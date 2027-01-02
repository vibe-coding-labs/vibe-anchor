#!/usr/bin/env bash
# 端到端 tab 补全回归：加载 src/completion.bash，模拟 COMP_WORDS/COMP_CWORD 调 _va_complete，
# 断言脚本/会话/短号/UUID/路径脚本/子命令后 等场景。可独立执行：bash tests/completion.bats.sh
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
COMP="$ROOT/src/completion.bash"
fail=0
pass=0

# 自包含：假 HOME + 假启动器目录（不依赖本机真实 cc-* 脚本），保证在任意机器可跑
# 临时目录统一落在 TMPDIR 下（/tmp 在部分机器是内存盘或只读）
TMP_BASE="${TMPDIR:-/tmp}"
TMP="$(mktemp -d "$TMP_BASE/va-comp-e2e.XXXXXX")"
trap 'rm -rf "$TMP"; kill "${uuid_pid:-0}" 2>/dev/null; rm -rf "$TMP_BASE/va-comp-uuid"' EXIT
mkdir -p "$TMP/home/.local/bin" "$TMP/bin"
for n in claude codex opencode gemini cc-agent cc-agent-001 cc-agent-002 cc-code cc-code-003; do
  printf '#!/bin/sh\nexit 0\n' > "$TMP/bin/$n"; chmod +x "$TMP/bin/$n"
done
export HOME="$TMP/home"
export PATH="$TMP/bin:/usr/bin:/bin"

# 覆盖 tmux：固定两个会话（其中 cc-agent-001 与脚本同名，用于验证会话优先+去重）
# list-panes 返回一个真实存活、cwd 在 UUID 目录下的进程 pid，供 UUID 前缀补全走 /proc fd 解析。
uuid_dir="$TMP_BASE/va-comp-uuid/11111111-2222-3333-4444-555555555555"
mkdir -p "$uuid_dir/tasks"
( cd "$uuid_dir" && exec sleep 30 > "$uuid_dir/tasks/out.log" 2>&1 ) &
uuid_pid=$!

tmux() {
  case "$*" in
    *list-sessions*) printf '%s\n' "va-vibe-anchor-2" "cc-agent-001" ;;
    *list-panes*) printf '%s\n' "$uuid_pid" ;;
  esac
}

