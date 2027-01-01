#!/usr/bin/env bash
# 端到端回归：内层 tmux server 的 cgroup 生命周期必须脱离「调用者 scope / tmux 3.4 pane scope」。
#
# 背景（2027-01-01 14:19 全部 va 会话同时退出）：内层 `-L va` server 不自己建 scope，
# 而是继承首次触发 `new-session` 的调用者的 cgroup。如果调用者在 `tmux-spawn-*.scope`
# 或 ensure 的 oneshot 单位里（KillMode=control-group），那个单位一结束/被 stop，
# 整个 cgroup（含 server 与全部 pane）会被一起 SIGTERM。
#   docs/audits/2027-01-01-vc-all-sessions-exit-incident.md
#   docs/audits/2027-01-01-vc-tmux-server-cgroup-fix.md
#
# 场景：
#   0. 对照：旧行为——server 由自建 scope 拉起且**不**做自愈时，stop 该 scope → server 死（连坐复现）。
#      （用 `tmux -L "$INNER" new-session` 在一个只 sleep 的自建 scope 里直接起 server 模拟
#        「server 继承调用者 scope」的现场，与 vibe-anchor 代码无关。）
#   1. 修复：`va new` 在自建 scope 里拉起隔离的 server，tmux_start 的自愈应把它迁入
#      专用持有单元（e2e 用 VIBE_ANCHOR_TMUX_HOLDER_UNIT 指定唯一临时 unit 名，不碰真实
#      vibe-anchor-tmux.service）；然后 stop 那个自建 scope → server PID 不变、会话仍在、
#      持有单元仍在 active。
#   2. `va ensure` 之后 stop 该 scope 同样不连坐（ensure 也会迁入）；`vc doctor` 对迁入后的
#      cgroup 不应报 tmux-server-cgroup ✘。
#
# 完全隔离：临时 TMUX_TMPDIR、唯一 socket 名、临时 holder unit 名、所有配置/状态在 TMP 下；
# 绝不接触用户的真实 `-L va` server 与 default server。脚本只 stop 自己用
# systemd-run / systemctl --user 创建的唯一命名 unit，绝不对任何真实 scope/unit 执行 stop。
#
# 用法：bash tests/tmux_server_cgroup_e2e.sh [vibe-anchor 二进制路径]
# 没有 tmux / systemd --user / systemd-run 写权限时跳过（退出码 0）。
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${1:-${VA_BIN:-}}"
if [ -z "$BIN" ]; then
  for cand in "$ROOT/target/release/vibe-anchor" "$ROOT/target/debug/vibe-anchor"; do
    [ -x "$cand" ] || continue
    if [ -z "$BIN" ] || [ "$cand" -nt "$BIN" ]; then BIN="$cand"; fi
  done
fi
if [ -z "$BIN" ] || [ ! -x "$BIN" ]; then
  echo "SKIP: 找不到 vibe-anchor 二进制（先 cargo build）"
  exit 0
fi
command -v tmux >/dev/null 2>&1 || { echo "SKIP: 没有 tmux"; exit 0; }
command -v systemd-run >/dev/null 2>&1 || { echo "SKIP: 没有 systemd-run"; exit 0; }
command -v systemctl >/dev/null 2>&1 || { echo "SKIP: 没有 systemctl"; exit 0; }
if ! timeout 5 systemctl --user show environment >/dev/null 2>&1; then
  echo "SKIP: systemd --user 不可用（容器/无 user bus）"
  exit 0
