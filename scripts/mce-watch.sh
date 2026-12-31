#!/usr/bin/env bash
#
# mce-watch.sh —— local-server-001 AMD MCE / data fabric sync flood 重启与硬件异常监控埋点
#
# 背景：2026-12-31 local-server-001 一天内硬复位 9 次，根因为物理核 core 5（cpu5/cpu21）
#   在 MC5 Bank 5 报不可纠正错误触发 data fabric sync flood（详见 docs/audits/2027-01-01-repeated-reboot-mce-rootcause.md）。
#   已做软件侧缓解（隔离 core 5 + rasdaemon + 新内核）。本脚本负责「下次再发生时我们自己能知道」：
#   它监听三类信号并通过飞书群机器人告警：
#     1) 非干净关机/硬复位重启：比较 boot_id 变化 + 干净关机标记，并读取启动日志中的
#        `Previous system reset reason [..]` 与启动瞬间上报的 Machine Check 行（含 CPU/Bank）；
#     2) 运行期新增 Machine Check：当前 boot 启动 180s 之后的新 MCE 行（超过已记录计数时告警一次）；
#     3) core 隔离失效：cpu5 / cpu21 任一被重新 online（online != 0）时告警一次。
#   同 boot 同类型告警只发一次（状态文件去重），跨重启保留记录。
#
# 状态/日志/凭据：
#   状态目录：/var/lib/mce-watch/（可用 MCE_WATCH_STATE_DIR 覆盖）
#     state.json            当前 boot_id、运行期 MCE 计数、已告警 key
#     clean-shutdown.json   干净关机标记（由 mce-watch-clean-shutdown.service 关机时写入并消费）
#     run.log               每轮检查摘要（不含任何凭据）
#   飞书凭据：/home/cc11001100/.config/aigchub/feishu.env（FEISHU_WEBHOOK_URL / FEISHU_WEBHOOK_SECRET，权限 600）
#     也可用 MCE_WATCH_FEISHU_ENV 覆盖路径；任何输出/日志/状态均不打印 URL 或 secret 明文。
#
# 用法：
#   mce-watch.sh                 正常轮询（systemd timer 每 2 分钟调用），有新异常才发飞书
#   mce-watch.sh --dry-run       只判定并打印将要发送的告警，不发 HTTP、不写 state
#   mce-watch.sh --test-notify   立即发一条测试卡片到飞书，验证通道（不改 state）
#   mce-watch.sh --status        打印 state.json 摘要
#   mce-watch.sh --self-test     用临时状态目录 + 样本日志跑全部判定场景的自检（不碰真实 state、不发 HTTP）
#
set -uo pipefail

exec /usr/bin/python3 -I - "$@" <<'PYEOF'
import base64, hashlib, hmac, json, os, re, subprocess, sys, tempfile, time, urllib.request, urllib.error
from datetime import datetime, timezone, timedelta

# ---------------------------------------------------------------- 配置
TZ = timezone(timedelta(hours=8))
STATE_DIR = os.environ.get("MCE_WATCH_STATE_DIR", "/var/lib/mce-watch")
STATE_FILE = os.path.join(STATE_DIR, "state.json")
CLEAN_FILE = os.path.join(STATE_DIR, "clean-shutdown.json")
LOG_FILE = os.path.join(STATE_DIR, "run.log")
FEISHU_ENV_FILE = os.environ.get("MCE_WATCH_FEISHU_ENV", "/home/cc11001100/.config/aigchub/feishu.env")
BOOT_WINDOW_SECS = 180  # boot_epoch 之后这么多秒内的日志算「启动残留」，之后算「运行期」
WATCH_CPUS = (5, 21)    # 已隔离的故障物理核 core 5 的两个 SMT 线程

ARGS = sys.argv[1:]
DRY_RUN = "--dry-run" in ARGS
TEST_NOTIFY = "--test-notify" in ARGS
SELF_TEST = "--self-test" in ARGS
SHOW_STATUS = "--status" in ARGS
MARK_CLEAN = "--mark-clean" in ARGS

MCE_RE = re.compile(r"mce: \[Hardware Error\]: CPU (\d+): Machine Check: (\d+) Bank (\d+): ([0-9a-fA-F]+)")
RESET_RE = re.compile(r"Previous system reset reason \[(0x[0-9a-fA-F]+)\](?::\s*(.*))?")
PROC_RE = re.compile(r"mce: \[Hardware Error\]: PROCESSOR")


