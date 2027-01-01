# 2027-01-01 tmux server 反复被连带杀掉：彻底修复（专用持有单元 + 运行期自愈）

## 一句话结论

内层 `-L va` tmux server 以前挂在「第一次拉起它的调用者」的 cgroup 里（常见是 tmux 3.4 给
每个 pane 建的瞬态 `tmux-spawn-*.scope`，或 ensure 的 oneshot 单位）。这些单位一结束/被停，
systemd 按 `KillMode=control-group` 把组里所有进程一起 SIGTERM，server 和全部 `va-*` 会话
瞬间消失——这就是反复退出的根因。

修复：新增一个**永远活着、停它也不连坐**的专用用户单元 `vibe-anchor-tmux.service`
（`KillMode=process` + `Restart=always`），并在 `va new` / `va ensure` 时把 server 的 pid
写进它的 `cgroup.procs` 迁过去。server 从此不再依赖任何瞬态 scope/oneshot 单位。

## 现象

- 用户多次遇到「刚进会话就被退出」「同一时间全部 `va-*` 会话一起消失」。
- `vc doctor` 的 `tmux-server` 行显示的 cgroup 经常是 `…/tmux-spawn-<uuid>.scope`。
- 2027-01-01 14:19 的全体会话同时退出事故，直接触发是误 `stop` 了一个
  `tmux-spawn-*.scope`（见 [`2027-01-01-vc-all-sessions-exit-incident.md`](2027-01-01-vc-all-sessions-exit-incident.md)），
  但其**根本脆弱性**是：server 本来就不该待在那个 scope 里。
- 隔离复现：在自建 `systemd-run --user --scope` 里 `tmux -L x new-session -d`，
  然后 `systemctl --user stop` 该 scope → server 立即消失（`no server running`）。
  新回归脚本场景 0 固化了这一对照。

## 根因

1. tmux server 是**第一次 `new-session` 时由调用者 fork 出来的**，它自己不调用
   `systemd-run --scope` 建 cgroup，于是继承调用者的 cgroup。
2. 调用者经常是短命单位：
   - tmux 3.4 + libsystemd 会为每个 pane 自动收编一个 `tmux-spawn-<uuid>.scope`；
   - `vibe-anchor-ensure.service` 是 `Type=oneshot`；
   - agent 的 Bash 工具 shell 也在某个 pane scope 里。
3. 这些瞬态单位默认 `KillMode=control-group`：单位结束或被 `stop`，cgroup 内**全部**进程
   一起 SIGTERM。第一次会话一结束，scope 收尾，server 连同全部分支一起死。

## 修复方案（最小改动）

### 1. 专用持有单元 `vibe-anchor-tmux.service`

定义在 `src/templates.rs:86-104`（模板 `TMUX_HOLDER_SERVICE`，`pub const TMUX_HOLDER_UNIT`）：

```ini
[Service]
Type=simple
ExecStart=<当前二进制> _tmux-holder
Environment=VIBE_ANCHOR_INTERNAL=1
KillMode=process      # 停单元只杀 _tmux-holder 自己，不连坐 cgroup 里的 server/pane
Restart=always        # 持有者崩了立刻补一个，cgroup 不消失
RestartSec=1
[Install]
WantedBy=default.target
```

- `_tmux-holder`（`src/cli.rs:228` 隐藏子命令，`src/commands.rs:4369` `cmd_tmux_holder`）是
  一个只睡 3600 秒的死循环，职责只是让单元一直 active、cgroup 一直存在。
- 即使它被重启（新 PID），已迁入的 server 仍在同一 cgroup，不受影响。
- `va install --systemd`（`src/templates.rs:355-374`）写入
  `~/.config/systemd/user/vibe-anchor-tmux.service` → `daemon-reload` →
  `systemctl --user enable --now vibe-anchor-tmux.service`。幂等：已 active 时不重启它。
- 自动更新自替换后执行 `install --systemd`（`src/update.rs:744`），老机器升级后自动补上单元。

### 2. 运行期自愈：只写 `cgroup.procs` 迁出，绝不 stop 任何真实 unit/scope

实现：`src/tmux.rs:250-393`（`ensure_server_in_holder_unit_with` /
`ensure_server_in_holder_unit`），调用点：

- `tmux_start` 在 `new-session` 之后立刻调用（`src/commands.rs:1603`、`1609`）。
- `cmd_ensure` 开头调用（`src/commands.rs:3720`），dry-run 也迁（这是安全兜底，不是会话变更）。
- 迁移成功记事件 `server.cgroup_moved`（含 pid/from/to），失败记
  `server.cgroup_move_skipped`（带原因）；失败只记事件，绝不让主流程报错。

流程：

1. 读内层 server 的 `/proc/<pid>/cgroup`，用 `classify_server_cgroup_for`
   （`src/tmux.rs:120`）分类：已在自有持有单元 → `AlreadyOwned`，什么都不做。
2. 否则 `systemctl --user show <unit>` 查状态：
   - 未 active → `systemctl --user start`（不 stop、不 restart，不碰别的单位）；
   - `LoadState=not-found` → 正常安装路径下不替用户造瞬态 unit，返回 `Skipped`
     「先运行 `va install --systemd`」；只有隔离 e2e 显式设置
     `VIBE_ANCHOR_TMUX_HOLDER_UNIT` 时才允许 `systemd-run --user --unit=<自建唯一名>` 现造。
3. 把 server pid 写进 `<unit cgroup>/cgroup.procs`（`src/tmux.rs:204`），再回读确认已在新 cgroup。

安全约束：全程**只写自己占有的 cgroup**，不对 `tmux-spawn-*.scope` 或任何非自建 unit
执行 `stop/restart/kill`（2027-01-01 事故教训，已写入 agent memory）。

