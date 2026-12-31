# 2027-01-01 `vc` 进入会话后立刻退出：根因与修复

## 现象

用户执行 `vc cc-commandcode-003`，屏幕打印完「已锚定会话：va-github-1 / …」与一段会话
帮助（`离开本会话：按 Ctrl-z …`）后**立刻回到原来的 shell 提示符**。看起来像「刚进去就
被踢出来」，且是间歇性的，重试偶尔正常。

现场凭证：`~/.local/state/vibe-anchor/events.log`（JSONL，字段 `time`/`event`/`session`/`detail`）。

## 复现（隔离环境）

真实 `-L va` server 不碰，全部实验在 `/tmp/va-dbg2` 的独立 socket / `TMUX_TMPDIR` 里做：

| 实验 | 构造 | 旧行为 |
|------|------|--------|
| `/tmp/va-dbg2/exp_view.sh` | 目标会话已存在 | attach 长期挂住（正常） |
| `/tmp/va-dbg2/exp_order.sh` | `_view` 先起、目标会话后建（或永不建） | `tmux attach 退出码 1` ×3，<1 秒后 `_view` 退出、把客户端切回外层 |
| `/tmp/va-dbg2/exp_server_kill.sh` | attach 期间 `kill-server` | 客户端打印 `[server exited]`，退出码 1 |
| `/tmp/va-dbg2/exp_regress.sh` | 目标会话 3 秒后才建（修复后回归） | — |

现场时间线（events.log，2027-01-01）：

```
00:02:25  外层 server l1-1798732943-2911 起
00:02:16/00:02:57  ensure 连续整分钟全量重建（每轮 65~80 条 ensure.start）
00:03:07  attach.begin(tty=%0) + view.start + view.spawn(view=va-view-va-github-1-evpts0)
00:03:21  view.attach_failed ×3（detail 均只有「tmux attach 退出码 1」）
00:03:21  view.switch_back → attach_failed_final → _view-cleanup phase=ended killed=true
```

同型重复：`21:28:22→21:28:42`（20s）、`00:07:14→00:07:22`（8s）。两次失败都**恰在同一条
`vibe-anchor-ensure.service` 显示 Finished 的同一秒**。

## 根因（两个叠加，缺一不可）

### 根因 A：内层 tmux server 在 attach 窗口里换代（触发条件）

`-L va` server 的 PID 与 socket mtime 显示它在 00:07:48 才起（这一代）；外层 server 起于
00:02:25 仍存活。也就是说 00:02:25~00:07:48 之间内层 server 换过一次代——期间目标会话
`va-github-1` 短暂不存在，`tmux attach-session` 立即以退出码 1 失败、stderr 只留
`no sessions` / `can't find session`。

### 根因 B：`_view` 的重试预算太短，正好落在窗口里（放大条件）

`src/commands.rs:4078`（HEAD）的循环：

```rust
for attempt in 0..3 {
    match ctx.tmux.attach_session_raw(&name) { ... }
    let transient = e.contains("can't find session")
        || e.contains("no such session")
        || e.contains("退出码 1");
    if !transient || attempt == 2 { break; }
    std::thread::sleep(Duration::from_millis(250));
}
```

三次、间隔 250ms，**总计 < 1 秒**。会话/server 重建只要超过 1 秒（实测 0~8 秒），
`_view` 必然放弃 → 恢复 mode → `switch-client` 切回外层 → view 会话销毁。用户视角就是
「进入会话后立刻退出」。

### 根因 C（为什么事件日志查不到原因）：`attach_session_raw` 丢掉了 stderr

`src/tmux.rs`（HEAD）只用 `child.status()`，错误串固定为 `tmux attach 退出码 {code}`。
tmux 对「会话不存在 / server 已退出」**只在 stderr 上说话**，全部被丢掉，于是现场只能看到
无法诊断的「退出码 1」——这也是这次问题排查绕远路的直接原因。

## 修复

| 位置 | 改动 |
|------|------|
| `src/tmux.rs:361` `attach_session_raw` | `stderr(Stdio::piped())` + `wait_with_output()`，失败时错误串拼上 `attach_failure_reason(stderr)` → `tmux attach 退出码 N：no sessions` |
| `src/tmux.rs:410` `attach_failure_reason` | 取 stderr 末条非空行，优先 `[server exited]` / `no server ...`（那才是真正死因） |
| `src/tmux.rs:437` `attach_failure_is_transient` | 只有 `no sessions` / `can't find session` / `no server running` / `server exited` / **裸**退出码 1 算瞬时；`can't find client`、`open terminal failed` 不算（不再白等） |
| `src/tmux.rs:452` `attach_with_budget` | 预算内重试（第 1 次立即、之后每 500ms 一次），非瞬时失败立刻放弃，耗尽时返回**最后一次真实错误** |
| `src/tmux.rs:59` 常量 | `ATTACH_BUDGET_MS = 10_000`、`ATTACH_RETRY_INTERVAL_MS = 500`（覆盖实测 0~8 秒的重建窗口） |
| `src/commands.rs:4079` `cmd_view` | 改调 `tmux::attach_with_budget`，失败原因写进 view 的 `@va_view_err`，由 `_view-cleanup` 显示给用户并记 `view.attach_failed_final` |

