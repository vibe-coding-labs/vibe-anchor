# vibe-anchor

把 Claude Code 会话锚在 tmux 里——SSH 断了，会话照常 7×24 跑；随时列出、人类接管、交还自动。

Rust 编写的单文件 CLI（零运行时依赖，除系统 `tmux` 与 `python3`+Pillow 仅用于出图）。

## 它解决什么

- 平时在 SSH/mosh 里开 Claude Code，终端一断、SSH 一掉，回合就没了。
- `vibe-anchor` 把每个 Claude Code 会话托管在本机 **独立的 tmux server** 里（默认 socket `va`，不干扰 `default` server 上已有的几十个 session），终端只是一个可随时进出、可随时换的客户端。
- **隔离键 = 目录的绝对路径**。同一目录只认一个锚定会话；会话名形如 `va-<目录名>-<hash8>`，同一目录永远是同一个 key。
- 启动器直接用你 PATH 上的快捷命令：`claude`、`cc-opencode`、`cc-agent`、`cc-code`、`cc-opencode-001`…（全部 `cc-*` 包装器原样走，等价于你在终端里直接敲它）。
- 状态机：`auto`（无人值守）与 `hold`（人类接管）。`attach` 进入即 `hold`，离开后自动恢复进入前的模式。

## 安装到本机（已执行）

```bash
./install.sh
# = cargo build --release
#   + 软链 ~/.local/bin/{va,vibe-anchor,vibe-claude} -> target/release/vibe-anchor
#   + 写 ~/.local/bin/vibe-anchor-shell.sh 并在 ~/.bashrc source 一行
#   + 安装并启用 ~/.config/systemd/user/vibe-anchor-ensure.timer
#   + 运行 va doctor 体检
```

## 日常用法（你要求的三个操作）

```bash
# 1) 当前目录绑定的会话（默认只看当前目录；--all 全部，--all-tmux 连非托管 tmux 会话）
vibe-anchor list
vibe-anchor list --dir ~/github/foo   # 看指定目录
vibe-anchor list --all

# 2) 用快捷启动脚本在当前目录起一个新会话（同目录已有活会话则直接接管；已退出则自动重启）
vibe-claude new cc-opencode
vibe-claude new cc-opencode-001 --dir ~/github/foo
vibe-anchor new cc-agent --fresh      # 不加 --continue
vibe-anchor new                              # 用配置默认启动器（claude）
vibe-claude new cc-opencode --no-attach      # 只起后台

# 3) 接管某个会话（目标可以是会话名 / 绝对路径 / 唯一子串；省略=当前目录）
vibe-anchor attach
vibe-anchor attach va-foo-1a2b3c4d
vibe-anchor attach ~/github/foo
```

### 怎么退出 attach？（安全退出）

tmux 的标准分离键，**不要按 Ctrl-C / Ctrl-D**（那会杀 Claude 或退到 tmux 外）：

```
先按 Ctrl-b，松开，再按 d
```

> 注意：如果你外层本身就在 tmux 里（比如 SSH 登录后进的 tmux），在 `vibe-claude attach` 之后按 `Ctrl-b d` 会先被**内层（va 会话）**接收（Ctrl-b 是内层 prefix），分离后自动切回外层原会话。离开外层 tmux 用 `Ctrl-a d`（va 把 `prefix2` 设为 `C-a`，与外层 `C-b` 不冲突），终端里直接 `exit`。

- 会话继续在后台跑，Claude 回合不会被打断。
- 退出后 `mode` 自动恢复为进入前（`auto`/`hold`）。
- 从外面踢掉所有客户端：`vibe-anchor detach <目标>`。
- **其他已连接的客户端**（比如之前的 SSH 没断）不受影响，你重新 `attach` 即可。
- 终端卡死/SSH 断了也没关系：tmux 检测到客户端消失，`client-detached` hook 同样自动恢复 mode，会话照常跑。

attach 前会打印一行提示 `进入会话… 离开：先按 Ctrl-b 再按 d`。

### 终端体验（每个锚定会话都按正常终端配置）

- **底部没有 tmux 绿色状态条**（`status off`）：只保留 Claude Code 自己的底栏。
- **两层 tmux 不打架**：va 自己用 `prefix2 C-a`（`C-b` 仍是默认 prefix），外层是你的 tmux 时相关快捷键不冲突。
- **能看超过一屏**：`history-limit 100000`；在 attach 里用鼠标滚轮或 PageUp 滚进 copy-mode 回看历史。
- **鼠标滚轮 / 选择复制**：`mouse on`；拖选自动进 copy-mode，松开即复制（`Ctrl-b ]` 粘贴）。`|` 管道模式下不受影响。
- **尺寸自适应**：`window-size latest`，attach 时按当前终端尺寸自适应（实测 35×120 客户端 → pane 变 120×35），退出后保持。
- 想要真正的系统剪贴板复制，可把 `~/.tmux.conf` 里的 `copy-pipe` 配好（本工具不覆盖用户自己的 tmux 配置）。

## 其余命令

