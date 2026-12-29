#!/usr/bin/env bash
# 端到端回归：启动器 /exit（进程退出，remain-on-exit 留下死画面）后，用户客户端
# 必须被自动救出（回到外层会话），且 view 残壳被清理。
#
# 完全隔离：内层 va server 与外层 default server 都用「临时 TMUX_TMPDIR 里的 -L 名字」
# （绝不带 -L 调用 tmux，所以不会碰用户真实的 default server），
# VIBE_ANCHOR_CONFIG / VIBE_ANCHOR_STATE_DIR 也都在 TMP 下。
#
# 两个场景：
#   A. v4 进程内监视器：`vc a` 进入 → 启动器退出 → `_view` 里 attach 的内层客户端
#      被精确 detach → 客户端 ≤15s 自动回到外层会话（events.log 有 inner_detach_rescue）。
#   B. ensure 看门狗（v3/legacy view 兜底）：内层目标 pane 已死、客户端还卡在 view 里，
#      `vibe-anchor ensure` 扫到 → 切回外层 + kill view（events.log 有 watchdog_rescue）。
#
# 用法：bash tests/rescue_e2e.sh [vibe-anchor 二进制路径]
# 没有 tmux / script 时跳过（退出码 0）。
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
if ! command -v tmux >/dev/null 2>&1; then
  echo "SKIP: 没有 tmux"
  exit 0
fi
if ! command -v script >/dev/null 2>&1; then
  echo "SKIP: 没有 script（util-linux）"
  exit 0
fi
# script 要在真实的 pty 上跑（tmux/ensure 要看 client tty 才会判定「用户卡在死画面」）。
# CI / 无终端环境默认 TERM=dumb，tmux 在这种终端上不会成为「真客户端」；脚本自己挑一个
# 有 terminfo 的 xterm 系 TERM，避免依赖宿主的 TERM 设置。
for want in xterm-256color xterm screen-256color; do
  if infocmp "$want" >/dev/null 2>&1; then TERM="$want"; export TERM; break; fi
done

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-rescue-e2e.XXXXXX")"
INNER="va-rescue-$$-$RANDOM"
# 外层必须是「default」（不带 -L）：产品代码（_view / guard_existing_views / rescue_view）
# 对外层 server 一律用裸 tmux，隔离靠临时 TMUX_TMPDIR 完成（default socket 落在 TMP 里，
# 碰不到用户真实的 default server）。内层用 -L $INNER 模拟 va server。
export TMUX_TMPDIR="$TMP/tmuxdir"
mkdir -p "$TMUX_TMPDIR" && chmod 700 "$TMUX_TMPDIR"
unset TMUX TMUX_PANE CLAUDECODE VIBE_ANCHOR_SESSION

client_pid=""
cleanup() {
  [ -n "$client_pid" ] && kill "$client_pid" >/dev/null 2>&1 || true
  tmux -L "$INNER" kill-server >/dev/null 2>&1 || true
  # 只在 TMUX_TMPDIR 仍指向本脚本的临时目录时才 kill default server（防误杀用户自己的）
  case "${TMUX_TMPDIR:-}" in
    "$TMP"*) tmux kill-server >/dev/null 2>&1 || true ;;
  esac
  rm -rf "$TMP"
}
trap cleanup EXIT

o() { tmux "$@"; }
i() { tmux -L "$INNER" "$@"; }
on_outer() { # tty → 该客户端当前所在会话名
  o display-message -p -c "$1" '#{session_name}' 2>/dev/null || true
}

mkdir -p "$TMP/bin" "$TMP/state" "$TMP/proj"
cat > "$TMP/config.toml" <<CFG
[tmux]
socket = "$INNER"
cols = 120
rows = 30
CFG
# 假启动器：等 FAKE_QUIT 文件出现后退出（模拟 Claude Code /exit），
# 退出后 remain-on-exit 把 pane 留成 dead 的死画面。
cat > "$TMP/bin/cc-fake-exit" <<'LA'
#!/bin/sh
while [ ! -f "$FAKE_QUIT" ]; do sleep 0.1; done
exit 0
LA
chmod +x "$TMP/bin/cc-fake-exit"
export FAKE_QUIT="$TMP/quit"
export VIBE_ANCHOR_STATE_DIR="$TMP/state"
export VIBE_ANCHOR_CONFIG="$TMP/config.toml"
export PATH="$TMP/bin:$PATH"
EVENTS="$TMP/state/events.log"

fail=0
pass=0
ok() { pass=$((pass + 1)); echo "  ok: $1"; }
bad() { fail=$((fail + 1)); echo "  FAIL: $1"; }
has_event() { grep -qF -- "$1" "$EVENTS" 2>/dev/null; }
pane_dead_of() { i list-panes -t "$1" -F '#{pane_dead}' 2>/dev/null | head -1; }