fi
# 必须能写自己的 cgroup（迁入 + 自建 scope 都需要）
if [ ! -w /sys/fs/cgroup/$(cut -d: -f3 /proc/self/cgroup | head -1)/cgroup.procs ]; then
  echo "SKIP: 当前用户对 cgroup 无写权限（cgroup v2 delegation 未开）"
  exit 0
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-cgroup-e2e.XXXXXX")"
INNER="va-cgroup-e2e-$$-$RANDOM"
HOLDER="va-cgroup-e2e-holder-$$-$RANDOM.service"
SCOPE_CTRL="va-cgroup-e2e-ctrl-$$-$RANDOM.scope"
SCOPE_FIX="va-cgroup-e2e-fix-$$-$RANDOM.scope"
SCOPE_ENSURE="va-cgroup-e2e-ensure-$$-$RANDOM.scope"
export TMUX_TMPDIR="$TMP/tmuxdir"
mkdir -p "$TMUX_TMPDIR" && chmod 700 "$TMUX_TMPDIR"
export VIBE_ANCHOR_CONFIG="$TMP/config.toml"
export VIBE_ANCHOR_STATE_DIR="$TMP/state"
export VIBE_ANCHOR_TMUX_HOLDER_UNIT="$HOLDER"
export VIBE_ANCHOR_AUTO_UPDATE=0
export VIBE_ANCHOR_BIN="$BIN"
export PATH="$TMP/bin:/usr/local/bin:/usr/bin:/bin"
unset TMUX TMUX_PANE CLAUDECODE VIBE_ANCHOR_SESSION

# 只 stop 本脚本自己创建的唯一命名 unit/scope（绝不碰任何真实 tmux-spawn-*.scope 或
# 用户自己的 service）。名字都带本脚本 PID+$RANDOM，撞上真实服务的概率为 0。
stop_own() {
  local u="$1"
  case "$u" in
    va-cgroup-e2e-*)
      systemctl --user stop "$u" >/dev/null 2>&1 || true
      systemctl --user reset-failed "$u" >/dev/null 2>&1 || true
      ;;
  esac
}
cleanup() {
  stop_own "$HOLDER"
  stop_own "$SCOPE_CTRL"
  stop_own "$SCOPE_FIX"
  stop_own "$SCOPE_ENSURE"
  tmux -L "$INNER" kill-server >/dev/null 2>&1 || true
  rm -rf "$TMP"
}
trap cleanup EXIT

mkdir -p "$TMP/bin" "$TMP/state" "$TMP/proj"
cat > "$VIBE_ANCHOR_CONFIG" <<CFG
[tmux]
socket = "$INNER"
cols = 120
rows = 30
CFG

EVENTS="$VIBE_ANCHOR_STATE_DIR/events.log"
ok() { printf '  ✔ %s\n' "$*"; }
bad() { printf '  ✘ %s\n' "$*"; FAILED=1; }
FAILED=0
i() { tmux -L "$INNER" "$@"; }
ev() { grep -c "\"event\":\"$1\"" "$EVENTS" 2>/dev/null || true; }
wait_for() { # wait_for <seconds> <command...>
  local limit="$1" end
  shift
  end=$(( $(date +%s) + limit ))
  while :; do
    "$@" >/dev/null 2>&1 && return 0
    [ "$(date +%s)" -ge "$end" ] && return 1
    sleep 0.2
  done
}
pid_cg() { cut -d: -f3 "/proc/$1/cgroup" 2>/dev/null | head -1; }
server_pid() { i display-message -p '#{pid}' 2>/dev/null | tr -d '[:space:]'; }
unit_cg() { systemctl --user show "$1" -p ControlGroup 2>/dev/null | cut -d= -f2- | tr -d '[:space:]'; }
unit_active() { systemctl --user show "$1" -p ActiveState 2>/dev/null | cut -d= -f2- | tr -d '[:space:]'; }
wait_unit_active() { [ "$(unit_active "$1")" = "active" ] && [ -n "$(unit_cg "$1")" ]; }

echo "== 场景 0：对照（旧行为，无自愈）—— server 继承自建 scope 的 cgroup，scope 一停连坐 =="
# 在自建 scope 里直接起一个隔离 socket 的 tmux server（不经过 vibe-anchor，避免自愈干扰）
systemd-run --user --scope --unit="$SCOPE_CTRL" --quiet -- \
  sh -c "tmux -L '$INNER-ctrl' new-session -d -s va-ctrl-1 'sleep 600'; exec sleep 600" \
  >"$TMP/ctrl.out" 2>&1 &
