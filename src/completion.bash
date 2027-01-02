#!/usr/bin/env bash
# vibe-anchor 命令行 bash tab 补全（source 即可，支持 va / vc / vibe-anchor / vibe-claude 四个名字）。
# 动态补全：new/start 的启动器名（扫描 PATH + ~/.local/bin 下的 claude / cc-* 包装器）、
# attach/kill 等目标（当前 tmux server 里的会话名与目录）、--dir 补全目录、子命令与常用选项。

_va_bin() {
  if [[ -x "$HOME/.local/bin/vibe-anchor" ]]; then
    printf '%s' "$HOME/.local/bin/vibe-anchor"
  else
    command -v vibe-anchor 2>/dev/null || printf '%s' vibe-anchor
  fi
}

# 子命令及别名
_va_subcommands() {
  printf '%s\n' \
    list ls l global g start st new n attach a release r detach d send s capture c anchor an run ru \
    restart re switch sw kill k prompt p ensure en rename mv install i autostart as recover rec \
    reconcile rc keep kp prune pr goal go doctor doc events e bug-report diag config cfg update up help
}

# 启动器列表：PATH 与 ~/.local/bin 里的内置 AI CLI（claude/codex/opencode/gemini/…）与 cc-*（跳过 .bak）
_va_launchers() {
  local cur="$1" d f n b
  local dirs=("$HOME/.local/bin" "$HOME/bin")
  local _old_ifs="$IFS"
  IFS=':'
  for d in $PATH; do dirs+=("$d"); done
  IFS="$_old_ifs"
  local -A seen=()
  local -a builtin_ai=(claude codex opencode gemini qwen aider cursor-agent amp droid goose crush kimi cline)
  for d in "${dirs[@]}"; do
    [[ -n "$d" && -d "$d" ]] || continue
    for f in "$d"/cc-*; do
      [[ -f "$f" && -x "$f" ]] || continue
      n="${f##*/}"
      case "$n" in
        *.bak|*.bak-*|*.bak.*) continue ;;
      esac
      [[ -z "${seen[$n]:-}" ]] || continue
      seen[$n]=1
      printf '%s\n' "$n"
    done
    for b in "${builtin_ai[@]}"; do
      f="$d/$b"
      [[ -f "$f" && -x "$f" ]] || continue
      [[ -z "${seen[$b]:-}" ]] || continue
      seen[$b]=1
      printf '%s\n' "$b"
    done
  done | sort -u | while IFS= read -r n; do
    [[ -z "$cur" || "$n" == "$cur"* ]] && printf '%s\n' "$n"
  done
}