```bash
# 不动终端投递 / 查看
vibe-anchor prompt "把单测跑一遍并修掉失败项"   # 当前目录会话；没有会话则用默认启动器新建
vibe-anchor send   <目标> "文本"              # 已有会话，强制发
vibe-anchor run    <目标> --compact "任务"     # 先 /compact 再等空闲再发
vibe-anchor capture <目标> --lines 40
vibe-anchor anchor  <目标>                     # PNG 截图 -> ~/.local/state/vibe-anchor/outputs/

# 生命周期
vibe-anchor release <目标>      # 交还 auto（working 时拒绝，VIBE_ANCHOR_FORCE=1 强制）
vibe-anchor detach  <目标>      # 从外面分离所有客户端（安全退出 attach 的远程版）
vibe-anchor restart <目标>      # 重新拉起（同目录 key 不变，保留原启动参数）
vibe-anchor kill    <目标> --yes # 关闭并移除
vibe-anchor recover             # registry 记录 vs tmux 实际存活
vibe-anchor ensure              # 按 registry 拉起所有消失/死掉的会话（timer 每分钟跑）
vibe-anchor ensure --dry-run
vibe-anchor rename  <目标> <新名>

vibe-anchor doctor [--fix]      # 体检：tmux、claude、61 个 cc-* 启动器、linger、Pillow、detach hook…
vibe-anchor config              # 当前生效配置
```

直接敲 `va`（无参数，交互终端）进入 TUI：`↑↓/jk` 选择、`Enter` 接管、`n` 新建（填 `目录 启动器`）、`s` 发 `continue`、`h` 切 hold/auto、`p` 出 PNG、`r` 刷新、`q` 退出。

## 在 Claude Code 子会话里用 `va`

Claude Code 的 Bash 工具是非交互子 shell，且继承了父会话的 `TMUX=/tmp/tmux-1000/default,...`。`~/.bashrc` 里的 hook 只在这类子 shell 生效：

- 自动 `env -u TMUX -u TMUX_PANE` 再调 `va` / `vibe-anchor`，避免误判「在 tmux 里」或连错 server；
- 交互 tty 时自动加 `-t` 进 TUI，非 tty（管道/脚本）直接执行；
- 用户自己的普通终端完全不受影响。

## 状态是怎么判断的

不依赖 Claude Code 内部协议，纯看 `tmux capture-pane` 的屏幕文本 + tmux 元数据：

| STATE | 判据 |
|---|---|
| `working` | 底部出现 `esc to interrupt`（含 `/goal active` 时 DETAIL 标 `/goal 运行中`） |
| `idle` | 出现 `bypass permissions` / `shift+tab` / `❯` 输入框 |
| `waiting` | 出现 `Do you want to proceed` / `Enter to confirm` 等确认提示 |
| `dead` | tmux pane 进程已退出（`remain-on-exit on`，带退出码） |

## 7×24 保障

1. 会话跑在 **独立 tmux server**（socket `va`）里；所有 `va` 命令都带 `-L va`，不会误伤现有 session。
2. `va ensure` 由 systemd user timer 每分钟跑一次：registry 中每个目录一个会话；会话不存在或 pane 已死就按原参数重建。本机 `linger=yes`，重启后仍生效。
3. 每个会话的启动命令固化为 `~/.local/state/vibe-anchor/run/<session>.sh`（0600，`unset CLAUDE*`/`AI_AGENT`/`TMUX*`，保留 `ANTHROPIC_*`）。
4. tmux server 挂全局 `client-detached` hook：任何客户端脱离时，若 `@va_mode=hold` 且已无客户端连着，自动恢复 `@va_prev_mode`。
5. `va autostart <target>` 额外装一个 `vibe-anchor-attach-<session>.service`：机器重启后由 systemd 以 detached 客户端把会话重新挂回。
6. `va start` / `va new` 默认在**该目录已有历史对话**时自动带 `--continue`（检查 `~/.claude/projects/<slug>/*.jsonl`，没有就不带，避免 `No conversation found to continue` 直接退出）；`--fresh` 强制不续跑。

## 非目标 / 已知边界

- **不替 Claude 做自动决策**（不自动填权限弹窗）；`hold/auto` 是给外部自动化（vibe-focus、脚本、hook）看的模式标记。
- 快捷启动器（`cc-opencode` 等）每个都会自检 Sub2API 健康、打印会话计数，`va` 只是原样执行它；它自己报错退出时 `list` 会显示 `dead` + 退出码，`va new` 会重新拉起。
- 崩溃重建是**新 Claude 会话**（新 session id）；要接回原对话在 Claude 里 `/resume`，或依赖上述 `--continue` 自动续跑。
- PNG 是纯文本渲染（无终端颜色），Nerd 图标替换为 ASCII。
- attach 里按 `tmux` 的 `Ctrl-b d` 分离；若你想改 prefix 键，在 `~/.tmux.conf` 配置后对 `va` 的独立 server 需自行 `tmux -L va source-file`。

## 配置

`~/.config/vibe-anchor/config.toml`（可选，全部有默认值），示例见 `examples/config.toml`：

```toml
[default]
launcher = "claude"
resume = true      # 该目录已有历史对话时自动 --continue
args = ["--dangerously-skip-permissions"]

[tmux]
socket = "va"      # 默认独立 socket；填 "" 用 default server
cols = 200
rows = 50

[launchers]
# 自定义别名，用 @名字 引用
# fast = "cc-opencode"

[env]
# 注入到每个锚定会话的环境变量（写进启动脚本，0600）
```

## 文件位置

- 状态：`~/.local/state/vibe-anchor/sessions.json`、`run/*.sh`、`outputs/*.png`
- 配置：`~/.config/vibe-anchor/config.toml`
- systemd：`~/.config/systemd/user/vibe-anchor-ensure.{service,timer}`
