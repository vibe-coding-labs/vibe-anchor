#!/usr/bin/env bash
# 断言两版 README 的「一键复制给 Claude 的安装提示词」仍然摆在最顶部、
# 内容仍然是一段可直接粘贴的三步提示词。
#
# 用法：bash tests/readme_one_prompt.sh [仓库根目录]
# 退出码：0 = 全部通过；1 = 有断言失败。
set -uo pipefail

ROOT="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
EN="$ROOT/README.md"
ZH="$ROOT/README.zh-CN.md"

# 提示词块必须出现在顶部这么多行之内（无需滚动即可看到）。
TOP_LINES=30

pass=0
fail=0

ok() { printf '  ok   %s\n' "$1"; pass=$((pass + 1)); }
no() { printf '  FAIL %s\n' "$1"; fail=$((fail + 1)); }

# contains <文本> <固定子串> —— 纯 bash 匹配，不用 grep -q：
# `tail … | grep -q` 在 pipefail 下会被 grep 提前关闭管道、上游收到 SIGPIPE(141) 而误报失败。
contains() {
  case "$1" in
    *"$2"*) return 0 ;;
    *) return 1 ;;
  esac
}

# has_line <文本> <整行内容> —— 判断某行完整等于给定内容。
has_line() {
  case $'\n'"$1"$'\n' in
    *$'\n'"$2"$'\n'*) return 0 ;;
    *) return 1 ;;
  esac
}

# window_of <文件> <行数> —— 取文件前 N 行。
window_of() { sed -n "1,${2}p" "$1"; }

# body_of <文件> <起始行> —— 取从第 N 行到文件末尾。
body_of() { tail -n +"$2" "$1"; }

# line_of <文件> <固定字符串> → 首次出现的行号（不出现输出空）
line_of() {
  grep -n -F -- "$2" "$1" 2>/dev/null | head -n1 | cut -d: -f1
}

# 检查单版 README：$1=文件 $2=提示词标题 $3=正文首节的标题（提示词必须排在它之前）
check_readme() {
  local file=$1 heading=$2 first_section=$3 label=$4
  local head_line first_line

  if [ ! -f "$file" ]; then
    no "${label}：文件不存在"
    return
  fi

  head_line=$(line_of "$file" "$heading")
  first_line=$(line_of "$file" "$first_section")

  if [ -z "$head_line" ]; then
    no "${label}：找不到提示词标题「${heading}」"
    return
  fi
  ok "${label}：提示词标题出现在第 $head_line 行"

  if [ "$head_line" -gt "$TOP_LINES" ]; then
    no "${label}：提示词标题在第 $head_line 行，超出顶部 $TOP_LINES 行"
  else
    ok "${label}：提示词标题在顶部 $TOP_LINES 行以内"
  fi

  if [ -z "$first_line" ]; then
    no "${label}：找不到正文首节「${first_section}」"
  elif [ "$head_line" -lt "$first_line" ]; then
    ok "${label}：提示词排在正文首节「${first_section}」（第 $first_line 行）之前"
  else
    no "${label}：提示词（第 $head_line 行）没有排在正文首节（第 $first_line 行）之前"
  fi

  # 顶部窗口内必须出现一段 fenced text 代码块，且内容含三要素。
  local window body
  window=$(window_of "$file" "$TOP_LINES")

  if has_line "$window" '```text'; then
    ok "${label}：顶部窗口内有 \`\`\`text 代码块"
  else
    no "${label}：顶部窗口内没有 \`\`\`text 代码块"
  fi

  local needle
  for needle in \
    'install.sh' \
    'VIBE_ANCHOR_VERSION=v0.2.0' \
    'vibe-goal' \
    'vibe-anchor --version' \
    'vibe-anchor doctor'; do
    if contains "$window" "$needle"; then
      ok "${label}：提示词含「${needle}」"
    else
      no "${label}：提示词缺少「${needle}」"
    fi
  done

  # 正文安装段必须仍然保留手动步骤，不能只剩一行指引。
  body=$(body_of "$file" "$first_line")
  for needle in 'install.sh' 'vibe-anchor install'; do
    if contains "$body" "$needle"; then
      ok "${label}：正文仍保留手动安装说明（含「${needle}」）"
    else
      no "${label}：正文安装说明被删掉了（缺少「${needle}」）"
    fi
  done
}

echo "README one-prompt placement check"
check_readme "$EN" '## One-prompt install' '## What it does' 'README.md'
check_readme "$ZH" '## 一键安装' '## 它解决什么' 'README.zh-CN.md'

printf '\n%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
