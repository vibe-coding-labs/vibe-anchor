# 2027-01-01 14:19 全部 `va-*` 会话同时退出：事故复盘

## 一句话

不是产品 bug。是排查过程中本 agent 误执行了
`systemctl --user stop tmux-spawn-c237a5de-6276-4ef6-a662-4c1e56b5c957.scope`，
而这个 scope 恰好装着当时**全部内层 `va-*` 会话所在的 `-L va` tmux server**；
systemd 按 `KillMode=control-group` 把整个 cgroup 一起 SIGTERM，秒级带走了全部会话。

## 发生了什么（时间线）

| 时间 | 事件 | 证据 |
|------|------|------|
| 00:02:25 | 外层 default tmux server（pid 3376480）由 `tmux new-session -d -s l1-1798732943-2911` 起，cgroup=`session-165.scope`（未受波及） | `ps -o lstart,cmd -p 3376480`、`/proc/3376480/cgroup` |
| 00:02:27 | 外层 pane 3376554 的瞬态 scope `tmux-spawn-c237a5de-…scope` 创建（tmux 3.4 + libsystemd 为每个 pane 自动收编） | `systemctl --user show …scope -p Description` |
| 14:19:27 | **本 agent 执行 `systemctl --user stop tmux-spawn-c237a5de-…scope`** | journal 原文见下 |
| 14:19:27–28 | 该 scope（当刻 2403 tasks / 109 成员）被整个 SIGTERM；内层 `-L va` server（pid 3509654）在其 cgroup 内，随之退出，其上全部 `va-*` 会话同时消失 | 命令以退出码 144 中断（自身 shell 也在该 scope 内） |
| 14:21:07 | 内层 `-L va` server 重建（pid 1875436），`va ensure` 按 registry 批量拉起缺失会话 | `events.log` 的 `ensure.start … started missing session` 成批出现 |

journal 原话（`journalctl _PID=1840 --since "2027-01-01 14:18" --until "14:23"`）：

```
1月 01 14:19:27 local-server-001 systemd[1840]: Stopping tmux-spawn-c237a5de-6276-4ef6-a662-4c1e56b5c957.scope - tmux child pane 3376554 launched by process 3376480...
```

## 为什么会误伤（机理）

1. 从任何 tmux pane 派生的进程（包括 agent 的 Bash 工具 shell）**继承该 pane 的 cgroup**。
2. 排查时为了「隔离验证」，本 agent 起了测试用 tmux socket，再用
   `sed 's#0::/user.slice/.*/##' /proc/$ip/cgroup` 取「测试 server 的 scope」去 stop——
   但 `/proc/$ip/cgroup` 显示的是**调用者自己继承的大 scope**（测试进程也在那个 pane 下），
   取到的正是 `tmux-spawn-c237a5de-…scope`。
3. systemd 的 transient scope 默认 `KillMode=control-group`：`stop` 会向 cgroup 内**所有**进程
   发 SIGTERM → 内层 tmux server 与全部 pane 一起死。
4. 同一个机制也是「内层 server 反复换代」的根：只要 `-L va` server 是在某个 pane/oneshot
   单位里被首次拉起的，它就一直挂在那个 cgroup 里，该 cgroup 一收尾就被连带杀掉（见
   [`2027-01-01-vc-exit-rootcause.md`](2027-01-01-vc-exit-rootcause.md) 与
   [`2027-01-01-vc-tmux-server-cgroup-fix.md`](2027-01-01-vc-tmux-server-cgroup-fix.md)）。

## 影响范围

- **被带走**：内层 `-L va` server 与当时其上全部 `va-*` 会话（Claude Code 进程及其 pane）、
  以及同 scope 内其他进程。
- **未受波及**：外层 default server（pid 3376480，`session-165.scope`）与其上 `l1-*` mosh 会话；
  PM2 God Daemon（pid 2174，uptime 16h）存活。
- **恢复**：14:21 起 ensure 按 registry 自动重建。事后核实 `tmux -L va ls` 共 **81** 个会话，
  `tmux ls` 共 37 个（l1 35 + view 若干）；`~/.local/state/vibe-anchor/run/*.sh` 中 106 个启动脚本
  有 73 个带 `--continue`，Claude Code 会话历史可续；事故瞬间正在跑的命令不续。

## 防再犯（硬性约定）

1. **绝不**对任何「不是自己用 `systemd-run --user --unit=<自建唯一名>` 新建的 unit」执行
   `systemctl --user stop / restart / kill`；尤其禁止按 `/proc/<pid>/cgroup` 读出的 scope 名去 stop。
2. 任何疑似 cgroup 隔离实验，只在**新起的自建 unit**（`systemd-run --user --unit=…`）里做，
   且确认 `systemctl --user show <自建unit> -p ControlGroup` 是自己新建的路径再动手。
3. 看真实 server 的归属只用只读命令：`systemctl --user show <scope> -p Description`、
   `cat /proc/<server_pid>/cgroup`、`vc doctor` 的 `tmux-server` 两行。
4. 已写入 agent memory（`vibe-anchor-no-systemctl-stop-real-cgroup`）。

## 与此前修复的关系

- 上一轮的 `ee8597a`「attach 重试预算 10s + 保留 stderr 原因」仍然有效且必要（它让「server
  换代窗口」不再把用户瞬间弹回外层），但它只治标；**真正常驻的根因修复**是把内层 server 从
  pane/oneshot 的 cgroup 迁到 vibe-anchor 自己的 `KillMode=none` 持有 unit，见 T2。
