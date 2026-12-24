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
    list ls l start new n attach a release r detach d send s capture c anchor run \
    restart kill k prompt p ensure rename install autostart recover reconcile keep \
    goal doctor config help
}

# 启动器列表：PATH 与 ~/.local/bin 里的 claude 与 cc-*（跳过 .bak）
_va_launchers() {
  local cur="$1" d f n
  local dirs=("$HOME/.local/bin" "$HOME/bin")
  local IFS=':'
  for d in $PATH; do dirs+=("$d"); done
  local -A seen=()
  for d in "${dirs[@]}"; do
    [[ -n "$d" && -d "$d" ]] || continue
    for f in "$d"/claude "$d"/cc-*; do
      [[ -f "$f" && -x "$f" ]] || continue
      n="${f##*/}"
      case "$n" in
        *.bak|*.bak-*|*.bak.*) continue ;;
      esac
      [[ -z "${seen[$n]:-}" ]] || continue
      seen[$n]=1
      printf '%s\n' "$n"
    done
  done | sort -u | while IFS= read -r n; do
    [[ -z "$cur" || "$n" == "$cur"* ]] && printf '%s\n' "$n"
  done
}

# 会话目标：va socket 与 default tmux 的会话名 + registry 里的目录
_va_targets() {
  local cur="$1" s d
  if command -v tmux >/dev/null 2>&1; then
    for s in $(tmux -L va list-sessions -F '#{session_name}' 2>/dev/null); do
      [[ -z "$cur" || "$s" == "$cur"* ]] && printf '%s\n' "$s"
    done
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

_va_complete() {
  local cur prev words cword
  COMPREPLY=()
  cur="${COMP_WORDS[COMP_CWORD]}"
  prev="${COMP_WORDS[COMP_CWORD-1]:-}"

  # 找子命令（第一个非选项词）
  local sub="" i w
  for ((i = 1; i < COMP_CWORD; i++)); do
    w="${COMP_WORDS[i]}"
    case "$w" in
      -*|"--json"|"-t"|"--tui") continue ;;
      *) sub="$w"; break ;;
    esac
  done

  # 选项值补全
  case "$prev" in
    --dir|-d)
      COMPREPLY=($(compgen -d -- "$cur"))
      return 0
      ;;
    --launcher|-l)
      if [[ "$sub" == "start" || "$sub" == "new" || "$sub" == "prompt" ]]; then
        COMPREPLY=($(compgen -W "$(_va_launchers "$cur")" -- "$cur"))
        return 0
      fi
      ;;
  esac

  # 还没有子命令：补全部子命令
  if [[ -z "$sub" ]]; then
    if [[ "$cur" == -* ]]; then
      COMPREPLY=($(compgen -W "--json -t --tui --help --version -h -V" -- "$cur"))
    else
      COMPREPLY=($(compgen -W "$(_va_subcommands)" -- "$cur"))
    fi
    return 0
  fi

  # 子命令之后的补全
  local sub_cmd=""
  case "$sub" in
    new|n|start)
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
    attach|a|release|r|detach|d|send|s|capture|c|anchor|run|restart|kill|k|rename|prompt|p|autostart|keep|recover|reconcile|ensure)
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
      if [[ $pos -eq 0 ]]; then
        if [[ "$sub" == "rename" ]]; then
          COMPREPLY=($(compgen -W "$(_va_targets "$cur")" -- "$cur"))
          return 0
        fi
        if [[ "$cur" == -* ]]; then
          COMPREPLY=($(compgen -W "--all --no-hold --release-on-exit --dry-run --lines -n --no-enter --delay --compact --wait --interrupt --yes -y --dry-run --prune-dead --stall-secs --json -t --tui" -- "$cur"))
        else
          COMPREPLY=($(compgen -W "$(_va_targets "$cur")" -- "$cur"))
        fi
        return 0
      fi
      if [[ "$sub" == "rename" ]]; then
        return 0
      fi
      ;;
    goal)
      if [[ $COMP_CWORD -eq $((i + 1)) ]]; then
        COMPREPLY=($(compgen -W "plan task-add approve start status current evidence achieve block pause resume extend abandon clear hook install uninstall help json" -- "$cur"))
        return 0
      fi
      return 0
      ;;
    doctor)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--fix --json" -- "$cur"))
      fi
      return 0
      ;;
    install)
      if [[ "$cur" == -* ]]; then
        COMPREPLY=($(compgen -W "--systemd --shell-hook --link-aliases" -- "$cur"))
      fi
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
    COMPREPLY=($(compgen -W "$(_va_targets "$cur")" -- "$cur"))
  fi
  return 0
}

# 注册四个命令名（va/vc 可能是 shell function，complete 仍按名字生效）
complete -F _va_complete va vc vibe-anchor vibe-claude 2>/dev/null || true
