#!/usr/bin/env bash
# 端到端回归：内层 tmux server 正在重启 / 会话正在被重建的窗口里进入会话，
# `_view` 必须按时间预算等会话回来再接上，而不是 <1 秒就放弃把人弹回外层。
#
# 背景（2027-01-01 现场）：`vc cc-commandcode-003` 刚进会话就回到 shell。根因是
#   内层 `-L va` server 换代 + `_view` 只重试 3 次共 <1 秒 + attach 丢掉 stderr。
#   docs/audits/2027-01-01-vc-exit-rootcause.md
#
# 场景：
#   A. 目标会话比 `_view` 晚 3 秒出现 → 旧实现必失败；新实现必须在预算内接上
#      （events.log 有若干 `view.attach_failed ... no sessions`，随后 attach 成功的
#       证据是 view pane 仍 dead=0 且内层有客户端连在目标会话）。
#   B. 目标会话始终不出现 → 预算耗尽后退出，但事件 detail 与屏幕提示都要带真实原因
#      （`no sessions`），不能只剩「退出码 1」。
#
# 完全隔离：外层用临时 TMUX_TMPDIR 里的 default socket，内层用 -L <唯一名>；
# VIBE_ANCHOR_CONFIG / VIBE_ANCHOR_STATE_DIR 都在 TMP 下，绝不碰用户真实的 server。
#
# 用法：bash tests/view_attach_retry_e2e.sh [vibe-anchor 二进制路径]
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
command -v tmux >/dev/null 2>&1 || { echo "SKIP: 没有 tmux"; exit 0; }
command -v script >/dev/null 2>&1 || { echo "SKIP: 没有 script（util-linux）"; exit 0; }
for want in xterm-256color xterm screen-256color; do
  if infocmp "$want" >/dev/null 2>&1; then TERM="$want"; export TERM; break; fi
done

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-viewretry-e2e.XXXXXX")"
INNER="va-viewretry-$$-$RANDOM"
export TMUX_TMPDIR="$TMP/tmuxdir"
mkdir -p "$TMUX_TMPDIR" && chmod 700 "$TMUX_TMPDIR"
export VIBE_ANCHOR_CONFIG="$TMP/config.toml"
export VIBE_ANCHOR_STATE_DIR="$TMP/state"
export PATH="$TMP/bin:/usr/local/bin:/usr/bin:/bin"
unset TMUX TMUX_PANE CLAUDECODE VIBE_ANCHOR_SESSION VIBE_ANCHOR_BIN

client_pid=""
cleanup() {
  [ -n "$client_pid" ] && kill "$client_pid" >/dev/null 2>&1 || true
  tmux -L "$INNER" kill-server >/dev/null 2>&1 || true
  kill_default_server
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

# 只允许杀本脚本临时 TMUX_TMPDIR 里的 default server —— 用户真实默认 server 上跑着
# 所有 l1-mosh 会话，裸 kill-server 绝对不能碰到。
kill_default_server() {
  case "${TMUX_TMPDIR:-}" in
    "$TMP"*) tmux kill-server >/dev/null 2>&1 || true ;;
  esac
}

start_outer() {
  # 上一次的 default server 可能还没收尾，先确保临时 socket 干净再起
  kill_default_server
  o new-session -d -s va-outer -x 120 -y 30 'sleep 600'
  o set-option -g remain-on-exit on
  script -qfec "$(command -v tmux) attach-session -t va-outer" /dev/null \
    >"$TMP/outer.out" 2>&1 &
  client_pid=$!
  for _ in $(seq 1 50); do
    tty=$(o list-clients -F '#{client_tty}' 2>/dev/null | head -1)
    [ -n "${tty:-}" ] && break
    sleep 0.1
  done
}
o() { tmux "$@"; }
i() { tmux -L "$INNER" "$@"; }
ev() { grep -c "\"event\":\"$1\"" "$EVENTS" 2>/dev/null || true; }

# 轮询等条件成立（最多 N 秒），而不是固定 sleep 拍脑袋定时间：本机常同时跑几十个
# agent 会话，负载高时固定 sleep 会偶发假红。超时返回 1，由调用方判 bad。
wait_for() { # wait_for <seconds> <command...>（谓词按普通命令调用，不拼字符串）
  local limit="$1" end
  shift
  end=$(( $(date +%s) + limit ))
  while :; do
    "$@" >/dev/null 2>&1 && return 0
    [ "$(date +%s)" -ge "$end" ] && return 1
    sleep 0.2
  done
}
inner_has_client() { i list-clients -F '#{session_name}' 2>/dev/null | grep -q '^va-slow-1$'; }
events_seen() { grep -q "$1" "$EVENTS" 2>/dev/null; }

