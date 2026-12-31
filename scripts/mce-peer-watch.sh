#!/usr/bin/env bash
#
# mce-peer-watch.sh —— 运行在 local-server-002 的外部看门狗：盯 local-server-001 是否失联/重启/监控掉线
#
# 为什么需要它：001 的 mce-watch.sh 跑在 001 本机，如果 001 在 sync flood 后直接死机或
#   重启尚未起来，本机 timer 无法发告警；由另一台机器（002，192.168.1.90）每分钟通过 SSH
#   拉取 001 的状态快照来兜底，一旦 001 不可达 / boot_id 变化 / 开机日志出现 reset reason
#   或 Machine Check / cpu5&21 被重新 online / 本机 mce-watch.timer 掉线，就通过 002 的
#   飞书群机器人发送告警（同 boot 同类型只发一次，恢复时补发恢复/重启通知）。
#
# 部署：002 上 ~/.local/bin/mce-peer-watch.sh（来源仓库 scripts/mce-peer-watch.sh）
#       + /etc/systemd/system/mce-peer-watch.service + .timer（每 1 分钟，User=cc11001100）
# 状态：~/.local/state/mce-peer-watch/{state.json,run.log}（可用 MCE_PEER_STATE_DIR 覆盖）
# 凭据：~/.config/aigchub/feishu.env（FEISHU_WEBHOOK_URL / FEISHU_WEBHOOK_SECRET，权限 600）
#       任何输出/日志/状态都不打印 URL 或 secret 明文。
#
# 用法：
#   mce-peer-watch.sh                 正常轮询（systemd timer 每分钟调用）
#   mce-peer-watch.sh --dry-run       只打印判定，不发 HTTP、不写 state
#   mce-peer-watch.sh --test-notify   发一条测试卡片到飞书验证通道（不改 state）
#   mce-peer-watch.sh --status        打印 state.json
#   mce-peer-watch.sh --self-test     用临时状态目录 + 模拟快照跑全部场景自检
#
set -uo pipefail

exec /usr/bin/python3 -I - "$@" <<'PYEOF'
import base64, hashlib, hmac, json, os, shutil, subprocess, sys, tempfile, time, urllib.request, urllib.error
from datetime import datetime, timezone, timedelta

# ---------------------------------------------------------------- 配置
TZ = timezone(timedelta(hours=8))
PEER_USER = os.environ.get("MCE_PEER_USER", "cc11001100")
PEER_HOST = os.environ.get("MCE_PEER_HOST", "192.168.1.83")
STATE_DIR = os.environ.get("MCE_PEER_STATE_DIR", os.path.expanduser("~/.local/state/mce-peer-watch"))
STATE_FILE = os.path.join(STATE_DIR, "state.json")
LOG_FILE = os.path.join(STATE_DIR, "run.log")
FEISHU_ENV_FILE = os.environ.get("MCE_PEER_FEISHU_ENV", os.path.expanduser("~/.config/aigchub/feishu.env"))
BOOT_WINDOW_SECS = 180
WATCH_CPUS = (5, 21)

ARGS = sys.argv[1:]
DRY_RUN = "--dry-run" in ARGS
TEST_NOTIFY = "--test-notify" in ARGS
SELF_TEST = "--self-test" in ARGS
SHOW_STATUS = "--status" in ARGS

# 在 001 上执行的只读快照命令（输出用 --- 分段）
REMOTE_CMD = (
    "cat /proc/sys/kernel/random/boot_id; echo ---; "
    "cut -d. -f1 /proc/uptime; echo ---; "
    "systemctl is-active mce-watch.timer 2>/dev/null || true; echo ---; "
    "for c in 5 21; do printf 'cpu%s=' \"$c\"; cat /sys/devices/system/cpu/cpu$c/online 2>/dev/null || echo missing; done; echo ---; "
    "journalctl -k -b 0 -o short-unix --no-pager 2>/dev/null | grep -E 'Previous system reset reason|Machine Check: [0-9]+ Bank' | head -20 || true"
)