"$BIN" start --dir "$TMP/proj" --launcher cc-fake-exit --hold --no-attach --name va-rescue-a-1 >/dev/null 2>&1
sleep 1
if [ "$(pane_dead_of va-rescue-a-1)" = "0" ]; then
  ok "A: 会话 va-rescue-a-1 启动且 pane 存活"
else
  bad "A: 会话未启动（$(i ls 2>&1 | head -2)）"
fi

# ---- 场景 A：v4 进程内监视器 -------------------------------------------------
echo "== 场景 A：launcher 退出后进程内监视器把客户端救回外层 =="
# 外层会话的 pane 必须长活：'sh' 在内核的 pty 上一读 EOF 就退出，整个外层会话随之销毁
o new-session -d -s l1-outer -x 120 -y 30 'sleep 3600'
sleep 0.3
script -qfec "tmux attach-session -t l1-outer" /dev/null >"$TMP/client-a.log" 2>&1 &
client_pid=$!
sleep 1
CTTY="$(o list-clients -F '#{client_tty}' 2>/dev/null | head -1)"
if [ -n "$CTTY" ]; then ok "A: 外层客户端已连接（tty=$CTTY）"; else bad "A: 外层客户端未连接"; fi

# 在外层 server 的一个 pane 里执行 vc a（等价于用户在 tmux 里敲命令：
# 进程自带 TMUX/TMUX_PANE，走 spawn_view_switch → _view 在 view pane 里 attach 内层）
VCMD="VIBE_ANCHOR_CONFIG='$VIBE_ANCHOR_CONFIG' VIBE_ANCHOR_STATE_DIR='$VIBE_ANCHOR_STATE_DIR' FAKE_QUIT='$FAKE_QUIT' TMUX_TMPDIR='$TMUX_TMPDIR' PATH='$PATH' '$BIN' attach va-rescue-a-1"
o new-window -d -t l1-outer "$VCMD"
sleep 2.5
VIEW_A="$(o list-sessions -F '#{session_name}' 2>/dev/null | grep '^va-view-va-rescue-a-1-' | head -1)"
if [ -n "$VIEW_A" ]; then ok "A: 已进入 view（$VIEW_A）"; else bad "A: 未进入 view（$(o ls 2>&1 | head -3)）"; fi
if [ -n "$VIEW_A" ] && [ "$(on_outer "$CTTY")" = "$VIEW_A" ]; then
  ok "A: 客户端已停在 view 里（模拟用户正在会话中）"
else
  bad "A: 客户端未停在 view 里（now=$(on_outer "$CTTY")）"
fi

# 触发 /exit：启动器退出 → pane dead（remain-on-exit 留死画面）
touch "$FAKE_QUIT"
sleep 0.5
if [ "$(pane_dead_of va-rescue-a-1)" = "1" ]; then
  ok "A: launcher 退出后 pane 变 dead（卡死现场就是它）"
else
  bad "A: launcher 退出后 pane 未变 dead"
fi

# 15s 内客户端必须自动回到外层会话
back=""
for _ in $(seq 1 30); do
  [ "$(on_outer "$CTTY")" = "l1-outer" ] && back=1 && break
  sleep 0.5
done
if [ -n "$back" ]; then
  ok "A: 客户端 ≤15s 自动回到外层会话（用户不再卡在死画面）"
else
  bad "A: 客户端 15s 内未回到外层（now=$(on_outer "$CTTY")）"
fi
if has_event "view.inner_detach_rescue"; then
  ok "A: events.log 记录 view.inner_detach_rescue（进程内监视器 detach 内层客户端）"
else
  bad "A: events.log 缺少 view.inner_detach_rescue（$(tail -3 "$EVENTS" 2>/dev/null | tr '\n' ' ')）"
fi

# ensure 兜底：清掉 view 残壳（_view 退出到 _view-cleanup 跑完是异步的，最多等 10s）
"$BIN" ensure >"$TMP/ensure-a.txt" 2>&1
gone=""
if [ -z "$VIEW_A" ]; then
  gone=1
else
  for _ in $(seq 1 20); do
    if ! o has-session -t "$VIEW_A" 2>/dev/null; then gone=1; break; fi
    sleep 0.5
  done
fi
if [ -n "$gone" ]; then
  ok "A: view 残壳已被清理"
else
  bad "A: view 残壳仍在（$(o ls 2>&1 | head -3)）"
fi

