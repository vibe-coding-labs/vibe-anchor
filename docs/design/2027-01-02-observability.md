# 可观测性与事件日志设计（events、cmd、panic、bug-report、update）

日期：2027-01-02

## 目的

让「出了 BUG 之后能一下根据日志定位原因」成为可复现的流程：每次命令执行、崩溃、升级动作都留下结构化记录，
再用一条命令汇总成可以直接贴给维护者的诊断包，而不是靠回忆和翻终端。

## 事件日志（`events.log`）

- 位置：`<state>/events.log`，默认 state 目录 `~/.local/state/vibe-anchor/`；可用 `VIBE_ANCHOR_STATE_DIR` 覆盖（测试与隔离用）。
- 格式：JSON Lines，一行一条记录，由 `src/events.rs:137` 的 `build_record` 统一生成，字段固定为
  `ts`（秒）、`time`（本地时间字符串 `YYYY-MM-DD HH:MM:SS`）、`pid`、`ppid`、`role`（`claude` / `human`）、
  `caller_session`、`argv`（完整命令行）、`event`、`session`、`detail`，再合并调用方传入的额外结构化字段（如 `sub`、`exit_code`、`duration_ms`、`error`、`message`、`location`、`attached_before`、`mode_before`）。
- 写失败静默忽略，日志问题永远不改变主流程退出码（`src/events.rs:115` 起）。

### 关键事件

| event | 写入位置 | 关键字段 | 用途 |
|---|---|---|---|
| `cmd` | `src/main.rs:65` `record_cmd_event`（每次 CLI 子命令退出时） | `sub`、`exit_code`、`duration_ms`、`error` | 看哪条命令失败、耗时多久、报错原文 |
| `panic` | `src/main.rs:148` `record_panic_event`（panic hook，`src/main.rs:139` 安装） | `message`、`location`、`thread` | 程序崩溃时的 panic 信息与源位置 |
| `update.install` | `src/update.rs:777` | `current`、`latest`、`tag` 等 | 成功升级记录（并发时正常恰好 1 条） |
| `update.failed` | `src/update.rs:620` | `version`、`error` | 升级/校验和失败原因 |
| `auto-update-check` | `src/auto_update.rs:279` `record` | 最新版本、是否有更新、错误 | 后台定期检查的结果 |
| `auto-update-install` | `src/auto_update.rs:250` | 成功/失败说明 | `_tick` 自动安装动作 |
| 会话生命周期 | `src/commands.rs` 各处 `events::log_with` | `attached_before`、`mode_before` 等 | `attach.*`、`view.*`、`detach`、`kill`、`restart`、`ensure.*`、`guard.blocked`、`goal.rotate` 等 |

### 轮转与磁盘上限

- 配置在 `[logging]`（`src/config.rs:67` `LoggingConfig`，默认 `events_log_mb=10`、`events_log_keep=3`，与 `examples/config.toml:45` 一致）。
- 每次追加前检查主文件大小：达到 `events_log_mb`（0 = 不轮转）时把 `events.log` 依次后移为 `.1 … .keep`，
  删除超过 `keep` 的旧份（`src/events.rs:42` `rotate_if_needed`）。读取时自动发现所有 `events.log.N` 旧文件（从旧到新）。
- 并发安全：多进程同时写时用 `events.log.lock` 上的 `flock(LOCK_EX)` 串行化「检查/轮转 + 单行追加」（`src/events.rs:172` 起），
  避免两进程同时 rename 主文件丢行或把一行 JSON 写断。

## 查询与汇总：`vibe-anchor events`

- 过滤参数（`src/cli.rs:620` `EventsArgs`）：`--session/-s`、`--event`（逗号分隔多选）、`--grep`、`--since`、`--until`（左闭右开）、`--tail/-n`（默认 50）。
- `--summary`（`src/commands.rs:6058` `print_events_summary`）：输出 `total`、`failed` 与按 event 的计数 `by_event`；`--json` 输出单个 JSON 对象。
  失败事件判定统一走 `is_failed_event`（`src/commands.rs:5037`）：`panic`、`update.failed`、`exit_code != 0`、`*-failed` / `*.failed`。
- 排查会话突然退出先看 `events`：`attach.*` / `view.*` / `kill` / `guard.blocked` 字段里有操作前后的 attached/mode 与调用者 argv。

## 一键诊断：`vibe-anchor bug-report`（别名 `diag`）

- 实现 `src/commands.rs:5093` `cmd_bug_report`，入口别名 `src/cli.rs:210`。
- 文本输出包含：版本、平台/目标三元组、`events.log` 路径与按 event 计数、失败 `cmd` 条数、`panic` 条数、`update.failed`/`update.install` 条数、
  最近最多 10 条失败事件摘要、`update-check` 路径与状态（最新版本/当前版本/是否可更新/上次检查/错误）、`[update]` 开关与间隔、
  `[logging]` 当前轮转配置、`[env]` 键名、`doctor` 体检结果。
- `--json` 输出单个 JSON 对象，顶层键为 `version` / `platform` / `generated_at` / `events` / `update` / `config` / `doctor`（`src/commands.rs:5191` 起）。
- 脱敏：`secret_values`（`src/commands.rs:5066`）收集 `VIBE_ANCHOR_GITHUB_TOKEN`、`GH_TOKEN`、`GITHUB_TOKEN` 与 `[env]` 配置值，
  `scrub_secrets`（`src/commands.rs:5055`）把输出中出现的这些值统一替换为 `***REDACTED***`；环境变量 token 只报告「已设置（长度 N）」或「未设置」，绝不输出值。
- 无状态文件（无 `events.log`、无 `update-check.json`）时也不报错，退出码 0；`doctor` 输出末尾提示可用 `va bug-report` 一键收集定位信息（`src/commands.rs:4806`）。

## 与自动升级/并发锁的关系

- 升级链路的成功/失败/自动检查/自动安装都落事件（`update.install`、`update.failed`、`auto-update-check`、`auto-update-install`），
  配合 `update.lock` 互斥（`src/update.rs:29`，`FileLock` 在 `src/util.rs`），并发升级时只有拿到锁的进程真正替换并记一次 `update.install`，
  其余进程提示「另一个更新正在进行」且不改动二进制；`tests/update_concurrency_e2e.sh` 断言成功事件恰好 1 条、状态目录无 `update.lock` 残留。
- 更完整的发版与自动升级流程见 [自动更新机制](../guides/2026-12-30-auto-update.md)。

## 测试与守卫

- 事件/命令/panic 埋点：`tests/events_cli.rs`、`tests/cmd_events.rs`；轮转与并发写单测：`src/events.rs` 测试模块。
- `bug-report`：`tests/bug_report_cli.rs`（含含 token 环境下输出不含该值的断言）、`src/commands.rs` 单元测试。
- 文档布局：`tests/docs_layout.rs`。