def now_str():
    return datetime.now(TZ).strftime("%Y-%m-%d %H:%M:%S +0800")


def log(msg, log_file=None):
    try:
        lf = log_file or LOG_FILE
        d = os.path.dirname(lf)
        if d:
            os.makedirs(d, exist_ok=True)
        with open(lf, "a", encoding="utf-8") as f:
            f.write(f"[{now_str()}] {msg}\n")
    except OSError:
        pass


def mask(s):
    if not s:
        return "<empty>"
    return s[:4] + "****" + s[-4:] if len(s) > 12 else s[:2] + "****"


# ---------------------------------------------------------------- 飞书（与 001 mce-watch.sh 相同签名方式）
def load_feishu_env():
    url = os.environ.get("FEISHU_WEBHOOK_URL", "")
    secret = os.environ.get("FEISHU_WEBHOOK_SECRET", "")
    try:
        with open(FEISHU_ENV_FILE, "r", encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                k, v = line.split("=", 1)
                k = k.strip()
                v = v.strip().strip('"').strip("'")
                if k == "FEISHU_WEBHOOK_URL" and not url:
                    url = v
                elif k == "FEISHU_WEBHOOK_SECRET" and not secret:
                    secret = v
    except OSError:
        pass
    return url, secret


def feishu_sign(secret, timestamp):
    string_to_sign = f"{timestamp}\n{secret}"
    digest = hmac.new(string_to_sign.encode("utf-8"), b"", digestmod=hashlib.sha256).digest()
    return base64.b64encode(digest).decode("utf-8")


def build_card(title, body_md, template="red"):
    return {
        "config": {"wide_screen_mode": True},
        "header": {"template": template, "title": {"tag": "plain_text", "content": title}},
        "elements": [
            {"tag": "div", "text": {"tag": "lark_md", "content": body_md}},
            {"tag": "note", "elements": [{"tag": "plain_text", "content": f"mce-peer-watch @ {os.uname().nodename} · {now_str()}"}]},
        ],
    }


def send_feishu(title, body_md, template="red", log_file=None):
    url, secret = load_feishu_env()
    if not url:
        log("feishu webhook url missing, skip notify", log_file)
        print("notify: missing FEISHU_WEBHOOK_URL", file=sys.stderr)
        return False, None
    body = {"msg_type": "interactive", "card": build_card(title, body_md, template)}
    if secret:
        ts = str(int(time.time()))
        body["timestamp"] = ts
        body["sign"] = feishu_sign(secret, ts)
    data = json.dumps(body, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json; charset=utf-8"}, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=15) as r:
            raw = r.read().decode("utf-8", "replace")
            status = r.status
    except urllib.error.HTTPError as e:
        log(f"feishu http error {e.code}", log_file)
        print(f"notify: http {e.code}", file=sys.stderr)
        return False, e.code
    except Exception as e:
        log(f"feishu request failed: {type(e).__name__}", log_file)
        print(f"notify: {type(e).__name__}", file=sys.stderr)
        return False, None
    try:
        resp = json.loads(raw)
    except ValueError:
        resp = {"raw": raw[:200]}
    code = resp.get("code", resp.get("StatusCode"))
    ok = status == 200 and code == 0
    log(f"feishu notify http={status} code={code} ok={ok}", log_file)
    return ok, resp


# ---------------------------------------------------------------- 采集 001 快照
def parse_snapshot(stdout, now=None):
    """把远程输出解析成 dict；格式不符返回 None。"""
    now = now or int(time.time())
    parts = (stdout or "").split("\n---\n")
    if len(parts) < 5:
        return None
    boot_id = parts[0].strip().splitlines()[0].strip() if parts[0].strip() else ""
    if not boot_id:
        return None
    try:
        uptime = int(parts[1].strip().splitlines()[0].strip())
    except (ValueError, IndexError):
        return None
    timer = (parts[2].strip().splitlines() or [""])[0].strip() or "unknown"
    cpu_online = {}
    for ln in parts[3].strip().splitlines():
        if "=" in ln:
            k, v = ln.split("=", 1)
            k = k.strip()
            if k.startswith("cpu"):
                try:
                    cpu_online[int(k[3:])] = v.strip()
                except ValueError:
                    pass
    klog = parts[4].splitlines() if len(parts) > 4 else []
    reset_lines = [ln.strip() for ln in klog if "Previous system reset reason" in ln]
    mce_lines = [ln.strip() for ln in klog if "Machine Check:" in ln]
    boot_epoch = now - uptime
    runtime_mce = 0
    for ln in mce_lines:
        ts_part = ln.split(None, 1)[0]
        try:
            ts = int(float(ts_part))
        except ValueError:
            continue
        if ts > boot_epoch + BOOT_WINDOW_SECS:
            runtime_mce += 1
    return {
        "boot_id": boot_id, "uptime": uptime, "timer": timer, "cpu_online": cpu_online,
        "reset_lines": reset_lines, "mce_lines": mce_lines, "boot_epoch": boot_epoch,
        "runtime_mce": runtime_mce,
    }


def fetch_snapshot(timeout=20):
    """SSH 到 001 拉快照；返回 (snapshot_or_None, error_str)。"""
    cmd = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5",
           "-o", "StrictHostKeyChecking=accept-new", f"{PEER_USER}@{PEER_HOST}", REMOTE_CMD]
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, "ssh timeout"
    except Exception as e:
        return None, f"ssh launch {type(e).__name__}"
    if p.returncode != 0:
        first = (p.stderr or "").strip().splitlines()[:1]
        return None, f"ssh rc={p.returncode} {first}"
    snap = parse_snapshot(p.stdout)
    if snap is None:
        return None, "snapshot parse failed"
    return snap, ""


# ---------------------------------------------------------------- 状态
def read_state(state_dir):
    try:
        with open(os.path.join(state_dir, "state.json"), "r", encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def write_state(state_dir, state):
    os.makedirs(state_dir, exist_ok=True)
    tmp = os.path.join(state_dir, "state.json.tmp")
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(state, f, ensure_ascii=False, indent=1)
    os.replace(tmp, os.path.join(state_dir, "state.json"))


# ---------------------------------------------------------------- 核心判定
def run_once(state_dir, snap, reachable, send=True, persist=True, log_file=None, dry_run=False, err=""):
    """执行一轮判定，返回 (alerts, state, summary)。"""
    state = read_state(state_dir)
    first_run = state is None
    if first_run:
        state = {"initialized": False, "boot_id": "", "alerted_keys": [], "unreachable_alerted": False,
                 "unreachable_since": 0, "created_ts": int(time.time())}
    alerted = list(state.get("alerted_keys", []))
    alerts = []

    def is_alerted(k):
        return k in alerted

    if not reachable:
        if not is_alerted("unreachable"):
            detail = [
                f"- 002 通过 SSH 无法访问 001（{PEER_USER}@{PEER_HOST}）：`{err}`",
                "- 可能性：001 正在重启 / 死机 / 网络异常；若 001 死亡则由 sync flood 等硬复位导致",
                f"- 上次已知 boot_id：`{state.get('boot_id') or '未知（尚未成功建立基线）'}`",
                f"- 上次可达时间：{datetime.fromtimestamp(state.get('last_seen_ts', 0), TZ).strftime('%Y-%m-%d %H:%M:%S %z') if state.get('last_seen_ts') else '无'}",
                "- 请登录 001 或查看其 IPMI/本地屏幕；恢复后 002 会自动补发重启报告",
            ]
            alerts.append({
                "key": "unreachable", "kind": "unreachable",
                "title": "[MCE-PEER] local-server-001 SSH 不可达（疑似死机/重启中）",
                "lines": detail, "template": "red",
            })
        state["unreachable_alerted"] = True
        if not state.get("unreachable_since"):
            state["unreachable_since"] = int(time.time())
        state["last_run_ts"] = int(time.time())
        new_alerts = [a for a in alerts if a["key"] not in alerted]
        for a in new_alerts:
            alerted.append(a["key"])
        state["alerted_keys"] = alerted[-200:]
        summary = f"reachable=False first={first_run} alerts={len(new_alerts)} err={err}"
        if new_alerts and send and not dry_run:
            ok, _ = send_feishu(new_alerts[0]["title"], "\n".join(new_alerts[0]["lines"]),
                                template=new_alerts[0]["template"], log_file=log_file)
            summary += f" feishu_ok={ok}"
        elif new_alerts and not send:
            for a in new_alerts:
                print("ALERT " + json.dumps(a, ensure_ascii=False))
        if persist and not dry_run:
            write_state(state_dir, state)
        log(f"[peer] {summary}", log_file)
        return new_alerts, state, summary

    # ---- 可达
    boot_id = snap["boot_id"]
    if not state.get("initialized") or not state.get("boot_id"):
        # 首次建立基线：不补发历史告警
        state.update({"initialized": True, "boot_id": boot_id, "unreachable_alerted": False,
                      "unreachable_since": 0, "last_seen_ts": int(time.time()),
                      "baseline_reset_lines": snap["reset_lines"], "baseline_mce_lines": snap["mce_lines"]})
        summary = f"reachable=True first=True baseline boot={boot_id[:8]} alerts=0"
        if persist and not dry_run:
            write_state(state_dir, state)
        log(f"[peer] {summary}", log_file)
        return [], state, summary

    prev_boot = state.get("boot_id")
    was_unreachable = state.get("unreachable_alerted", False)
    was_unreachable_since = state.get("unreachable_since", 0)

    if boot_id != prev_boot:
        key = f"reboot:{boot_id}"
        if not is_alerted(key):
            detail = []
            if was_unreachable:
                detail.append(f"- 001 曾在 {datetime.fromtimestamp(was_unreachable_since, TZ).strftime('%Y-%m-%d %H:%M:%S %z') if was_unreachable_since else '?'} 起 SSH 不可达，恢复后发现已重启")
            detail.append(f"- 001 boot_id 变化：`{prev_boot}` → `{boot_id}`")
            if snap["reset_lines"]:
                for ln in snap["reset_lines"][:3]:
                    detail.append(f"- 开机日志复位原因：`{ln.split('kernel: ', 1)[-1]}`")
            else:
                detail.append("- 开机日志未出现 reset reason 行（可能为正常关机重启，或日志已轮转）")
            for ln in snap["mce_lines"][:6]:
                detail.append(f"- 启动残留 Machine Check：`{ln.split('kernel: ', 1)[-1][:140]}`")
            if not snap["reset_lines"] and not snap["mce_lines"]:
                detail.append("- 启动日志未见 Machine Check 残留")
            detail.append(f"- 001 当前 uptime：{snap['uptime']}s")
            alerts.append({
                "key": key, "kind": "reboot",
                "title": "[MCE-PEER] local-server-001 已重启（boot_id 变化）",
                "lines": detail, "template": "red",
            })
        state["boot_id"] = boot_id
        state["unreachable_alerted"] = False
        state["unreachable_since"] = 0
    else:
        if was_unreachable:
            key = f"recovered:{boot_id}:{was_unreachable_since}"
            if not is_alerted(key):
                alerts.append({
                    "key": key, "kind": "recovered",
                    "title": "[MCE-PEER] local-server-001 已恢复 SSH 可达（未重启）",
                    "lines": [
                        f"- 001 的 boot_id 未变化：`{boot_id}`，之前为网络/SSH 短时不可达",
                        f"- 当前 uptime：{snap['uptime']}s",
                    ],
                    "template": "blue",
                })
            state["unreachable_alerted"] = False
            state["unreachable_since"] = 0

    # 001 本机监控 timer 是否掉线（双保险：001 自己挂了就没人报）
    if snap["timer"] != "active":
        key = f"timer-down:{boot_id}"
        if not is_alerted(key):
            alerts.append({
                "key": key, "kind": "timer-down",
                "title": "[MCE-PEER] local-server-001 本机 mce-watch.timer 未 active",
                "lines": [
                    f"- 001 上 `systemctl is-active mce-watch.timer` 返回 `{snap['timer']}`",
                    "- 请到 001 检查 `systemctl status mce-watch.timer mce-watch.service` 与 `journalctl -u mce-watch -n 20`",
                    f"- boot_id：`{boot_id}`",
                ],
                "template": "orange",
            })

    # 001 上 core 5 隔离是否失效（002 侧双保险）
    for c in WATCH_CPUS:
        v = snap["cpu_online"].get(c)
        if v is not None and v != "0":
            key = f"core-online:{boot_id}:{c}"
            if not is_alerted(key):
                alerts.append({
                    "key": key, "kind": "core-online",
                    "title": f"[MCE-PEER] local-server-001 故障核 cpu{c} 隔离失效",
                    "lines": [
                        f"- 002 从 001 读到 cpu{c}/online = `{v}`（预期 0：core 5 的 SMT 线程应保持离线）",
                        "- 请到 001 检查 `systemctl status cpu-core5-isolate.service` 与 `/usr/local/bin/cpu-core5-isolate.sh`",
                        f"- boot_id：`{boot_id}`",
                    ],
                    "template": "orange",
                })

    # 001 运行期新增 Machine Check（当前 boot 启动 180s 之后的 MCE 行）
    n_rt = snap.get("runtime_mce", 0)
    if n_rt > state.get("runtime_mce_count", 0):
        key = f"runtime-mce:{boot_id}:{n_rt}"
        if not is_alerted(key):
            alerts.append({
                "key": key, "kind": "runtime-mce",
                "title": "[MCE-PEER] local-server-001 运行期新增 Machine Check",
                "lines": [
                    f"- 001 当前 boot 运行期（启动 180s 后）新增 Machine Check 行 {n_rt} 条",
                    f"- boot_id：`{boot_id}` · uptime：{snap['uptime']}s",
                    "- 请到 001 看 `journalctl -k -b 0 | grep -E 'Machine Check|reset reason'`",
                ],
                "template": "red",
            })
    state["runtime_mce_count"] = max(state.get("runtime_mce_count", 0), n_rt)
    state["last_seen_ts"] = int(time.time())
    state["last_run_ts"] = int(time.time())
    state["last_uptime"] = snap["uptime"]

    new_alerts = [a for a in alerts if a["key"] not in alerted]
    for a in new_alerts:
        alerted.append(a["key"])
    state["alerted_keys"] = alerted[-200:]

    summary = f"reachable=True boot={boot_id[:8]} alerts={len(new_alerts)} keys={[a['key'] for a in new_alerts]}"
    if new_alerts and send and not dry_run:
        title = new_alerts[0]["title"] if len(new_alerts) == 1 else \
            f"[MCE-PEER] local-server-001 检测到 {len(new_alerts)} 项异常"
        md = "\n\n".join(f"**{a['kind']}**\n" + "\n".join(a["lines"]) for a in new_alerts)
        ok, _ = send_feishu(title, md, template=new_alerts[0]["template"], log_file=log_file)
        summary += f" feishu_ok={ok}"
    elif new_alerts and not send:
        for a in new_alerts:
            print("ALERT " + json.dumps(a, ensure_ascii=False))

    if persist and not dry_run:
        write_state(state_dir, state)
    log(f"[peer] {summary}", log_file)
    return new_alerts, state, summary


# ---------------------------------------------------------------- 自检
def self_test():
    tmp = tempfile.mkdtemp(prefix="mce-peer-selftest-")
    lf = os.path.join(tmp, "run.log")
    passed = 0
    failed = 0

    def check(name, cond, extra=""):
        nonlocal passed, failed
        if cond:
            passed += 1
            print(f"[PASS] {name}")
        else:
            failed += 1
            print(f"[FAIL] {name} {extra}")

    def snap(boot_id, uptime=100, timer="active", cores=None, reset=None, mce=None, runtime_mce=0):
        return {"boot_id": boot_id, "uptime": uptime, "timer": timer,
                "cpu_online": cores if cores is not None else {5: "0", 21: "0"},
                "reset_lines": reset or [], "mce_lines": mce or [], "boot_epoch": 0,
                "runtime_mce": runtime_mce}

    # 场景 1：首次可达 → 只建基线不告警；随后正常轮询不告警
    a, st, _ = run_once(tmp, snap("b1"), True, send=False, persist=True, log_file=lf)
    check("场景1 首次建立基线不告警", len(a) == 0 and st["initialized"] is True and st["boot_id"] == "b1", str(a))
    a, st, _ = run_once(tmp, snap("b1", uptime=500), True, send=False, persist=True, log_file=lf)
    check("场景1 正常轮询不告警", len(a) == 0, str(a))

    # 场景 2：SSH 不可达 → 告警 1 条；连续不可达不重复
    a, st, _ = run_once(tmp, None, False, send=False, persist=True, log_file=lf, err="ssh rc=255")
    check("场景2 不可达告警 1 条", len(a) == 1 and a[0]["kind"] == "unreachable", str(a))
    a, st, _ = run_once(tmp, None, False, send=False, persist=True, log_file=lf, err="ssh rc=255")
    check("场景2 连续不可达不重复告警", len(a) == 0, str(a))

    # 场景 3：恢复可达、boot_id 未变 → 发「恢复（未重启）」通知 1 条，再跑不重复
    a, st, _ = run_once(tmp, snap("b1", uptime=900), True, send=False, persist=True, log_file=lf)
    check("场景3 恢复未重启发恢复通知 1 条", len(a) == 1 and a[0]["kind"] == "recovered", str(a))
    a, st, _ = run_once(tmp, snap("b1", uptime=960), True, send=False, persist=True, log_file=lf)
    check("场景3 再轮询不重复告警", len(a) == 0, str(a))

    # 场景 4：不可达之后恢复且 boot_id 变化（sync flood 重启） → 重启告警 1 条，含 0x08000800 与 CPU 5 Bank 5
    run_once(tmp, None, False, send=False, persist=True, log_file=lf, err="ssh rc=255")
    rst = ["1798731000 local-server-001 kernel: x86/amd: Previous system reset reason [0x08000800]: an uncorrected error caused a data fabric sync flood event"]
    mce = ["1798731001 local-server-001 kernel: mce: [Hardware Error]: CPU 5: Machine Check: 0 Bank 5: bea0000000000108",
           "1798731001 local-server-001 kernel: mce: [Hardware Error]: CPU 21: Machine Check: 0 Bank 5: baa0000000090150"]
    a, st, _ = run_once(tmp, snap("b2", uptime=120, reset=rst, mce=mce), True, send=False, persist=True, log_file=lf)
    body = json.dumps(a, ensure_ascii=False)
    check("场景4 重启告警 1 条", len(a) == 1 and a[0]["kind"] == "reboot", str(a))
    check("场景4 告警含 0x08000800 与 CPU 5 Bank 5、CPU 21 Bank 5",
          "0x08000800" in body and "CPU 5: Machine Check: 0 Bank 5" in body and "CPU 21: Machine Check: 0 Bank 5" in body, body[:500])
    check("场景4 告警提及曾不可达", "不可达" in body, body[:300])
    a, st, _ = run_once(tmp, snap("b2", uptime=180, reset=rst, mce=mce), True, send=False, persist=True, log_file=lf)
    check("场景4 同 boot 重复运行不重复告警", len(a) == 0, str(a))

    # 场景 5：001 本机 mce-watch.timer 未 active → 告警 1 条
    a, st, _ = run_once(tmp, snap("b2", uptime=240, timer="inactive"), True, send=False, persist=True, log_file=lf)
    check("场景5 timer 掉线告警 1 条", len(a) == 1 and a[0]["kind"] == "timer-down", str(a))
    a, st, _ = run_once(tmp, snap("b2", uptime=300, timer="inactive"), True, send=False, persist=True, log_file=lf)
    check("场景5 重复运行不重复告警", len(a) == 0, str(a))

    # 场景 6：cpu5 被重新 online → 告警 1 条
    a, st, _ = run_once(tmp, snap("b2", uptime=360, cores={5: "1", 21: "0"}), True, send=False, persist=True, log_file=lf)
    check("场景6 cpu5 online 告警 1 条", len(a) == 1 and a[0]["kind"] == "core-online", str(a))

    # 场景 7：运行期新增 MCE → 告警 1 条
    a, st, _ = run_once(tmp, snap("b2", uptime=420, runtime_mce=1), True, send=False, persist=True, log_file=lf)
    check("场景7 运行期新增 MCE 告警 1 条", len(a) == 1 and a[0]["kind"] == "runtime-mce", str(a))
    a, st, _ = run_once(tmp, snap("b2", uptime=480, runtime_mce=1), True, send=False, persist=True, log_file=lf)
    check("场景7 重复运行不重复告警", len(a) == 0, str(a))

    # 场景 8：dry-run 不落盘
    st_before = open(os.path.join(tmp, "state.json"), "r", encoding="utf-8").read()
    run_once(tmp, None, False, send=False, persist=True, log_file=lf, err="x", dry_run=True)
    st_after = open(os.path.join(tmp, "state.json"), "r", encoding="utf-8").read()
    check("场景8 dry-run 不写 state", st_before == st_after)

    # 场景 9：快照解析
    sample = ("6195106c-e11c-4e24-b83e-37cbeb51d01c\n---\n12345\n---\nactive\n---\ncpu5=0\ncpu21=0\n---\n"
              "1798725166 local-server-001 kernel: x86/amd: Previous system reset reason [0x08000800]: an uncorrected error caused a data fabric sync flood event\n"
              "1798725166 local-server-001 kernel: mce: [Hardware Error]: CPU 5: Machine Check: 0 Bank 5: bea0000000000108\n")
    ps = parse_snapshot(sample, now=1798725166 + 12345)  # now - uptime == boot_epoch == MCE 行的 ts
    check("场景9 快照解析正确", ps is not None and ps["boot_id"].startswith("6195106c") and ps["uptime"] == 12345
          and ps["timer"] == "active" and ps["cpu_online"] == {5: "0", 21: "0"} and len(ps["reset_lines"]) == 1
          and len(ps["mce_lines"]) == 1 and ps["runtime_mce"] == 0, str(ps))

    # 场景 10：日志不泄漏凭据
    leaked = False
    try:
        txt = open(lf, "r", encoding="utf-8").read()
        url, secret = load_feishu_env()
        if url and url in txt:
            leaked = True
        if secret and secret in txt:
            leaked = True
    except OSError:
        pass
    check("场景10 run.log 不含 webhook URL/secret 明文", not leaked)

    shutil.rmtree(tmp, ignore_errors=True)
    print(f"----\nself-test: PASS={passed} FAIL={failed}")
    return 0 if failed == 0 else 1


# ---------------------------------------------------------------- 入口
def main():
    if SHOW_STATUS:
        st = read_state(STATE_DIR)
        print(json.dumps(st, ensure_ascii=False, indent=1) if st else "no state file")
        return 0
    if TEST_NOTIFY:
        ok, _ = send_feishu("[MCE-PEER] 测试通知",
                            "- 这是一条来自 local-server-002 `mce-peer-watch.sh --test-notify` 的测试卡片，验证 001 外部看门狗飞书通道可用。\n"
                            "- 正式告警会在 001 失联 / 重启（boot_id 变化）/ 开机日志出现 MCE / timer 掉线 / core 隔离失效时发送。",
                            template="blue")
        print(f"test-notify ok={ok}")
        return 0 if ok else 1
    if SELF_TEST:
        return self_test()

    snap, err = fetch_snapshot()
    reachable = snap is not None
    alerts, state, summary = run_once(STATE_DIR, snap, reachable, err=err, dry_run=DRY_RUN)
    if DRY_RUN:
        print(f"dry-run: {summary}")
        for a in alerts:
            print("DRY-RUN would alert: " + a["kind"] + " | " + a["title"])
    print(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
PYEOF