# ---- 场景 B：ensure 看门狗救老 view（v3 没有进程内监视器） --------------------
echo "== 场景 B：ensure 看门狗救出卡在死画面的 v3 view =="
# 场景 A 已经把 quit 文件 touch 过了；不复位的话 B 的假启动器会瞬间退出，
# 内层会话在 remain-on-exit 生效前就销毁，start 直接报「解析 pane_pid 失败」。
rm -f "$FAKE_QUIT"
# A 救出后 _view 已退出，外层那个跑 vc a 的 window 也就跟着没了；重新建一个长活会话
# 作为「用户在 tmux 里的工作环境」，并把那个真实的 pty 客户端重新 attach 上去。
if ! o has-session -t l1-outer 2>/dev/null; then
  o new-session -d -s l1-outer -x 120 -y 30 'sleep 3600'
  sleep 0.3
  script -qfec "tmux attach-session -t l1-outer" /dev/null >"$TMP/client-b.log" 2>&1 &
  client_pid=$!
  sleep 1
  CTTY="$(o list-clients -F '#{client_tty}' 2>/dev/null | head -1)"
  [ "$(on_outer "$CTTY")" = "l1-outer" ] || bad "B: 无法重新接回外层客户端（tty=$CTTY）"
fi
"$BIN" start --dir "$TMP/proj" --launcher cc-fake-exit --hold --no-attach --name va-rescue-b-1 >/dev/null 2>&1
sleep 1
touch "$FAKE_QUIT"   # launcher 直接退出 → 内层 pane dead
sleep 0.8
if [ "$(pane_dead_of va-rescue-b-1)" = "1" ]; then
  ok "B: 内层目标 pane 已 dead"
else
  bad "B: 内层目标 pane 未变 dead"
fi

# 手工造一个老式（v3）view：pane 里直接内层 attach，没有进程内监视器
HASH="$(printf '%s' "${CTTY:-pts0}" | tr -cd 'a-zA-Z0-9' | tail -c 6 | tr 'A-Z' 'a-z')"
VIEW_B="va-view-va-rescue-b-1-${HASH:-pts000}"
o new-session -d -s "$VIEW_B" "env -u TMUX -u TMUX_PANE TMUX_TMPDIR='$TMUX_TMPDIR' tmux -L '$INNER' attach-session -t va-rescue-b-1"
o set-option -t "$VIEW_B" remain-on-exit on
o set-option -t "$VIEW_B" @va_view_outer l1-outer
o set-option -t "$VIEW_B" @va_view_tty "${CTTY:-/dev/pts/0}"
o set-option -t "$VIEW_B" @va_view_target va-rescue-b-1
o set-option -t "$VIEW_B" @va_view_guard v3
sleep 0.8
o switch-client -c "$CTTY" -t "$VIEW_B"
sleep 0.5
if [ "$(on_outer "$CTTY")" = "$VIEW_B" ]; then
  ok "B: 客户端已卡在 v3 view 的死画面上（模拟线上老 view）"
else
  bad "B: 未能把客户端切进 view（now=$(on_outer "$CTTY")）"
fi
if [ "$(o list-sessions -F '#{session_name}:#{session_attached}' 2>/dev/null | grep -F "$VIEW_B:" | cut -d: -f2)" = "1" ]; then
  ok "B: view 上有客户端连着（ensure 才会判定为卡死）"
else
  bad "B: view 上客户端计数不对（$(o list-sessions -F '#{session_name}:#{session_attached}' 2>&1 | head -3)）"
fi

"$BIN" ensure >"$TMP/ensure-b.txt" 2>&1
back=""
for _ in $(seq 1 30); do
  [ "$(on_outer "$CTTY")" = "l1-outer" ] && back=1 && break
  sleep 0.5
done
if [ -n "$back" ]; then
  ok "B: ensure 看门狗把客户端 ≤15s 切回外层（零延迟离开死画面）"
else
  bad "B: ensure 后客户端未回到外层（now=$(on_outer "$CTTY")）"
fi
if has_event "view.watchdog_rescue"; then
  ok "B: events.log 记录 view.watchdog_rescue"
else
  bad "B: events.log 缺少 view.watchdog_rescue（$(tail -3 "$EVENTS" 2>/dev/null | tr '\n' ' ')）"
fi
if ! o has-session -t "$VIEW_B" 2>/dev/null; then
  ok "B: view 残壳已被清理"
else
  bad "B: view 残壳仍在（$(o ls 2>&1 | head -3)）"
fi
if grep -q "watchdog_rescue\|已救出" "$TMP/ensure-b.txt"; then
  ok "B: ensure 输出报告了救出动作"
else
  bad "B: ensure 输出未报告救出（$(cat "$TMP/ensure-b.txt")）"
fi

echo "rescue e2e: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
