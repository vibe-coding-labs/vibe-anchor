# vibe-anchor

[![License: MIT](https://img.shields.io/github/license/vibe-coding-labs/vibe-anchor.svg)](LICENSE)
[![CI](https://github.com/vibe-coding-labs/vibe-anchor/actions/workflows/ci.yml/badge.svg)](https://github.com/vibe-coding-labs/vibe-anchor/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/vibe-coding-labs/vibe-anchor)](https://github.com/vibe-coding-labs/vibe-anchor/releases/latest)
[![Rust](https://img.shields.io/badge/rust-1.96%2B-orange)](https://www.rust-lang.org/)

**把 AI 编程会话锚在 tmux 里——SSH 断了，会话照常 7×24 跑；随时列出、人类接管、交还自动。**

[English](README.md) | [简体中文](README.zh-CN.md)

## 一键安装（复制粘贴给 Claude Code）

```text
帮我把 vibe-anchor 和 vibe-goal 安装到这台机器上：
1. 执行 vibe-anchor 安装脚本：curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh | bash
   （需要固定版本时加 VIBE_ANCHOR_VERSION=v0.2.0；脚本会自动校验 SHA256SUMS 并运行 `vibe-anchor install --systemd`）。
2. 安装独立 goal 引擎 `vibe-goal`：
   git clone https://github.com/vibe-coding-labs/vibe-goal.git && cd vibe-goal && ./install.sh
   （拆分测试期间该仓库为私有，需要 SSH/`gh` 登录态或用已有本地检出；脚本安装 ~/.local/bin/vibe-goal 并运行 `vibe-goal install` 写入 /vibe-goal 斜线命令与 Stop/SessionStart hooks，幂等）。
3. 确认 `vibe-anchor --version`、`vibe-goal --version`、`vibe-anchor doctor` 和 `vibe-anchor goal status` 通过，并把输出结果告诉我。
```

把上面整段复制给 Claude Code，它会下载并校验 release 二进制、执行 `vibe-anchor install`、安装独立 goal 引擎，并回报体检结果。手动安装与自动更新（`vc up`）见下文 [安装到本机](#安装到本机已执行)。

---

Rust 编写的单文件 CLI（零运行时依赖，除系统 `tmux` 与 `python3`+Pillow 仅用于出图）。

## 它解决什么

- 平时在 SSH/mosh 里开 Claude Code，终端一断、SSH 一掉，回合就没了。
- `vibe-anchor` 把每个 Claude Code 会话托管在本机 **独立的 tmux server** 里（默认 socket `va`，不干扰 `default` server 上已有的几十个 session），终端只是一个可随时进出、可随时换的客户端。
- **隔离键 = 目录的绝对路径**。同一目录可以绑定**多个**会话（每次 `vc new` 新建一个）；会话名形如 `va-<短slug>-<序号>`（slug ≤12 字符、序号 1,2,3…，方便手敲，如 `va-vibe-anchor-1`）。
- 启动器直接用你 PATH 上的快捷命令：内置 AI CLI（`claude`、`codex`、`opencode`、`gemini`、`qwen`、`aider`、`cursor-agent`、`amp`、`droid`、`goose`、`crush`、`kimi`、`cline`）与 `cc-*` 包装器（`cc-opencode`、`cc-agent`、`cc-code`、`cc-opencode-001`…）；全部原样走，等价于你在终端里直接敲它。
- **续跑参数按工具自动适配**：`claude`/`cc-*` → `--continue`；`codex` → `resume --last`；`opencode` → `--continue`；`gemini` → `--resume`；未知 CLI 不自动加（`--fresh` 强制新会话）。
- 支持任意 CLI 工具与自定义脚本：把命令名写进 `--dir` 同级位置（`vc new ./my-agent.sh`）或 `[launchers]` 别名；`vc <可执行脚本>` 直接建会话。
- 状态机：`auto`（无人值守）与 `hold`（人类接管）。`attach` 进入即 `hold`，离开后自动恢复进入前的模式。
- **按会话隔离，跨 CLI 也成立**：goal 状态存放在 `.vibe-anchor/goal/sessions/<session_id>/`，每个会话一棵独立状态树，同一目录的多个会话永远不读写、不驱动彼此的 goal。vibe-anchor 对**所有**启动器都会导出 `VIBE_ANCHOR_SESSION` / `VIBE_ANCHOR_DIR`，所以 tmux/目录级隔离对 Codex、OpenCode、Gemini 等同样生效；会话 ID 级的 hook 隔离按协议族分层接入（Codex、Qwen 与 Claude 的 Stop/SessionStart 协议同构；Gemini 需要翻译 AfterAgent；OpenCode 需要插件 shim）。逐环审计链路与 Claude Code / Codex CLI / Gemini CLI / Qwen Code / OpenCode / Cursor CLI / Aider 的对比表见 [docs/audits/2026-12-29-session-isolation.md](docs/audits/2026-12-29-session-isolation.md)。
- **goal 闭环（`/vibe-goal`，由独立引擎 `vibe-goal` 提供）**：拆任务 → 预算（turns / tokens / minutes）→ 每条验收标准要有证据 → Stop hook 自动续跑 → 方法阶段门控与 validate 连续通过才放行。goal 引擎已拆到独立仓库 [`vibe-coding-labs/vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal)；`vibe-anchor goal …` 委托给 `vibe-goal` 二进制。

## 官网 & 产品价值

- **官网**：<https://vibe-coding-labs.github.io/vibe-anchor/>（源码 `website/`，TypeScript + React + Ant Design + Vite + **Three.js 3D 演示**：首屏 tmux 锚定世界、SSH 断线恢复 3D 流水线、Goal 门控轨道，含演示动画与产品价值介绍）；本地 `cd website && npm install && npm run dev`，或 `npm run build` 后由 `.github/workflows/deploy-website.yml` 部署 GitHub Pages。
- **为什么需要 vibe-anchor**：AI 编程 CLI 很猛，但「挂在终端里」很难受——SSH 断线回合就没了、终端不敢关、十几个目录会话管不过来、模型 503 重试时被灌消息、长任务上下文撑爆、AI 说「完成了」却没有可复核证据。vibe-anchor 用独立 tmux server 锚定会话 + 状态机 + watchdog + 内置 goal 闭环把这些一一兜住。
- **还能展现的价值**：多会话并行与一表总览；无人值守闭环（goal + watchdog + systemd timer 三层兜底）；方法论驱动的质量控制（TDD/根因调试/重构/审查模板 + 分级门控）；可追溯交付物（report.md / audit.json / retro.md / handoff.md）；多 AI 工具统一入口（Claude Code / Codex / OpenCode / Gemini / 自定义脚本与 cc-* 包装器）。

## 开源

vibe-anchor 是以 [MIT License](LICENSE) 发布的开源项目。欢迎提 issue、参与讨论和提交 PR——请看
[CONTRIBUTING.md](CONTRIBUTING.md)、[Code of Conduct](CODE_OF_CONDUCT.md)；安全漏洞请按
[SECURITY.md](SECURITY.md) 私下报告。用户可见变更记录在 [CHANGELOG.md](CHANGELOG.md)；
长期文档（计划/审计/设计/运行手册）统一索引在 [docs/README.md](docs/README.md)。

## 安装到本机（已执行）

给 Claude 的复制粘贴入口就是本 README 最顶部那一块 —— 它会下载并校验 release 二进制、执行 `vibe-anchor install`、安装独立 goal 引擎（写入 `/vibe-goal` 斜线命令与 hooks），并回报体检结果。下面是等价的手动步骤。

### 从 Release 安装（预编译二进制）

```bash
# 最新版（Linux x86_64/aarch64、macOS x86_64/arm64）
curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh | bash

# 固定版本 / 自定义安装目录
VIBE_ANCHOR_VERSION=v0.2.0 VIBE_ANCHOR_INSTALL_DIR=~/.local/bin \
  bash -c "$(curl -fsSL https://github.com/vibe-coding-labs/vibe-anchor/releases/latest/download/install.sh)"
```

安装前会用 release 的 `SHA256SUMS` 校验压缩包，再安装到 `~/.local/bin/vibe-anchor`。

### 更新

```bash
vibe-anchor update --check   # 已是最新退出 0，有新版本退出 2
vibe-anchor update           # 下载 → 校验 SHA256SUMS → 替换二进制 → 自动重跑 install
vc up                        # 同上，短别名
```

`update` 请求 `https://api.github.com/repos/vibe-coding-labs/vibe-anchor/releases/latest`，
按平台选择 `vibe-anchor-<版本>-<target-triple>.tar.gz`（Linux x86_64/aarch64 的 gnu 或 musl、
macOS x86_64/arm64），用 `SHA256SUMS` 校验，旧版本备份为 `vibe-anchor.prev`，新二进制跑不起来
会自动回滚。多个 `update` 进程并发时由 `<state>/update.lock`（O_EXCL，内容含 pid/token/时间，超过 600 秒视为过期可回收）
互斥，没抢到锁的进程提示「另一个更新正在进行」且不会改动目标二进制。`--version v0.2.0` 装指定版本，`--force` 重装最新版，`--dry-run` 只打印计划，
`--json` 输出机器可读结果。走 `curl`，与 `install.sh` 一致；`VIBE_ANCHOR_REPO`、
`VIBE_ANCHOR_API_URL`、`VIBE_ANCHOR_RELEASE_BASE_URL`、`VIBE_ANCHOR_BIN_PATH`、
`VIBE_ANCHOR_GITHUB_TOKEN` 可覆盖默认值。

### 自动更新（默认开启）

vibe-anchor 在后台连接 GitHub Releases 检测新版本，并自动完成自更新。**默认开启**，不需要就关掉。

```toml
# ~/.config/vibe-anchor/config.toml
[update]
enabled = true        # 总开关
interval_hours = 24   # 两次检查的最小间隔（0 = 不做定时检查）
auto_install = true   # false = 只提示新版本，由你手动跑 `vc up`
```

- 命令行绝不等待网络：到期时只派生一个独立的 `vc _tick` 进程，由它按
  `<state>/update-check.json` 节流（每个 `interval_hours` 最多一次请求；失败只记日志，
  永远不会让你的命令失败）。
- `vibe-anchor install --systemd` 会同时装 `vibe-anchor-update.timer`，周期就是
  `interval_hours`；把 `enabled` 关掉会删除这两个单元并停掉 timer。
- 随时关闭：配置里 `[update] enabled = false`，或单个 shell 里
  `VIBE_ANCHOR_AUTO_UPDATE=0`（也可 `1/on/true/yes/force` 强制打开）；
  `VIBE_ANCHOR_UPDATE_INTERVAL_HOURS=N` 覆盖间隔。
- 自动安装复用 `update` 流程：`SHA256SUMS` 校验、备份 `vibe-anchor.prev`、新二进制跑不起来
  自动回滚。`vc config` 与 `vc doctor` 能看到开关、间隔和上次检查结果。
- 匿名 GitHub API 每 IP 每小时限 60 次；回 403（被限流）时自动退回
  `github.com/<repo>/releases/latest` 的 302 重定向解析 tag（网页入口没有 API 额度），
  所以自动更新不会因为限流停摆；设 `VIBE_ANCHOR_GITHUB_TOKEN` 可用自己的额度走 API。

### 从源码安装

```bash
git clone https://github.com/vibe-coding-labs/vibe-anchor.git
cd vibe-anchor
./install.sh
# = cargo build --release
#   + 软链 ~/.local/bin/{va,vc,vibe-anchor,vibe-claude,vcl,vck,vca,vcn,vcr,vcd,vcs,vcg,vcp,vcc,vce} -> target/release/vibe-anchor
#   + 写 ~/.local/bin/vibe-anchor-shell.sh 并在 ~/.bashrc source 一行
#   + 安装并启用 ~/.config/systemd/user/vibe-anchor-ensure.timer
#   + 运行 va doctor 体检
```

`install.sh` 自动判断模式（`VIBE_ANCHOR_MODE=auto|source|release`）：在源码树里用 Cargo 构建，否则下载校验过的 release 二进制。

依赖：系统 `tmux`、`python3` + Pillow（仅用于出 PNG 截图）；源码模式另需 Rust 工具链。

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

# 3) 接管某个会话（目标可以是会话名 / 短号 / Claude session-id 前缀 / 绝对路径 / 唯一子串；省略=当前目录）
vibe-anchor attach
vibe-anchor attach va-foo-1a2b3c4d
vibe-anchor attach ~/github/foo

# 4) 裸目标简写：第一个位置参数不是子命令时自动当作 attach（不用每次打 `a`）
vc va-vibe-anchor-2                  # 等价 vc a va-vibe-anchor-2
vc vibe-anchor-2                     # 等价 vc va-vibe-anchor-2（省略 va- 前缀）
vc 2                                 # 短序号：全库唯一的 va-<slug>-2（同序号多会话会列候选）
vc c4a49402                          # Claude session-id 前缀（唯一即可，大小写不敏感）
vc /home/u/github/foo       # 目录（等价 vc a ~/github/foo）
vc cc-agent-001                 # 没匹配到会话 → 自动识别为启动器脚本，在当前目录新建并进入（等价 vc new cc-agent-001）
                                     # 优先级：会话（名/短号/session-id 前缀/目录/子串） > 启动器脚本
vc va-vibe-anchor-2 --dry-run        # 选项照常可用（--no-hold / --release-on-exit / --json 等）
```

### 支持的 AI 工具

vibe-anchor 本质是「把任意终端 TUI 程序锚在 tmux 里 + 多会话/自动续跑/状态识别」，所以不绑定 Claude Code：

| 工具 | 启动方式 | 续跑参数 | 状态识别 |
|---|---|---|---|
| Claude Code（`claude` / `cc-*` 包装器） | `vc new claude` | `--continue` | 完整（working/idle/waiting/retrying、`/goal active`） |
| Codex（`codex`） | `vc new codex` 或 `vc codex` | `codex resume --last` | TUI（idle/working/waiting，见状态表） |
| OpenCode（`opencode`） | `vc new opencode` | `--continue` | idle/working |
| Gemini CLI（`gemini`） | `vc new gemini` | `--resume` | 通用 idle/working |
| 其他 AI CLI（qwen / aider / cursor-agent / amp / droid / goose / crush / kimi / cline…） | `vc new <名字>` | 不自动（可加 `--arg`） | 通用 |
| 自定义脚本 / 包装器（`./agent.sh`、`cc-*`） | `vc new ./agent.sh`、`vc cc-agent-001` | 自定义脚本由用户控制 | 通用 |

- `vibe-anchor doctor` 会列出内置 AI CLI 是否在 PATH；`vc <TAB>` 补全同时列出会话与这些启动器。
- 新增/接入一个工具只需：它在 PATH 上有命令（或给路径/别名），`vc new <launcher>` 即可锚定；需要定制网关/模型就走 `cc-*` 包装器（任意脚本）。

### 更短的写法（日常）

每个用户可见子命令都有短别名，用法与全名完全一样：

```bash
cd ~/github/foo
vibe-claude            # 当前目录只绑定了 1 个会话 → 直接接管；否则进 TUI
vc vibe-anchor-2       # 直接接管：裸目标等价 attach（也支持 vc 2 / vc <session-id前缀> / vc <目录>）
vibe-claude a / ls     # 子命令简写：a=attach ls=list n=new r=release d=detach p=prompt c=capture
vcl                    # = vibe-claude list（快捷命令，install 自动软链）
vck va-a-1 va-b-2      # = vibe-claude kill（支持一次多个目标）
vck '*'                # 通配符：关闭当前目录全部会话（va-*、va-vibe-anchor-*、[12] 等；全局加 --all）
vca / vcn / vcr / vcd  # = attach / new / release / detach
vcs <脚本>             # = switch：把当前目录会话原地换成 <脚本>（原来是 send，现用 vc s / vibe-anchor send）
vcp / vcc / vcg        # = prompt / capture / global
vce                    # = events（可观测性事件日志）
vibe-claude reconcile  # 目录改名后认领会话、报告游离/孤儿会话（list/ensure 每次也会自动静默对账）
```

完整别名表（前缀同样可用：`vc sta<TAB>` 能补出 `start`）：

| 子命令 | 别名 | 子命令 | 别名 | 子命令 | 别名 |
|---|---|---|---|---|---|
| `list` | `ls` `l` | `global` | `g` | `start` | `st` |
| `new` | `n` | `attach` | `a` | `anchor` | `an` |
| `release` | `r` | `detach` | `d` | `send` | `s` |
| `capture` | `c` | `switch` | `sw` | `kill` | `k` |
| `prompt` | `p` | `run` | `ru` | `restart` | `re` |
| `ensure` | `en` | `rename` | `mv` | `install` | `i` |
| `autostart` | `as` | `recover` | `rec` | `reconcile` | `rc` |
| `keep` | `kp` | `prune` | `pr` | `goal` | `go` |
| `doctor` | `doc` | `events` | `e` | `config` | `cfg` |
| `update` | `up` | `bug-report` | `diag` | | |

### 只想换个启动脚本（例如从 cc-opendesign-008 切到 cc-opendesign-004）？

不用 `vck` 再 `vc` 两步，一条命令原地换脚本并接管：

```bash
vcs cc-opendesign-004
# 最常用写法：等价 vc switch cc-opendesign-004，当前目录会话原地换成 004 并接管。

vc switch cc-opendesign-004
# 当前目录只有这一个会话时最省事：原地换成 004、自动 --resume 旧 session id、换完直接接管。

vc switch va-markdown-ren-1 --launcher cc-opendesign-004
# 指定某一个会话来换（等价 vc restart <会话> --launcher <新脚本>）。

vc switch cc-opendesign-004 --dry-run
# 先看看会切到哪个脚本、续跑哪个会话，不清不楚的东西先不落实。

# 同一个 tmux 会话、同一个目录 key，不新建会话；新脚本是 claude/cc-* 时自动 --resume 旧 session id，
# 同一对话与它的 .vibe-anchor/goal/sessions/<session-id>/ 继续；交互式终端里换完直接接管。
# 脚本/管道里想也进入加 --attach；只想后台换用 --no-attach。
# 目标不是已有会话、但名字是启动器时，就在当前目录用它新建（等价 `vc <脚本>`）。
```

### 多个 SSH / mosh 同时 attach 同一会话？

**可以共享，不需要额外操作。** 同一个 tmux 会话可以被任意多个客户端 attach（`tmux` 原生能力）：

- 所有客户端看到的是**同一个屏幕**；任何一方打字，其他方都能看到结果（包括你输入的内容）。
- 每个客户端的尺寸取 min（不同终端大小会取较小者，尽量保持一致）。
- 离开只分离你自己（`Ctrl-b d` 或 `vibe-claude d`），不影响其它客户端；`list` 的 ATTACHED 列会显示 `yes(2)` 表示 2 个客户端。
- 模式语义：第一个客户端进入时 `auto→hold` 并记下 `prev=auto`；只要还有客户端连着就保持 `hold`；最后一个客户端离开时才恢复 `auto`（`client-detached` hook 兜底，SSH 断线/强杀同样生效）。
- 想强制踢掉所有客户端：`vibe-claude detach <目标>`；想交还自动：`vibe-claude release <目标>`。

### 目录改名 / 移动了怎么办？

- **活着时改名/移动**：进程的 cwd 会跟随 inode 变化。`vibe-claude list` / `ensure` / `reconcile` 会自动发现「`@va_dir` 旧路径已不存在、进程 cwd 已是新路径」，把 `@va_dir` 和 registry 里的目录更新为新路径（会话名 `va-<旧目录名>-<hash>` 保持不变，因为 key 是旧的 hash）。
- **改名后进程挂了**：`ensure` 用更新后的目录重新生成启动脚本并在新目录重建会话（旧脚本里的 `cd 旧路径` 不会再用到）。
- **死会话**：tmux 会话里 pane 已退出（`dead`，带退出码）会一直保留，`list` 可见、`ensure` 自动 respawn；`reconcile` 会列出「目录不存在」的死会话与「registry 无记录」的孤儿会话（tmux 的 `@va_*` 元数据可自愈回 registry）。
- 清理：`vibe-claude reconcile --prune-dead`。

### 怎么退出 attach？（安全退出）

**直接按 `Ctrl-z`**（推荐；`vibe-claude` 的 va tmux 已把 `root` 表的 `C-z` 绑成 `detach-client`）：
只分离你自己这个客户端，回到你进入前的终端/外层 tmux 会话；Claude 继续在后台跑，`mode` 按原逻辑恢复。
`Ctrl-b d` 也可以，但不要按 `Ctrl-C` / `Ctrl-D`（那会打断/交出 Claude 输入）。
进入会话时底部会显示一条 6 秒提示条：`离开：Ctrl-z 或 Ctrl-b d · 关闭：vc k <会话> [<会话2>] · 回看：PageUp/PageDown 或 C-b [`。

### 怎么杀掉某个会话？

```bash
vc k <会话名>             # 直接关闭（无人连接/非 hold 时不再询问；有客户端连接或 hold 时会选择性确认）
vc k -f <会话名>          # -f/--force：跳过选择性确认（也会跳过 AI 子 shell 护栏），强制关闭
vc k <会话1> <会话2> ...  # 一次关闭多个会话（支持连续输入多个 ID；先全量校验，非法/被拒则整体不执行）
vc k                      # 当前目录只绑定 1 个会话时可省略目标
vc k <子串>               # 子串匹配（唯一时）
vck '*'                   # 通配符：关闭当前目录绑定的全部会话（* ? [...]，如 va-vibe-anchor-* / va-*-[12]）
vck '*' --all             # 通配符跨目录：匹配全部托管会话（模式含 / 时按目录路径匹配）
vc k 'va-*' -f            # -f 跳过选择性确认；通配符一次匹配多个时只确认一次
vc kill <会话名> -f       # 旧写法 -y/--yes 仍兼容，等价 -f
```

- **通配符**：`*` 任意长度、`?` 单字符、`[...]` 字符类（`[12]`、`[a-z]`、`[!0-9]`）。不加 `--all` 时只匹配**当前目录绑定**的会话（`vck '*'` 不会误关别的项目）；模式里含 `/`（如 `'/home/ci/proj-*'`）按目录绝对路径匹配、自动跨目录；`--all` 匹配全部托管会话。通配符只匹配 vibe-anchor 托管会话（`va-*`），不碰 `va-view-*` 等临时会话；一个都没匹配到会报错，而不是静默当作「已关闭 0 个」。
- **为什么 `vck *` 不会先被 shell 展开成文件名**：`install` 写进 `~/.local/bin/vibe-anchor-shell.sh` 的 shell hook 会给交互 shell 的 `vck` / `vc` / `vibe-anchor` / `vibe-claude` 套一层 no-glob 包装（bash `alias` + `set -f`，执行完/被 Ctrl-C 打断后立即恢复原来的 glob 状态），`*` 原样传给程序自己匹配。不用记引号；已经手动 `set -f` 时也照常工作。
- 未装 shell hook 时（比如裸跑二进制或别的 shell），通配符需要自己加引号：`vck '*'`，避免被 shell 先展开为当前目录文件名。
- 关闭 = `tmux kill-session` + 删启动脚本 + 从 registry 移除；`list` 里不再显示，`ensure` 也不会再把它拉起来。
- 在 TUI（`va`）里选中会话按 `x` → 按 `y` 确认关闭；`d` 只是分离客户端（不杀会话）。
- 只想暂时离开、让会话继续跑：`Ctrl-z` / `Ctrl-b d`（见上）；`vc detach <会话>` 从外面踢掉所有客户端。

> 如果你外层本身就在 tmux 里（比如 SSH/mosh 登录后进的 tmux）：`vibe-claude attach` 会为**发起 attach 的那个客户端**单独开一个 view 会话（`va-view-<target>-<ttyhash>`），只把该客户端 `switch-client -c <client_tty>` 切过去；view 里禁用外层 prefix（`prefix None` / `prefix2 None`），按键穿透到内层 va tmux。
> - 多个 mosh 客户端同时 attach 同一会话：各自独立 view + 独立内层 client，按 `Ctrl-z` 只退出自己，回到自己原来的外层会话，**不会** `switch-client` 切错到别的最 近活跃客户端上（之前没带 `-c`，会导致别人的 iTerm2 整条链路回退）。
> - view 的 `destroy-unattached off`（**v3 起**）：客户端断线（mosh 掉线）时**不再**立刻销毁 view。旧版设的是 `on`，客户端一掉线 view 就没了，`pane-died` hook 来不及跑，客户端随即被全局 `detach-on-destroy on` 踢出外层 tmux —— 这就是「进入会话后莫名整个终端退出」的**最主要**路径。没有客户端、也没在 spawn 中的残留 view 由 `ensure`（每分钟）清扫。
> - 离开外层 tmux 用外层自己的 prefix。
> - **view 异常结束不会再把你踢出外层 tmux**（这是「进入会话后莫名整个终端退出」的真因修复）：view 里的唯一进程（`_view`）退出会让 view 会话销毁，而 default server 默认 `detach-on-destroy on` 会把客户端从外层 tmux 里直接踢掉。现在 view 同时设 `remain-on-exit on` + `detach-on-destroy off` + `destroy-unattached off`（护栏版本 `@va_view_guard=v3`），并挂 `pane-died` hook 调 `vibe-anchor _view-cleanup`：**在 view 之外**把用户客户端切回进入前的外层会话、在屏幕上一句话说明原因、再清掉 view 残壳。
>   - 用户正常 `Ctrl-z` 分离：`_view` 自己走完收尾并把 view 标记 `@va_view_phase=ended`，cleanup 只清残壳，**不弹任何异常提示**；
>   - `_view` 死在 setup（例如目标会话刚被重建）或运行中途（崩溃/被打死）：cleanup 切回外层并显示原因（`@va_view_err` 里有具体错误就把错误带上），同时写 `events.log` 的 `view.cleanup` / `view.cleanup_done`；
>   - 客户端自己掉线（mosh 断线 / 终端被关）：view 留着，`_view` 进程随后退出触发 `pane-died` hook，cleanup 发现没人连着就只清残壳；示例：`view.guard_cleanup` 事件记录「pane 已 dead 但客户端还连着」的兜底收尾（`ensure` 每分钟扫一次）；
>   - 用户已经自己离开这个 view 时，cleanup 不会再动他的终端（不会把正在用的界面又拽回外层）。
> - 这四项（`remain-on-exit` / `detach-on-destroy` / `destroy-unattached` / `pane-died` hook）**每次 attach 都会重新应用到 view**，所以老版本留下的残留 view 也会被就地修好；`ensure` 每分钟扫描现存所有 `va-view-*`，把还没打上 v3 护栏的在用 view 就地补好（日志/报告里显示 `view 加固 …`），对「pane 已经 dead 但客户端还连着」的当场主动跑一次 cleanup。
> 万一 view 会话残留（比如外层客户端被强杀）：`ensure` 会自动清理；`tmux kill-session -t va-view-*` 也可手动清。

### Claude Code 状态栏里的托管标记

`claude-code-status-skills` 的状态栏脚本已扩展：vibe-anchor 启动脚本 export 了 `VIBE_ANCHOR_SESSION=va-...`，状态栏第二段（启动器名）会自动追加 ` [va]` 标记（中间有空格）：

```
example-model | cc-agent-003 [va] | shop-web | ...
```

非托管会话没有 `[va]`（如 `cc-agent-003 | foo`）。兜底也识别 `TMUX` 指向 `/tmp/tmux-<uid>/va` 的会话；可用 `STATUSBAR_ANCHOR_MARK` 改标记文本。修改在 `~/github/vibe-coding-labs/claude-code-status-skills`（已安装到 `~/.claude/statusbar-git-link.sh`，冒烟测试 15/15）。

### goal 模式（`/vibe-goal`，由独立引擎 `vibe-goal` 提供）

拆分后 goal 引擎位于独立仓库 [`vibe-coding-labs/vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal)（拆分测试期间为私有仓库），以独立二进制 `vibe-goal` 发布。`vibe-anchor` 不再内置 goal 引擎：`vibe-anchor goal …` 只是薄桥接层，查找 `~/.local/bin/vibe-goal`（或 PATH 上的 `vibe-goal`）并把全部参数与退出码原样透传；`vibe-anchor start --no-attach` 调用 `vibe-goal kickoff --session <会话> --session-id <claude-session-id>`，`vibe-anchor attach` 调用 `vibe-goal human-attach --session <会话> --session-id <claude-session-id> --pid <pane-pid>`（只暂停该会话的 goal），tmux 的 `client-detached` hook 调用 `vibe-goal human-detach --session <会话> --pid <pane-pid>`（最后一个客户端离开后恢复该会话的 goal）。未带 `--session` 的旧 hook 会被 `vibe-anchor doctor` 报出，并在下次 attach 或 `vibe-anchor doctor --fix` 时自动升级。

用 `vibe-goal` 仓库的 `install.sh` 安装引擎（安装 `~/.local/bin/vibe-goal` 并执行 `vibe-goal install`），之后既可用 `/vibe-goal` 斜线命令也可用命令行：

`vibe-goal` 提供目标驱动持续执行：目标拆解 → 预算（**turns / tokens / minutes** 三维）→ 每条验收标准必须有证据 → Stop hook 自动续跑 → 验收通过推进下一任务。

```bash
vibe-goal install                 # 安装斜线命令 ~/.claude/commands/vibe-goal.md + hooks 到 settings.json（幂等）
# `vibe-anchor goal <任意子命令>` 会委托给 `vibe-goal <同样的子命令>`（同参数、同退出码）
# 在 Claude Code 里（新开/重载会话后可用）：
#   /vibe-goal 把 todo API 做完            → 直接给目标：自动 plan→调研→拆任务→start→立刻开工（全自动）
#   /vibe-goal plan "把 todo API 做完"     → 只创建 goal 并拆出 3~8 个任务（带验收标准/validate 命令）
#   /vibe-goal approve                    → 批准计划
#   /vibe-goal start --turns 100 --tokens 5m --minutes 4h
#   /vibe-goal status | current | evidence --criterion 1 "..." | achieve | block "原因" | pause | resume | extend --tokens 5m | abandon | clear
#   /vibe-goal phase [list|next|note|skip|reset] | review [--note 结论] | retro | verify | audit | insights | finish
# 命令行等价（直接用 vibe-goal，或用 `vibe-anchor goal …` 委托到它）：
vibe-goal plan "目标"
vibe-goal task-add --title "..." --desc "..." --criteria "标准1;;标准2" --validate "cargo test" \
    [--methodology tdd|debug|refactor|review|standard|light] [--phases "a;;b;;c"] [--kind feat|fix|docs|...] [--risk low|medium|high]
vibe-goal approve
vibe-goal start --turns 100 --tokens 5000000 --minutes 240
vibe-goal status
vibe-goal evidence --criterion 1 "测试通过输出"
vibe-goal achieve
vibe-goal hook             # Stop hook 入口（Claude Code 自动调用，无需手动）
vibe-goal kickoff --dir D --session S [--session-id ID]  # 桥接：该会话有 pursuing goal 时投递「立即开工」指令（vibe-anchor start 调用）
vibe-goal human-attach --dir D --session S [--session-id ID] [--pid P] [--dry-run]  # 桥接：人类接管时只暂停该会话的 goal
vibe-goal human-detach --dir D --session S [--session-id ID] [--pid P]              # 桥接：人类离开后恢复该会话的 goal
```

机制要点（参考 `lokafinnsw/claude-code-goal-mode` 的思路重做，纯 Rust 零依赖）：
- 状态在项目 `.vibe-anchor/goal/sessions/<session_id>/` 下（并写 `.vibe-anchor/.gitignore` 忽略），每个 Claude Code 会话一棵独立状态树（`state.json`、`handoff.md`、`archive/`、`report.md`、`retro.md`、`review-<task>.md`），跨压缩/重开都在；目录或会话不存在 goal 时 hook 直接放行（空操作）。会话 ID 来自 `--session-id`、`CLAUDE_CODE_SESSION_ID` 或 hook JSON 的 `session_id`；旧版单份 `.vibe-anchor/goal/state.json` 首次访问时自动迁移到对应会话目录。
- **项目与会话隔离**：一个（项目根，Claude Code 会话）只有一套 state（子目录执行任意 `goal` 子命令都会重定向到同项目根；向上查找止于最近 `.git` 边界，不借用嵌套工作区父项目的 state），同一项目里的多个会话互不读写、互不驱动对方的 goal；Stop/SessionStart hook 优先用会话启动脚本 export 的 `VIBE_ANCHOR_DIR`（@va_dir），其次 cwd 同项目边界内最近 state，并按 hook JSON 的 `session_id` 定位自己的 state 目录；状态文件读写走该会话的 `state.lock`（flock）锁内重读-改-写，hook 的慢 validate 在锁外跑、结果在锁内合并，所有产物用唯一临时文件原子 rename；手动 `vibe-goal watchdog` 默认只处理当前项目，`--all` 与 systemd timer 按 `(dir, session_id)` 逐个独立兜底；`rotate`/`kickoff`/`human-attach`/`human-detach` 通过 `--session-id`/`--session`/`--pid` 定位目标会话，歧义或错配时直接拒绝。
- **预算三维**：`--turns N`（续跑轮次）、`--tokens N`（`5000000` / `5m` / `500k`，统计 transcript 里 `input+output+cache_creation+cache_read`，增量读取且按 `message.id` 去重——同一条 assistant 消息会按 thinking/tool_use/text 拆成多条记录、usage 相同，逐条累加会高估约 1.76x）、`--minutes N`（`240` / `240m` / `4h`；暂停时间不计）。任一耗尽 → `budget-limited` 自动停止，`goal extend` 可加预算。
- **真验收门槛（validate ≠ 完成）**：任务带 `criteria` 时，每条标准都需 `goal evidence --criterion N "..."`（或 `<evidence criterion="N" note="..."/>` 标签），否则 `achieve` 会被拒绝并列出缺哪条。
  - 有 `validate` 命令时，它**只**能自动覆盖第 1 条标准，且必须**连续通过 `min_validate_rounds` 轮**（默认 2；`task-add --min-validate-rounds N` 可调，失败即清零）。
  - 第 2 条起一律要真证据 —— 避免「validate 绿了就把所有标准打勾」的假验收。
  - **质量门禁**：`goal achieve` 会同步跑一遍 validate，失败直接拒绝；hook 自动 achieve 也要求 validate 已通过（`validate_passes >= 1`）。
  - **可观测性事件日志**：`~/.local/state/vibe-anchor/events.log`（JSON Lines，10MiB 轮转）记录所有会导致会话变化的行为——`attach.begin`/`attach.mode`/`attach.end`、`view.start`/`view.spawn`/`view.attach_failed`/`view.end`、`view.cleanup`/`view.cleanup_done`/`view.switch_back`、`view.guard_cleanup`、`detach`、`kill`、`restart`、`release`、`guard.blocked`、`ensure.dead_session`/`ensure.respawn`/`ensure.start`、`goal.rotate`/`session.rebuild_kill` 等，每条带时间、pid/ppid、`role`（claude/human）、`caller_session`、完整 argv、操作前 attached/mode。用 `vibe-anchor events [--session 名] [--tail N]` 查看；支持 `--event`/`--grep`/`--since`/`--until` 过滤，`vibe-anchor events --summary [--json]` 输出按 event 的计数汇总；排查「会话莫名退出」先看它。每条 CLI 子命令也会记 `cmd` 事件（`sub`/`exit_code`/`duration_ms`/`error`），panic hook 记 `panic` 事件（`message`/`location`）。一键收集可贴给维护者的诊断包：`vibe-anchor bug-report`（别名 `diag`；`--json` 机器可读；token/密钥已脱敏）。AI/Claude 子 shell（`CLAUDECODE`/`VIBE_ANCHOR_SESSION`）对有人连着或 `hold` 中的会话执行 detach/kill/release/restart 会被拒绝（`guard.blocked`），需 `VIBE_ANCHOR_AGENT_FORCE=1` 才放行。`_view` 内层 attach 失败会重试 2 次，并把失败原因用 `display-message` 显示到外层客户端。
- **证据质量**：`goal evidence` 拒绝过短（<8 字）或敷衍证据（`done`/`ok`/`完成`/`全部完成，测试通过` 等）；必须带真实可复核锚点（存在的文件路径 / 命令 / 输出数字，如 `cargo test --release passed exit 0`、`src/x.rs:10`）；同一句证据不能重复（同 criterion 或跨 criterion 复贴）；.validate 自动记的 c1 与 tag 证据带 `auto` 标记，人工为主；`goal verify`/`audit`/`status`/`report` 输出证据合格率、重复证据、有效覆盖与 auto/human 分布。
- **完整工作流**：continuation prompt 要求像完整团队一样「调研 → 方案 → 实现 → 编译 → 测试 → 自审 → 交付」，不能只做最小一步就停；`goal start` 输出同样带质量要求。
- **首轮即干**：`goal start` 的输出直接点名当前任务并要求立即动手；`vibe-anchor start --no-attach` 起来后发现该目录有 pursuing 的 goal，会先把一条「立即开工」短指令投进会话（`SessionStart` 上下文只在会话启动时注入一次，交互式 claude 停在空提示符不会自己动）；新会话启动时 `SessionStart` hook 也会注入完整目标+当前任务+验收标准。
- **自动续跑**：Stop hook 在 `pursuing` 且还有预算时返回 `{"decision":"block","reason":<渲染好的当前任务+验收标准+证据+下一步指令+上下文体检>}`，Claude Code 立即开始下一轮（同一会话内）。也兼容 agent 输出 `<task-status>achieved|blocked</task-status>` / `<blocker>..</blocker>` 标签（代码块内的不解析）。
- **会话重绑**：会话重启/`--resume` 后 session_id 变了会自动重绑并记录 history。`vibe-anchor restart <目标> --launcher <B>` 在原 tmux 会话内原地切换启动脚本，对新启动器是 `claude`/`cc-*` 时自动带 `--resume <旧 Claude session_id>`，同一对话与其 `.vibe-anchor/goal/sessions/<session-id>/` goal 目录继续；`--fresh` / `--resume-id <sid>` / `--arg` / `--env K=V` 控制续跑与参数。
- 关键：Claude Code 默认只允许 Stop hook 连续 block **3~4 次**，`vibe-anchor` 的启动脚本已 export `CLAUDE_CODE_STOP_HOOK_BLOCK_CAP=1000`（`vibe-claude new/start` 创建的会话自动有；手动 `claude` 需自己设）。
- **人类接管即暂停**：`vc attach` 会把该会话 pursuing 的 goal 置为 `paused`（`paused_by=human-attached`，history 记 `human-attached`），Stop hook 立刻放行，不再和人抢终端；最后一个客户端脱离（`client-detached` hook → `vibe-goal human-detach --dir <目录> --session <会话> --pid <pane-pid>`）后自动恢复 `pursuing`（history `human-released`）。多客户端共用时保持暂停，直到最后一个离开；手动 `goal pause` 不会被误恢复。
- **API 重试不打扰**：`status.rs` 识别 Claude Code 的 API 自动重试为 `State::Retrying`（`vc list` / TUI 显示 `[retrying] API 重试中（503 ... retrying in 19s · attempt 50/100）`）；watchdog 返回 `ok`（不投递、不 rotate、不按 Esc），`keep` 也跳过；`Goal paused after 3 automatic retries` 视为 `idle`（不是 retrying）。
- **Token 成本控制（四层，实测口径）**：本机当前会话 349 轮平均上下文 293k tokens、cache_read 合计 1.02 亿（上下文从 29k 一路涨到 500k，0 次自动压缩），每轮续跑提示固定样板约 2000 字符；上一轮 goal 44 个模型轮次里 17 轮（38% 上下文，9.55M/24.7M tokens）全是纯管理命令（phase next 21 次、achieve 7 次、evidence 5 次、review 2 次）。
  1. **轻量续跑提示**：Stop hook 每轮默认走紧凑版（实测 617 字符，只含当前阶段/待补标准/validate 状态/预算/上下文告警/一行操作规则）；完整指南（自审清单/省 token 规则/完整 workflow）只在 SessionStart 首轮和 `goal start` 输出一次；`GOAL_PROMPT=full` 或 `state.compact_prompt=false` 可回退完整版。
  2. **上下文自动压缩**：Claude 家族（claude / cc-*）启动脚本默认 `export CLAUDE_CODE_AUTO_COMPACT_WINDOW=150000`（`[limits] auto_compact_window` 可改，0 关闭，`[env]` 已显式设置不覆盖；非 Claude 启动器不注入）——Claude Code 在上下文接近 150k 时自动 compact，把每轮 cache_read 从 30~50 万降到 15 万以内（对比：snapsnap 配置了 167k 窗口，自动压缩 37 次；本机当前会话没配，0 次）。
  3. **goal start 上下文体检 + rotate 不重试**：`goal start` 读取当前 transcript 最近一次上下文，超过 rotate 阈值时打印 ⚠ 告警并建议先 `goal rotate` 或新开会话；`goal rotate` 被拒（有人连接/hold）时明确「不要重试（每次重试都白烧一轮上下文），继续当前任务，分离后再 rotate」，续跑提示的【上下文将满】同步说明。
  4. **管理命令批量收尾**：`<evidence criterion="N" note="..."/>` 标签（Stop hook 自动写入，0 次 CLI 调用）或一条 `goal evidence --criterion 1 "…" --criterion 2 "…"` 批量记多条；`goal phase next --all` 一次通过剩余阶段（review 缺产物自动生成、verify 仍要求 validate 通过、strict 不放松）；`goal finish [--note 说明]` 一条命令完成收尾（validate 自动跑满连续轮数→自动过剩余阶段含 review 产物→证据门禁→achieve 推进下一任务）。把原来每任务 5~8 次管理调用压成 1~2 次，少烧几轮 50 万上下文。
- **省 token 与上下文成本**：state 记录最近一次请求的上下文 token 数（`input+cache_creation+cache_read`，`context_tokens`）与峰值（`context_peak_tokens`）——实测 230 次请求里 98.5% 的 token 是 cache_read，上下文从 28k 涨到 324k 后每轮都按 30 万+ 计费；现在上下文 ≥ **150k tokens**（`GOAL_ROTATE_CONTEXT_TOKENS` 可覆盖，`<=0` 关闭该维度）或 transcript ≥ 40 MiB 就会在续跑提示/status 里给【上下文将满】，watchdog 自动 rotate 同样用这个判定。续跑提示带【省 token 规则】：不反复 Read 大截图/图片（一张几百 KB 的 PNG 每次进上下文都反复付 cache_read，优先用脚本断言 DOM/样式/文本）、大输出只看尾部/关键行、先 grep 再精读、同一文件不反复整篇读写、一次性跑全量测试、证据只写「文件:行号 + 命令 + 输出摘要」。`goal audit`/`report` 增加效率指标：每证据/每完成任务 token、上下文峰值、被去重的重复记录数。
- **上下文自愈（rotate）**：continuation prompt 带「上下文 tokens/峰值 / rotate 阈值（150k tokens 或 40 MiB）/ transcript MiB / block 计数」体检行；超阈值时追加【上下文将满】段——先落证据/achieve，再 `goal rotate`：**归档旧 transcript 到 `.vibe-anchor/goal/sessions/<session_id>/archive/` → 写 `.vibe-anchor/goal/sessions/<session_id>/handoff.md`（目标/当前任务/验收标准/已有证据/已完成要点/下一步）→ kill 旧会话 → 同 key 重建，且启动脚本带 `--va-fresh`（去掉 `--continue/-c/--resume`，不再复灌旧历史）**；rotate 按 `--session-id`、tmux 绑定或 `/proc` 定位目标会话，显式 id 不存在时拒绝；新会话的 SessionStart/Stop hook 续跑提示首段会要求【先读交接记录】`handoff.md`，goal 进度与任务全保留。
- **watchdog 投递去重 + 退避**：`GoalState.recent_deliveries` 记录最近投递（kind+digest+ts，最多 20 条）；同一条续跑指令（同 kind+digest）在 `DELIVERY_DEDUP_SECS=600s` 内只发一次（动作 `ok` + note `deduped：...`）；nudge 等待阈值按 `turns_since_progress` 退避（每 3 轮 +600s，最多 +1200s），会话越停滞灌得越稀。
- **死循环保护**：连续 block ≥ 30 轮且距上次实质进展（evidence/achieve）≥ 45 分钟 → 自动 `paused`（history `auto-paused`），放行并提示人去检查，不会无限烧 token。watchdog 连续无进展 nudge 达 **`GOAL_MAX_NUDGES`（默认 3，`<=0` 关闭）** 也会自动 `paused`（`paused_by=nudge-stalled`）——本机实测单会话被 nudged 48 次却无进展，不能一直灌提示。
- **同目录多会话防抢绑定**：`GoalState.bound_tmux_session` 记录 start 时的 `VIBE_ANCHOR_SESSION`，hook/SessionStart 只接受同一 tmux 会话、同一 session_id 的调用（空绑定/无 env 的旧调用放行；同会话内 session_id 变化仍自动重绑，但 state 本身按 session_id 隔离在各自目录，不会互相覆盖）。本机 snapsnap 实测：rotate 新建的干净会话（400KB transcript）与带 `--continue` 的旧会话（124MB）并存，旧会话反复把 `session_id` 抢回去，累计 3.4B tokens。
- **机器级分析 `goal insights [--json] [--top N]`**：扫描 registry 里全部托管目录的 `.vibe-anchor/goal/sessions/*/state.json` 与 `~/.local/state/vibe-goal/goal-watchdog.log`（只读不写），输出生命周期分布、token 消耗排行、nudge/rotate 热点、证据长度膨胀、无 token 统计的 goal、长期停滞 pursuing 与数据驱动的建议（如 nudge 热点 → 调 `GOAL_MAX_NUDGES`、反复 rotate → 查绑定）。本机首次分析：60 个 goal、token 合计 5.4B（其中 snapsnap 3.4B 为旧大会话反复续跑）、nudge 161 次（com.NuanuanTC 48 次）、rotate 15 次（snapsnap 12 次）、证据平均 400 字/最长 1813 字、28 个 goal tokens_used=0。
- **单轮达成也计 token**：`goal achieve` / `status` / `current` / `audit` 读取前会调用 `sync_transcript_tokens` 从 transcript 补算 token/上下文（复用了按 message.id 去重的逻辑），没经过 Stop hook 的单轮 goal 也能看到真实预算消耗。
- **兜底驱动 `goal watchdog`**：`--once`（默认）/`--loop`（`--iterations N`，0=常驻）处理 pursuing goal 的会话。**默认只处理当前项目目录**，显式 `--all` 才扫描所有项目（systemd timer 兜底专用）；同一目录的多个会话按 `(dir, session_id)` 去重并各自独立处理（各自在自己的 pane 里 nudge / rotate），JSON 条目带 `session` 与 `session_id`：
  - `dead`（pane 已退出）→ 报告并提示 `vibe-anchor ensure` 重建；
  - `missing`（tmux 里没有）→ 报告（ensure 会重建）；
  - `idle` 超过 `--stall-secs`（默认 600）→ 把续跑指令投进会话（`nudged`）；
  - `waiting`（权限确认弹窗）→ `needs-human`，不代答；
  - 每轮输出 JSON（goal/dir/session/cursor/turns/action/note），可挂 cron/systemd。
  - **`--auto` 自动恢复**（`vibe-goal install` 会装 `vibe-goal-watchdog.timer`，每 2 分钟跑一次 `--once --auto --all`）：
    `dead`/`missing` → 自动重建会话（同 key，`--continue` 续跑）；`idle` 且 transcript 超 rotate 阈值 → 自动 `rotate`；
    `idle` 超阈值 → 投递续跑指令；动作写入 `~/.local/state/vibe-goal/goal-watchdog.log`（只记非 ok 条目）。
- **停滞感知**：continuation prompt 显示「距上次进展 N 轮」；连续 ≥5 轮无新证据加【停滞警告】（换方案/别空转），
  ≥15 轮加【严重停滞】（本轮必须有可验证推进，否则 block）；剩余 turns ≤3 加【预算将尽】提示先收尾。
- **文档落盘约定**：续跑提示（完整/紧凑）、开工提示、slash 命令、`help`、阶段要求，以及 `report.md` / `retro.md` / `review-<task>.md` 三个模板都写清文档位置——过程性产物（report/retro/review/handoff/audit）留在 `.vibe-anchor/goal/sessions/<session_id>/` 不进仓库；长期文档放 `docs/<类别>/YYYY-MM-DD-<slug>.md`（`plans`/`audits`/`design`/`ops`/`guides`/`notes`/`archive`），`docs/` 根只放 `docs/README.md` 索引，每篇新文档补一行索引，被取代的移到 `docs/archive/`；`achieve`/`finish` 输出按任务 kind 推导的建议归档路径（`docs→guides`、`fix→ops`、其余 `design`，目标级 → `audits`）。
- **交付报告**：goal 达成（achieved）时自动生成 `.vibe-anchor/goal/report.md`（目标/任务/每条验收标准与证据/validate/耗时/过程记录）；
  `goal report [--print]` 可随时生成/打印。
- **自审清单与证据加固**：continuation prompt 带【自审清单】（逐条对照验收标准 / 回归检查跑全量测试 / 边界与错误处理 / 无遗留 TODO / 证据与标准一一对应可复核）；`goal evidence` 额外拒绝敷衍长句（「全部完成了，测试也通过了，没问题」）、重复单字符（`11111111`/`aaaaaaaa`）、无任何可复核锚点（<24 字且无路径/命令/数字）的证据。自动验收（tag/hook）的任务在 state 标 `auto_achieved`，`status` 显示 `[achieved/auto]`，交付报告标题同样标注，并新增「质量摘要」表（验收覆盖/证据条/validate 轮数/完成方式）与证据偏少时的复核提示。
- **任务质量校验**：`task-add` 对无 criteria/validate 的任务给出警告；`goal start` 启动时检查并提示弱任务。
- **阶段门控（方法论工作流）**：`task-add --methodology <名>` 给任务挂阶段序列，`--phases "a;;b;;c"` 自定义（方法名记为 custom）。内置模板：`standard`（research→plan→implement→review→verify→retro）、`tdd`（red→green→refactor→review）、`debug`（reproduce→hypothesis→fix→regression→verify）、`refactor`（baseline→step→verify）、`review`（checklist→findings→fix→verify）、`light`（implement→verify）。`goal phase list|next [说明]|note <说明>|skip <原因>|reset` 控制阶段：当前阶段与要求写在续跑提示最前；**阶段没走完 `achieve` 会被拒**（hook 自动验收和 `<task-status>achieved</task-status>` 标签同样受门控）；`review` 阶段需先 `goal review` 生成 `review-<task>.md`（或 next 带说明）；`verify` 阶段要求 validate 已通过。
- **任务分级与自适应**：`--kind`（feat/fix/refactor/docs/chore/test/perf/security）与 `--risk`（low/medium/high）推导 gate 强度，不是一刀切：
  - `strict`（risk=high 或 kind=fix/security）：所有阶段不可跳过、`regression` 阶段必须 passed、validate 默认 3 轮、review 必须有产物；
  - `standard`（默认）：validate 2 轮，review/verify 不可跳；
  - `light`（risk=low 或 kind=docs/chore，且未显式给 methodology）：自动用 light 模板、validate 默认 1 轮、仅 verify 不可跳。
  `status` 每任务显示 `kind/risk[gate]`；`goal current` 显示 methodology/phases/当前阶段；`goal task-add` 输出分级与阶段。
- **审查与回顾**：`goal review [--note "approve/needs-change：…"]` 生成 `.vibe-anchor/goal/review-<task>.md`（git diff/status 摘要 + 7 项审查清单 + 验收标准与证据）；`goal retro [--print]` 生成 `.vibe-anchor/goal/retro.md`（做了什么/卡在哪/下次如何避免/方法论是否有效/过程统计）；goal 达成时自动生成 retro；`report.md` 增加「方法论与阶段」表；`handoff.md` 带入方法论、分级与逐阶段进度。
- **预算真计量**：`tokens` 统计 `input+output+cache_creation+cache_read`（cache_read 通常是最大头）；goal start 时用该项目最新 transcript 定基线（不把 start 前历史算进预算）；续跑提示/`status` 显示三轴百分比，任一 ≥80% 加【预算将尽】强提示；`watchdog` 对已耗尽预算的 pursuing goal 自动置 `budget-limited`；`extend` 后重新按新预算评估（仍有轴耗尽会报错说明还差哪轴）。
- **validate 高质量门禁**：`achieve`（人工与 hook 自动验收同门槛）要求 validate **连续通过** `min_validate_rounds` 轮（默认 2；strict 3 / light 1），跑一次不行；validate 默认超时 **120s**（`GOAL_VALIDATE_TIMEOUT` 可覆盖，超时杀整个进程组按失败算）；失败时把末尾错误输出写进 `Task.last_validate_error` 并在续跑提示显示【validate 上次失败】；`goal install` 会把 Stop hook timeout 升到 130s（旧 15s 会误杀慢测试）。
- **审查新鲜度 & 验收自检**：`goal review` 记录工作区改动指纹；review 之后代码再改 → `phase next` 在 review 阶段被拒，要求重新 review；`goal verify [--task Tx]` 输出逐项 PASS/FAIL（阶段/证据/validate/审查产物/strict 门控，不改状态）；证据里提到的文件路径不存在时给警告；`goal audit [--json]` 输出运行审计（预算利用率/证据/validate 失败/rotate/auto vs 人工）并写会话目录里的 `audit.json`，`report.md` 含「验收自检」「预算与运行审计」段。
- `vibe-goal uninstall`（或 `vibe-anchor goal uninstall`）可移除斜线命令与 Stop hook（Stop 与 SessionStart 一起清）。

### 除了 /goal，让 Claude Code 持续工作的其他手段

1. **`vibe-anchor keep`**（本次新增，推荐兜底）：`vibe-anchor keep --all --stall-secs 600` 检查每个会话：
   - 屏幕出现 `Goal paused ... send a message to continue` → 发 `continue`；
   - `waiting`（权限确认弹窗）→ **不代答**，只报告 `needs-human`；
   - `idle` 超过阈值 → 发 `continue`；
   - `working` 但屏幕超过阈值无变化（卡死/重试循环）→ `Esc` 中断后发 `continue`。
   `--dry-run` 只看不动；可挂 cron / systemd timer（如每分钟），JSON 输出 `--json`。
2. **时间盒 Stop hook `~/.claude/hooks/timebox-guard.sh`**（本机已有，全局 Stop 挂载）：激活后没跑满 N 分钟不许停——
   `printf '60\n目标描述\n' > ~/.claude/timebox-active`（取消 `rm ~/.claude/timebox-active`），自带 `MAX_BLOCKS=60` 防死循环。
3. **goal-mode 插件（已安装启用，`/goal-mode:*` 斜线命令）**：来自 `lokafinnsw/claude-code-goal-mode`（Better Goal，v3.0.9）。提供 `/goal-mode:goal-plan "任务"` → `goal-approve-plan` → `goal-start --max-iter N --token-budget N --time-budget 8h`，由 Stop hook 驱动多轮执行直到验收标准全部有证据或预算耗尽；状态存项目 `.claude/goals/active/`（可跨 `/clear`/压缩/重开会话）；还有 `goal-status`、`goal-pause`/`goal-resume`、`goal-abandon`、`goal-clear`、`goal-help`。无 active goal 时 Stop hook 为空操作，不影响普通会话。新开会话/`/reload-plugins` 后斜线列表可见。与 `/vibe-goal` 可共存（它是插件命名空间命令，不会与 `/goal` 冲突）。
4. **Ralph Loop 插件**（`claude-plugins-official/ralph-loop`，未启用）：Stop hook 在会话退出时把同一 prompt 喂回，直到输出 completion promise 或达到 `--max-iterations`；用 `/ralph-loop "任务" --completion-promise DONE --max-iterations 50`，`/cancel-ralph` 取消。
5. **Claude Code 内置后台会话**：`claude --bg` + `claude agents` / `claude attach <id>` / `claude logs <id>` / `claude respawn <id>`，可 `--resume` 续跑。
6. **`vibe-anchor run <目标> --compact "任务"`**：等空闲（或 `/compact` 后）投递任务，适合脚本/定时批量推进。
7. **`/loop`（内置技能，若当前版本提供）**：在会话内定期重发命令；注意长 loop 要配 `autoCompactWindow`（见上）否则会撞上下文上限。
8. **会话级 webhook/自动驱动**：vibe-focus / AreYouWorking 已挂的 hook（Stop/UserPromptSubmit/SessionStart）可做外部编排，但不会替 Claude 继续跑。

### 终端体验（每个锚定会话都按正常终端配置）

- **底部没有 tmux 绿色状态条**（`status off`）：只保留 Claude Code 自己的底栏。
- **两层 tmux 不打架**：va 自己用 `prefix2 C-a`（`C-b` 仍是默认 prefix），外层是你的 tmux 时相关快捷键不冲突。
- **能看超过一屏（多屏回看）**：`history-limit 50000`（在创建 pane 之前设全局，新会话才有 5 万行历史；旧会话需 `doctor --fix` 后新建/重建才生效）。
  - `PageUp` / `Shift+PageUp`：进入 copy-mode 并向上翻一页；`PageDown` / `Shift+PageDown`：在 copy-mode 里向下翻页；`q` 退出 copy-mode。
  - 也可以 `C-b [`（或 `C-a [`）进入 copy-mode 后用 `PageUp/PageDown`、方向键、`g`/`G` 跳转。
  - 注意：`mouse off` 后滚轮由终端自己处理（iTerm2 滚的是终端自身的回滚缓冲，不是 tmux 历史）；要看 tmux 的完整历史用 PageUp 或 copy-mode。
- **鼠标/复制交给终端（`mouse off`）**：托管 tmux 不再接管鼠标，拖选和滚轮都直接交给终端——
  - **iTerm2**：按住鼠标拖选文字即复制到系统剪贴板（原生选区），`Cmd+V` 粘贴；滚轮就是终端自己的回滚。
  - 其他终端：拖选复制，用终端自身的粘贴快捷键。
  - 键盘 copy-mode 仍可用：`C-b [`（或 `C-a [`）进入 → `C-Space` 开始选择 → 方向键移动 → `y` 复制并退出；复制走 OSC52（`set-clipboard on`）直接进终端剪贴板。
  - `vibe-anchor doctor` 的 `mouse-copy` 项会检查 `mouse off` + `set-clipboard on`；`doctor --fix` 与任意 `start/new/attach` 都会重新应用（老 server 上残留的 `mouse on` 会被改回 `off`）。
  - 注意：若 `~/.tmux.conf` 里自己写了 `set -g mouse on`，va 的独立 server 启动时会加载它；`doctor --fix` / 任意 attach 会再覆盖回 `off`。
- **尺寸自适应**：`window-size latest`，attach 时按当前终端尺寸自适应（实测 35×120 客户端 → pane 变 120×35），退出后保持。
- 本工具不覆盖用户自己的 `~/.tmux.conf`；但 va 的独立 server 会加载它，所以 `mouse` / `set-clipboard` 以 va 的设置为准（`mouse off`、`set-clipboard on`）。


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
vibe-anchor restart <目标>      # 重新拉起（同目录 key 不变，保留原启动参数）；在交互式终端里默认重启完直接接管（一条命令代替「vck <目标> && vc <脚本>」）
vibe-anchor restart <目标> --launcher cc-opencode   # 原地切换启动脚本（同一个 tmux 会话，不新建）；新启动器是 claude/cc-* 时自动带 --resume <旧 Claude session_id>，同一对话与其 vibe-goal 会话继续
vibe-anchor restart <目标> --launcher cc-opendesign-004   # 换脚本并立刻进入：就是想「从 cc-opendesign-008 切到 004」时最常用的一条
vibe-anchor switch cc-opendesign-004               # 更短的说法：在当前目录的会话上换脚本并接管（等价于上一行；别名 sw，快捷名 vcs）
vibe-anchor switch <目标> --launcher cc-opendesign-004   # 指定会话换脚本；目标不是会话但像启动器时按 `vc <脚本>` 新建
vibe-anchor restart <目标> --fresh                  # 切启动器但不接续旧对话（不带 --resume/--continue，开全新会话）
vibe-anchor restart <目标> --resume-id <sid>        # 切启动器并接续指定的 Claude session id
vibe-anchor restart <目标> --arg --model=... --env GATEWAY_URL=...  # 追加启动参数 / 环境变量（可多次）
vibe-anchor restart <目标> --attach                 # 脚本/管道里也强制重启后接管；--no-attach 反之（即使交互终端也只重启不进）
vibe-anchor restart <目标> --dry-run                # 只打印会做什么（切到哪个启动器、续跑哪个会话、是否进入），不改现场
vibe-anchor kill <目标> [<目标2> ...] [-f]  # 关闭并移除（可一次关多个；目标支持通配符 * ? [...]，默认只匹配当前目录，--all 全局；有人连接/hold 时会选择性确认，-f 强制跳过；目标可省略=当前目录）
vibe-anchor recover             # registry 记录 vs tmux 实际存活
vibe-anchor ensure              # 按 registry 拉起所有消失/死掉的会话（timer 每分钟跑）
vibe-anchor ensure --dry-run
vibe-anchor rename  <目标> <新名>

vibe-anchor doctor [--fix]      # 体检：tmux、claude、61 个 cc-* 启动器、linger、Pillow、detach hook…
vibe-anchor events --summary    # 按 event 的计数汇总（total/failed/by_event）；--json 供脚本消费
vibe-anchor bug-report          # 一键诊断包（别名 diag；已脱敏）
vibe-anchor config              # 当前生效配置
```

直接敲 `va`（无参数，交互终端）进入 TUI：

- **两种视图**：`v` 切换 **行视图**（平铺表格：STATE/DETAIL/LAUNCHER/MODE/ATT/IDLE/UPTIME/BUSY/最后活跃/SESSION）与 **树形视图**（按目录层级分组：`▾ /tmp/va5proj/ → ▾ sub/ → ▾ a/ → · va-xxx`，目录节点显示该目录下会话数）。
- **`list` / `vc l` 表格**：每个会话严格独占一行（多会话之间用横线分隔，单元格内容超宽时截断而非折行）；列宽按真实终端宽度自适应，终端 <140 列时自动切紧凑列集（STATE/SESSION/LAUNCHER/MODE/IDLE/DIR），宽终端显示完整 11 列并把剩余空间给 DIR，表格底部附一行列说明。SESSION 列只显示会话名一次（短号输入仍可用，不再在列表里重复展示）。各时间列含义：
  - `IDLE`：当前状态持续多久（等待指令/出弹窗/已退出从上次活动起算；运行中从创建起算），中文时长，如 `9分钟`、`1天2小时`。
  - `UPTIME`：会话从创建到现在存活多久，中文时长。
  - `BUSY`：累计工作（working）时长，中文时长，**不是**时间点，不带「前」。
  - `最后活跃`：距现在多久，相对时间 `刚刚` / `x分钟前` / `x小时x分钟前` / `x天x小时x分钟前`。
  - **单链目录合并**：父目录到子目录之间没有会话且只有一个子目录时合并成一行（如 `/tmp/va5proj/`、`deep/x/`），把屏幕高度留给会话；有会话或多子目录处才断开。
- **树形视图折叠/展开**：`←` 折叠当前目录（已折叠则跳到父目录）、`→` 展开（已展开则进第一个子项）、`Space` 或 `Enter` 在目录上切换折叠/展开（在会话上 `Enter` 接管、`Space` 也接管）、`z` 全部折叠/全部展开。
- **翻页与滚动**：`↑↓/jk` 选择、`PgUp/PgDn` 按可见行数翻页、`g/G` 首尾；标题右侧显示位置 `[start-end/total]`（如 `[276-304/304]`）。几百个会话时自动放慢刷新（>150 个 2.5s、>60 个 1.5s、否则 700ms），抓屏并发化。
- **过滤**：`/` 输入关键字（匹配 session/dir/launcher/state），两种视图都生效；`Esc` 清除。
- 其他：`Enter` 接管、`s` 发 `continue`、`h` 切 hold/auto、`d` 分离、`x` 关闭（`y` 确认）、`p` 出 PNG、`n` 新建（填 `目录 启动器`）、`r` 刷新、`q` 退出。

## 在 Claude Code 子会话里用 `va`

Claude Code 的 Bash 工具是非交互子 shell，且继承了父会话的 `TMUX=/tmp/tmux-1000/default,...`。`~/.bashrc` 里的 hook 只在这类子 shell 生效：

- 自动 `env -u TMUX -u TMUX_PANE` 再调 `va` / `vibe-anchor`，避免误判「在 tmux 里」或连错 server；
- 交互 tty 时自动加 `-t` 进 TUI，非 tty（管道/脚本）直接执行；
- 用户自己的普通终端完全不受影响。

## 状态是怎么判断的

不依赖 Claude Code 内部协议，纯看 `tmux capture-pane` 的屏幕文本 + tmux 元数据：

| STATE | 判据 |
|---|---|
| `retrying` | 底部活跃区出现 API 自动重试：`503 Service temporarily unavailable · retrying in 28s · attempt 39/100`、`retrying in 1 min (1/3)`、`Goal still active · retrying in 15 min (3/3)`、中文`正在重试`。**优先于 working 判断**（重试屏底部同样有 `esc to interrupt`）；只看底部 3 行活跃区且必须以 UI 状态符号 `✻/∷/●` 或 API 错误措辞开头，所以历史输出里提过 retrying 不会误判；`Goal paused after 3 automatic retries ... send a message to continue` 是已停止重试的 `idle`，不算 `retrying`。watchdog / keep 对 `retrying` **不投递、不打断、不 rotate**（打断会丢掉正在重试的回合，灌消息也解决不了 503） |
| `working` | 底部出现 `esc to interrupt`（含 `/goal active` 时 DETAIL 标 `/goal 运行中`） |
| `idle` | 出现 `bypass permissions` / `shift+tab` / `❯` 输入框 |
| `waiting` | 出现 `Do you want to proceed` / `Enter to confirm` 等确认提示 |
| `dead` | tmux pane 进程已退出（`remain-on-exit on`，带退出码） |

非 Claude 工具（Codex / OpenCode 等）的状态判据：
- **Codex TUI**：`idle` = 底部有 `› Ask Codex to do anything` / `? for shortcuts` / `/model to change`；`working` = 底部 hint 出现 `esc to queue`（Codex 独有）或 `Working` + `gpt-* … · /path` 状态行；`waiting` = `Do you trust the contents of this directory?` / `Press enter to continue` 等确认弹窗。detail 标 `（Codex）`。
- **OpenCode**：`idle` = `Ask anything` / `tab agents` / `ctrl+p commands`；`working` = `esc interrupt` / `ctrl+c interrupt` / `Thinking`。detail 标 `（OpenCode）`。
- 其他 CLI / 自定义脚本：沿用通用判据（`esc to interrupt` → working；`❯`/`bypass permissions` → idle），识别不了时显示 `unknown`（不误停，watchdog 只按 idle 才投递）。

## 7×24 保障

1. 会话跑在 **独立 tmux server**（socket `va`）里；所有 `va` 命令都带 `-L va`，不会误伤现有 session。
2. `va ensure` 由 systemd user timer 每分钟跑一次：registry 中每个目录一个会话；会话不存在或 pane 已死就按原参数重建。本机 `linger=yes`，重启后仍生效。
3. 每个会话的启动命令固化为 `~/.local/state/vibe-anchor/run/<session>.sh`（0600，`unset CLAUDE*`/`AI_AGENT`/`TMUX*`，保留 `ANTHROPIC_*`）。
4. tmux server 挂全局 `client-detached` hook：任何客户端脱离时，若 `@va_mode=hold` 且已无客户端连着，自动恢复 `@va_prev_mode`。
5. `va autostart <target>` 额外装一个 `vibe-anchor-attach-<session>.service`：机器重启后由 systemd 以 detached 客户端把会话重新挂回。
6. `va start` / `va new` 默认在**该目录已有历史对话**时自动带 `--continue`（检查 `~/.claude/projects/<slug>/*.jsonl`，没有就不带，避免 `No conversation found to continue` 直接退出）；`--fresh` 强制不续跑。

## 上下文压缩（auto-compact）

- Claude Code 对未识别的第三方模型（如 `example-model`）默认按 1M 窗口假设；`cc-opencode*` 启动器会设 `CLAUDE_CODE_AUTO_COMPACT_WINDOW=100000/200000`，但 `cc-agent*` 之前没设，长 loop 会一直涨到上游 1048568 tokens 上限后报 `Input is too long` 而卡住（gateway 日志里 3289 次这类错误，集中在 agent-004 / 008）。
- 已修：在 `~/.claude/settings.json` 加
  ```json
  "modelSettings": { "example-model": { "autoCompactWindow": 200000 } }
  ```
  之后所有 `cc-agent-*` 启动的会话自动压缩窗口为 200k（`/autocompact` 显示 `200k tokens (from settings)`）。
- 临时调整：会话里 `/autocompact 300k`；或 `vibe-claude start --env CLAUDE_CODE_AUTO_COMPACT_WINDOW=200000`；或 `client-detached` 之外的 `--autocompact 200000` 参数。

## 会话数量与内存管控（[limits] + prune）

长期运行会话会越积越多（每个 Claude 进程约 150~250MB RSS）。`~/.config/vibe-anchor/config.toml` 新增 `[limits]`：

```toml
[limits]
max_per_dir = 20         # 单目录最多活会话数（0=不限）；start/new 超限会先自动 prune 再拒绝
max_sessions = 200       # 全局最多活会话数（0=不限；支持 100+ 会话）
dead_ttl_secs = 3600     # 已退出(dead)会话保留秒数，超时自动清理（0=不按时间清理）
idle_ttl_secs = 0        # idle 且 detached 的会话保留秒数（0=不清理；默认关，避免误杀）
max_memory_mb = 0        # 托管 claude 进程树 RSS 总和上限 MB（0=不限）；超限时清理最老的 idle 会话
```

- `vibe-anchor prune [--dry-run]`：按上述规则清理并打印报告（存活数、内存、limits、被清理会话及原因）。
- `vibe-anchor ensure`（systemd timer 每分钟）开头自动执行 prune，再拉起缺失会话。
- **保护规则**：`attached`（有人连着）、`mode=hold`（人工接管）、`working`/`waiting` 的会话不会被自动清理；只清 `dead` 超时、`idle+detached` 超时、超内存/超数量时最老的 `idle+detached`。
- 清理同时删除 `~/.local/state/vibe-anchor/run/<session>.sh` 与 registry 记录。
- 同目录多会话：`vc new` 每次新建 `va-<短slug>-<n>`（n = 已有最大序号+1，不复用）；`vc attach`/`vc prompt` 在多会话时提示列出会话名，不再静默选第一个。
- **目标简写（tab 补全全覆盖）**：`vc <目标>`（省略 `a`）；目标支持精确会话名、省略 `va-` 前缀的 `<slug>-<n>`、纯数字短序号 `n`、Claude `session-id`（全量为 `~/.claude/projects/<slug>/<uuid>.jsonl` 的 UUID，或唯一前缀）、目录路径、唯一子串、**可执行启动器脚本**（`cc-agent-001` / `cc-*` / `claude` / `./x.sh` 等可执行路径）。补全列表合并**会话 + 脚本**（会话优先、去重）：`vc cc-opend<TAB>` → 全部 `cc-agent*` 脚本，`vc <slug>-<n><TAB>` / `vc 2<TAB>` → 会话，UUID 前缀只补 session id（不混入脚本），含 `/` 的输入只补可执行文件；`vc a <TAB>` / `vc --dry-run <TAB>` 等位置同样生效。

## 非目标 / 已知边界

- **不替 Claude 做自动决策**（不自动填权限弹窗）；`hold/auto` 是给外部自动化（vibe-focus、脚本、hook）看的模式标记。
- 快捷启动器（`cc-opencode` 等）每个都会自检 Sub2API 健康、打印会话计数，`va` 只是原样执行它；它自己报错退出时 `list` 会显示 `dead` + 退出码，`va new` 会重新拉起。
- 崩溃重建是**新 Claude 会话**（新 session id）；要接回原对话在 Claude 里 `/resume`，或依赖上述 `--continue` 自动续跑。若只是想换启动脚本而保留同一对话，用 `vibe-anchor switch <新脚本>`（当前目录会话）或 `vibe-anchor switch <目标> --launcher <B>`（指定会话）：在同一 tmux 会话内原地换脚本，`claude`/`cc-*` 自动 `--resume` 旧 session id，交互式终端里换完直接接管，一条命令代替 `vck` + `vc`。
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
# CLAUDE_CODE_AUTO_COMPACT_WINDOW = "100000"

[limits]
max_per_dir = 20               # 单目录最多活会话数
max_sessions = 200             # 全局最多活会话数
dead_ttl_secs = 3600           # 已退出会话保留秒数
idle_ttl_secs = 0              # idle+detached 保留秒数（0 = 不限）
max_memory_mb = 0              # RSS 总和上限（0 = 不限）
auto_compact_window = 150000   # Claude 家族自动 compact 阈值（0 = 关闭）
```

## 文件位置

- 状态：`~/.local/state/vibe-anchor/sessions.json`、`run/*.sh`、`outputs/*.png`
- 配置：`~/.config/vibe-anchor/config.toml`
- systemd：`~/.config/systemd/user/vibe-anchor-ensure.{service,timer}`
- `goal` 状态（`vibe-anchor` 与 `vibe-goal` 共用，按会话隔离）：`.vibe-anchor/goal/sessions/<session_id>/{state.json,report.md,retro.md,handoff.md,audit.json,archive/}`
- Claude Code 斜线命令与 hooks：`~/.claude/commands/vibe-goal.md`、`~/.claude/settings.json`
- `vibe-goal` 二进制：`~/.local/bin/vibe-goal`（由 [`vibe-coding-labs/vibe-goal`](https://github.com/vibe-coding-labs/vibe-goal) 安装）
- systemd watchdog（`vibe-goal install` 安装）：`~/.config/systemd/user/vibe-goal-watchdog.{service,timer}`；日志 `~/.local/state/vibe-goal/goal-watchdog.log`

长期文档的目录约定见 [docs/README.md](docs/README.md)：`docs/<类别>/YYYY-MM-DD-<slug>.md`，`docs/` 根只放索引；
过程性产物（report/retro/review/handoff/audit）留在上面那个会话目录，不进仓库。

## 其它

- 完整命令说明、状态判据、配置项、故障排查见本文件其余章节与 GitHub 仓库；English 版见 [README.md](README.md)。
- 官网：<https://vibe-coding-labs.github.io/vibe-anchor/>
- 仓库：<https://github.com/vibe-coding-labs/vibe-anchor>
- 文档索引：[docs/README.md](docs/README.md)
- 项目规则：[CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) · [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) · [CHANGELOG.md](CHANGELOG.md)

## 许可证

[MIT](LICENSE) © vibe-coding-labs
