#!/usr/bin/env bash
# 端到端回归：vibe-anchor restart 原地切换启动器（不碰真实会话）。
# 在独立 tmux socket + 独立 VIBE_ANCHOR_STATE_DIR / VIBE_ANCHOR_CONFIG 下运行，
# 用假启动器记录参数并持有含 UUID 的 fd，验证：
#   1) restart --launcher B 重写脚本且 STATUSBAR_LAUNCHER / tmux metadata / registry 更新为 B
#   2) 默认携带旧 Claude session_id 的 --resume 保持同一对话
#   3) --fresh 不接续、--resume-id 显式指定
#   4) --arg / --env 透传（脚本 export + exec 参数）
#   5) pane 已死（respawn-pane）时保留显式 --resume 与 @va_created
# 用法：bash tests/restart_e2e.sh [vibe-anchor 二进制路径]
# 没有 tmux / python3 或找不到二进制时跳过（退出码 0），便于 macOS CI 直接跑。
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="${1:-${VA_BIN:-}}"
if [ -z "$BIN" ]; then
  # 取最新构建的那个（debug / release 可能一新一旧）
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
if ! command -v python3 >/dev/null 2>&1; then
  echo "SKIP: 没有 python3"
  exit 0
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/va-restart-e2e.XXXXXX")"
SOCK="va-e2e-$$-$RANDOM"
UUID="8631d46e-57b5-4381-8b7f-c925b8673651"
cleanup() {
  tmux -L "$SOCK" kill-server >/dev/null 2>&1 || true
  rm -rf "$TMP"
}
trap cleanup EXIT

mkdir -p "$TMP/bin" "$TMP/state" "$TMP/proj" "$TMP/sid"
cat > "$TMP/config.toml" <<CFG
[tmux]
socket = "$SOCK"
cols = 120
rows = 30
CFG
# 假启动器：记录参数；fd 3 指向含 UUID 的 jsonl，让 /proc/<pid>/fd 能读到 session_id
for n in cc-fake-a cc-fake-b; do
  cat > "$TMP/bin/$n" <<'LA'
#!/bin/sh
echo "$(basename "$0") $*" >> "$FAKE_LOG"
exec 3< "$FAKE_SID_FILE"
exec sleep 300
LA
  chmod +x "$TMP/bin/$n"
done
touch "$TMP/sid/$UUID.jsonl"

export FAKE_LOG="$TMP/log.txt"
export FAKE_SID_FILE="$TMP/sid/$UUID.jsonl"
export VIBE_ANCHOR_STATE_DIR="$TMP/state"
export VIBE_ANCHOR_CONFIG="$TMP/config.toml"
export PATH="$TMP/bin:$PATH"
unset CLAUDECODE VIBE_ANCHOR_SESSION TMUX TMUX_PANE

fail=0
pass=0
ok() { pass=$((pass + 1)); echo "  ok: $1"; }
bad() { fail=$((fail + 1)); echo "  FAIL: $1"; }
assert_has() { # 文件 子串 描述
  if grep -qF -- "$2" "$1"; then ok "$3"; else bad "$3（缺少: $2）"; fi
}
assert_lacks() {
  if grep -qF -- "$2" "$1"; then bad "$3（不该出现: $2）"; else ok "$3"; fi
}

script="$TMP/state/run/va-e2e-1.sh"
launcher_line() { grep '^exec ' "$script" | head -1; }
meta() { tmux -L "$SOCK" show-options -t va-e2e-1 2>/dev/null | awk -v k="$1" '$1==k {print $2}'; }

# 1. start（--hold 避免触发 vibe-goal kickoff）
"$BIN" start --dir "$TMP/proj" --launcher cc-fake-a \
  --arg '--model' --arg 'x' --arg '--continue' --hold --no-attach --name va-e2e-1 >/dev/null 2>&1
sleep 1
assert_has "$script" "export STATUSBAR_LAUNCHER='cc-fake-a'" "start 脚本启动器为 A"
assert_has "$script" "'--model' 'x' '--continue'" "start 参数写入脚本"

# 2. restart -> cc-fake-b：默认携带旧 session_id 的 --resume，--arg/--env 透传
"$BIN" --json restart va-e2e-1 --launcher cc-fake-b --arg '--foo' --env MY_VAR=hello > "$TMP/r1.json" 2>&1
sleep 1
assert_has "$script" "export STATUSBAR_LAUNCHER='cc-fake-b'" "切换后 STATUSBAR_LAUNCHER=B"
assert_has "$script" "export MY_VAR='hello'" "restart --env 写入脚本 export"
assert_has "$script" "'--resume' '$UUID'" "默认携带旧 session_id 的 --resume"
assert_has "$script" "'--model' 'x' '--foo'" "旧非续跑参数保留 + --arg 透传"
assert_lacks "$script" "--continue" "旧 --continue 被清理"
if [ "$(meta @va_launcher)" = "cc-fake-b" ] && [ "$(meta @va_launcher_cmd)" = "cc-fake-b" ]; then
  ok "tmux metadata @va_launcher=cc-fake-b"
