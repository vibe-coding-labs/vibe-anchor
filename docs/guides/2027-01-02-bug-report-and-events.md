# 排障指南：用 `events` 与 `bug-report` 快速定位问题

日期：2027-01-02

本文是操作视角的排障手册：当 `vibe-anchor` 出现异常（命令失败、会话突然退出、自动升级没生效等）时，按这里的顺序取日志、看汇总、出诊断包。
机制与字段设计见 [可观测性与事件日志设计](../design/2027-01-02-observability.md)。

## 日志在哪、怎么看

- 事件日志默认在 `<state>/events.log`，state 目录通常是 `~/.local/state/vibe-anchor/`，`VIBE_ANCHOR_STATE_DIR` 可覆盖。
- 每条是一个 JSON 对象（JSON Lines），关键字段：`time`、`event`、`detail`、`pid`/`ppid`、`role`、`caller_session`、`argv`，以及事件自带的 `sub`、`exit_code`、`duration_ms`、`error`、`message`、`location` 等。
- 轮转：达到 `[logging] events_log_mb`（默认 10 MB，0 关闭）时主文件改名为 `events.log.1`，保留 `events_log_keep`（默认 3）份旧文件；`events` 读取时会自动把旧份和主文件按时间拼起来，不会因为轮转丢历史。

## 第一站：`va events --summary`

```bash
va events --summary                 # 总数 / 失败数 / 每个 event 的计数
va events --summary --json          # 机器可读：{"total":..,"failed":..,"by_event":{..}}
va events --event cmd,panic --tail 20
va events --event update.install,update.failed --json
va events --grep "checksum" --since "2027-01-02 10:00:00" --until "2027-01-02 12:00:00"
va events --session va-foo-1
```

- `--event` 用逗号分隔精确匹配事件名；`--grep` 匹配整行 JSON 文本；`--since`/`--until` 与日志里的 `time` 同格式、左闭右开。
- 判断「有没有问题」先看 `--summary` 的 `failed` 计数：`panic`、`update.failed`、任意 `exit_code != 0` 的 `cmd`、以及 `*-failed` / `*.failed` 都算失败事件。

## 第二站：`va bug-report`（别名 `va diag`）

```bash
va bug-report                       # 人读的诊断报告，直接整段贴给维护者
va bug-report --json                # 机器可读，顶层键 version / platform / generated_at / events / update / config / doctor
```

报告包含：

- 版本、平台和目标三元组（`version`、`platform`）；
- `events.log` 路径与按 `event` 计数、失败 `cmd` 条数、`panic` 条数、`update.failed` / `update.install` 条数、最近最多 10 条失败事件的时间/事件/detail/sub/exit_code；
- `update-check.json` 路径与状态（最新版本、当前版本、是否可更新、上次检查时间、上次错误）、`[update]` 开关/间隔/是否自动安装、GitHub token 是否已设置（只报状态与长度）；
- 当前配置路径、`[logging]` 轮转参数、`[env]` 键名、`doctor` 体检项。

安全：所有输出都经过脱敏，`VIBE_ANCHOR_GITHUB_TOKEN` / `GH_TOKEN` / `GITHUB_TOKEN` 和 `[env]` 的值若出现在输出里会被替换成 `***REDACTED***`，不会回显 token 原文。无任何状态文件时也能正常出报告并退出 0。

## 常见场景速查

| 症状 | 先看什么 | 怎么判断 |
|---|---|---|
| 某条 `va` 命令报错 | `va events --event cmd --tail 20` | 找对应 `sub`，看 `exit_code`、`duration_ms` 与 `error` 原文 |
| 进程崩溃 / 突然退出 | `va events --event panic --tail 10` | 看 `message`、`location`（文件:行:列）、`thread` |
| 会话莫名其妙退出 | `va events --session <名字> --tail 50` | 看 `attach.*`/`view.*`/`detach`/`kill`/`guard.blocked` 的操作前后 `attached_before`/`mode_before` 与 `argv` |
| 新版本没自动升级 | `va bug-report` 的 update-check 段 + `va events --event update.install,update.failed,auto-update-check,auto-update-install` | 看上次检查是否成功、是否有更新、安装失败原因（`error`）、并发时是否出现过「另一个更新正在进行」 |
| 日志太大占磁盘 | `va bug-report` 的 `[logging]` 段 | 调小 `events_log_mb` / `events_log_keep`（`~/.config/vibe-anchor/config.toml`），旧份自动清理 |
| 给维护者报 BUG | `va bug-report`（文本整段复制） | JSON 版供脚本消费 |

## 定位到原因后的回归

- 命令失败路径：`tests/cmd_events.rs` + `tests/events_cli.rs` 验证 `cmd` 事件、过滤与 `--summary` 计数。
- 崩溃路径：`tests/cmd_events.rs` 用 `_panic` 触发 panic hook，断言 `event=panic` 且进程非 0 退出。
- 诊断包：`tests/bug_report_cli.rs` 断言文本与 JSON 字段、含 token 环境下不泄露、无状态文件仍退出 0。
- 升级并发与锁：`tests/update_concurrency_e2e.sh` + `tests/update_e2e.sh` + `tests/auto_update_e2e.sh`。