### 3. `vc doctor` 判据

`src/commands.rs:4940-4990`：

- `tmux-server` 仅在 server cgroup 属于自有持有单元时 ✔（`OwnHolder`）；
- 若落在 `tmux-spawn-*.scope` → 新增 ✘ 行 `tmux-server-cgroup`，说明风险并提示
  `va ensure` / `va install --systemd`；
- 若落在其它非自有控制组 → ✘ `tmux-server-cgroup`；
- 空 cgroup → 按非自有处理（报 ✘）。

## 改动清单

| 文件 | 改动 |
|------|------|
| `src/templates.rs` | `TMUX_HOLDER_SERVICE` / `TMUX_HOLDER_UNIT` / `tmux_holder_service()`（:86-104, :394-395）；`install_with` 写入并启用持有单元（:355-374）；单测 `tmux_holder_service_has_safe_directives`（:503） |
| `src/cli.rs` | 隐藏子命令 `_tmux-holder`（:228） |
| `src/main.rs` | `is_internal_tmux_holder`：内部子命令跳过 cfg check |
| `src/tmux.rs` | `HOLDER_UNIT`（:73）、`ServerCgroup`（:105）、`classify_server_cgroup*`（:120/:136）、`show_holder_unit`（:158）、`move_pid_to_cgroup`（:204）、`HolderMove`（:212）、`ensure_server_in_holder_unit*`（:250/:386）；单测 `mod holder_cgroup_tests`（:2112） |
| `src/commands.rs` | `cmd_tmux_holder`（:4369）、`ensure_server_cgroup`（:1609）、`tmux_start` 调用（:1603）、`cmd_ensure` 调用（:3720）、doctor 判据（:4940-4990）、单测 `tmux_server_cgroup_ownership_is_readable_from_doctor`（:6090） |
| `src/update.rs` | 自替换后 `install --systemd`（:744） |
| `tests/tmux_server_cgroup_e2e.sh` / `.rs` | 隔离 e2e（无 systemd 自动 SKIP），随 `cargo test` 运行 |

## 验证证据

1. **隔离 e2e**（`tests/tmux_server_cgroup_e2e.sh`，`cargo test` 自动跑）：
   - 场景 0 对照：自建 scope 直接起 server → stop scope → server 死（连坐复现）；
   - 场景 1：`va new` 在自建 scope 内拉起 server → 自愈把它迁入临时持有单元 →
     `server.cgroup_moved` 事件存在 → stop 原 scope 后 server PID 不变、会话仍在；
   - 场景 2：stop 持有单元（`KillMode=process`）→ server 仍在；
   - 场景 3：`kill-server` 后于自建 scope 重建 server → `va ensure --json` 迁入持有单元 →
     stop scope 后会话仍在，`va doctor --json` 无 `tmux-server-cgroup` 且 `tmux-server` ok=true。
2. **单测**：`cargo test` 全绿（`cargo fmt --check` 通过）；`holder_cgroup_tests` 覆盖
   `OwnHolder` 放行、`TmuxSpawnScope` / 其它 service / 未知 cgroup 判危险、
   环境变量覆盖名合法性、无 systemd 路径非致命；`tmux_server_cgroup_ownership_is_readable_from_doctor`
   用真实/构造 cgroup 路径断言 doctor 输出。
3. **旧 e2e 无回归**：`tests/restart_e2e.sh` 51 passed / 0 failed，
   `tests/rescue_e2e.sh` 15 passed，`tests/update_e2e.sh` 10 passed。
4. **本机落地**（2027-01-01 15:47）：
   - `va install --systemd` → 写入 `~/.config/systemd/user/vibe-anchor-tmux.service`，
     `systemctl --user enable --now` 成功，`UnitFileState=enabled`、`ActiveState=active`、
     `KillMode=process`、`Restart=always`；
   - `cat /proc/1875436/cgroup` →
     `/user.slice/user-1000.slice/user@1000.service/app.slice/vibe-anchor-tmux.service`；
   - `va doctor`：`✔ tmux-server pid 1875436，已运行 1小时26分钟（…/app.slice/vibe-anchor-tmux.service）`，
     不再出现 `tmux-server-cgroup` ✘；
   - `tmux -L va ls | wc -l` = 81，`tmux ls | wc -l` = 44（会话未受影响）。

## 本机落地 / 新机器步骤

```bash
cargo build --release
va install --systemd          # 写并启用 vibe-anchor-tmux.service（幂等）
va ensure --dry-run           # 可先看会做什么；自愈迁移只写 cgroup.procs
va ensure                     # 若 server 不在持有单元里，会迁入并打印「server cgroup 迁入自有持有单元」
vc doctor                     # 确认 tmux-server ✔ 且没有 tmux-server-cgroup ✘
```

## 遗留风险与边界

- 持有单元是**用户级** systemd 单元：用户退出登录/系统重启后由 `WantedBy=default.target`
  拉起；若机器上 systemd --user 不可用（容器、无 user bus），自愈返回 `Skipped` 只记事件，
  行为退化为旧状（不崩溃）。
- 本机曾用 `systemd-run --collect` 造过同名瞬态 unit；启用正式单元前需先 stop 该瞬态
  并删除 `/run/user/<uid>/systemd/transient/vibe-anchor-tmux.service`，否则 `systemctl
  enable` 报 “transient or generated”。正常新机器不会有此问题（只影响本轮开发机）。
- 旧会话 pane 仍在各自的 `tmux-spawn-*.scope` 里；它们结束时不会连带 server 了，但
  单个 pane 本身仍随其 scope 退出，属正常行为。
- 自愈只在 `va new` / `va ensure`（ensure.timer 每分钟）触发；极端情况下 server 在两次
  ensure 之间由别的调用者拉起，最多一分钟后被迁入。