sleep 3
ctrl_pid="$(tmux -L "$INNER-ctrl" display-message -p '#{pid}' 2>/dev/null | tr -d '[:space:]')"
if [ -n "$ctrl_pid" ]; then
  ctrl_cg="$(pid_cg "$ctrl_pid")"
  case "$ctrl_cg" in
    *"$SCOPE_CTRL"*) ok "对照 server pid=$ctrl_pid 确实继承在自建 scope cgroup 里" ;;
    *) bad "对照 server 未落在自建 scope 里：$ctrl_cg" ;;
  esac
  systemctl --user stop "$SCOPE_CTRL" >/dev/null 2>&1 || true
  sleep 1
  if tmux -L "$INNER-ctrl" has-session -t va-ctrl-1 >/dev/null 2>&1; then
    bad "旧行为对照组：stop scope 后 server 居然还活着（复现前提不成立）"
  else
    ok "旧行为复现：stop 自建 scope → server 与会话一起消失（连坐）"
  fi
  tmux -L "$INNER-ctrl" kill-server >/dev/null 2>&1 || true
else
  bad "对照组没能起 server：$(tail -2 "$TMP/ctrl.out" 2>/dev/null)"
fi

echo "== 场景 1：va new 在自建 scope 里起 server → 自愈迁入持有 unit → stop scope 仍存活 =="
systemd-run --user --scope --unit="$SCOPE_FIX" --quiet -- \
  bash -c "'$BIN' new /bin/sleep --arg 600 --no-attach --dir '$TMP/proj' --name va-e2e-1 --fresh; sleep 600" \
  >"$TMP/fix.out" 2>&1 &
wait_for 20 bash -c "tmux -L '$INNER' has-session -t va-e2e-1" || true
pid1="$(server_pid)"
holder_cg="$(unit_cg "$HOLDER")"
if [ -z "$pid1" ]; then
  bad "va new 没有起出内层 server：$(tail -3 "$TMP/fix.out" 2>/dev/null)"
else
  cg1="$(pid_cg "$pid1")"
  case "$cg1" in
    *"$HOLDER"*) ok "server pid=$pid1 已被 tmux_start 自愈迁入持有单元（cgroup=$cg1）" ;;
    *) bad "server pid=$pid1 cgroup 未迁入持有单元：$cg1（期望含 $HOLDER）" ;;
  esac
  wait_for 10 wait_unit_active "$HOLDER" || true
  [ "$(unit_active "$HOLDER")" = "active" ] && ok "持有单元 $HOLDER active，ControlGroup=$(unit_cg "$HOLDER")" \
    || bad "持有单元 $HOLDER 未 active（state=$(unit_active "$HOLDER")）"
  [ "$(ev server.cgroup_moved)" -ge 1 ] && ok "events.log 记录 server.cgroup_moved" \
    || bad "events.log 缺 server.cgroup_moved 事件"
  # 关键断言：stop 自己创建的源 scope，server 与会话都必须活着
  systemctl --user stop "$SCOPE_FIX" >/dev/null 2>&1 || true
  sleep 1
  pid2="$(server_pid)"
  if [ -n "$pid2" ] && [ "$pid2" = "$pid1" ] && i has-session -t va-e2e-1 >/dev/null 2>&1; then
    ok "stop 自建 scope 后 server pid=$pid1 未变、会话 va-e2e-1 仍在（不再连坐）"
  else
    bad "stop 自建 scope 后 server/会话消失：pid1=$pid1 pid2=${pid2:-<无>}"
  fi
fi