def now_str():
    return datetime.now(TZ).strftime("%Y-%m-%d %H:%M:%S +0800")


def log(msg, log_file=None):
    try:
        d = os.path.dirname(log_file or LOG_FILE)
        if d:
            os.makedirs(d, exist_ok=True)
        with open(log_file or LOG_FILE, "a", encoding="utf-8") as f:
            f.write(f"[{now_str()}] {msg}\n")
    except OSError:
        pass


def mask(s):
    if not s:
        return "<empty>"
    return s[:4] + "****" + s[-4:] if len(s) > 12 else s[:2] + "****"


# ---------------------------------------------------------------- 飞书（复用 feishu-gitwatch 的签名方式，绝不打印凭据）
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
            {"tag": "note", "elements": [{"tag": "plain_text", "content": f"mce-watch @ {os.uname().nodename} · {now_str()}"}]},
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


# ---------------------------------------------------------------- 采集（真机 / 测试可注入）
def read_kernel_log():
    """返回 [(epoch 秒, 行文本)]；读当前 boot 的 kernel 日志（short-unix 格式）。"""
    try:
        p = subprocess.run(
            ["journalctl", "-k", "-b", "0", "-o", "short-unix", "--no-pager"],
            capture_output=True, text=True, timeout=60,
        )
    except Exception as e:
        log(f"journalctl failed to launch: {type(e).__name__}")
        return []
    if p.returncode != 0:
        log(f"journalctl rc={p.returncode}: {(p.stderr or '').strip().splitlines()[:1]}")
        return []
    lines = []
    for ln in p.stdout.splitlines():
        parts = ln.split(None, 1)
        if len(parts) < 2:
            continue
        try:
            ts = int(float(parts[0]))
        except ValueError:
            continue
        lines.append((ts, parts[1]))
    return lines


def get_boot_id():
    try:
        with open("/proc/sys/kernel/random/boot_id", "r", encoding="utf-8") as f:
            return f.read().strip()
    except OSError:
        return "unknown"


def get_boot_epoch():
    try:
        with open("/proc/uptime", "r", encoding="utf-8") as f:
            up = float(f.read().split()[0])
        return int(time.time() - up)
    except (OSError, ValueError):
        return int(time.time())


def get_cpu_online():
    """返回 {cpu: online 文件内容字符串}；文件不存在（如 cpu0）按 '1' 处理。"""
    out = {}
    for c in WATCH_CPUS:
        p = f"/sys/devices/system/cpu/cpu{c}/online"
        try:
            with open(p, "r", encoding="utf-8") as f:
                out[c] = f.read().strip()
        except OSError:
            out[c] = "missing"
    return out


def parse_mce(line):
    m = MCE_RE.search(line)
    if not m:
        return None
    return {"cpu": int(m.group(1)), "node": int(m.group(2)), "bank": int(m.group(3)), "status": m.group(4)}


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


def consume_clean_marker(state_dir, old_boot_id):
    """读取并消费干净关机标记；返回 True 表示 old_boot_id 是干净关机。"""
    p = os.path.join(state_dir, "clean-shutdown.json")
    try:
        with open(p, "r", encoding="utf-8") as f:
            data = json.load(f)
    except (OSError, ValueError):
        return False
    try:
        os.remove(p)
    except OSError:
        pass
    return data.get("boot_id") == old_boot_id


