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
# 绝对化：下面会 cd 到临时项目目录执行它，并拿它做软链目标 / VIBE_ANCHOR_BIN
BIN="$(cd "$(dirname "$BIN")" && pwd)/$(basename "$BIN")"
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
# 脚本尾部 `_rescue` 兜底经 ${VIBE_ANCHOR_BIN:-vibe-anchor} 找到被测二进制：
# 显式钉住本次 BIN，避免 ~/.local/bin 上的旧版被选中（旧版没有 _rescue）。
export VIBE_ANCHOR_BIN="$BIN"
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
# wrap_exit 默认开启后，启动器行是 `_va_wrap '<launcher>' <args…>`（不再是 `exec`），
# 只有 `_rescue` 兜底那一行以 exec 开头；旧模板（wrap 关）才是 `exec '<launcher>'`。
launcher_line() { grep '^_va_wrap ' "$script" | head -1; }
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
assert_has "$script" "_va_wrap 'cc-fake-a'" "dead respawn 切回 A"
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

# 6. --attach / --no-attach / 非 tty 默认：一条命令完成「vck + vc」
#    （e2e 在管道里跑，stdin 不是 tty，默认必须保持后台，不能挂住）
"$BIN" --json restart va-e2e-1 > "$TMP/r5.json" 2>&1
if python3 - "$TMP/r5.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["attached"] is False, d
PY
then ok "非 tty 默认保持后台（JSON attached=false）"; else bad "非 tty 默认不该进入会话"; fi
"$BIN" --json restart va-e2e-1 --attach > "$TMP/r6.json" 2>&1
if python3 - "$TMP/r6.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["attached"] is False, d
PY
then ok "--json 下 --attach 也不真正进入（只报 attached=false）"; else bad "--json 下 --attach 行为不对"; fi
"$BIN" --json restart va-e2e-1 --attach --no-attach > "$TMP/r7.json" 2>&1
if [ $? -ne 0 ] && grep -q '不能同时' "$TMP/r7.json"; then
  ok "--attach 与 --no-attach 互斥报错"
else
  bad "--attach/--no-attach 互斥未报错"
fi
md5_before="$(md5sum "$script" | awk '{print $1}')"
"$BIN" restart va-e2e-1 --launcher cc-fake-b --dry-run > "$TMP/r8.txt" 2>&1
md5_after="$(md5sum "$script" | awk '{print $1}')"
if grep -q '\[dry-run\]' "$TMP/r8.txt" && [ "$(meta @va_launcher)" = "cc-fake-a" ] \
   && [ "$md5_before" = "$md5_after" ]; then
  ok "--dry-run 只报告：不改 tmux metadata 也不写启动脚本"
else
  bad "--dry-run 改动了现场（@va_launcher=$(meta @va_launcher) script_changed=$([ "$md5_before" = "$md5_after" ] && echo no || echo yes)）"
fi

# 7. vc switch：一条命令切脚本（会话已存在 → restart 语义；找不到会话 → 当前目录新建）
#    7a. 会话名 + --launcher：等价 restart，换脚本 + 接续同一对话
"$BIN" --json switch va-e2e-1 --launcher cc-fake-b > "$TMP/s1.json" 2>&1
sleep 1
assert_has "$script" "export STATUSBAR_LAUNCHER='cc-fake-b'" "switch 会话换脚本到 B"
# 重读活着的 pane 拿到的 sid（假启动器 fd 指向 $UUID.jsonl）应优先，其次沿用显式 --resume
if grep -qE "'--resume' '($UUID|other-sid-123)'" "$script"; then
  ok "switch 保留接续对话"
else
  bad "switch 未接续对话（脚本：$(launcher_line "$script")）"
fi
if python3 - "$TMP/s1.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["launcher"] == "cc-fake-b" and d["attached"] is False, d
PY
then ok "switch JSON launcher=B 且非 tty 不进入"; else bad "switch JSON 不对"; fi
if [ "$(meta @va_launcher)" = "cc-fake-b" ]; then ok "switch 后 tmux metadata=B"; else bad "switch 后 metadata 不对"; fi
#    7b. 唯一位置参数是启动器 → 会话默认为当前目录（此处从 proj 目录执行）
( cd "$TMP/proj" && "$BIN" --json switch cc-fake-a > "$TMP/s2.json" 2>&1 )
if python3 - "$TMP/s2.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["launcher"] == "cc-fake-a" and d["launcher_from"] == "cc-fake-b", d
PY
then ok "switch <新启动器> 在当前目录会话上换脚本"; else bad "switch <启动器> 未作用到当前目录会话：$(cat "$TMP/s2.json")"; fi
#    7c. switch 缺启动器：明确报错而不是静默重启
"$BIN" switch va-e2e-1 > "$TMP/s3.txt" 2>&1
if [ $? -ne 0 ] && grep -q '少给了新启动器' "$TMP/s3.txt"; then
  ok "switch <会话> 缺 --launcher 时有清晰报错"