run_comp() {
  COMP_WORDS=("$@")
  COMP_CWORD=$(( ${#COMP_WORDS[@]} - 1 ))
  cur="${COMP_WORDS[COMP_CWORD]}"
  COMPREPLY=()
  _va_complete
}

check_not() {
  local name="$1" bad="$2"; shift 2
  run_comp "$@"
  if printf '%s\n' "${COMPREPLY[@]}" | grep -qx -- "$bad"; then fail=$((fail+1)); echo "  ✗ [$name] 不应出现：$bad（实际：${COMPREPLY[*]:0:5}）"; else pass=$((pass+1)); echo "  ✓ $name"; fi
}

check() {
  local name="$1" expect="$2"; shift 2
  run_comp "$@"
  local ok=1 w
  IFS=',' read -ra wants <<< "$expect"
  for w in "${wants[@]}"; do
    printf '%s\n' "${COMPREPLY[@]}" | grep -qx -- "$w" || { ok=0; echo "  ✗ [$name] 缺少候选：$w"; echo "    实际前 5：${COMPREPLY[*]:0:5}"; }
  done
  if [[ "$ok" == 1 ]]; then pass=$((pass+1)); echo "  ✓ $name"; else fail=$((fail+1)); fi
}

source "$COMP"

# 1) 启动器脚本：全名/前缀
check "脚本全名 cc-agent-001" "cc-agent-001" vc cc-agent-001
check "脚本前缀 cc-agent" "cc-agent,cc-agent-001,cc-agent-002" vc cc-agent
check "脚本前缀 cc-code" "cc-code,cc-code-003" vc cc-code
# 2) 会话：短号/前缀/序号
check "会话前缀 vibe-anchor-" "vibe-anchor-2" vc vibe-anchor-
check "短号 2" "vibe-anchor-2" vc 2
check "UUID 前缀 11111111" "11111111-2222-3333-4444-555555555555" vc 11111111
# 3) 子命令后 / 选项后
check "vc a 后补脚本" "cc-agent,cc-agent-001" vc a cc-agent
check "vc --dry-run 后补脚本" "cc-agent-001" vc --dry-run cc-agent-001
# 4) 裸位置同时含子命令与会话/脚本/内置 AI CLI
check "vc 空 TAB 含子命令与会话/脚本" "list,attach,vibe-anchor-2,cc-agent-001" vc ""
check "内置 AI CLI codex/opencode 可补全" "codex,opencode" vc ""
check "内置 AI CLI 前缀 code<TAB>" "codex" vc code
check "内置 AI CLI 前缀 open<TAB>" "opencode" vc open
# 5) 路径脚本只补可执行
check "路径脚本 ./ 只补可执行" "./install.sh" vc ./
# 6) UUID 前缀只补 UUID、不混脚本
run_comp vc 11111111
if printf '%s\n' "${COMPREPLY[@]}" | grep -q "cc-"; then fail=$((fail+1)); echo "  ✗ UUID 前缀混入了脚本"; else pass=$((pass+1)); echo "  ✓ UUID 前缀不混脚本"; fi
# 7) 同名会话+脚本去重，且会话排在脚本前面
run_comp vc cc-agent-001
n=$(printf '%s\n' "${COMPREPLY[@]}" | grep -cx "cc-agent-001")
if [[ "$n" == "1" ]]; then pass=$((pass+1)); echo "  ✓ 同名会话+脚本去重只 1 条"; else fail=$((fail+1)); echo "  ✗ 去重失败: $n"; fi
run_comp vc cc-agent
out="${COMPREPLY[*]}"
first_script=$(printf '%s\n' "${COMPREPLY[@]}" | grep -n '^cc-agent$' | cut -d: -f1)
first_sess=$(printf '%s\n' "${COMPREPLY[@]}" | grep -n '^cc-agent-001$' | cut -d: -f1)
if [[ -n "$first_sess" && ( -z "$first_script" || "$first_sess" -lt "$first_script" ) ]]; then pass=$((pass+1)); echo "  ✓ 会话候选排在脚本候选前（位置 sess=$first_sess script=$first_script）"; else fail=$((fail+1)); echo "  ✗ 顺序不对：${COMPREPLY[*]:0:5}"; fi

check "restart 后补目标" "vibe-anchor-2" vc restart ""
check "restart --launcher 后补启动器" "cc-agent,cc-agent-001" vc restart vibe-anchor-2 --launcher cc-agent
check "restart 选项补全含 --launcher/--fresh/--resume-id/--arg/--env" "--launcher,--fresh,--resume-id,--arg,--env" vc restart vibe-anchor-2 --
check "restart 选项补全含 --attach/--no-attach/--dry-run" "--attach,--no-attach,--dry-run" vc restart vibe-anchor-2 --
check "restart --resume-id 后不补目标" "" vc restart vibe-anchor-2 --resume-id ""

# switch：第一个位置参数同时补会话与启动器，--launcher 后只补启动器
check "switch 后同时补会话与启动器" "vibe-anchor-2,cc-agent-001" vc switch ""
check "switch 子命令出现在顶层补全" "switch" vc ""
check "switch --launcher 后补启动器" "cc-agent,cc-agent-001" vc switch vibe-anchor-2 --launcher cc-agent
check "switch 选项补全" "--launcher,--attach,--no-attach,--dry-run" vc switch vibe-anchor-2 --
check "switch --resume-id 后不补目标" "" vc switch vibe-anchor-2 --resume-id ""

# vcs：switch 的快捷名（曾指向 send），语义与 vc switch 完全一致
check "vcs 后同时补会话与启动器" "vibe-anchor-2,cc-agent-001" vcs ""
check "vcs 选项补全" "--launcher,--attach,--no-attach,--dry-run" vcs --
check "vcs 前缀 c<TAB> 补启动器" "cc-agent,cc-agent-001" vcs c
check "vcs --launcher 后补启动器" "cc-agent,cc-agent-001" vcs vibe-anchor-2 --launcher cc-agent
check "vcs --resume-id 后不补目标" "" vcs vibe-anchor-2 --resume-id ""

# 8) 子命令短别名：每个用户可见子命令都应有别名，且补全表/分派都要认
# 顶层候选：新别名出现在空 TAB 的候选列表里
check "顶层候选含新别名 st/an/up 等" "st,an,ru,re,en,mv,i,as,rec,rc,kp,pr,go,doc,e,cfg,update,up" vc ""
# start 的别名 st 后补启动器（与 start/new 一致）
check "vc st 后补启动器" "claude,cc-agent-001" vc st ""
check "vc st 前缀补启动器" "cc-agent,cc-agent-001" vc st cc-agent
check "vc st --launcher 后补启动器" "cc-agent,cc-agent-001" vc st --launcher cc-agent
# restart 的别名 re 后补目标
check "vc re 后补会话" "vibe-anchor-2" vc re ""
# rename 的别名 mv 后只补目标
check "vc mv 后补会话" "vibe-anchor-2" vc mv ""
# attach/kill 风格子命令的别名（an/ru）后补目标
check "vc an 后补会话" "vibe-anchor-2" vc an ""
check "vc ru 后补会话" "vibe-anchor-2" vc ru ""
# goal 的别名 go：位置参数补 goal 自身子命令
check "vc go 后补 goal 子命令" "plan,task-add,start,status,current,evidence,achieve,block,extend,abandon,clear,help" vc go ""
# install 的别名 i / doctor 的别名 doc：选项
check "vc i -- 补 install 选项" "--systemd,--shell-hook,--link-aliases" vc i --
check "vc doc -- 补 doctor 选项" "--fix,--json" vc doc --
# events 的别名 e
check "vc e -- 补 events 选项" "--session,--tail,--json,--event,--grep,--since,--until,--summary" vc e --
# bug-report 的别名 diag：选项与顶层出现
check "vc diag -- 补 bug-report 选项" "--json" vc diag --
check "bug-report 出现在顶层补全" "bug-report,diag" vc ""
# config 的别名 cfg：无候选
check_not "vc cfg 后不补子命令" "plan" vc cfg ""
# update 预留别名 up：选项
check "vc up -- 补 update 选项" "--check,--json,--force,--dry-run" vc up --
# 纯数字短号只补会话，不混子命令/目录
run_comp vc 2
if printf '%s\n' "${COMPREPLY[@]}" | grep -qx "vibe-anchor-2" && ! printf '%s\n' "${COMPREPLY[@]}" | grep -qx "va-"; then
  pass=$((pass+1)); echo "  ✓ 纯数字短号只补会话短写"
else
  fail=$((fail+1)); echo "  ✗ 纯数字短号补全异常：${COMPREPLY[*]:0:5}"
fi

echo "completion e2e: $pass passed, $fail failed"
[[ $fail -eq 0 ]]