# ---------------------------------------------------------------- 核心判定
def run_once(state_dir, boot_id=None, boot_epoch=None, log_lines=None, cpu_online=None,
             send=True, persist=True, log_file=None):
    """执行一轮检查，返回 (alerts, state, summary)。

    alerts: [{"key","kind","title","lines":[...],"template"}]
    """
    boot_id = boot_id or get_boot_id()
    boot_epoch = boot_epoch or get_boot_epoch()
    if log_lines is None:
        log_lines = read_kernel_log()
    if cpu_online is None:
        cpu_online = get_cpu_online()

    state = read_state(state_dir)
    first_run = state is None
    if first_run:
        state = {"boot_id": boot_id, "boot_epoch": boot_epoch, "runtime_mce_count": 0,
                 "alerted_keys": [], "created_ts": int(time.time())}
    alerted = list(state.get("alerted_keys", []))
    alerts = []

    def is_alerted(key):
        return key in alerted

    # --- 1) 重启判定（boot_id 变化）
    reboot_info = None
    if state.get("boot_id") != boot_id:
        old_boot = state.get("boot_id", "")
        clean = consume_clean_marker(state_dir, old_boot)
        boot_lines = [(ts, ln) for ts, ln in log_lines if ts <= boot_epoch + BOOT_WINDOW_SECS]
        reset_lines = [ln for _, ln in boot_lines if RESET_RE.search(ln)]
        boot_mces = [parse_mce(ln) for _, ln in boot_lines if parse_mce(ln)]
        dirty = not clean
        if (dirty or reset_lines) and not is_alerted(f"reboot:{boot_id}"):
            detail = []
            if clean:
                detail.append("- 关机方式：干净关机（shutdown 标记匹配）但启动日志出现 reset reason / MCE 残留")
            else:
                detail.append("- 关机方式：**非干净关机 / 硬复位**（未找到匹配的 clean-shutdown 标记）")
            for ln in reset_lines[:3]:
                m = RESET_RE.search(ln)
                detail.append(f"- 复位原因：`{m.group(1)}` {m.group(2) or ''}".strip())
            for mc in boot_mces[:6]:
                detail.append(f"- 启动残留 MCE：CPU {mc['cpu']} Bank {mc['bank']} status `{mc['status']}`")
            detail.append(f"- 上一 boot_id：`{old_boot}` → 当前 boot_id：`{boot_id}`")
            detail.append(f"- 本机启动时间：{datetime.fromtimestamp(boot_epoch, TZ).strftime('%Y-%m-%d %H:%M:%S %z')}")
            alerts.append({
                "key": f"reboot:{boot_id}", "kind": "reboot",
                "title": "[MCE-WATCH] local-server-001 异常重启（疑似 MCE / sync flood）",
                "lines": detail, "template": "red",
            })
            reboot_info = detail
        state["boot_id"] = boot_id
        state["boot_epoch"] = boot_epoch
        state["runtime_mce_count"] = 0
    else:
        state["boot_epoch"] = boot_epoch
        state.setdefault("runtime_mce_count", 0)

    # --- 2) 运行期新增 Machine Check（启动 180s 之后的行）
    runtime_mce = []
    for ts, ln in log_lines:
        if ts <= boot_epoch + BOOT_WINDOW_SECS:
            continue
        mc = parse_mce(ln)
        if mc:
            runtime_mce.append(mc)
    if not first_run and len(runtime_mce) > state.get("runtime_mce_count", 0):
        new = runtime_mce[state.get("runtime_mce_count", 0):]
        key = f"runtime-mce:{boot_id}:{len(runtime_mce)}"
        if not is_alerted(key):
            detail = [f"- 当前 boot 运行期新增 Machine Check **{len(new)}** 条（累计 {len(runtime_mce)} 条）"]
            for mc in new[:6]:
                detail.append(f"- CPU {mc['cpu']} Bank {mc['bank']} status `{mc['status']}`")
            detail.append(f"- boot_id：`{boot_id}` · uptime 约 {max(0, int(time.time() - boot_epoch))}s")
            alerts.append({
                "key": key, "kind": "runtime-mce",
                "title": "[MCE-WATCH] local-server-001 运行期新增 Machine Check",
                "lines": detail, "template": "red",
            })
        state["runtime_mce_count"] = len(runtime_mce)
    else:
        state["runtime_mce_count"] = max(state.get("runtime_mce_count", 0), len(runtime_mce))

    # --- 3) 隔离失效：cpu5 / cpu21 被重新 online
    for c in WATCH_CPUS:
        v = cpu_online.get(c)
        if v is not None and v != "0":
            key = f"core-online:{boot_id}:{c}"
            if not is_alerted(key):
                alerts.append({
                    "key": key, "kind": "core-online",
                    "title": f"[MCE-WATCH] local-server-001 故障核 cpu{c} 隔离失效",
                    "lines": [
                        f"- cpu{c}/online = `{v}`（预期 0：core 5 的 SMT 线程应保持离线）",
                        f"- 请检查 `systemctl status cpu-core5-isolate.service` 与 `/usr/local/bin/cpu-core5-isolate.sh`",
                        f"- boot_id：`{boot_id}`",
                    ],
                    "template": "orange",
                })

    # --- 发送 / 记录
    new_alerts = [a for a in alerts if a["key"] not in alerted]
    for a in new_alerts:
        alerted.append(a["key"])
    state["alerted_keys"] = alerted[-200:]
    state["last_run_ts"] = int(time.time())
    state["last_run_boot_id"] = boot_id

    tag = "self-test" if log_file and log_file != LOG_FILE else "watch"
    summary = f"boot={boot_id[:8]} first={first_run} alerts={len(new_alerts)} keys={[a['key'] for a in new_alerts]}"

    if new_alerts and send and not DRY_RUN:
        title = new_alerts[0]["title"] if len(new_alerts) == 1 else \
            f"[MCE-WATCH] local-server-001 检测到 {len(new_alerts)} 项异常"
        md_parts = []
        for a in new_alerts:
            md_parts.append(f"**{a['kind']}**\n" + "\n".join(a["lines"]))
        ok, _ = send_feishu(title, "\n\n".join(md_parts), template=new_alerts[0]["template"], log_file=log_file)
        summary += f" feishu_ok={ok}"
    elif new_alerts and not send:
        for a in new_alerts:
            print("ALERT " + json.dumps(a, ensure_ascii=False))

    if persist and not DRY_RUN:
        write_state(state_dir, state)
    log(f"[{tag}] {summary}", log_file)
    return new_alerts, state, summary