# 路径形式的启动器脚本（./run.sh、/abs/x.sh 等）：只补可执行文件（目录不补）。
_va_path_scripts() {
  local cur="$1" f
  [[ "$cur" == */* ]] || return 0
  while IFS= read -r f; do
    [[ -f "$f" && -x "$f" ]] && printf '%s\n' "$f"
  done < <(compgen -f -- "$cur" 2>/dev/null)
}

# 裸目标补全（vc <TAB> / vc a <TAB>）：会话优先，启动器脚本其次；去重。
# 规则与 `vc <目标>` 的运行时解析一致：
#   - 路径形式（含 /）只补可执行脚本；
#   - 像 UUID 前缀（>=4 位 hex/连字符）只补 session id，不混入脚本；
#   - 其余：先 _va_targets（会话名/短号/序号/目录），再 _va_launchers（claude/cc-* 脚本）。
_va_attach_targets() {
  local cur="$1" x
  local -A seen=()
  local IFS=$'\n'
  if [[ "$cur" == */* ]]; then
    while IFS= read -r x; do
      [[ -n "$x" && -z "${seen[$x]:-}" ]] && { seen[$x]=1; printf '%s\n' "$x"; }
    done < <(_va_path_scripts "$cur")
    return 0
  fi
  case "$cur" in
    *[!0-9a-fA-F-]*|"") ;;
    *)
      if [[ ${#cur} -ge 4 ]]; then
        _va_targets "$cur"
        return 0
      fi
      ;;
  esac
  while IFS= read -r x; do
    [[ -n "$x" && -z "${seen[$x]:-}" ]] && { seen[$x]=1; printf '%s\n' "$x"; }
  done < <(_va_targets "$cur")
  while IFS= read -r x; do
    [[ -n "$x" && -z "${seen[$x]:-}" ]] && { seen[$x]=1; printf '%s\n' "$x"; }
  done < <(_va_launchers "$cur")
}

# 会话目标：va socket 与 default tmux 的会话名（含短写 <slug>-<序号>）+ registry 里的目录
# + 按需补全的 Claude session_id。
_va_targets() {
  local cur="$1" s d
  if command -v tmux >/dev/null 2>&1; then
    for s in $(tmux -L va list-sessions -F '#{session_name}' 2>/dev/null); do
      if [[ -z "$cur" || "$s" == "$cur"* ]]; then
        printf '%s\n' "$s"
      fi
      # 短写：va-<slug>-<n> → <slug>-<n>（与 va- 名等价，vc <slug>-<n> 可直接用）
      # 纯数字输入（vc 2<TAB>）额外按序号后缀命中，补全为 <slug>-<n> 方便手敲。
      if [[ "$s" =~ ^va-(.+-[0-9]+)$ ]]; then
        local short="${BASH_REMATCH[1]}"
        if [[ -z "$cur" || "$short" == "$cur"* ]]; then
          printf '%s\n' "$short"
        elif [[ "$cur" =~ ^[0-9]+$ && "$short" == *-"$cur" ]]; then
          printf '%s\n' "$short"
        fi
      fi
    done
    # 从 pane 进程 fd 反查 UUID → 会话名（只在输入像 UUID 前缀时扫，避免常态开销）
    case "$cur" in
      *[!0-9a-fA-F-]*|"") ;;
      *)
        if [[ ${#cur} -ge 4 ]]; then
          local pid u cur_l
          cur_l="${cur,,}"
          declare -A _uuid_seen=()
          while IFS=$'\t' read -r pid u; do
            [[ -z "$u" || -n "${_uuid_seen[$u]:-}" ]] && continue
            _uuid_seen[$u]=1
            [[ "${u:0:${#cur_l}}" == "$cur_l" ]] && printf '%s\n' "$u"
          done < <(tmux -L va list-panes -a -F '#{pane_pid}' 2>/dev/null | while read -r pid; do
            ls -l "/proc/$pid/fd" 2>/dev/null | sed -n 's/^.* -> .*\([0-9a-f]\{8\}-[0-9a-f]\{4\}-[0-9a-f]\{4\}-[0-9a-f]\{4\}-[0-9a-f]\{12\}\).*/'$pid'\t\1/p'
          done)
        fi
        ;;
    esac
    for s in $(tmux list-sessions -F '#{session_name}' 2>/dev/null); do
      [[ -z "$cur" || "$s" == "$cur"* ]] && printf '%s\n' "$s"
    done
  fi
  local reg="$HOME/.local/state/vibe-anchor/sessions.json"
  if [[ -f "$reg" ]]; then
    while IFS= read -r d; do
      [[ -z "$cur" || "$d" == "$cur"* ]] && printf '%s\n' "$d"
    done < <(grep -o '"dir":[[:space:]]*"[^"]*"' "$reg" 2>/dev/null | sed 's/^"dir":[[:space:]]*"//; s/"$//')
  fi
}

# 子命令名前缀（用于判断某个词是不是已知子命令）
_va_is_subcmd() {
  case "$1" in
    list|ls|l|global|g|start|st|new|n|attach|a|release|r|detach|d|send|s|capture|c|anchor|an|run|ru|restart|re|switch|sw|kill|k|prompt|p|ensure|en|rename|mv|install|i|autostart|as|recover|rec|reconcile|rc|keep|kp|prune|pr|goal|go|doctor|doc|events|e|bug-report|diag|config|cfg|update|up|help) return 0 ;;
  esac
  return 1
}

_va_complete() {
  local cur prev words cword
  COMPREPLY=()
  cur="${COMP_WORDS[COMP_CWORD]}"
  prev="${COMP_WORDS[COMP_CWORD-1]:-}"
  # 快捷命令名（vck/vcl/...）自带隐式子命令：按 argv0 basename 决定 sub，并把起始扫描位置挪到 0 之后
  local prog="${COMP_WORDS[0]##*/}"
  prog="${prog%.exe}"
  local shortcut_sub=""
  case "$prog" in
    vcl) shortcut_sub="l" ;;
    vck) shortcut_sub="k" ;;
    vca) shortcut_sub="a" ;;
    vcn) shortcut_sub="n" ;;
    vcr) shortcut_sub="r" ;;
    vcd) shortcut_sub="d" ;;
    vcs) shortcut_sub="switch" ;;
    vcg) shortcut_sub="g" ;;
    vcp) shortcut_sub="p" ;;
    vcc) shortcut_sub="c" ;;
    vce) shortcut_sub="events" ;;
  esac
  if [[ -n "$shortcut_sub" ]]; then
    local sub="$shortcut_sub" i=0 w
    # 选项/目标均按该子命令走后续分支
    case "$prev" in
      --dir|-d)
        COMPREPLY=($(compgen -d -- "$cur"))
        return 0
        ;;
    esac
    if [[ "$sub" == "l" ]]; then
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--dir -d --all --all-tmux --plain --json -t --tui" -- "$cur"))
      elif [[ -n "$prev" && "$prev" != -* ]]; then
        COMPREPLY=($(compgen -d -- "$cur"))
      fi
      return 0
    fi
    if [[ "$sub" == "switch" || "$sub" == "sw" ]]; then
      # vcs / vc switch：第一个位置参数既可能是会话也可能是启动器，两者都给
      case "$prev" in
        --launcher|-l)
          COMPREPLY=($(compgen -W "$(_va_launchers "$cur")" -- "$cur"))
          return 0
          ;;
        --resume-id|--arg|--env)
          return 0
          ;;
      esac
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--launcher -l --fresh --resume-id --arg --env --attach -a --no-attach --dry-run --json -t --tui" -- "$cur"))
        return 0
      fi
      local _spos=0 _sj _sskip=0
      for ((_sj = 1; _sj < COMP_CWORD; _sj++)); do
        word="${COMP_WORDS[_sj]}"
        if [[ $_sskip -eq 1 ]]; then _sskip=0; continue; fi
        case "$word" in
          --launcher|-l|--resume-id|--arg|--env) _sskip=1; continue ;;
          -*) continue ;;
          *) _spos=$((_spos + 1)) ;;
        esac
      done
      if [[ $_spos -eq 0 ]]; then
        local _t
        local -a _cands=() _launchers=()
        while IFS= read -r _t; do
          [[ -n "$_t" ]] && _cands+=("$_t")
        done < <(_va_attach_targets "$cur")
        while IFS= read -r _t; do
          [[ -n "$_t" ]] && _launchers+=("$_t")
        done < <(_va_launchers "$cur")
        # 会话名与启动器名可能重名，启动器里只补没出现在会话列表里的
        local _l _joined=" ${_cands[*]} "
        for _l in "${_launchers[@]}"; do
          [[ "$_joined" == *" $_l "* ]] || _cands+=("$_l")
        done
        COMPREPLY=("${_cands[@]}")
      fi
      return 0
    fi
    if [[ "$cur" == -* ]]; then
      COMPREPLY=($(compgen -W "--all --no-hold --release-on-exit --dry-run --lines -n --no-enter --delay --compact --wait --interrupt --force -f --yes -y --dry-run --prune-dead --stall-secs --json -t --tui" -- "$cur"))
    else
      local _t
      local -a _cands=()
      while IFS= read -r _t; do
        [[ -n "$_t" ]] && _cands+=("$_t")
      done < <(_va_attach_targets "$cur")
      # kill / vck 支持通配符：无输入或输入像模式时提示几个常用写法（不会干扰已有会话名补全）
      if [[ -z "$cur" || "$cur" == *[*?\[]* ]]; then
        _cands+=("*" "va-*" "va-vibe-anchor-*")
      fi
      COMPREPLY=("${_cands[@]}")
    fi
    return 0
  fi

  # 找子命令（第一个非选项词）
  local sub="" i w
  for ((i = 1; i < COMP_CWORD; i++)); do
    w="${COMP_WORDS[i]}"
    case "$w" in
      -*|"--json"|"-t"|"--tui") continue ;;
      *) sub="$w"; break ;;
    esac
  done

  # 第一个非选项词不是已知子命令 → 隐式 attach 的目标：后续只补选项或更多目标
  if [[ -n "$sub" ]] && ! _va_is_subcmd "$sub"; then
    if [[ "$cur" == -* ]]; then
      COMPREPLY=($(compgen -W "--no-hold --release-on-exit --dry-run --switch --json -t --tui" -- "$cur"))
    else
      local _t
      local -a _cands=()
      while IFS= read -r _t; do
        [[ -n "$_t" ]] && _cands+=("$_t")
      done < <(_va_attach_targets "$cur")
      COMPREPLY=("${_cands[@]}")
    fi
    return 0
  fi

  # 选项值补全
  case "$prev" in
    --dir|-d)
      COMPREPLY=($(compgen -d -- "$cur"))
      return 0
      ;;
    --launcher|-l)
      if [[ "$sub" == "start" || "$sub" == "st" || "$sub" == "new" || "$sub" == "n" || "$sub" == "prompt" || "$sub" == "p" ]]; then
        COMPREPLY=($(compgen -W "$(_va_launchers "$cur")" -- "$cur"))
        return 0
      fi
      ;;
  esac

  # 还没有子命令：选项补选项；否则同时补子命令与「裸目标」（vc <会话名|短号|session-id|目录> 等价 vc a <目标>）
  if [[ -z "$sub" ]]; then
    if [[ "$cur" == -* ]]; then
      COMPREPLY=($(compgen -W "--json -t --tui --help --version -h -V" -- "$cur"))
    else
      # 纯数字是会话短号（vc 2 = 第 2 个会话），只补目标，不混子命令：
      # 否则 vc 2<TAB> 会冒出 run/ru/re 这类同前缀子命令。
      # 像 UUID（>=4 位十六进制/连字符）时只补 session-id，同样不混子命令与目录。
      # 其余（含空输入）先补会话/启动器目标（用户最常用），再补子命令。
      local t
      local -a _cands=()
      case "$cur" in
        ""|*[!0-9]*) ;;
        *)
          while IFS= read -r t; do
            [[ -n "$t" ]] && _cands+=("$t")
          done < <(_va_targets "$cur")
          COMPREPLY=("${_cands[@]}")
          return 0
          ;;
      esac
      case "$cur" in
        -*) ;;
        *[!0-9a-fA-F-]*) ;;
        *)
          if [[ ${#cur} -ge 4 ]]; then
            while IFS= read -r t; do
              [[ -n "$t" ]] && _cands+=("$t")
            done < <(_va_targets "$cur")
            COMPREPLY=("${_cands[@]}")
            return 0
          fi
          ;;
      esac
      while IFS= read -r t; do
        [[ -n "$t" ]] && _cands+=("$t")
      done < <(_va_attach_targets "$cur"; compgen -W "$(_va_subcommands)" -- "$cur")
      COMPREPLY=("${_cands[@]}")
    fi
    return 0
  fi

  # 子命令之后的补全
  local sub_cmd=""
  case "$sub" in
    new|n|start|st)
      # 第一个位置参数是启动器
      local pos=0 j
      local skip_next=0
      for ((j = i + 1; j < COMP_CWORD; j++)); do
        w="${COMP_WORDS[j]}"
        if [[ $skip_next -eq 1 ]]; then skip_next=0; continue; fi
        case "$w" in
          --launcher|-l|--dir|-d|--arg|--env|--resume-id|--name)
            skip_next=1; continue ;;
          -*) continue ;;
          *) pos=$((pos + 1)) ;;
        esac
      done
      if [[ $pos -eq 0 ]]; then
        if [[ "$cur" == -* ]]; then
          COMPREPLY=($(compgen -W "--dir -d --fresh --resume-id --no-attach --second --hold --env --name --arg --launcher -l --force --replace --resume --fresh --json -t --tui" -- "$cur"))
        else
          COMPREPLY=($(compgen -W "$(_va_launchers "$cur")" -- "$cur"))
        fi
        return 0
      fi
      ;;
    restart|re)
      # 选项：--launcher/-l 后补启动器；--resume-id/--arg/--env 后不补；否则补目标或选项
      case "$prev" in
        --launcher|-l)
          COMPREPLY=($(compgen -W "$(_va_launchers "$cur")" -- "$cur"))
          return 0
          ;;
        --resume-id|--arg|--env|--dir|-d)
          return 0
          ;;
      esac
      local _rpos=0 _rj _rskip=0
      for ((_rj = i + 1; _rj < COMP_CWORD; _rj++)); do
        w="${COMP_WORDS[_rj]}"
        if [[ $_rskip -eq 1 ]]; then _rskip=0; continue; fi
        case "$w" in
          --launcher|-l|--resume-id|--arg|--env|-d) _rskip=1; continue ;;
          -*) continue ;;
          *) _rpos=$((_rpos + 1)) ;;
        esac
      done
      if [[ $_rpos -eq 0 ]]; then
        local _t
        local -a _cands=()
        while IFS= read -r _t; do
          [[ -n "$_t" ]] && _cands+=("$_t")
        done < <(_va_attach_targets "$cur")
        COMPREPLY=("${_cands[@]}")
      fi
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--launcher -l --fresh --resume-id --arg --env --attach -a --no-attach --dry-run --json -t --tui" -- "$cur"))
      fi
      return 0
      ;;
    switch|sw)
      # --launcher/-l 后补启动器；第一个位置参数既可能是会话也可能是启动器，两者都给
      case "$prev" in
        --launcher|-l)
          COMPREPLY=($(compgen -W "$(_va_launchers "$cur")" -- "$cur"))
          return 0
          ;;
        --resume-id|--arg|--env)
          return 0
          ;;
      esac
      local _spos=0 _sj _sskip=0
      for ((_sj = i + 1; _sj < COMP_CWORD; _sj++)); do
        w="${COMP_WORDS[_sj]}"
        if [[ $_sskip -eq 1 ]]; then _sskip=0; continue; fi
        case "$w" in
          --launcher|-l|--resume-id|--arg|--env) _sskip=1; continue ;;
          -*) continue ;;
          *) _spos=$((_spos + 1)) ;;
        esac
      done
      if [[ $_spos -eq 0 ]]; then
        local _t
        local -a _cands=() _launchers=()
        while IFS= read -r _t; do
          [[ -n "$_t" ]] && _cands+=("$_t")
        done < <(_va_attach_targets "$cur")
        while IFS= read -r _t; do
          [[ -n "$_t" ]] && _launchers+=("$_t")
        done < <(_va_launchers "$cur")
        # 会话名与启动器名可能重名，启动器里只补没出现在会话列表里的
        local _l _joined=" ${_cands[*]} "
        for _l in "${_launchers[@]}"; do
          [[ "$_joined" == *" $_l "* ]] || _cands+=("$_l")
        done
        COMPREPLY=("${_cands[@]}")
      fi
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--launcher -l --fresh --resume-id --arg --env --attach -a --no-attach --dry-run --json -t --tui" -- "$cur"))
      fi
      return 0
      ;;
    attach|a|release|r|detach|d|send|s|capture|c|anchor|an|run|ru|kill|k|rename|mv|prompt|p|autostart|as|keep|kp|recover|rec|reconcile|rc|ensure|en)
      # 第一个位置参数：会话/目录（若还没给）
      local pos=0 j
      for ((j = i + 1; j < COMP_CWORD; j++)); do
        w="${COMP_WORDS[j]}"
        case "$w" in
          --dir|-d|--lines|-n|--delay|--wait|--stall-secs|--out) continue ;;
          -*) continue ;;
          *) pos=$((pos + 1)) ;;
        esac
      done
      if [[ $pos -eq 0 || "$sub" == "kill" || "$sub" == "k" ]]; then
        if [[ "$sub" == "rename" || "$sub" == "mv" ]]; then
          COMPREPLY=($(compgen -W "$(_va_targets "$cur")" -- "$cur"))
          return 0
        fi
        if [[ "$cur" == -* ]]; then
          COMPREPLY=($(compgen -W "--all --no-hold --release-on-exit --dry-run --lines -n --no-enter --delay --compact --wait --interrupt --force -f --yes -y --dry-run --prune-dead --stall-secs --json -t --tui" -- "$cur"))
        else
          local _t
          local -a _cands=()
          while IFS= read -r _t; do
            [[ -n "$_t" ]] && _cands+=("$_t")
          done < <(_va_attach_targets "$cur")
          COMPREPLY=("${_cands[@]}")
        fi
        return 0
      fi
      if [[ "$sub" == "rename" || "$sub" == "mv" ]]; then
        return 0
      fi
      ;;
    goal|go)
      if [[ $COMP_CWORD -eq $((i + 1)) ]]; then
        COMPREPLY=($(compgen -W "plan task-add approve start status current evidence achieve block pause resume extend abandon clear hook install uninstall help json" -- "$cur"))
        return 0
      fi
      return 0
      ;;
    doctor|doc)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--fix --json" -- "$cur"))
      fi
      return 0
      ;;
    bug-report|diag)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--json" -- "$cur"))
      fi
      return 0
      ;;
    install|i)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--systemd --shell-hook --link-aliases" -- "$cur"))
      fi
      return 0
      ;;
    events|e)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--session -s --event --grep --since --until --summary --tail -n --json" -- "$cur"))
      elif [[ -n "$prev" && "$prev" != -* ]]; then
        COMPREPLY=($(compgen -W "$(_va_targets "$cur")" -- "$cur"))
      fi
      return 0
      ;;
    update|up)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--check --json --force --dry-run --version --bin" -- "$cur"))
      fi
      return 0
      ;;
    config|cfg)
      return 0
      ;;
    list|ls|l)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--dir -d --all --all-tmux --plain --json -t --tui" -- "$cur"))
      elif [[ -n "$prev" && "$prev" != -* ]]; then
        COMPREPLY=($(compgen -d -- "$cur"))
      fi
      return 0
      ;;
  esac

  # 通用：选项补全或目录补全
  if [[ "$cur" == -* ]]; then
    COMPREPLY=($(compgen -W "--json -t --tui --help -h" -- "$cur"))
  else
    local _t
    local -a _cands=()
    while IFS= read -r _t; do
      [[ -n "$_t" ]] && _cands+=("$_t")
    done < <(_va_attach_targets "$cur")
    COMPREPLY=("${_cands[@]}")
  fi
  return 0
}

# 注册四个命令名（va/vc 可能是 shell function，complete 仍按名字生效）
complete -F _va_complete va vc vibe-anchor vibe-claude vcl vck vca vcn vcr vcd vcs vcg vcp vcc vce 2>/dev/null || true