# 在 view 里跑 `_view`（相当于 spawn_view_switch 建出来的临时 view 会话）
spawn_view() {
  local view="$1" target="$2"
  o new-session -d -s "$view" -x 120 -y 30 \
    "env -u TMUX -u TMUX_PANE '$BIN' _view '$target' va-outer '$tty' >>'$TMP/view.log' 2>&1"
}

echo "== 场景 A：目标会话在 _view 已经重试若干次后才出现（应等回来并接上）=="
start_outer
VIEW_A="va-view-va-slow-1-${tty//\//}"
spawn_view "$VIEW_A" "va-slow-1"
# 先确认 _view 真的撞上了失败（目标会话此刻还不存在，第一次 attach 必然 no sessions），
# 再等它重试几轮后才建会话。这样即使本机负载高、_view 启动慢，也不会「建得太早导致
# 第一次就成功」而把断言打成假红（2027-01-01 就踩过：固定 sleep 3 秒偶发不成立）。
wait_for 25 events_seen view.attach_failed || true
sleep 2   # 重试间隔 500ms ⇒ 这段时间至少再失败 3 次
i new-session -d -s va-slow-1 -x 120 -y 30 'sleep 300'
# 等 attach 成功（内层出现连在 va-slow-1 的客户端）最多 20 秒
wait_for 20 inner_has_client || true
alive_view=$(o list-panes -t "$VIEW_A" -F '#{pane_dead}' 2>/dev/null | head -1)
inner_clients=$(i list-clients -F '#{session_name}' 2>/dev/null | grep -c '^va-slow-1$' || true)
[ "${alive_view:-1}" = "0" ] && ok "view pane 仍活着（dead=$alive_view），没被弹回" \
  || bad "view pane 已死（dead=${alive_view:-?}）：修复未生效"
[ "${inner_clients:-0}" -ge 1 ] && ok "内层已有客户端连上 va-slow-1" \
  || bad "内层没有客户端连上 va-slow-1（attach 未成功）"
[ "$(ev view.attach_failed)" -ge 3 ] && ok "events.log 记录了重试（view.attach_failed ≥3）" \
  || bad "events.log 没有重试记录"
events_seen 'no sessions' \
  && ok "事件 detail 带真实原因（no sessions）" \
  || bad "事件 detail 缺 stderr 原因"
# 让 A 的 view 收尾，再跑 B
o send-keys -t "$VIEW_A" C-c 2>/dev/null || true
kill "$client_pid" >/dev/null 2>&1 || true
client_pid=""
kill_default_server
i kill-server >/dev/null 2>&1 || true
rm -f "$EVENTS" "$TMP/view.log"
sleep 0.5

echo "== 场景 B：目标会话始终不出现（预算耗尽后要带真实原因退出）=="
start_outer
VIEW_B="va-view-va-never-1-${tty//\//}"
spawn_view "$VIEW_B" "va-never-1"
# 等最终失败事件出现（预算 10 秒 + 排空余量），最多 25 秒
wait_for 25 events_seen view.attach_failed_final || true
final=$(grep '"event":"view.attach_failed_final"' "$EVENTS" 2>/dev/null | tail -1)
if [ -n "$final" ]; then
  case "$final" in
    *"no sessions"*) ok "最终失败原因带 stderr：$final" ;;
    *) bad "最终失败原因仍不可诊断：$final" ;;
  esac
else
  bad "没有任何 view.attach_failed_final 事件"
fi
attempts=$(ev view.attach_failed)
[ "${attempts:-0}" -ge 10 ] && ok "预算内重试了 $attempts 次（旧实现只 3 次）" \
  || bad "重试次数只有 ${attempts:-0} 次，预算没生效"
grep -q 'no sessions' "$TMP/view.log" 2>/dev/null \
  && ok "屏幕上给用户的提示也带真实原因" \
  || bad "屏幕提示缺真实原因"

echo
if [ "$FAILED" -ne 0 ]; then
  echo "FAIL: 见上面 ✘ 项（events.log 片段）"
  grep -E '"event":"(view|attach)\.' "$EVENTS" 2>/dev/null | tail -8
  exit 1
fi
echo "PASS: view attach 预算重试与失败诊断都符合预期"
exit 0