else
  bad "switch 缺启动器未报错"
fi
#    7d. switch --dry-run：不写脚本、不改现场
md5_before="$(md5sum "$script" | awk '{print $1}')"
"$BIN" switch va-e2e-1 --launcher cc-fake-b --dry-run > "$TMP/s4.txt" 2>&1
md5_after="$(md5sum "$script" | awk '{print $1}')"
if grep -q '\[dry-run\]' "$TMP/s4.txt" && [ "$(meta @va_launcher)" = "cc-fake-a" ] \
   && [ "$md5_before" = "$md5_after" ]; then
  ok "switch --dry-run 只报告不改现场"
else
  bad "switch --dry-run 改动了现场"
fi
#    7e. 找不到任何会话/脚本：报错并给出用法
"$BIN" switch no-such-thing > "$TMP/s5.txt" 2>&1
if [ $? -ne 0 ] && grep -q '找不到会话' "$TMP/s5.txt"; then
  ok "switch 未知名字报错并提示用法"
else
  bad "switch 未知名字行为不对"
fi
#    7f. 目标不是会话但是启动器，且当前目录没有会话 → 新建
mkdir -p "$TMP/proj2"
( cd "$TMP/proj2" && "$BIN" --json switch cc-fake-b > "$TMP/s6.json" 2>&1 )
if python3 - "$TMP/s6.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["launcher"] == "cc-fake-b", d
PY
then ok "switch <启动器> 在没有会话的目录新建"; else bad "switch 新建路径失败：$(cat "$TMP/s6.json")"; fi
#    7g. vcs 是 switch 的快捷名（原 send）：以 vcs 名字调用 = vc switch（会话优先 + 启动器回退）
#         （按 argv0 basename 决定子命令，所以必须真的以 `vcs` 名字执行）
ln -sf "$BIN" "$TMP/bin/vcs"
ls -l "$TMP/bin/vcs" > "$TMP/s7-link.txt" 2>&1
( cd "$TMP/proj" && "$TMP/bin/vcs" --json cc-fake-b > "$TMP/s7.json" 2>&1 )
sleep 1
assert_has "$script" "export STATUSBAR_LAUNCHER='cc-fake-b'" "vcs <脚本> 在当前目录会话上换脚本"
#    验收 #1 的「带 --resume 旧 sid」：新脚本必须接续同一对话，而不是 --fresh
if grep -qE "'--resume' '($UUID|other-sid-123)'" "$script"; then
  ok "vcs <脚本> 保留接续对话（--resume 旧 sid）"
else
  bad "vcs <脚本> 丢了 --resume：$(launcher_line "$script")"
fi
if python3 - "$TMP/s7.json" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
assert d["ok"] and d["launcher"] == "cc-fake-b", d
assert d.get("launcher_from") in ("cc-fake-b", "cc-fake-a"), d
PY
then ok "vcs <脚本> JSON 走 switch 语义（launcher=B）"; else bad "vcs <脚本> 输出不对：$(cat "$TMP/s7.json")"; fi
#    vcs 帮助必须显示 switch 用法（argv0 决定子命令，不能落回 send）
"$TMP/bin/vcs" --help > "$TMP/s8.txt" 2>&1
if grep -q 'Usage: vcs switch' "$TMP/s8.txt" && ! grep -q -- '--no-enter' "$TMP/s8.txt"; then
  ok "vcs --help 显示 switch 用法（不是 send 的 --no-enter）"
else
  bad "vcs --help 未落到 switch：$(head -1 "$TMP/s8.txt")"
fi
#    vcs <会话> 缺新启动器：与 vc switch 同样报错
"$TMP/bin/vcs" va-e2e-1 > "$TMP/s9.txt" 2>&1
if [ $? -ne 0 ] && grep -q '少给了新启动器' "$TMP/s9.txt" && grep -q -- '--launcher' "$TMP/s9.txt" \
   && grep -q 'vc switch <启动器>' "$TMP/s9.txt"; then
  ok "vcs <会话> 缺 --launcher 报错并给出两种写法"
else
  bad "vcs 缺启动器未报错"