修复后的两种结局：

- **会话回来了** → 预算内接上，用户察觉不到（`exp_regress.sh`：前 8 次 `no sessions`，
  第 9 次成功；view pane `dead=0`，内层 `list-clients` 显示 `/dev/pts/179 va-x`）。
- **会话一直不回来** → 10 秒后放弃，但事件与屏幕提示都带真实原因
  （`tmux attach 退出码 1：no sessions`），不再是「什么都没发生就弹回」。

## 根因 A 的深层机制与残留风险

`systemd` 的瞬态 scope 结束/被 stop 时，会按 `KillMode=control-group` 把**整个 cgroup**
（含 daemon 化后的 tmux server 与所有 pane）一起 SIGTERM/SIGKILL。现场内层 server 的
cgroup 就是 tmux 3.4 自己收编的 `tmux-spawn-*.scope`：

```
/user.slice/user-1000.slice/user@1000.service/tmux-spawn-c237a5de-….scope
```

实验（`systemd-run --user --scope -- sh -c 'tmux -L t5 new-session -d …'` + `systemctl --user
stop`）复现：scope 一停，server 立即消失（`no server running`）。因此**任何**把 tmux 进程挂进
oneshot 单位控制组的做法，都会在该单位结束时杀掉内层 server。

`vibe-anchor-ensure.service` 自己是 `Type=oneshot` + `KillMode=control-group`（
`systemctl --user show` 实测）。它不主动 detach/kill 客户端（`session.rebuild_kill` 全部来自
`vibe-goal watchdog`），但它派生的进程有可能把 server 拉进自己的控制组，这是「内层 server
换代」的候选成因链之一。

### 可执行的缓解 / 观测

1. **`vc doctor` 新增两行判据**（`src/commands.rs` doctor 的 `tmux-server` / `tmux-server-cgroup`）：

   ```
   ✔ tmux-server   pid 3509654，已运行 1小时15分钟（/user.slice/.../tmux-spawn-….scope）
   ```

   - uptime < 60s 会附一句「刚重启过，若紧接着进入会话失败属正常，可稍等重进」；
   - server 的 cgroup 若落在 `*.service/`（而非 `tmux-spawn-*.scope`），直接报 ✘ 并说明
     「该单位结束时会连带杀掉 server」。

2. **需要把自己派生的 server 与单位生命周期解耦时，用 detached 单位**（已实测有效）：

   ```bash
   systemd-run --user --unit=va-mytmux --property=KillMode=none \
       --property=Type=oneshot --property=RemainAfterExit=yes -q -- \
       /usr/bin/tmux -L t9 new-session -d -s t9a 'sleep 300'
   systemctl --user stop va-mytmux   # 实测：unit=inactive，server 仍在（pid 不变）
   ```

   即 `KillMode=none` + `RemainAfterExit=yes`：单位停止时不杀控制组内进程，server 存活。

## 验证

- `cargo test`：121 单测 + 3 + 3 集成全绿；新增回归
  `retries_until_session_comes_back_within_budget`、`non_transient_failure_gives_up_immediately`、
  `budget_exhaustion_returns_the_real_last_error`、`attach_failure_reason_prefers_the_dying_line`、
  `attach_failure_transient_matches_session_gone_messages`、
  `tmux_server_cgroup_ownership_is_readable_from_doctor`。
- 红/绿对照：把 HEAD 版 `for attempt in 0..3` 循环搬到 `/tmp/va-dbg2/oldtree` 跑
  `regression_session_comeback_is_survived` → **红**（"旧实现没等到第 6 次会话回来就放弃了"）；
  工作区版同场景 → **绿**。
- 隔离 e2e（已进仓库，随 `cargo test` 自动跑）：`tests/view_attach_retry_e2e.sh` +
  `tests/view_attach_retry.rs`。场景 A（先确认 `_view` 已撞上 `no sessions` 并重试几轮，
  再建目标会话）断言 view pane 仍 `dead=0`、内层有客户端连上目标会话、事件里出现
  `no sessions`；场景 B（目标始终不出现）断言 `view.attach_failed_final` 带真实原因、
  重试次数 ≥10。用 HEAD 版二进制跑同一脚本会在「pane 已死 / 只试 3 次 / detail 只有
  『退出码 1』」上失败，即该 e2e 能抓住这次回归。脚本全程轮询等待（不靠固定 sleep）、
  只在临时 `TMUX_TMPDIR` 里 kill default server，连跑 11 次均为 PASS；开发期的临时脚本
  是 `/tmp/va-dbg2/exp_regress.sh` 与 `exp_order.sh`（非仓库产物，已清理）。

## 教训

1. **子进程的 stderr 是诊断的全部**：吞掉它，事件日志就只剩「退出码 1」，等于把根因埋掉。
2. **重试要用时间预算而不是次数**：对「对端正在重启」这类失败，3 次 250ms 与不重试没区别。
3. **瞬时失败的判据要窄**：`退出码 1` 一刀切会把 `can't find client` 这类永久失败也拖进 10 秒等待。