echo "== 场景 2：stop 持有单元自身（KillMode=process）也不连带杀掉迁入的 server =="
if [ -n "${pid2:-}" ]; then
  systemctl --user stop "$HOLDER" >/dev/null 2>&1 || true
  sleep 1
  pid3="$(server_pid)"
  if [ -n "$pid3" ] && [ "$pid3" = "$pid2" ] && i has-session -t va-e2e-1 >/dev/null 2>&1; then
    ok "stop 持有单元后 server pid=$pid2 仍存活（KillMode=process 只杀 _tmux-holder）"
  else
    bad "stop 持有单元把 server 也带走了：pid2=$pid2 pid3=${pid3:-<无>}"
  fi
else
  bad "场景 1 未得到存活 server，跳过场景 2"
fi

echo "== 场景 3：server 在被 stop 后重新起、落在自建 scope → ensure 自愈迁入并存活 =="
i kill-server >/dev/null 2>&1 || true
stop_own "$HOLDER"
sleep 0.5
systemd-run --user --scope --unit="$SCOPE_ENSURE" --quiet -- \
  bash -c "tmux -L '$INNER' new-session -d -s va-e2e-2 -x 120 -y 30 'sleep 600'; sleep 600" \
  >"$TMP/ensure.out" 2>&1 &
wait_for 15 bash -c "tmux -L '$INNER' has-session -t va-e2e-2" || true
epid="$(server_pid)"
if [ -z "$epid" ]; then
  bad "场景 3 没起出 server：$(tail -2 "$TMP/ensure.out" 2>/dev/null)"
else
  ecg_before="$(pid_cg "$epid")"
  "$BIN" ensure --json >"$TMP/ensure.json" 2>"$TMP/ensure.err" || true
  ecg_after="$(pid_cg "$epid")"
  case "$ecg_after" in
    *"$HOLDER"*) ok "ensure 把 server pid=$epid 从 $ecg_before 迁入 $ecg_after" ;;
    *) bad "ensure 后 server cgroup 仍是 $ecg_after（期望含 $HOLDER；stderr=$(cat "$TMP/ensure.err" 2>/dev/null)）" ;;
  esac
  systemctl --user stop "$SCOPE_ENSURE" >/dev/null 2>&1 || true
  sleep 1
  if i has-session -t va-e2e-2 >/dev/null 2>&1 && [ -n "$(server_pid)" ]; then
    ok "ensure 自愈后 stop 自建 scope，会话 va-e2e-2 仍存活"
  else
    bad "ensure 自愈后 stop 自建 scope，会话消失"
  fi
  # doctor 对上述隔离 server：tmux-server-cgroup 应判 ✔（自有持有单元），而不再报 ✘
  "$BIN" doctor --json >"$TMP/doctor.json" 2>"$TMP/doctor.err" || true
  if grep -q '"name": "tmux-server-cgroup"' "$TMP/doctor.json" 2>/dev/null; then
    bad "doctor 对已迁入自有持有单元的 server 仍报 tmux-server-cgroup：$(cat "$TMP/doctor.json" | tr -d '\n' | grep -o '"name": "tmux-server-cgroup"[^}]*' | head -1)"
  elif grep -q '"name": "tmux-server"' "$TMP/doctor.json" 2>/dev/null; then
    if grep -A2 '"name": "tmux-server"' "$TMP/doctor.json" | grep -q '"ok": true'; then
      ok "doctor 对自有持有单元里的 server 判 tmux-server ✔（放行）"
    else
      bad "doctor tmux-server 未放行：$(grep -A3 '"name": "tmux-server"' "$TMP/doctor.json" | tr -d '\n' | head -c 300)"
    fi
  else
    bad "doctor 输出里找不到 tmux-server（输出：$(head -c 300 "$TMP/doctor.json" 2>/dev/null)）"
  fi
fi

echo
if [ "$FAILED" -ne 0 ]; then
  echo "FAIL: 见上面 ✘ 项"
  echo "--- events（server.*） ---"
  grep -E '"event":"server\.' "$EVENTS" 2>/dev/null | tail -6
  exit 1
fi
echo "PASS: tmux server cgroup 生命周期脱离自建 scope（自愈迁入持有单元 + stop scope 不连坐）"
exit 0