fi
#    vcs 未知目标：既不是会话也不是脚本 → 报错
"$TMP/bin/vcs" no-such-thing > "$TMP/s10.txt" 2>&1
if [ $? -ne 0 ] && grep -q '找不到会话' "$TMP/s10.txt"; then
  ok "vcs 未知名字报错（与 vc switch 一致）"
else
  bad "vcs 未知名字行为不对"
fi
#    #3 解析一致性：同一输入 vcs 与 vc switch 的错误消息必须逐字相同（argv0 只换子命令，不改语义）
for probe in va-e2e-1 no-such-thing; do
  "$TMP/bin/vcs" "$probe" > "$TMP/cmp-vcs.txt" 2>&1
  rc_vcs=$?
  "$BIN" switch "$probe" > "$TMP/cmp-switch.txt" 2>&1
  rc_sw=$?
  if [ "$rc_vcs" = "$rc_sw" ] && cmp -s "$TMP/cmp-vcs.txt" "$TMP/cmp-switch.txt"; then
    ok "vcs 与 vc switch 对 \`$probe\` 退出码($rc_vcs)与报错逐字一致"
  else
    bad "vcs 与 vc switch 对 \`$probe\` 解析不一致（rc=$rc_vcs/$rc_sw）"
  fi
done

# 8. wrap_exit 模板回归：启动器行没被 _rescue 顶替，兜底真的运行
#    （本轮 T2 修的就是这个 bug：旧模板尾部只有 `exec vibe-anchor _rescue`，启动器根本没执行）
echo "== 8. wrap_exit 模板：启动器真执行 + 退出后 _rescue 兜底 =="
# 此刻脚本已在 7a 里 switch 到 B，所以断言 B（A 的正确断言在 7a 用 launcher_line 覆盖）
assert_has "$script" "_va_wrap 'cc-fake-b'" "脚本尾部包装调用启动器（switch 后的 B）"
assert_lacks "$script" "exec 'cc-fake-a'" "启动器不再被 _rescue 顶替（老 bug 回归）"
assert_has "$script" "exec \"\${VIBE_ANCHOR_BIN:-vibe-anchor}\" _rescue" "_rescue 兜底仍在脚本尾部"
if [ "$(grep -cE '^[[:space:]]*exec ' "$script")" != "0" ]; then
  ok "脚本里仍有 exec（_rescue 兜底），不是「启动器被 exec 顶替」的老模板"
else
  bad "脚本里连 _rescue 的 exec 都没有"
fi
# 让当前 A 启动器退出：pane 变成 `_rescue` 兜底后再 dead，tombstone 必须被写下
if [ -f "$FAKE_SID_FILE" ]; then
  pkill -f "$TMP/bin/cc-fake-a" >/dev/null 2>&1 || true
fi
tmux -L "$SOCK" set-option -t va-e2e-1 -u @va_launcher_exit 2>/dev/null || true
tmux -L "$SOCK" set-option -t va-e2e-1 -u @va_launcher_rescued 2>/dev/null || true
# 直接 kill 启动器进程树里那层 sleep/launcher（是真的让启动器退出，不是杀 pane 的 shell）
pane_pid="$(tmux -L "$SOCK" list-panes -t va-e2e-1 -F '#{pane_pid}' | head -1)"
pkill -P "$pane_pid" sleep >/dev/null 2>&1 || true
sleep 1.2
if [ "$(tmux -L "$SOCK" list-panes -t va-e2e-1 -F '#{pane_dead}' | head -1)" = "1" ]; then
  ok "launcher 退出后 pane 进入 dead（_rescue 兜底跑完 + 透传退出码）"
else
  bad "launcher 退出后 pane 未 dead"
fi
if [ "$(meta @va_launcher_rescued)" = "1" ] && [ -n "$(meta @va_launcher_exit)" ]; then
  ok "tmux option @va_launcher_exit=$(meta @va_launcher_exit) / @va_launcher_rescued=1（_rescue 真的运行）"
else
  bad "_rescue 未写 tombstone（exit=$(meta @va_launcher_exit) rescued=$(meta @va_launcher_rescued)）"
fi
if grep -qF "launcher.exit" "$TMP/state/events.log" 2>/dev/null; then
  ok "events.log 记录 launcher.exit（兜底路径可审计）"
else
  bad "events.log 缺少 launcher.exit"
fi
assert_has "$script" "_va_wrap 'cc-fake-b'" "最后仍调用真实启动器（B，switch 7a 之后）"

echo "restart e2e: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
