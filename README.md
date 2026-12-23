# vibe-anchor

把 Claude Code 会话锚在 tmux 里——SSH 断了，会话照常 7×24 跑；随时列出、人类接管、交还自动。

Rust 编写的单文件 CLI（零运行时依赖，除系统 `tmux` 与 `python3`+Pillow 仅用于出图）。

## 它解决什么

- 平时在 SSH/mosh 里开 Claude Code，终端一断、SSH 一掉，回合就没了。
- `vibe-anchor` 把每个 Claude Code 会话托管在本机 **独立的 tmux server** 里（默认 socket `va`，不干扰你已有的 ~90 个 `default` session），终端只是一个可随时进出、可随时换的客户端。
- **隔离键 = 目录的绝对路径**。同一目录只认一个锚定会话；会话名形如 `va-<目录名>-<hash8>`，同一目录永远是同一个 key。
- 启动器直接用你 PATH 上的快捷命令：`claude`、`cc-opencode`、`cc-agent`、`cc-code`、`cc-opencode-001`…（全部 `cc-*` 包装器原样走，等价于你在终端里直接敲它）。
- 状态机只有两个模式：`auto`（无人值守）与 `hold`（人类接管）。`attach` 进入即 `hold`，退出恢复原模式；`release` 交还 `auto`。

## 快速开始

```bash
cargo build --release          # 产出 target/release/vibe-anchor
va install --systemd           # 建 va / vibe-anchor 软链 + ~/.bashrc hook + systemd ensure.timer

# 用某个快捷启动器，在目录里锚一个会话（默认 --continue 续跑最近对话）
va start --dir ~/github/foo --launcher cc-opencode

# 列出所有锚定会话（STATE / DETAIL / LAUNCHER / MODE / ATTACHED / AGE / SESSION / DIR）
va list

# 接管（自动 hold，Ctrl-b d 分离后恢复 auto）
va attach ~/github/foo

# 无人值守发指令 / 查看 / 出图
va send ~/github/foo "把单测跑一遍并修掉失败项"
va run  ~/github/foo --compact "继续完成 docs/990 的任务"
va capture ~/github/foo --lines 40
va anchor ~/github/foo            # -> ~/.local/state/vibe-anchor/outputs/<slug>.png

# 交还自动 / 重启 / 关闭 / 现场恢复
va release ~/github/foo
va restart ~/github/foo
va kill ~/github/foo --yes
va recover
va ensure
```

在交互终端直接敲 `va`（无参数）进入 TUI：`↑↓/jk` 选择、`Enter` 接管、`a` 新建、`s` 发 `continue`、`h` 切 hold/auto、`p` 出 PNG、`r` 刷新、`q` 退出。

## 在 Claude Code 子会话里用 `va`

Claude Code 是非交互子 shell，直接跑 TUI 会报「Raw mode is not supported」。`va install` 会往 `~/.bashrc` 追加一段 hook：当 `CLAUDE_CODE_SESSION_ID` 存在且 stdin/stdout 是 TTY 时，`va` 自动带 `-t`；无参数 `va` 也进 TUI。`va list --json`、`va send ...` 这类非交互用法完全不受影响。

## 状态是怎么判断的

不依赖 Claude Code 内部协议，纯看 `tmux capture-pane` 的屏幕文本 + tmux 元数据：

| STATE | 判据 |
|---|---|
| `working` | 底部出现 `esc to interrupt`（含 `/goal active` 时 DETAIL 标 `/goal 运行中`） |
| `idle` | 出现 `bypass permissions` / `shift+tab` / `❯` 输入框 |
| `waiting` | 出现 `Do you want to proceed` / `Enter to confirm` 等确认提示 |
| `dead` | tmux pane 进程已退出（`remain-on-exit on`，带退出码） |

## 7×24 保障

1. 会话跑在 **独立 tmux server**（`socket = "va"`）里，与你的 `default` server 解耦；所有 `va` 命令都带 `-L va`，不会误伤现有 session。
2. `va ensure`（registry 中每个目录一个会话）由 systemd user timer 每分钟跑一次：目录有记录但会话不存在或 pane 已死，就按原参数重建。本机 `linger=yes`，重启后仍生效。
3. 每个会话的启动命令固化为 `~/.local/state/vibe-anchor/run/<session>.sh`（0600，启动脚本自动 `unset CLAUDE*`/`AI_AGENT`/`TMUX*`，保留 `ANTHROPIC_*`）。
4. `va autostart <target>` 额外装一个 `vibe-anchor-attach-<session>.service`：机器重启后由 systemd 以 detached 客户端把会话重新挂回（`attach --no-switch`）。
5. 如果 Claude 进程崩溃，systemd 一分钟内重建会话；要续跑刚才的对话：新会话默认在该目录已有 `~/.claude/projects/<slug>/*.jsonl` 时自动 `--continue`，也可在 `claude` 里 `/resume`。

## 非目标 / 已知边界

- **不替 Claude 做自动决策**（不自动填权限弹窗）；`hold/auto` 是给外部自动化（vibe-focus、脚本、hook）看的模式标记，`release` 在 `working` 状态会拒绝，除非 `VIBE_ANCHOR_FORCE=1`。
- 快捷启动器（`cc-opencode` 等）每个都会自检 Sub2API 健康、打印会话计数，因此「本次启动后 N 个」的计数语义是它自己的；`va` 只是原样执行它。
- 崩溃后重建是**新 Claude 会话**（新 session id）；要接回原对话在 Claude 里 `/resume`。`va start` 默认在**该目录已有历史对话时**自动带 `--continue`（先检查 `~/.claude/projects/<slug>/*.jsonl`，没有就不带，避免 "No conversation found to continue" 直接退出）；`--fresh` 强制不续跑。
- PNG 截图用 Pillow + Noto Sans CJK，字体缺失时退回纯色卡片 PNG；不含终端颜色。

## 配置

`~/.config/vibe-anchor/config.toml`（可选，全部有默认值）：

```toml
[default]
launcher = "claude"
resume = true      # 该目录已有历史对话时自动 --continue
args = ["--dangerously-skip-permissions"]

[tmux]
socket = "va"      # 默认独立 socket；填 "" 用 default server
cols = 200         # 锚定会话固定 200x50，接管时 tmux 会按客户端尺寸自适应
rows = 50

[launchers]
# 自定义别名，用 @名字 引用
# fast = "cc-opencode"
```

## 文件位置

- 状态：`~/.local/state/vibe-anchor/sessions.json`、`run/*.sh`、`outputs/*.png`
- 配置：`~/.config/vibe-anchor/config.toml`
- systemd：`~/.config/systemd/user/vibe-anchor-ensure.{service,timer}`