# ---------------------------------------------------------------- 自检
def self_test():
    def reset_line(code="0x08000800", msg="an uncorrected error caused a data fabric sync flood event"):
        return f"local-server-001 kernel: x86/amd: Previous system reset reason [{code}]: {msg}"

    def mce_line(cpu, bank, status):
        return f"local-server-001 kernel: mce: [Hardware Error]: CPU {cpu}: Machine Check: 0 Bank {bank}: {status}"

    tmp = tempfile.mkdtemp(prefix="mce-watch-selftest-")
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

    OFF = {5: "0", 21: "0"}
    ON5 = {5: "1", 21: "0"}

    # 场景 1：首次运行只建立基线，不告警
    a, st, _ = run_once(tmp, boot_id="b1", boot_epoch=1000,
                        log_lines=[(1001, reset_line()), (1001, mce_line(5, 5, "bea0000000000108"))],
                        cpu_online=OFF, send=False, persist=True, log_file=lf)
    check("场景1 首次基线不告警", len(a) == 0, f"alerts={a}")
    check("场景1 基线 state 已生成", st["boot_id"] == "b1" and st["runtime_mce_count"] == 0, str(st))

    # 场景 2：干净关机后正常重启，不告警
    with open(os.path.join(tmp, "clean-shutdown.json"), "w") as f:
        json.dump({"boot_id": "b1", "ts": 1900}, f)
    a, st, _ = run_once(tmp, boot_id="b2", boot_epoch=2000, log_lines=[],
                        cpu_online=OFF, send=False, persist=True, log_file=lf)
    check("场景2 干净关机重启不告警", len(a) == 0, f"alerts={a}")
    check("场景2 clean 标记已消费", not os.path.exists(os.path.join(tmp, "clean-shutdown.json")))
    check("场景2 boot_id 已更新为 b2", st["boot_id"] == "b2", st["boot_id"])

    # 场景 3：非干净关机 + sync flood 重启 → 告警一次，含 reset reason 与 CPU/Bank
    log3 = [(3001, reset_line()), (3001, mce_line(5, 5, "bea0000000000108")), (3001, mce_line(21, 5, "baa0000000090150"))]
    a, st, _ = run_once(tmp, boot_id="b3", boot_epoch=3000, log_lines=log3,
                        cpu_online=OFF, send=False, persist=True, log_file=lf)
    body = json.dumps(a, ensure_ascii=False)
    check("场景3 硬复位重启告警 1 条", len(a) == 1 and a[0]["kind"] == "reboot", f"alerts={a}")
    check("场景3 告警含 0x08000800 与 CPU 5 Bank 5",
          "0x08000800" in body and "CPU 5 Bank 5" in body and "CPU 21 Bank 5" in body, body[:400])
    check("场景3 boot_id 更新为 b3", st["boot_id"] == "b3")

    # 场景 4：同 boot 重复运行不重复告警
    a, st, _ = run_once(tmp, boot_id="b3", boot_epoch=3000, log_lines=log3,
                        cpu_online=OFF, send=False, persist=True, log_file=lf)
    check("场景4 同 boot 重复运行不重复告警", len(a) == 0, f"alerts={a}")

    # 场景 5：运行期（boot 后 >180s）新增 Machine Check → 告警一次；再跑不重复
    log5 = log3 + [(3500, mce_line(7, 1, "bea0000000000108"))]
    a, st, _ = run_once(tmp, boot_id="b3", boot_epoch=3000, log_lines=log5,
                        cpu_online=OFF, send=False, persist=True, log_file=lf)
    check("场景5 运行期新增 MCE 告警 1 条", len(a) == 1 and a[0]["kind"] == "runtime-mce", f"alerts={a}")
    check("场景5 告警含 CPU 7 Bank 1", "CPU 7 Bank 1" in json.dumps(a, ensure_ascii=False))
    a, st, _ = run_once(tmp, boot_id="b3", boot_epoch=3000, log_lines=log5,
                        cpu_online=OFF, send=False, persist=True, log_file=lf)
    check("场景5 重复运行不重复告警", len(a) == 0, f"alerts={a}")

    # 场景 6：cpu5 被重新 online → 告警一次；再跑不重复
    a, st, _ = run_once(tmp, boot_id="b3", boot_epoch=3000, log_lines=log5,
                        cpu_online=ON5, send=False, persist=True, log_file=lf)
    check("场景6 cpu5 重新 online 告警 1 条", len(a) == 1 and a[0]["kind"] == "core-online", f"alerts={a}")
    a, st, _ = run_once(tmp, boot_id="b3", boot_epoch=3000, log_lines=log5,
                        cpu_online=ON5, send=False, persist=True, log_file=lf)
    check("场景6 重复运行不重复告警", len(a) == 0, f"alerts={a}")

    # 场景 7：--dry-run 不写 state
    st_before = read_state(tmp)
    a, _, _ = run_once(tmp, boot_id="b4", boot_epoch=4000,
                       log_lines=[(4001, reset_line()), (4001, mce_line(5, 5, "bea0000000000108"))],
                       cpu_online=OFF, send=False, persist=True, log_file=lf)
    st_after = read_state(tmp)
    check("场景7 新 boot 的告警不影响旧 state (先验证 b4 产生告警)", len(a) == 1, f"alerts={a}")
    # 重新写回，再以 dry-run 验证不落盘
    a, _, _ = run_once(tmp, boot_id="b5", boot_epoch=5000, log_lines=[], cpu_online=OFF,
                       send=False, persist=True, log_file=lf)
    st_dry_before = read_state(tmp)
    old_dry = DRY_RUN
    globals()["DRY_RUN"] = True
    try:
        a, _, _ = run_once(tmp, boot_id="b6", boot_epoch=6000, log_lines=[], cpu_online=OFF,
                           send=False, persist=True, log_file=lf)
    finally:
        globals()["DRY_RUN"] = old_dry
    st_dry_after = read_state(tmp)
    check("场景7 --dry-run 不写 state", st_dry_before == st_dry_after, "state changed during dry-run")

    # 场景 8：日志不泄漏凭据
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
    check("场景8 run.log 不含 webhook URL/secret 明文", not leaked)

    try:
        import shutil
        shutil.rmtree(tmp, ignore_errors=True)
    except Exception:
        pass
    print(f"----\nself-test: PASS={passed} FAIL={failed}")
    return 0 if failed == 0 else 1