else
  bad "tmux metadata 未更新（@va_launcher=$(meta @va_launcher)）"
fi
if python3 - "$TMP/state/sessions.json" "$UUID" <<'PY'
import json, sys
rec = json.load(open(sys.argv[1]))["sessions"][0]
assert rec["launcher"] == "cc-fake-b" and rec["command"] == "cc-fake-b", rec
assert rec["args"] == ["--resume", sys.argv[2], "--model", "x", "--foo"], rec
PY
then ok "registry 同步 launcher/command/args"; else bad "registry 未同步"; fi
if grep -qF "cc-fake-b --dangerously-skip-permissions --resume $UUID --model x --foo" "$TMP/log.txt"; then
  ok "新启动器实际收到 --resume 与 --arg 参数"
else
  bad "新启动器参数不对：$(tail -1 "$TMP/log.txt")"
fi
if python3 - "$TMP/r1.json" "$UUID" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["launcher_from"] == "cc-fake-a" and d["launcher"] == "cc-fake-b", d
assert d["resumed_session_id"] == sys.argv[2] and d["fresh"] is False, d
PY
then ok "restart JSON 输出 launcher_from/resumed_session_id"; else bad "restart JSON 输出不对"; fi

# 3. --fresh：不接续（脚本即无 --resume，也不自动补 --continue）
"$BIN" --json restart va-e2e-1 --fresh > "$TMP/r2.json" 2>&1
sleep 1
assert_lacks "$script" "'--resume'" "--fresh 不带 --resume"
assert_lacks "$script" "'--continue'" "--fresh 也不自动补 --continue"
if python3 - "$TMP/r2.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["fresh"] is True and d["resumed_session_id"] is None, d
PY
then ok "--fresh JSON fresh=true"; else bad "--fresh JSON 不对"; fi

# 4. --resume-id：显式指定接续 id，优先于旧 sid
"$BIN" --json restart va-e2e-1 --resume-id other-sid-123 > "$TMP/r3.json" 2>&1
sleep 1
assert_has "$script" "'--resume' 'other-sid-123'" "--resume-id 写入指定 id"
if python3 - "$TMP/r3.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["resumed_session_id"] == "other-sid-123" and d["fresh"] is False, d
PY
then ok "--resume-id JSON resumed_session_id=other-sid-123"; else bad "--resume-id JSON 不对"; fi

# 5. pane 已死（respawn-pane 分支）：保留显式 --resume 与 @va_created
created_before="$(meta @va_created)"
pane_pid="$(tmux -L "$SOCK" list-panes -t va-e2e-1 -F '#{pane_pid}' | head -1)"
pkill -P "$pane_pid" sleep >/dev/null 2>&1 || true
kill "$pane_pid" >/dev/null 2>&1 || true
sleep 1
if [ "$(tmux -L "$SOCK" list-panes -t va-e2e-1 -F '#{pane_dead}' | head -1)" = "1" ]; then
  ok "pane 已进入 dead（remain-on-exit）"
else
  bad "pane 未变 dead，无法验证 respawn 分支"
fi
"$BIN" --json restart va-e2e-1 --launcher cc-fake-a > "$TMP/r4.json" 2>&1
sleep 1
assert_has "$script" "exec 'cc-fake-a'" "dead respawn 切回 A"
assert_has "$script" "'--resume' 'other-sid-123'" "dead 且拿不到 sid 时保留显式 --resume"
if [ "$(meta @va_launcher)" = "cc-fake-a" ]; then ok "dead respawn 后 metadata 更新为 A"; else bad "dead respawn metadata 不对"; fi
if [ "$(meta @va_created)" = "$created_before" ]; then
  ok "dead respawn 保留 @va_created（$created_before）"
else
  bad "@va_created 被重置：before=$created_before after=$(meta @va_created)"
fi
if [ "$(tmux -L "$SOCK" list-panes -t va-e2e-1 -F '#{pane_dead}' | head -1)" = "0" ]; then
  ok "respawn 后 pane 重新存活"
else
  bad "respawn 后 pane 仍为 dead"
fi

echo "restart e2e: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