# ---------------------------------------------------------------- 入口
def mark_clean(state_dir):
    """关机时由 mce-watch-clean-shutdown.service 调用：记录当前 boot_id 为干净关机。"""
    os.makedirs(state_dir, exist_ok=True)
    data = {"boot_id": get_boot_id(), "ts": int(time.time())}
    tmp = os.path.join(state_dir, "clean-shutdown.json.tmp")
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f)
    os.replace(tmp, os.path.join(state_dir, "clean-shutdown.json"))
    log("marked clean shutdown for boot " + data["boot_id"][:8])
    return 0


def main():
    if MARK_CLEAN:
        return mark_clean(STATE_DIR)
    if SHOW_STATUS:
        st = read_state(STATE_DIR)
        print(json.dumps(st, ensure_ascii=False, indent=1) if st else "no state file")
        return 0
    if TEST_NOTIFY:
        ok, _ = send_feishu("[MCE-WATCH] 测试通知",
                            "- 这是一条来自 local-server-001 `mce-watch.sh --test-notify` 的测试卡片，验证飞书告警通道可用。\n"
                            "- 正式告警会在非干净重启/MCE 新增/core 隔离失效时发送。",
                            template="blue")
        print(f"test-notify ok={ok}")
        return 0 if ok else 1
    if SELF_TEST:
        return self_test()

    alerts, state, summary = run_once(STATE_DIR)
    if DRY_RUN:
        print(f"dry-run: {summary}")
        for a in alerts:
            print("DRY-RUN would alert: " + a["kind"] + " | " + a["title"])
            for ln in a["lines"]:
                print("  " + ln)
    print(summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
PYEOF
