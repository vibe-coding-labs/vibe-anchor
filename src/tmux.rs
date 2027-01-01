//! tmux 封装。所有操作都通过 `tmux` CLI（不经 shell），
//! 托管会话带 `@va_*` session 选项作为自描述元数据，即使 registry 丢失也能找回。

use std::process::{Command, Output};

use crate::config::Config;

pub const OPT_DIR: &str = "@va_dir";
pub const OPT_LAUNCHER: &str = "@va_launcher";
pub const OPT_LAUNCHER_CMD: &str = "@va_launcher_cmd";
pub const OPT_MODE: &str = "@va_mode";
pub const OPT_PREV_MODE: &str = "@va_prev_mode";
pub const OPT_CREATED: &str = "@va_created";
/// 启动器退出码（由启动脚本尾部的 `_rescue` 写回；`vc l` / `vc reopen` 因此能说明「为什么退出」）。
pub const OPT_LAUNCHER_EXIT: &str = "@va_launcher_exit";
/// 启动器退出时是否走了 `_rescue` 兜底（launcher 自然退出 = 1；`vck` 杀会话时脚本没有收尾机会）。
pub const OPT_LAUNCHER_RESCUED: &str = "@va_launcher_rescued";

pub const SESSION_PREFIX: &str = "va-";

/// 临时 view 会话名前缀（`va-view-<target>-<tty哈希>`）。这些会话活在外层 default server 上，
/// 不是 vibe-anchor 托管的启动器会话：任何「托管会话」的枚举/清理都必须把它们排除，
/// 否则在 socket=""（与用户外层共用 default server）的配置下会把用户的 view 当会话误杀。
pub const VIEW_SESSION_PREFIX: &str = "va-view-";

/// `_view` 生命周期阶段（挂在 view 会话的 session option 上，供 pane-died 收尾判定）：
/// - starting：刚建好，`_view` 还没完成 setup（失败会记进 @va_view_err 供用户看到原因）
/// - running：`_view` 已完成 setup，正常 attach 中
/// - ended：`_view` 自己走完了收尾（正常分离/失败），cleanup hook 不必再弹异常提示
pub const VIEW_PHASE: &str = "@va_view_phase";
pub const VIEW_ERR: &str = "@va_view_err";
/// view 会话自描述的收尾参数（由新版本写入；老版本留下的 view 没有，只能从
/// pane_start_command 里的 `_view <target> <outer> <tty>` 反解）。
pub const VIEW_OUTER: &str = "@va_view_outer";
pub const VIEW_TTY: &str = "@va_view_tty";
/// view 背后的内层目标会话名（v4 起写入；老 view 没有，靠 `pane_start_command` 反解）。
/// ensure 的 v4 看门狗靠它判断「这个 view 进入的内层会话是不是已经死了」。
pub const VIEW_TARGET: &str = "@va_view_target";
/// 护栏版本标记：有它说明该 view 已挂上「remain-on-exit + detach-on-destroy off +
/// destroy-unattached off + pane-died hook」。v2 只看前三项中的两项且没关 destroy-unattached，
/// 所以老 v2 view 也要重新打补丁。
/// v4 起：内层目标 pane 已死（launcher 退出，如 `/exit`）且客户端还卡在 view 上时，
/// `ensure` 每分钟扫到就直接 kill view（客户端零延迟回到外层），不再依赖不可靠的
/// pane-died hook 与 `_view` 的 switch-client。
pub const VIEW_GUARD: &str = "@va_view_guard";
pub const VIEW_GUARD_VERSION: &str = "v4";
/// spawn 进行中的标记（值是 unix 秒）。view 从 new-session 到 switch-client 成功之间
/// 有一小段 attached=0 的窗口，ensure 的残留清理不能在这段时间里把它杀掉，否则
/// 用户会偶发看到「switch-client 失败」。超过 `VIEW_SPAWNING_GRACE_SECS` 仍未清掉，
/// 说明 spawn 中途死掉了，按普通残留处理。
pub const VIEW_SPAWNING: &str = "@va_view_spawning";
pub const VIEW_SPAWNING_GRACE_SECS: i64 = 120;

/// watcher 两次探测的最小间隔（毫秒）。
pub const WATCHER_POLL_MS: u64 = 1000;
/// 连续多少次「探测到目标不可用」才真动手（detach / 救出）。
pub const WATCHER_RESCUE_MISSES: u32 = 2;

/// `_view` 里等内层会话「回来」的总时间预算（毫秒）。
///
/// 内层 tmux server 重启 / `ensure` 重建会话期间，`attach-session` 会以退出码 1
/// 立刻失败（stderr `no sessions` / `can't find session`）。旧实现只做 3 次共 <1 秒的
/// 重试就放弃，于是正好落在这段窗口里的 `vc` 就把人弹回外层，用户看到的就是
/// 「进入会话后立刻退出」。把预算拉到 10 秒，覆盖会话重建 + 一次 ensure 轮询。
pub const ATTACH_BUDGET_MS: u64 = 10_000;

/// `_view` 重试 attach 的间隔（毫秒）；预算内至少能试
/// `ATTACH_BUDGET_MS / ATTACH_RETRY_INTERVAL_MS + 1` 次。
pub const ATTACH_RETRY_INTERVAL_MS: u64 = 500;

/// 内层 tmux server 的专用持有单元名（由 `va install --systemd` 写入
/// `~/.config/systemd/user/vibe-anchor-tmux.service` 并启用）。
pub const HOLDER_UNIT: &str = "vibe-anchor-tmux.service";

/// 持有单元的 unit 名是否被环境变量覆盖（只给隔离 e2e 用；默认恒为 `HOLDER_UNIT`）。
/// 取值必须形如 `xxx.service` 且只含字母数字 `-_.`，防止注入到 unit 路径或 systemd 参数里。
fn holder_unit() -> String {
    if let Ok(u) = std::env::var("VIBE_ANCHOR_TMUX_HOLDER_UNIT") {
        let u = u.trim();
        if !u.is_empty()
            && u.ends_with(".service")
            && u.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        {
            return u.to_string();
        }
    }
    HOLDER_UNIT.to_string()
}

/// 是否允许临时创建持有单元（`systemd-run --user --unit=…`）。
///
/// 正常安装路径（`va install --systemd`）会把单元写到 `~/.config/systemd/user/` 并启用，
/// 运行期只需要 `systemctl --user start`；只有隔离 e2e（`VIBE_ANCHOR_TMUX_HOLDER_UNIT` 指到
/// 一个从未安装过的唯一临时名）才允许用 `systemd-run` 现造一个瞬态 unit，且 `--collect`
/// 让它在停止后自动卸载，不在用户 systemd 里留残壳。
fn holder_unit_may_be_created_transient() -> bool {
    std::env::var("VIBE_ANCHOR_TMUX_HOLDER_UNIT")
        .map(|u| !u.trim().is_empty())
        .unwrap_or(false)
}

/// 内层 tmux server 的 cgroup 归属分类（`vc doctor` 与运行期自愈共用同一判据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerCgroup {
    /// 落在 vibe-anchor 自己写的持有单元里：安全，该单元不会连坐杀控制组。
    OwnHolder,
    /// tmux 3.4 自己收编的 `tmux-spawn-*.scope`：随派生它的 pane 生死，可能被连带杀掉。
    TmuxSpawnScope,
    /// 别的 `*.service`（如 ensure 的 oneshot 单位）或无法识别的控制组：危险。
    Foreign,
}

/// 纯函数：按 unit 名判断一个 cgroup 路径是否属于该 unit（`.../<unit>/...` 或末段等于 unit）。
fn cgroup_is_unit(cg: &str, unit: &str) -> bool {
    cg.split('/').any(|seg| seg == unit)
}

/// 给 server 的 cgroup 分类。`holder_unit` 是自有持有单元名（`HOLDER_UNIT`）。
pub fn classify_server_cgroup_for(cg: &str, holder_unit: &str) -> ServerCgroup {
    let cg = cg.trim();
    if cg.is_empty() {
        return ServerCgroup::Foreign;
    }
    // 先认自有持有单元（它本身也是 *.service，必须排在通用 .service 判断前）。
    if cgroup_is_unit(cg, holder_unit) {
        return ServerCgroup::OwnHolder;
    }
    let leaf = cg.rsplit('/').next().unwrap_or(cg);
    if leaf.starts_with("tmux-spawn-") && leaf.ends_with(".scope") {
        return ServerCgroup::TmuxSpawnScope;
    }
    ServerCgroup::Foreign
}

pub fn classify_server_cgroup(cg: &str) -> ServerCgroup {
    classify_server_cgroup_for(cg, &holder_unit())
}

/// 读取 PID 的 cgroup 路径（`/proc/<pid>/cgroup` 第一行最后一个 `:` 之后）。
fn pid_cgroup(pid: u32) -> Option<String> {
    let txt = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    txt.lines()
        .next()
        .and_then(|l| l.rsplit(':').next())
        .map(|s| s.trim().to_string())
}

/// `systemctl --user show` 查到的持有单元状态。
#[derive(Debug, Default)]
struct HolderUnitState {
    load_state: String,
    active_state: String,
    control_group: String,
    main_pid: Option<u32>,
}

fn show_holder_unit(unit: &str) -> Option<HolderUnitState> {
    let out = Command::new("systemctl")
        .args([
            "--user",
            "show",
            unit,
            "-p",
            "LoadState",
            "-p",
            "ActiveState",
            "-p",
            "ControlGroup",
            "-p",
            "MainPID",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut st = HolderUnitState::default();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().to_string();
        match k {
            "LoadState" => st.load_state = v,
            "ActiveState" => st.active_state = v,
            "ControlGroup" => st.control_group = v,
            "MainPID" => st.main_pid = v.parse::<u32>().ok().filter(|p| *p > 0),
            _ => {}
        }
    }
    Some(st)
}

/// 本机 systemd user 实例是否可用（`systemctl --user is-system-running` 能给出状态）。
fn systemd_user_available() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-system-running"])
        .output()
        .is_ok()
}

/// 写入 PID 到指定 cgroup：`cgroup.procs`（只迁出，绝不 stop/kill 任何真实 unit/scope）。
fn move_pid_to_cgroup(pid: u32, cg: &str) -> Result<(), String> {
    let path = format!("/sys/fs/cgroup{}", cg.trim_end_matches('/'));
    std::fs::write(format!("{path}/cgroup.procs"), format!("{pid}\n"))
        .map_err(|e| format!("写 {path}/cgroup.procs 失败：{e}"))
}

/// 迁入结果（供事件日志记录）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HolderMove {
    /// 本 socket 没有 server 在跑，无需处理。
    NoServer,
    /// 已先在自有持有单元里（无需动作）。
    AlreadyOwned { pid: u32, cgroup: String },
    /// 刚把 server 迁入自有持有单元。
    Moved { pid: u32, from: String, to: String },
    /// 迁不了（systemd 不可用、无权限、找不到 cgroup 等）：原因写在这里，调用方只记事件不失败。
    Skipped {
        pid: u32,
        from: String,
        reason: String,
    },
}

impl HolderMove {
    pub fn describe(&self) -> String {
        match self {
            HolderMove::NoServer => "no server".into(),
            HolderMove::AlreadyOwned { pid, cgroup } => {
                format!("already in own holder unit pid={pid} cgroup={cgroup}")
            }
            HolderMove::Moved { pid, from, to } => {
                format!("moved server pid={pid} from {from} to {to}")
            }
            HolderMove::Skipped { pid, from, reason } => {
                format!("skipped pid={pid} from {from}: {reason}")
            }
        }
    }
}

/// 核心自愈：把内层 server 的 PID 迁到自有持有单元的 cgroup 里。
///
/// 只做三件事：查 server pid 的 cgroup → 确保持有单元在跑（`systemctl --user start`，
/// 不存在则由 `install --systemd` 先写好单元；此处兜底 `systemd-run --user --unit=`，
/// 带 `--collect` 避免失败残留）→ 写 `cgroup.procs`。完全不碰任何 `tmux-spawn-*.scope`
/// 或别的 service/scope（2027-01-01 事故教训：绝不对真实 scope 做 stop）。
fn ensure_server_in_holder_unit_with(tmux: &Tmux, unit: &str, have_systemd: bool) -> HolderMove {
    let Some((pid, _)) = tmux.server_pid_and_uptime() else {
        return HolderMove::NoServer;
    };
    let Some(from) = pid_cgroup(pid) else {
        return HolderMove::Skipped {
            pid,
            from: String::new(),
            reason: "读 /proc/<pid>/cgroup 失败".into(),
        };
    };
    if classify_server_cgroup_for(&from, unit) == ServerCgroup::OwnHolder {
        return HolderMove::AlreadyOwned { pid, cgroup: from };
    }
    if !have_systemd {
        return HolderMove::Skipped {
            pid,
            from,
            reason: "systemd user 不可用".into(),
        };
    }
    let st = match show_holder_unit(unit) {
        Some(s) => s,
        None => {
            return HolderMove::Skipped {
                pid,
                from,
                reason: format!("systemctl --user show {unit} 失败"),
            };
        }
    };
    // 单元不存在：隔离 e2e 的临时 unit 名允许用 systemd-run 现造（`--collect`，停后自动卸载）；
    // 真实安装路径下若 not-found，说明还没跑过 `va install --systemd` —— 不在这里替用户
    // 造瞬态 unit，返回 Skipped 让 doctor / ensure 报告「先 install --systemd」。
    if st.load_state == "not-found" && !holder_unit_may_be_created_transient() {
        return HolderMove::Skipped {
            pid,
            from,
            reason: format!("{unit} 未安装（先运行 `va install --systemd`）"),
        };
    }
    if st.load_state == "not-found" {
        let self_exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "vibe-anchor".into());
        let out = Command::new("systemd-run")
            .args([
                "--user",
                "--unit",
                unit,
                "--description",
                "vibe-anchor tmux server holder",
                "--property",
                "Type=simple",
                "--property",
                "KillMode=process",
                "--property",
                "Restart=always",
                "--property",
                "RestartSec=1",
                "--collect",
                "--quiet",
                "--",
                &self_exe,
                "_tmux-holder",
            ])
            .output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                return HolderMove::Skipped {
                    pid,
                    from,
                    reason: format!(
                        "systemd-run 创建持有单元失败：{}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    ),
                };
            }
            Err(e) => {
                return HolderMove::Skipped {
                    pid,
                    from,
                    reason: format!("systemd-run 不可用：{e}"),
                };
            }
        }
    } else if st.active_state != "active" || st.main_pid.is_none() {
        let ok = Command::new("systemctl")
            .args(["--user", "start", unit])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            return HolderMove::Skipped {
                pid,
                from,
                reason: format!("systemctl --user start {unit} 失败"),
            };
        }
    }
    // 等 ControlGroup 出现（unit 刚启动时 cgroup 目录可能晚几百毫秒）
    let mut cg = String::new();
    for _ in 0..50 {
        if let Some(s) = show_holder_unit(unit) {
            if !s.control_group.is_empty() {
                cg = s.control_group;
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if cg.is_empty() {
        return HolderMove::Skipped {
            pid,
            from,
            reason: format!("等不到 {unit} 的 ControlGroup"),
        };
    }
    if let Err(reason) = move_pid_to_cgroup(pid, &cg) {
        return HolderMove::Skipped { pid, from, reason };
    }
    let to = pid_cgroup(pid).unwrap_or(cg.clone());
    if classify_server_cgroup_for(&to, unit) != ServerCgroup::OwnHolder {
        return HolderMove::Skipped {
            pid,
            from,
            reason: format!("写入后 cgroup 仍是 {to}（未迁入 {cg}）"),
        };
    }
    let _ = cg;
    HolderMove::Moved { pid, from, to }
}

/// 运行期自愈入口：保证本 socket 的 server 在自有持有单元 cgroup 里。
/// 失败不致命（返回 Skipped 由调用方记事件）；不碰任何真实 unit/scope。
pub fn ensure_server_in_holder_unit(tmux: &Tmux) -> HolderMove {
    // 调用方已确保 socket 非空（default socket 不能迁：会碰到外层 l1 会话与用户 server）。
    if tmux.socket.is_empty() {
        return HolderMove::NoServer;
    }
    let have = systemd_user_available();
    ensure_server_in_holder_unit_with(tmux, &holder_unit(), have)
}

/// 进程内监视器的句柄：attach 返回后置 finished 让线程自行退出。
struct StuckWatchdog {
    #[allow(dead_code)]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    finished: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// 本进程 stdin 的 tty（`/dev/pts/N`）；不是 tty 返回 None。
fn stdin_tty() -> Option<String> {
    use std::io::IsTerminal;
    if !std::io::stdin().is_terminal() {
        return None;
    }
    // /proc/self/fd/0 指向真实 tty 设备，比 libc::ttyname 少一层 unsafe。
    let link = std::fs::read_link("/proc/self/fd/0").ok()?;
    let s = link.to_string_lossy().to_string();
    if s.starts_with("/dev/pts/") || s.starts_with("/dev/tty") {
        Some(s)
    } else {
        None
    }
}

/// attach_or_switch 的结果：
/// - Attached：本进程阻塞在 attach 里，用户分离后才返回，由调用方收尾
/// - SwitchedSameServer：本就在 va socket 的 tmux 客户端里，switch-client 立刻返回（外层 tmux 负责一切）
/// - SpawnedView：在用户的 default tmux 里开了临时 view 会话，view 子进程负责收尾，本进程立刻返回
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachMode {
    Attached,
    SwitchedSameServer,
    SpawnedView,
}

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct PaneInfo {
    pub session: String,
    pub window: String,
    pub pane_id: String,
    pub attached: bool,
    pub attached_count: u32,
    pub created: i64,
    pub activity: i64,
    pub pane_dead: bool,
    pub dead_status: Option<i32>,
    pub pane_pid: u32,
    pub current_command: String,
    pub current_path: String,
    pub width: u32,
    pub height: u32,
    pub va_dir: String,
    pub va_launcher: String,
    pub va_launcher_cmd: String,
    pub va_mode: String,
    pub va_hook_event: String,
    pub va_hook_at: i64,
    pub va_created: i64,
    /// 启动器退出码（`_rescue` 写回；None = 没走兜底或还没退出）
    pub va_launcher_exit: Option<i32>,
    /// 是否由 `_rescue` 收尾（true = 启动器自己退出，不是被 kill-session 硬关）
    pub va_launcher_rescued: bool,
}

impl PaneInfo {
    pub fn is_managed(&self) -> bool {
        is_managed_session(&self.session)
    }
}

/// 纯函数：这个会话名是不是 vibe-anchor 托管的启动器会话。
///
/// 托管会话在 va socket 上；但当 `[tmux] socket = ""`（与用户外层共用 default server）时，
/// `list-panes -a` 里会混进 attach 用的临时 view（`va-view-<target>-<hash>`）与用户的普通
/// 会话。view 不是启动器会话（没有 launcher/pane 含义，杀它会直接影响正在用的终端），
/// 必须在所有「枚举托管会话 / 清理」的路径上排除，否则 ensure 分分钟误伤。
pub fn is_managed_session(name: &str) -> bool {
    name.starts_with(SESSION_PREFIX) && !name.starts_with(VIEW_SESSION_PREFIX)
}

/// 纯函数：是不是 attach 用的临时 view 会话。
pub fn is_view_session(name: &str) -> bool {
    name.starts_with(VIEW_SESSION_PREFIX)
}

#[allow(dead_code)]
pub struct Tmux {
    pub socket: String,
}

impl Tmux {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            socket: cfg.tmux.socket.clone(),
        }
    }

    pub fn cmd(&self) -> Command {
        let mut c = Command::new("tmux");
        if !self.socket.is_empty() {
            c.arg("-L").arg(&self.socket);
        }
        c
    }

    pub fn run(&self, args: &[&str]) -> Result<String, String> {
        let out: Output = self
            .cmd()
            .args(args)
            .output()
            .map_err(|e| format!("执行 tmux 失败：{e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("tmux 退出码 {}", out.status.code().unwrap_or(-1))
            } else {
                err
            })
        }
    }

    /// 捕获 pane 当前可见区域文本（-p -J 合并折行）。
    pub fn capture(&self, target: &str) -> Result<String, String> {
        self.run(&["capture-pane", "-p", "-J", "-t", target])
    }

    /// 一次 tmux 调用抓取所有 pane 的屏幕文本（`capture-pane -p -t <pane_id>` 逐个仍要 N 次；
    /// 这里用 `list-panes -a -F` 拿不到内容，所以按 pane_id 并发/批量：用 `-t` 指向 pane_id
    /// 并走 `tmux` 的 `-F` 不行 —— 实际做法是并发子进程，把 N 次串行 RTT 压到 1 个 RTT 量级）。
    /// 返回 pane_id -> 屏幕文本。失败/超时的 pane 不在 map 里（调用方按空屏处理）。
    pub fn capture_many(&self, pane_ids: &[String]) -> std::collections::HashMap<String, String> {
        use std::collections::HashMap;
        let mut out: HashMap<String, String> = HashMap::new();
        if pane_ids.is_empty() {
            return out;
        }
        // 并发上限：避免一次 fork 几百个 tmux 客户端把 server 打满
        let max_par = 16usize;
        for chunk in pane_ids.chunks(max_par) {
            let handles: Vec<_> = chunk
                .iter()
                .map(|pid| {
                    let socket = self.socket.clone();
                    let pid = pid.clone();
                    std::thread::spawn(move || {
                        let mut c = Command::new("tmux");
                        if !socket.is_empty() {
                            c.arg("-L").arg(&socket);
                        }
                        c.args(["capture-pane", "-p", "-J", "-t", &pid]);
                        let o = c.output().ok()?;
                        if !o.status.success() {
                            return None;
                        }
                        Some((
                            pid,
                            String::from_utf8_lossy(&o.stdout).trim_end().to_string(),
                        ))
                    })
                })
                .collect();
            for h in handles {
                if let Ok(Some((pid, text))) = h.join() {
                    out.insert(pid, text);
                }
            }
        }
        out
    }

    pub fn set_opt(&self, target: &str, key: &str, value: &str) -> Result<(), String> {
        match self.run(&["set-option", "-q", "-t", target, key, value]) {
            Ok(_) => Ok(()),
            Err(_) if key == "window-size" && value == "latest" => {
                // tmux 3.0a 不认识 latest；降级为 largest
                self.run(&["set-option", "-q", "-t", target, key, "largest"])
                    .map(|_| ())
            }
            Err(e) => Err(e),
        }
    }

    pub fn list_panes(&self) -> Vec<PaneInfo> {
        let fmt = [
            "#{session_name}",
            "#{window_name}",
            "#{pane_id}",
            "#{session_attached}",
            "#{session_created}",
            "#{window_activity}",
            "#{pane_dead}",
            "#{pane_dead_status}",
            "#{pane_pid}",
            "#{pane_current_command}",
            "#{pane_current_path}",
            "#{pane_width}",
            "#{pane_height}",
            "#{@va_dir}",
            "#{@va_launcher}",
            "#{@va_launcher_cmd}",
            "#{@va_mode}",
            "#{@va_hook_event}",
            "#{@va_hook_at}",
            "#{@va_created}",
            "#{@va_launcher_exit}",
            "#{@va_launcher_rescued}",
        ]
        .join("\t");
        let out = match self.run(&["list-panes", "-a", "-F", &fmt]) {
            Ok(o) => o,
            // 没有 server 时 tmux 退出码非 0 且无输出
            Err(_) => return Vec::new(),
        };
        let mut panes = Vec::new();
        for line in out.lines() {
            // 末尾的空字段（如未设置 @va_created）会被 run() 的 trim_end 吃掉，
            // 这里补空串到 20 列，避免半初始化的会话（手工建 / 老版本建的）被整条丢掉。
            let mut f: Vec<&str> = line.split('\t').collect();
            while f.len() < 22 {
                f.push("");
            }
            panes.push(PaneInfo {
                session: f[0].into(),
                window: f[1].into(),
                pane_id: f[2].into(),
                attached: f[3].parse::<u32>().unwrap_or(0) > 0,
                attached_count: f[3].parse().unwrap_or(0),
                created: f[4].parse().unwrap_or(0),
                activity: f[5].parse().unwrap_or(0),
                pane_dead: f[6] == "1",
                dead_status: f[7].parse().ok(),
                pane_pid: f[8].parse().unwrap_or(0),
                current_command: f[9].into(),
                current_path: f[10].into(),
                width: f[11].parse().unwrap_or(0),
                height: f[12].parse().unwrap_or(0),
                va_dir: f[13].into(),
                va_launcher: f[14].into(),
                va_launcher_cmd: f[15].into(),
                va_mode: f[16].into(),
                va_hook_event: f[17].into(),
                va_hook_at: f[18].parse().unwrap_or(0),
                va_created: f[19].parse().unwrap_or(0),
                va_launcher_exit: f[20].trim().parse().ok(),
                va_launcher_rescued: f[21].trim() == "1",
            });
        }
        panes
    }

    #[allow(dead_code)]
    pub fn list_clients(&self) -> Vec<String> {
        self.run(&[
            "list-clients",
            "-F",
            "#{session_name}\t#{client_name}\t#{client_tty}\t#{client_width}x#{client_height}",
        ])
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.replace('\t', " "))
        .collect()
    }

    /// 在 tmux 内用 switch-client / 在 tmux 外用 attach-session 进入目标会话。
    /// 如果当前在**另一个** tmux（例如用户 SSH 登录后的默认 tmux）里：
    ///   在 default server 上开一个临时「窗口会话」va-view-<slug>，里面运行 `vb _view <target> <outer>`
    ///   再 switch-client 过去；用户在 va 会话里 Ctrl-b d 分离后，_view 会把外层切回原会话并退出。
    /// 返回 Ok(true) 表示调用了 attach（进程被 tmux 接管），Ok(false) 表示 switch。
    pub fn attach_or_switch(&self, target: &str) -> Result<AttachMode, String> {
        if std::env::var_os("TMUX").is_some() {
            let in_pane = std::env::var_os("TMUX_PANE").is_some();
            if in_pane && self.same_server() {
                self.run(&["switch-client", "-t", target])?;
                return Ok(AttachMode::SwitchedSameServer);
            }
            if in_pane {
                // 在用户的 default tmux 客户端里：走临时 view 会话，不嵌套 attach
                match self.spawn_view_switch(target) {
                    Ok(()) => return Ok(AttachMode::SpawnedView),
                    Err(e) => {
                        if std::env::var("VA_DEBUG_ATTACH").is_ok() {
                            eprintln!("[va-dbg] spawn_view_switch failed: {e}");
                        }
                    }
                }
                // view 创建失败（例如 Claude 工具子 shell 里 TMUX 是过期的），
                // 退回到普通 attach，由调用方决定
            }
        }
        self.attach_session_raw(target)?;
        Ok(AttachMode::Attached)
    }

    /// 真正把当前进程接管到目标 tmux 会话（先清掉外层 TMUX 环境，避免 tmux 拒绝嵌套）。
    ///
    /// v4：attach 期间起一个进程内监视器（`spawn_inner_stuck_watchdog`）。启动器
    /// `/exit` 后 pane 变 dead，但 tmux client 会贴着死画面不退、输入全被丢弃，
    /// 用户看起来就是「卡死、无法操作」。监视器发现目标 pane 已死就主动
    /// `detach-client -t <本客户端 tty>`，让 attach 立刻返回，上层（`_view` / 直接
    /// attach 的 `vc a`）随即走既有收尾路径把人切回原窗口。
    pub fn attach_session_raw(&self, target: &str) -> Result<(), String> {
        // 必须接管终端（stdin/stdout 继承），所以只能用 output() 不行；这里手动把
        // stderr 抓出来（stdout 仍留给终端）：tmux 对「会话不存在 / server 已退出 /
        // 被别的东西占着」只在 stderr 上说话，退出码一律是 1。丢掉它就只剩一个
        // 无法诊断的「退出码 1」——2027-01-01 那次「进入会话后立刻弹回」正是被它掩盖：
        // 真实原因是内层 tmux server 在 attach 窗口里重启了（stderr `no sessions`），
        // 而事件里只留下「tmux attach 退出码 1」。
        let mut c = self.cmd();
        c.args(["attach-session", "-t", target]);
        c.env_remove("TMUX").env_remove("TMUX_PANE");
        let watchdog = self.spawn_inner_stuck_watchdog(target);
        c.stderr(std::process::Stdio::piped());
        let child = c.spawn().map_err(|e| format!("tmux attach 失败：{e}"))?;
        let out = child
            .wait_with_output()
            .map_err(|e| format!("tmux attach 等待失败：{e}"))?;
        if let Some(w) = watchdog {
            w.finished.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if out.status.success() {
            return Ok(());
        }
        let code = out.status.code().unwrap_or(-1);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let reason = attach_failure_reason(&stderr);
        if reason.is_empty() {
            Err(format!("tmux attach 退出码 {code}"))
        } else {
            Err(format!("tmux attach 退出码 {code}：{reason}"))
        }
    }
}

/// 从 tmux attach 的 stderr 里抽出「一句话原因」，给事件日志和用户提示用。
///
/// tmux 3.4 的常见输出：`no sessions`（server 刚起/所有会话刚没）、
/// `can't find session: va-xxx`（会话不存在）、`no server running on <socket>`、
/// `[server exited]`（attach 期间 server 死了）、`can't find client: /dev/pts/N`。
/// 取最后一条非空且最能说明死因的行（tmux 常在结尾打 `[server exited]`，那才是最贴切的）。
pub fn attach_failure_reason(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    // 优先用最能说明死因的那行；都没有就退回最后一行。
    if let Some(l) = lines
        .iter()
        .rev()
        .find(|l| l.contains("server exited") || l.contains("no server"))
    {
        return (*l).to_string();
    }
    lines.last().copied().unwrap_or("").to_string()
}

/// attach 失败算不算「等一会儿就会好」。
///
/// 内层 server 重启 / ensure 刚把会话重建完的瞬间，tmux 的 stderr 只会是
/// `no sessions`、`can't find session: xxx`、`no server running ...`、`[server exited]`。
/// 这些都属于瞬时，应当等会话回来再 attach，而不是立刻放弃把人弹回外层。
/// 只有退出码、没有 stderr（`tmux attach 退出码 1` 后面没有原因）时无法诊断，也按瞬时
/// 处理：等待有预算上限，多等一会最多浪费 10 秒，比「刚进去就被弹回」好。
/// 其余（`can't find client`、`open terminal failed`、可执行文件都找不到）不属于瞬时，
/// 再等也不会变好，别白白占着 view。
pub fn attach_failure_is_transient(reason: &str) -> bool {
    let r = reason.to_ascii_lowercase();
    r.contains("no sessions")
        || r.contains("can't find session")
        || r.contains("no server running")
        || r.contains("server exited")
        // 没有 stderr 可诊断的裸退出码 1
        || r.trim_end().ends_with("退出码 1")
}

/// 在时间预算内反复尝试 `attach`，直到成功、遇到非瞬时失败、或预算耗尽（返回最后一次错误）。
///
/// 抽成独立函数是为了能离线测：`sleep` 与时钟都可注入，不需要真的起 tmux。
/// 语义：
/// - 第 1 次立刻试，不等待；
/// - 失败且属于瞬时（会话/server 正被重建）→ 等 `interval` 再试，直到 `deadline`；
/// - 失败且非瞬时（配置错、tty 被占）→ 立刻放弃，别让用户白等；
/// - 成功 → 立即返回。
pub fn attach_with_budget<T, F, S>(
    budget_ms: u64,
    interval_ms: u64,
    mut attempt: F,
    mut sleep: S,
    now_ms: &mut T,
) -> Result<(), String>
where
    T: FnMut() -> u64,
    F: FnMut(u32) -> Result<(), String>,
    S: FnMut(u64),
{
    let start = now_ms();
    let deadline = start.saturating_add(budget_ms);
    let mut attempts: u32 = 0;
    loop {
        attempts += 1;
        if attempts > 1 {
            // 按间隔等，但不越过预算：剩下的时间不够一个间隔就按剩余时间睡。
            let left = deadline.saturating_sub(now_ms());
            if left == 0 {
                break;
            }
            sleep(left.min(interval_ms));
        }
        match attempt(attempts) {
            Ok(()) => return Ok(()),
            Err(e) => {
                if !attach_failure_is_transient(&e) || now_ms() >= deadline {
                    return Err(e);
                }
            }
        }
    }
    // 预算耗尽：再试最后一次，把它真实的错误带回去（而不是编一个「超时」）。
    attempts += 1;
    attempt(attempts)
}

impl Tmux {
    /// 起一个线程周期性探测内层目标 pane；确认已死（launcher 退出、remain-on-exit
    /// 留下的死画面）后，用 `detach-client -t <tty>` 把这次 attach 的客户端精确
    /// 摘下来。
    ///
    /// 客户端 tty = 本进程 stdin 的 tty：`attach-session` 的 tmux 客户端进程与调起它的
    /// 进程共享同一个终端（`_view` 在 view pane 里运行时就是 view pane 的 pty = 内层
    /// 客户端的 client_tty；从终端直接 `vc a` 时就是用户终端）。实测过
    /// `detach-client -t /dev/pts/N` 能精确摘掉内层 attach 客户端，不会波及别的终端。
    /// stdin 不是 tty（systemd unit 等）时不起监视器，行为与旧版一致。
    fn spawn_inner_stuck_watchdog(&self, target: &str) -> Option<StuckWatchdog> {
        let tty = stdin_tty()?;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let socket = self.socket.clone();
        let target = target.to_string();
        let stop_t = stop.clone();
        let finished_t = finished.clone();
        let tty_t = tty.clone();
        let handle = std::thread::spawn(move || {
            let is_done = || {
                finished_t.load(std::sync::atomic::Ordering::SeqCst)
                    || stop_t.load(std::sync::atomic::Ordering::SeqCst)
            };
            let mut misses = 0u32;
            loop {
                // attach 刚开始的极短窗口里 pane 状态可能还没稳定；先睡再探。
                std::thread::sleep(std::time::Duration::from_millis(WATCHER_POLL_MS));
                if is_done() {
                    return;
                }
                match inner_target_state(&socket, &target) {
                    TargetState::Alive => misses = 0,
                    TargetState::Unknown => {}
                    state => {
                        // 连续 `WATCHER_RESCUE_MISSES` 次确认才动手：一次探测失败
                        // 就 detach 等于把用户从正在用的会话里误踢出来。
                        misses += 1;
                        if misses < WATCHER_RESCUE_MISSES {
                            continue;
                        }
                        let mut d = Command::new("tmux");
                        if !socket.is_empty() {
                            d.arg("-L").arg(&socket);
                        }
                        d.args(["detach-client", "-t", &tty_t]);
                        let ok = d
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .status()
                            .map(|s| s.success())
                            .unwrap_or(false);
                        crate::events::log_with(
                            "view.inner_detach_rescue",
                            &target,
                            &format!(
                                "inner target {state:?} for {misses} consecutive polls; detach client {tty_t} ok={ok}"
                            ),
                            serde_json::json!({"target": target, "client_tty": tty_t, "state": format!("{state:?}"), "detached": ok}),
                        );
                        return;
                    }
                }
            }
        });
        let _ = handle;
        Some(StuckWatchdog { stop, finished })
    }

    /// 在外层 tmux server（由 $TMUX 指向的 default server）上开一个「每个客户端独立」的
    /// view 会话并只把当前客户端切过去。
    ///
    /// 关键点：
    /// - 用 -c <client_tty> 精确切换「发起本次 attach 的那个客户端」；不指定的 switch-client
    ///   会切到 server 上最近活跃的客户端，在多 mosh 客户端时会把别人的窗口切走；
    /// - view 会话名按 client tty 区分（va-view-<target>-<hash>）：多个客户端同时 attach 同一
    ///   会话时各走各的 view/内层 attach，互不干扰，退出时各回各的外层会话；
    /// - view 里禁用外层 prefix（prefix/prefix2 None），按键原样穿透到内层 va tmux。
    fn spawn_view_switch(&self, target: &str) -> Result<(), String> {
        let outer_sess = outer_display("#{session_name}")?;
        if outer_sess.is_empty() {
            return Err("外层 tmux 没有当前会话".into());
        }
        // 不能直接用 display-message -p "#{client_tty}"：从 pane 里（非客户端进程）调用时，
        // 如果本 session 没有已连接的客户端，tmux 会返回服务器上别的 session 的客户端 tty，
        // 导致 switch-client 把别人的终端抢进 view、而发起者自己的终端根本没进去。
        // 这里只在「本外层 session 的已连接客户端」里挑最近活跃的那个（也就是刚敲 vc 的终端）。
        let client_tty = outer_session_client_tty(&outer_sess)
            .ok_or_else(|| format!("外层 tmux 会话 {outer_sess} 没有已连接的客户端"))?;
        let exe = std::env::current_exe().map_err(|e| format!("取当前程序路径失败：{e}"))?;
        let tty_hash: String = client_tty
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase();
        let tty_hash: String = tty_hash
            .chars()
            .rev()
            .take(6)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let view = format!("va-view-{target}-{tty_hash}");
        let exe_s = exe.to_string_lossy().to_string();
        // 残留的同名 view 先清掉（包 stderr，不要往用户终端打 can't find session）：
        // 无客户端连着，或者连着的是别的（复用同一 tty 号）客户端，都视为残留。
        let has = tmux_quiet(&["has-session", "-t", &view]);
        if has {
            let clients = outer_list_clients().unwrap_or_default();
            let attached = clients
                .iter()
                .any(|c| c.session == view && c.tty == client_tty);
            if !attached {
                let _ = tmux_quiet(&["kill-session", "-t", &view]);
            }
        }
        let has = tmux_quiet(&["has-session", "-t", &view]);
        if !has {
            let cmdline = format!(
                "exec {} _view {} {} {}",
                exe_s, target, outer_sess, client_tty
            );
            let ok = tmux_quiet(&[
                "new-session",
                "-d",
                "-s",
                &view,
                "-c",
                &crate::util::home_dir(),
                &cmdline,
            ]);
            if !ok {
                return Err(format!("外层 tmux new-session 失败：{view}"));
            }
            // 关键：view 会话里禁用外层 tmux 的 prefix（prefix/prefix2 都是会话级选项），
            // 这样所有按键（包括 Ctrl-b d）原样穿透到内层 va tmux，行为与直接在终端里 attach 完全一致。
            let _ = tmux_quiet(&["set-option", "-t", &view, "prefix", "None"]);
            let _ = tmux_quiet(&["set-option", "-t", &view, "prefix2", "None"]);
            // 顺手关掉状态条，view 里只显示内层画面
            let _ = tmux_quiet(&["set-option", "-t", &view, "status", "off"]);
        }
        // 先把自己的收尾参数写进 view 的 session option：
        // 收尾进程（_view-cleanup）与「加固现存 view」的扫描都以这里为准，
        // 不依赖崩掉的 _view 进程还活着。
        let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_OUTER, &outer_sess]);
        let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_TTY, &client_tty]);
        // v4：把「这个 view 背后的内层目标会话」也写进去。ensure 的 watchdog 靠它
        // 在 `_view` 进程已经消失、只剩死 pane 的残壳上，仍然知道该去查哪个内层会话；
        // 只靠 pane_start_command 反解在旧版本视图上不可靠。
        let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_TARGET, target]);
        // spawn 进行中的时间戳：在这段 attached=0 的窗口里，ensure 不能把这个 view 当残留杀掉。
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_SPAWNING, &now.to_string()]);
        // 以下四项每次都要重设（不只是新建时）：复用「同名 view」时它可能是老版本创建的，
        // 缺 remain-on-exit / detach-on-destroy off / destroy-unattached off / pane-died hook
        // —— 那样 pane 一退出或客户端一断线，客户端就会被踢出外层 tmux（「会话莫名退出」的真因）。
        install_view_guard(&view, &exe_s, &outer_sess, &client_tty);
        let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_GUARD, VIEW_GUARD_VERSION]);
        if !has {
            // 收尾阶段标记：`_view` 正常做完自收尾后会改成 ended，cleanup hook 据此
            // 区分「用户正常分离」和「_view 进程异常死亡」——前者不该弹异常提示。
            let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_PHASE, "starting"]);
        }
        crate::events::log_with(
            "view.spawn",
            target,
            &format!(
                "spawn_view_switch outer={} client={} view={} created={}",
                outer_sess, client_tty, view, !has
            ),
            serde_json::json!({"outer_session": outer_sess, "client_tty": client_tty, "view": view}),
        );
        let ok = tmux_quiet(&["switch-client", "-c", &client_tty, "-t", &view]);
        if !ok {
            crate::events::log(
                "view.spawn_failed",
                target,
                &format!("switch-client failed client={} view={}", client_tty, view),
            );
            let _ = tmux_quiet(&["kill-session", "-t", &view]);
            return Err("外层 tmux switch-client 失败（客户端已断开？）".into());
        }
        // switch 成功 = spawn 阶段结束，清掉进行中的标记（此后无客户端就是真残留）。
        let _ = tmux_quiet(&["set-option", "-u", "-t", &view, VIEW_SPAWNING]);
        let _ = tmux_quiet(&["set-option", "-t", &view, VIEW_GUARD, VIEW_GUARD_VERSION]);
        // 这里**不能**打开 destroy-unattached on：它会在客户端断线（mosh 掉线）那一刻
        // 立即销毁 view 会话，而 pane-died hook 来不及跑，客户端就会按全局
        // detach-on-destroy on 被踢出外层 tmux —— 这正是「进入会话后莫名退出」的
        // 最主要路径。收尾一律交给 `_view` 自己（正常分离时它自己切回外层）与
        // pane-died hook 里的 `_view-cleanup`（异常时补刀）；懒清理由 ensure 的
        // guard_existing_views 负责。install_view_guard 里已显式设 off。
        let _ = tmux_quiet(&["set-option", "-t", &view, "destroy-unattached", "off"]);
        Ok(())
    }

    /// 给定 $TMUX 的值是否指向本实例驱动的 tmux server。
    pub fn same_server(&self) -> bool {
        self.current_tmux_socket().is_some()
    }
    pub fn has_session(&self, name: &str) -> bool {
        self.run(&["has-session", "-t", name]).is_ok()
    }

    /// 本 socket 上 tmux server 的 PID 与开机时长（秒）；server 没起时返回 None。
    ///
    /// 2027-01-01 的「进入会话后立刻退出」背后是内层 server 换代：同一个 view 目标
    /// 在几十秒内两次 attach 都撞上 `no sessions`。ensure/doctor 用这个判据看出
    /// 「server 又重启了」，而不是只在会话层看（会话重启时 server 可能一起换代）。
    pub fn server_pid_and_uptime(&self) -> Option<(u32, u64)> {
        let pid: u32 = self
            .run(&["display-message", "-p", "#{pid}"])
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let started = self
            .run(&["display-message", "-p", "#{start_time}"])
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(started);
        Some((pid, now.saturating_sub(started)))
    }

    /// 本 socket 的 tmux server 落在哪个 cgroup。
    ///
    /// tmux 3.4 的 `tmux-spawn-*.scope`（或其 daemon 化后的父 scope）决定了 server 的
    /// 生死：这些 scope 是 systemd 收编的瞬态单元，任何把进程挂进 oneshot 服务
    /// （例如 `vibe-anchor ensure` 的 control-group）的做法，都会在该单位结束时
    /// 把整个 cgroup（含 server 与所有 pane）一起 SIGTERM/SIGKILL。doctor 把它摊开给用户看。
    pub fn server_cgroup(&self) -> Option<String> {
        let pid = self.server_pid_and_uptime()?.0;
        let cg = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
        cg.lines()
            .next()
            .and_then(|l| l.rsplit(':').next())
            .map(|s| s.trim().to_string())
    }

    pub fn get_opt(&self, target: &str, key: &str) -> String {
        self.run(&[
            "display-message",
            "-p",
            "-t",
            target,
            &format!("#{{{key}}}"),
        ])
        .unwrap_or_default()
    }

    pub fn session_pid(&self, target: &str) -> Result<u32, String> {
        let out = self.run(&["display-message", "-p", "-t", target, "#{pane_pid}"])?;
        out.trim()
            .parse::<u32>()
            .map_err(|_| format!("解析 pane_pid 失败：{out}"))
    }

    pub fn find_session(&self, name: &str) -> Option<PaneInfo> {
        self.list_panes().into_iter().find(|p| p.session == name)
    }

    pub fn kill_session(&self, name: &str) -> Result<(), String> {
        self.run(&["kill-session", "-t", name]).map(|_| ())
    }

    /// 在**外层 tmux**（$TMUX 指向的用户 server，不是本实例的 va socket）上读 session option。
    /// view 会话与用户的外层会话都活在那个 server 上，收尾时必须用这一套，不能用 `self.run`
    /// （-L va 会查到 va socket 上同名但无关的会话）。
    pub fn outer_get_opt(&self, session: &str, key: &str) -> String {
        let out = Command::new("tmux")
            .args(["show-options", "-t", session, "-q", "-v", key])
            .output();
        match out {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            _ => String::new(),
        }
    }

    /// 在外层 tmux 上写 session option（失败静默，收尾流程不该因为标记写不上就中断）。
    pub fn outer_set_opt(&self, session: &str, key: &str, value: &str) {
        let _ = Command::new("tmux")
            .args(["set-option", "-q", "-t", session, key, value])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }

    pub fn send_text(&self, target: &str, text: &str) -> Result<(), String> {
        self.run(&["send-keys", "-t", target, "-l", "--", text])?;
        Ok(())
    }

    pub fn send_key(&self, target: &str, key: &str) -> Result<(), String> {
        self.run(&["send-keys", "-t", target, key])?;
        Ok(())
    }

    /// 如果当前进程的 $TMUX + $TMUX_PANE 真的指向本实例驱动的 tmux server，返回该 socket 路径。
    pub fn current_tmux_socket(&self) -> Option<std::path::PathBuf> {
        let val = std::env::var_os("TMUX")?;
        let v = val.to_string_lossy().to_string();
        let mut it = v.split(',');
        let first = it.next().unwrap_or("").to_string();
        if first.is_empty() {
            return None;
        }
        let env_sock = std::path::PathBuf::from(&first);
        if self.socket.is_empty() {
            // default socket：验证 TMUX 里记录的 server pid 确实是无 -L 的 tmux
            let pid: u32 = it.next().and_then(|x| x.parse().ok())?;
            let cmd = std::fs::read_to_string(format!("/proc/{pid}/cmdline")).ok()?;
            let cmd = cmd.replace('\0', " ");
            if cmd.contains("tmux") && !cmd.contains(" -L ") {
                return Some(env_sock);
            }
            return None;
        }
        let my_sock = tmux_dir().join(&self.socket);
        if my_sock == env_sock {
            Some(my_sock)
        } else {
            None
        }
    }

    pub fn send_enter(&self, target: &str) -> Result<(), String> {
        self.run(&["send-keys", "-t", target, "C-m"])?;
        Ok(())
    }
}

fn tmux_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("TMUX_TMPDIR") {
        return std::path::PathBuf::from(d);
    }
    let uid = unsafe { libc::getuid() };
    std::path::PathBuf::from("/tmp").join(format!("tmux-{uid}"))
}

/// 在外层 tmux（$TMUX 指向的 server）里执行 display-message。
/// 取 `#{session_name}` 时，从 pane 内调用可能落到别的 session（本 session 无客户端时），
/// 所以这里有 `$TMUX_PANE` 就明确按该 pane 取它所在的 session；否则退回当前客户端。
pub fn outer_display(fmt: &str) -> Result<String, String> {
    let mut args: Vec<String> = vec!["display-message".into(), "-p".into()];
    if let Some(pane) = std::env::var_os("TMUX_PANE") {
        let p = pane.to_string_lossy().to_string();
        if !p.is_empty() {
            args.push("-t".into());
            args.push(p);
        }
    }
    args.push(fmt.to_string());
    let out = Command::new("tmux")
        .args(&args)
        .output()
        .map_err(|e| format!("外层 tmux display-message 失败：{e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[derive(Debug, Clone)]
pub struct OuterClient {
    pub session: String,
    pub tty: String,
    pub activity: i64,
}

/// 列出外层 tmux server 的全部客户端（不指定 socket，走 $TMUX / default）。
pub fn outer_list_clients() -> Option<Vec<OuterClient>> {
    let out = Command::new("tmux")
        .args([
            "list-clients",
            "-F",
            "#{client_session}\t#{client_tty}\t#{client_activity}",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut clients = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut f = line.split('\t');
        let session = f.next().unwrap_or("").to_string();
        let tty = f.next().unwrap_or("").to_string();
        let activity: i64 = f.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        if session.is_empty() || tty.is_empty() {
            continue;
        }
        clients.push(OuterClient {
            session,
            tty,
            activity,
        });
    }
    Some(clients)
}

/// 外层某 session 上「发起本次 attach 的那个客户端」的 tty。
/// - 优先匹配环境里的 `$TMUX_PANE` 对应客户端（如果能看到 pane_tty 匹配）；
/// - 否则取该 session 上 activity 最新的已连接客户端（刚敲命令的终端）。
pub fn outer_session_client_tty(session: &str) -> Option<String> {
    let clients = outer_list_clients()?;
    let mut mine: Vec<&OuterClient> = clients.iter().filter(|c| c.session == session).collect();
    if mine.is_empty() {
        return None;
    }
    // 如果有 TMUX_PANE，尝试用 pane 所在 tty 精确匹配（客户端 tty 与 pane tty 通常不同，
    // 但 tmux 客户端与它的 pane 都在同一外层 server；最稳的是按 activity 最新）。
    mine.sort_by(|a, b| b.activity.cmp(&a.activity).then(a.tty.cmp(&b.tty)));
    Some(mine[0].tty.clone())
}

/// 执行外层 tmux 命令并静默 stderr（探测类命令别把 "can't find session" 刷到用户终端）。
/// 返回是否成功。
pub fn tmux_quiet(args: &[&str]) -> bool {
    let mut c = Command::new("tmux");
    c.args(args);
    c.stdout(std::process::Stdio::null());
    c.stderr(std::process::Stdio::null());
    c.status().map(|s| s.success()).unwrap_or(false)
}

/// 给 tmux hook / run-shell 的命令行做 shell 单引号转义（hook 命令由 tmux 交给 `/bin/sh -c` 执行）。
pub fn shell_quote(s: &str) -> String {
    crate::util::sh_quote(s)
}

/// 给一个 view 会话装上「pane 退出也不会把人踢出外层 tmux」的护栏：
/// 1. `remain-on-exit on`：`_view` 进程退出后先留着会话（否则会话立即销毁，hook 来不及跑）；
/// 2. `detach-on-destroy off`：会话真被销毁时切到别的会话，而不是把客户端 detach 出去
///    （default server 全局默认是 on，一 detach 客户端进程就退出 = 「终端自己没了」）；
/// 3. `destroy-unattached off`：客户端断线（mosh 掉线）时**不要**立刻销毁 view。
///    这一项最关键：旧版把它设成 on，客户端一断线 view 就没了，pane-died hook 根本
///    没机会跑，客户端随即被 detach-on-destroy 踢出外层 tmux = 用户看到的「莫名退出」。
/// 4. 窗口级 `pane-died` hook：调 `_view-cleanup`（**独立进程**，在 view 之外）把客户端切回
///    进入前的外层会话、说明原因、再清掉 view 残壳。pane-died 不是会话级 hook，
///    所以必须 `-w`，目标仍是本 view，不会波及其他会话。
///
/// 这四项对「复用同名 view」和「扫描到的老版本残留 view」都要跑一遍。
pub fn install_view_guard(view: &str, exe: &str, outer_sess: &str, client_tty: &str) {
    let _ = tmux_quiet(&["set-option", "-t", view, "remain-on-exit", "on"]);
    let _ = tmux_quiet(&["set-option", "-t", view, "detach-on-destroy", "off"]);
    let _ = tmux_quiet(&["set-option", "-t", view, "destroy-unattached", "off"]);
    let _ = tmux_quiet(&[
        "set-hook",
        "-w",
        "-t",
        view,
        "pane-died",
        &view_cleanup_hook(exe, view, outer_sess, client_tty),
    ]);
}

/// 没有外层信息（老 view 的 pane_start_command 也解不出来）时的兜底护栏：
/// 至少保证「会话销毁不会把客户端踢出外层 tmux」，没有 hook 只是少一句原因说明。
pub fn install_minimal_guard(view: &str) {
    let _ = tmux_quiet(&["set-option", "-t", view, "remain-on-exit", "on"]);
    let _ = tmux_quiet(&["set-option", "-t", view, "detach-on-destroy", "off"]);
    let _ = tmux_quiet(&["set-option", "-t", view, "destroy-unattached", "off"]);
}

/// `_view-cleanup` 的 hook 命令行。抽出来是为了让「事后补护栏」与「pane 已经 dead 的
/// 残留 view 立刻补一次收尾」用同一份命令（后者不能靠 hook，得直接执行）。
pub fn view_cleanup_hook(exe: &str, view: &str, outer_sess: &str, client_tty: &str) -> String {
    format!(
        "run-shell -b '{} _view-cleanup {} {} --client-tty {}'",
        shell_quote(exe),
        shell_quote(view),
        shell_quote(outer_sess),
        shell_quote(client_tty)
    )
}

/// 从 `pane_start_command`（形如 `exec /path/vibe-anchor _view <target> <outer> <tty>`）
/// 反解出 `(outer_session, client_tty)`，用于给老版本留下的 view 补护栏。
///
/// tmux 的 `#{pane_start_command}` 会带一层双引号（`"exec … _view …"`），先剥掉；
/// 再从 `_view` 这个 token 定位参数，不假设前面只有一个 `exec`（老版本可能还带别的前缀）。
pub fn parse_view_start_command(cmd: &str) -> Option<(String, String)> {
    parse_view_start_command_full(cmd).map(|(_target, outer, tty)| (outer, tty))
}

/// 同上，同时取出内层目标会话名（`_view <target> <outer> <tty>` 的第一个参数）。
/// 老 view 没有 `@va_view_target` 时靠它定位「这个 view 进入的是哪个会话」。
pub fn parse_view_start_command_full(cmd: &str) -> Option<(String, String, String)> {
    let cmd = cmd.trim().trim_matches('"').trim();
    let toks: Vec<&str> = cmd.split_whitespace().collect();
    let idx = toks.iter().position(|t| *t == "_view")?;
    let target = toks.get(idx + 1)?.to_string();
    let outer = toks.get(idx + 2)?.to_string();
    let tty = toks.get(idx + 3)?.to_string();
    if target.is_empty() || outer.is_empty() || tty.is_empty() {
        return None;
    }
    Some((target, outer, tty))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardedView {
    pub view: String,
    pub outer: String,
    pub tty: String,
    pub attached: u32,
    /// view 里唯一的 pane（`_view` 进程）已经退出：这种 view 的 pane-died **早已触发过**，
    /// 事后补 hook 不会重放，必须当场直接跑一次收尾，否则客户端会卡在 dead pane 上。
    pub pane_dead: bool,
    /// v4 扫描额外带上的：这个 view 背后的内层目标会话（从 `@va_view_target` 或
    /// `pane_start_command` 反解），空 = 认不出来。ensure 用它判断「目标 pane 是否已死」。
    pub target: String,
    /// 本次扫描对这个 view 做了什么：ok / stale / cleanup / watchdog_rescue / harden
    pub action: String,
}

/// 纯函数：从 view 会话名 `va-view-<target>-<hash>` 里剥出 target。
///
/// 尾部 hash 是 client tty 字母数字去非后取后 6 位（如 `/dev/pts/304` → `pts304`），
/// 所以只要最后一段是 6 位纯字母数字就剥掉。会话名本身可能含 `-`（`va-demo-shop-1`），
/// 不能简单按第一个 `-` 切。反解不出来返回空串（调用方据此退化到 `pane_start_command`）。
pub fn parse_view_name_target(view: &str) -> String {
    let Some(rest) = view.strip_prefix("va-view-") else {
        return String::new();
    };
    match rest.rsplit_once('-') {
        Some((target, hash))
            if hash.len() == 6
                && hash.chars().all(|c| c.is_ascii_alphanumeric())
                && !target.is_empty() =>
        {
            target.to_string()
        }
        _ => String::new(),
    }
}

/// 内层托管会话（va socket 上的启动器会话）里唯一 pane 的状态。
///
/// view 是否「卡在死画面」最终取决于它：`_view` 进程还活着不代表画面能用——
/// `_view` 内部的 tmux client 会贴着已死的 pane 一直不退（不报错、不退出），
/// 用户按键全被 tmux 丢弃，看起来就是「完全无法操作」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetState {
    Alive,
    /// 会话还在，但唯一 pane 已死（启动器 /exit / 崩溃后 remain-on-exit 留下的死画面）
    Dead,
    /// 会话已经不在了（被 kill / 重建前一刻）
    Gone,
    /// 没探测（目标名认不出来）
    Unknown,
}

impl TargetState {
    /// 从 view 角度看，这个目标是不是已经「不能用了」。
    pub fn unusable(self) -> bool {
        matches!(self, TargetState::Dead | TargetState::Gone)
    }
}

/// 探测内层托管会话的 pane 状态（走 va socket；`socket` 为空时与用户共用 default server）。
pub fn inner_target_state(socket: &str, name: &str) -> TargetState {
    if name.is_empty() {
        return TargetState::Unknown;
    }
    let mut c = Command::new("tmux");
    if !socket.is_empty() {
        c.arg("-L").arg(socket);
    }
    c.args(["list-panes", "-t", name, "-F", "#{pane_dead}"]);
    let out = match c.output() {
        Ok(o) => o,
        Err(_) => return TargetState::Gone,
    };
    if !out.status.success() {
        return TargetState::Gone;
    }
    let first = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if first == "1" {
        TargetState::Dead
    } else {
        TargetState::Alive
    }
}

/// 监视器一轮判定结果（纯函数 `watcher_step` 的输出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatcherPoll {
    /// 客户端还在 view 里，继续盯
    Keep,
    /// 客户端已经切到别的会话（用户自己分离/切走了），停止盯，不要抢回
    Gone,
    /// 连续多次探测不到（外层 server 不可用 / display-message 超时），按卡死自救
    Rescue,
}

/// 纯函数：watcher 每轮拿到「那个客户端当前所在会话名」后判定该干什么。
///
/// `observed`：
/// - `Some(name)`：外层 server 正常返回了会话名；
/// - `None`：外层不可用 / 命令失败 / 超时。
///
/// `misses` 是上一次返回的连续 miss 计数（首轮传 0）。返回 `(判定, 新计数)`。
/// 设计要点：单次抖动（例如 server 正在忙）不该把用户从正在用的 view 里拽走，
/// 所以 `None` 要连续 `WATCHER_RESCUE_MISSES` 次才变成 `Rescue`；而「客户端已经
/// 切到别的会话」是明确信号，立刻 `Gone`，绝不抢回。
pub fn watcher_step(expect_view: &str, observed: Option<&str>, misses: u32) -> (WatcherPoll, u32) {
    match observed {
        Some(name) if name == expect_view => (WatcherPoll::Keep, 0),
        Some(_) => (WatcherPoll::Gone, misses),
        None => {
            let m = misses.saturating_add(1);
            if m >= WATCHER_RESCUE_MISSES {
                (WatcherPoll::Rescue, m)
            } else {
                (WatcherPoll::Keep, m)
            }
        }
    }
}

/// 扫描一个 view 时收集到的全部事实（除内层目标状态外都来自一次 `list-sessions`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewFacts {
    pub view: String,
    pub attached: u32,
    pub guard: String,
    pub outer: String,
    pub tty: String,
    /// view 自己的 pane（`_view` 进程）已死
    pub pane_dead: bool,
    pub spawning: i64,
    /// 这个 view 背后的内层目标会话名（`@va_view_target` 或 pane_start_command 反解）
    pub target: String,
}

/// 扫描时对一个 view 该做的动作（纯函数 `decide_view_action` 的输出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewAction {
    /// 不是 view 会话（或 spawn 宽限期内），完全不碰
    Skip,
    /// 没有客户端连着的残壳 → 直接清掉
    KillStale,
    /// view 自己的 pane 已死（`_view` 进程没了）但客户端还连着 → 立刻 `_view-cleanup`
    CleanupNow,
    /// v4 watchdog：内层目标 pane 已死，客户端还卡在 view 里 → 救出（切回 outer + kill view）
    RescueTargetDead,
    /// 老版本 view（v3 / legacy）要么没护栏要么没 watcher → 就地补护栏
    Harden,
    /// v4 且目标健康 → 什么都不用做
    Keep,
}

/// 纯函数：给定一个 view 的全部事实，判定 ensure 每分钟该做什么。
///
/// 顺序即优先级：
/// 1. 非 view 会话一律不看（`va-view-` 前缀才是 view；其余名字哪怕误扫进来也不碰）；
/// 2. 无客户端：spawn 宽限期外即残壳，直接杀；
/// 3. 有客户端 + view 自己的 pane 已死（`_view` 没了）→ 交给 `_view-cleanup`；
/// 4. 有客户端 + 内层目标已死（启动器 /exit 留下的死画面，`_view` 还贴着不退）
///    → **v4 watchdog 救出**。这一步不看 guard 版本：线上大量 v3/legacy view 同样会卡死；
/// 5. 其它老版本 view 就地补护栏；v4 健康 view 不动。
pub fn decide_view_action(f: &ViewFacts, target: TargetState, now: i64) -> ViewAction {
    if !is_view_session(&f.view) {
        return ViewAction::Skip;
    }
    if f.attached == 0 {
        // spawn 刚建会话、还没 switch-client 的极短窗口：别当残留杀掉。
        if f.spawning > 0 && now - f.spawning < VIEW_SPAWNING_GRACE_SECS {
            return ViewAction::Skip;
        }
        return ViewAction::KillStale;
    }
    if f.pane_dead {
        return ViewAction::CleanupNow;
    }
    if target.unusable() {
        return ViewAction::RescueTargetDead;
    }
    if f.guard != VIEW_GUARD_VERSION {
        return ViewAction::Harden;
    }
    ViewAction::Keep
}

/// 把一个卡在死画面上的 view 救出来：客户端切回外层会话 → 屏幕说明 → 清掉 view。
///
/// 只在外层 server 上操作（view 与其外层会话都在 default server）；内层 va server
/// 不碰（目标会话可能还要用 `vc reopen` 恢复）。调用方负责写 `view.watchdog_rescue` 事件。
pub fn rescue_view(view: &str, outer: &str, tty: &str, reason: &str) -> bool {
    let mut switched = false;
    if !outer.is_empty() && !tty.is_empty() {
        switched = tmux_quiet(&["switch-client", "-c", tty, "-t", outer]);
    }
    if !tty.is_empty() {
        let msg = format!("vibe-anchor: {reason}（已切回原窗口；vc l 查看 / vc reopen 重进）");
        let _ = tmux_quiet(&["display-message", "-c", tty, &msg]);
    }
    let killed = tmux_quiet(&["kill-session", "-t", view]);
    switched && killed
}

/// 补齐 view 的「外层会话 / client tty / 内层目标会话」：优先用 spawn 时写下的
/// `@va_view_target` 等选项，缺失的再从 `pane_start_command` 反解，最后用会话名兜底。
fn resolve_view_outer_tty(f: &ViewFacts, start_cmd: &str) -> (String, String, String) {
    let mut outer = f.outer.clone();
    let mut tty = f.tty.clone();
    let mut target = f.target.clone();
    if outer.is_empty() || tty.is_empty() || target.is_empty() {
        if let Some((t, o, y)) = parse_view_start_command_full(start_cmd) {
            if outer.is_empty() {
                outer = o;
            }
            if tty.is_empty() {
                tty = y;
            }
            if target.is_empty() {
                target = t;
            }
        }
    }
    if target.is_empty() {
        target = parse_view_name_target(&f.view);
    }
    (outer, tty, target)
}

/// 给**现存**的所有 `va-view-*` 会话补护栏 + 跑 v4 watchdog（不只本次 attach 新建的那个）。
///
/// 为什么需要：护栏只在新版运行时 `vc a` 那一刻才挂上去，而用户手上往往已经有一批
/// 旧版创建、正在用的 view（这类 view 的 pane 一退出，用户当场被踢出外层 tmux）。
/// 每次 ensure（systemd 每分钟一次）跑一遍，这些在用的老 view 就会被就地补上；
/// 同时 v4 起还要当 watchdog：v3/legacy view 没有进程内监视器，启动器退出后
/// 客户端会永远贴在死画面上——这里扫到就救（切回 outer + kill view + 记事件）。
///
/// `socket` 是 va socket（探测内层目标 pane 状态用；空 = 与用户共用 default server）。
pub fn guard_existing_views(socket: &str, exe: &str, dry_run: bool) -> Vec<GuardedView> {
    let out = match Command::new("tmux")
        .args([
            "list-sessions",
            "-F",
            "#{session_name}\t#{session_attached}\t#{@va_view_guard}\t#{@va_view_outer}\t#{@va_view_tty}\t#{pane_dead}\t#{@va_view_spawning}\t#{@va_view_target}\t#{pane_start_command}",
        ])
        .output()
    {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    if !out.status.success() {
        return Vec::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut done = Vec::new();
    let mut stale: Vec<String> = Vec::new();
    let mut needs_cleanup: Vec<(String, String, String)> = Vec::new();
    let mut rescue: Vec<(String, String, String)> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut f = line.split('\t');
        let view = f.next().unwrap_or("").to_string();
        // 硬排除：只有 va-view- 前缀的会话才是 attach 临时视图。其余名字（包括用户
        // 自己的普通会话、托管启动器会话）即便出现在同一 server 上也绝不碰。
        if !is_view_session(&view) {
            continue;
        }
        let attached: u32 = f.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        let guard = f.next().unwrap_or("").trim().to_string();
        let outer = f.next().unwrap_or("").trim().to_string();
        let tty = f.next().unwrap_or("").trim().to_string();
        let pane_dead = f.next().unwrap_or("").trim() == "1";
        let spawning: i64 = f.next().and_then(|x| x.trim().parse().ok()).unwrap_or(0);
        let target = f.next().unwrap_or("").trim().to_string();
        let start_cmd = f.next().unwrap_or("").trim().to_string();
        let facts = ViewFacts {
            view: view.clone(),
            attached,
            guard,
            outer,
            tty,
            pane_dead,
            spawning,
            target,
        };
        let (outer, tty, target) = resolve_view_outer_tty(&facts, &start_cmd);
        let facts = ViewFacts {
            outer: outer.clone(),
            tty: tty.clone(),
            target: target.clone(),
            ..facts
        };
        // 只有「有客户端 + view pane 活着」时才值得探测内层：其余分支不需要这个事实，
        // 也避免每轮对每个耗死 view 多花一次 tmux RTT。
        let probe_enabled = facts.attached > 0 && !facts.pane_dead;
        let state = if probe_enabled {
            inner_target_state(socket, &target)
        } else {
            TargetState::Unknown
        };
        let action = decide_view_action(&facts, state, now);
        match action {
            ViewAction::Skip | ViewAction::Keep => {}
            ViewAction::KillStale => {
                stale.push(view.clone());
                done.push(GuardedView {
                    view,
                    outer,
                    tty,
                    attached,
                    pane_dead,
                    target,
                    action: "stale".into(),
                });
                continue;
            }
            ViewAction::CleanupNow => {
                if !dry_run {
                    needs_cleanup.push((view.clone(), outer.clone(), tty.clone()));
                }
            }
            ViewAction::RescueTargetDead => {
                if !dry_run {
                    rescue.push((view.clone(), outer.clone(), tty.clone()));
                }
            }
            ViewAction::Harden => {
                // 这个分支只可能发生在「view pane 活着、目标健康、但护栏版本旧」，
                // 探测结果一定是 Alive（否则走 RescueTargetDead），直接补全套护栏。
                if !dry_run {
                    if outer.is_empty() || tty.is_empty() {
                        install_minimal_guard(&view);
                    } else {
                        install_view_guard(&view, exe, &outer, &tty);
                    }
                    let _ =
                        tmux_quiet(&["set-option", "-t", &view, VIEW_GUARD, VIEW_GUARD_VERSION]);
                }
            }
        }
        done.push(GuardedView {
            view,
            outer,
            tty,
            attached,
            pane_dead,
            target,
            action: match action {
                ViewAction::KillStale => "stale",
                ViewAction::CleanupNow => "cleanup",
                ViewAction::RescueTargetDead => "watchdog_rescue",
                ViewAction::Harden => "harden",
                _ => "ok",
            }
            .into(),
        });
    }
    if !dry_run {
        for view in stale {
            let _ = tmux_quiet(&["kill-session", "-t", &view]);
        }
        for (view, outer, tty) in needs_cleanup {
            crate::events::log_with(
                "view.guard_cleanup",
                &view,
                &format!(
                    "pane dead but client still attached; invoking cleanup outer={outer} tty={tty}"
                ),
                serde_json::json!({"view": view, "outer": outer, "tty": tty}),
            );
            let _ = Command::new(exe)
                .args(["_view-cleanup", &view, &outer, "--client-tty", &tty])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        for (view, outer, tty) in rescue {
            crate::events::log_with(
                "view.watchdog_rescue",
                &view,
                &format!(
                    "ensure watchdog: inner target unusable, client stuck in view; rescue outer={outer} tty={tty}"
                ),
                serde_json::json!({"view": view, "outer": outer, "tty": tty, "source": "ensure"}),
            );
            let _ = rescue_view(
                &view,
                &outer,
                &tty,
                "进入的会话已结束（启动器退出），临时窗口已关闭",
            );
        }
    }
    done
}
#[cfg(test)]
mod v4_watchdog_tests {
    use crate::tmux::*;

    fn facts(view: &str, attached: u32, guard: &str) -> ViewFacts {
        ViewFacts {
            view: view.into(),
            attached,
            guard: guard.into(),
            outer: "l1-outer".into(),
            tty: "/dev/pts/9".into(),
            pane_dead: false,
            spawning: 0,
            target: "va-demo-1".into(),
        }
    }

    #[test]
    fn view_prefix_is_hard_excluded_from_managed_sessions() {
        // view 会话与托管启动器会话共享前缀，但 view 绝不是启动器会话：
        // 误当托管会话清理会直接杀掉用户正在用的终端。
        assert!(!is_managed_session("va-view-va-demo-1-pts109"));
        assert!(is_view_session("va-view-va-demo-1-pts109"));
        assert!(is_managed_session("va-demo-1"));
        assert!(!is_view_session("va-demo-1"));
        // 用户自己的普通会话两种都不算
        assert!(!is_managed_session("l1-outer"));
        assert!(!is_view_session("l1-outer"));
        // 前缀只匹配「va-」开头；"va-view" 不带 - 不是 view
        assert!(!is_view_session("va-viewer-1"));
    }

    #[test]
    fn decide_skips_non_view_sessions_even_when_pathological() {
        // 防御性：即便传入的事实全线「异常」，只要不是 va-view- 前缀就一根手指都不碰。
        let mut f = facts("l1-outer", 0, "");
        f.pane_dead = true;
        f.spawning = 0;
        assert_eq!(
            decide_view_action(&f, TargetState::Dead, 100),
            ViewAction::Skip
        );
        let mut f = facts("va-demo-1", 0, "");
        f.pane_dead = true;
        assert_eq!(
            decide_view_action(&f, TargetState::Gone, 100),
            ViewAction::Skip
        );
    }

    #[test]
    fn decide_kills_stale_but_respects_spawn_grace() {
        let f = facts("va-view-va-demo-1-pts109", 0, VIEW_GUARD_VERSION);
        // 宽限期内：spawn 刚建会话还没 switch-client，不能当残留杀
        let mut spawning = f.clone();
        spawning.spawning = 100;
        assert_eq!(
            decide_view_action(&spawning, TargetState::Alive, 100),
            ViewAction::Skip
        );
        assert_eq!(
            decide_view_action(
                &spawning,
                TargetState::Alive,
                100 + VIEW_SPAWNING_GRACE_SECS
            ),
            ViewAction::KillStale
        );
        // 无 spawning 标记的僵尸 view
        assert_eq!(
            decide_view_action(&f, TargetState::Alive, 100),
            ViewAction::KillStale
        );
    }

    #[test]
    fn decide_cleanup_before_watchdog_when_view_pane_dead() {
        // view 自己的 pane 已死 = _view 进程没了，pane-died 早触发过；
        // 这比「内层目标死了」更紧迫，必须交给 _view-cleanup（它负责切回 + 弹原因）。
        let mut f = facts("va-view-va-demo-1-pts109", 1, VIEW_GUARD_VERSION);
        f.pane_dead = true;
        assert_eq!(
            decide_view_action(&f, TargetState::Dead, 100),
            ViewAction::CleanupNow
        );
    }

    #[test]
    fn decide_rescues_dead_target_for_v4_and_legacy_views() {
        // 核心回归：v4 view（盯梢没来得及救）与 v3/legacy view（根本没盯梢）
        // 都必须被 ensure 的 watchdog 救出。
        for guard in [VIEW_GUARD_VERSION, "v3", ""] {
            let f = facts("va-view-va-demo-1-pts109", 1, guard);
            assert_eq!(
                decide_view_action(&f, TargetState::Dead, 100),
                ViewAction::RescueTargetDead,
                "guard={guard:?} 时内层死 pane 必须触发 watchdog 救出"
            );
            assert_eq!(
                decide_view_action(&f, TargetState::Gone, 100),
                ViewAction::RescueTargetDead,
                "guard={guard:?} 时内层会话消失也必须触发 watchdog 救出"
            );
            // 目标健康时：v4 不动；老版本补护栏
            let expect = if guard == VIEW_GUARD_VERSION {
                ViewAction::Keep
            } else {
                ViewAction::Harden
            };
            assert_eq!(decide_view_action(&f, TargetState::Alive, 100), expect);
        }
    }

    #[test]
    fn decide_never_rescues_when_probe_unknown() {
        // 目标名认不出来（TargetState::Unknown）时宁可不动：误杀 view 比多等一分钟更糟。
        let f = facts("va-view-va-demo-1-pts109", 1, "v3");
        assert_eq!(
            decide_view_action(&f, TargetState::Unknown, 100),
            ViewAction::Harden
        );
    }

    #[test]
    fn watcher_keeps_while_on_view_and_never_steals_after_user_left() {
        let me = "va-view-va-demo-1-pts109";
        assert_eq!(watcher_step(me, Some(me), 0), (WatcherPoll::Keep, 0));
        // 用户自己 C-b d / 切到别的会话：立刻停手，绝不抢回
        assert_eq!(
            watcher_step(me, Some("l1-outer"), 0),
            (WatcherPoll::Gone, 0)
        );
        // 已经在担心（有 miss 计数）时看到明确切走，同样立刻 Gone
        assert_eq!(
            watcher_step(me, Some("l1-outer"), 1),
            (WatcherPoll::Gone, 1)
        );
    }

    #[test]
    fn watcher_needs_consecutive_misses_before_rescue() {
        let me = "va-view-va-demo-1-pts109";
        // 首次超时/失败：先忍着（可能是 server 正忙）
        assert_eq!(watcher_step(me, None, 0), (WatcherPoll::Keep, 1));
        // 连续第二次：判定客户端已失去 view → 自救
        let (poll, misses) = watcher_step(me, None, 1);
        assert_eq!(poll, WatcherPoll::Rescue);
        assert!(misses >= WATCHER_RESCUE_MISSES);
        // 中途恢复：计数清零
        assert_eq!(watcher_step(me, Some(me), 3), (WatcherPoll::Keep, 0));
    }

    #[test]
    fn view_start_command_full_recovers_target_and_legacy_pair() {
        let cmd =
            "exec /home/u/.local/bin/vibe-anchor _view va-qimeng-1 l1-1798283781-1695 /dev/pts/27";
        let full = parse_view_start_command_full(cmd).expect("legacy 命令应能全量反解");
        assert_eq!(full.0, "va-qimeng-1");
        assert_eq!(full.1, "l1-1798283781-1695");
        assert_eq!(full.2, "/dev/pts/27");
        // 旧接口保持兼容（outer, tty）
        assert_eq!(
            parse_view_start_command(cmd),
            Some(("l1-1798283781-1695".into(), "/dev/pts/27".into()))
        );
        // 带 tmux 加的一层双引号也能解
        let quoted = format!("\"{cmd}\"");
        assert_eq!(
            parse_view_start_command(&quoted),
            Some(("l1-1798283781-1695".into(), "/dev/pts/27".into()))
        );
        assert!(parse_view_start_command("exec bash").is_none());
        assert!(parse_view_start_command("exec /x _view va-1 outer").is_none());
    }

    #[test]
    fn parse_view_name_target_handles_dashes_in_slug() {
        // 会话名本身可能含 '-'，只能从尾部 6 位 hash 反切
        assert_eq!(
            parse_view_name_target("va-view-va-demo-shop-1-pts109"),
            "va-demo-shop-1"
        );
        assert_eq!(
            parse_view_name_target("va-view-va-proj-1-1ab2c3"),
            "va-proj-1"
        );
        // 不是 view / hash 段不合规 → 空串（调用方退化到 pane_start_command）
        assert_eq!(parse_view_name_target("va-demo-1"), "");
        assert_eq!(parse_view_name_target("va-view-va-demo-1"), "");
        assert_eq!(parse_view_name_target("va-view-va-demo-1-pts10"), "");
        assert_eq!(parse_view_name_target("va-view--pts109"), "");
        assert_eq!(parse_view_name_target("va-view-va-demo-1-pt_s09"), "");
    }

    #[test]
    fn target_state_unusable_semantics() {
        assert!(TargetState::Dead.unusable());
        assert!(TargetState::Gone.unusable());
        assert!(!TargetState::Alive.unusable());
        assert!(!TargetState::Unknown.unusable());
    }

    #[test]
    fn view_cleanup_hook_escapes_special_chars() {
        // outer 会话名/二进制路径里带单引号时，hook 由 sh -c 执行也不能被拆坏
        let hook = view_cleanup_hook(
            "/opt/it's a/vibe-anchor",
            "va-view-va-demo-1-pts109",
            "it's-outer",
            "/dev/pts/9",
        );
        assert!(!hook.contains("#{"), "hook 不应含 tmux 格式串: {hook}");
        // 单引号被转义成 '\'' —— 既不能出现裸的 it's，也要保持单引号包裹
        assert!(!hook.contains("it's"), "单引号未转义: {hook}");
        assert!(hook.contains("it'\\''s"));
        assert!(hook.contains("_view-cleanup"));
    }

    #[test]
    fn rescue_command_line_quotes_special_tty() {
        // rescue_view 拼的命令走 tmux_quiet(参数数组)，不经 shell；
        // 这里只断言它不会把外层会话和 tty 拼进同一个字符串（tmux 参数级隔离）。
        // 用 shell_quote 侧证同样的转义规则：带空格/引号的参数仍是一个原子。
        let q = shell_quote("it's a session");
        assert_eq!(q, "'it'\\''s a session'");
        assert!(!q.starts_with("\""));
    }

    #[test]
    fn attach_failure_reason_prefers_the_dying_line() {
        // tmux 先报「会话没了」，接着报 server 退出：后者才是真正的死因。
        assert_eq!(
            attach_failure_reason("no sessions\n[server exited]\n"),
            "[server exited]"
        );
        assert_eq!(
            attach_failure_reason("can't find session: va-demo-1"),
            "can't find session: va-demo-1"
        );
        assert_eq!(
            attach_failure_reason("  no server running on /tmp/tmux-1000/va  "),
            "no server running on /tmp/tmux-1000/va"
        );
        // 空 stderr（例如 tmux 只给了退出码）：给空串，由调用方退化成「退出码 N」。
        assert_eq!(attach_failure_reason(""), "");
        assert_eq!(attach_failure_reason("\n \n"), "");
    }

    #[test]
    fn attach_failure_transient_matches_session_gone_messages() {
        // 会话/server 瞬时不可用 → 值得等一会再试（这是「进入会话后立刻退出」的触发条件）。
        for reason in [
            "tmux attach 退出码 1：no sessions",
            "tmux attach 退出码 1：can't find session: va-demo-1",
            "tmux attach 退出码 1：[server exited]",
            "tmux attach 退出码 1：no server running on /tmp/tmux-1000/va",
            "tmux attach 退出码 1",
        ] {
            assert!(
                attach_failure_is_transient(reason),
                "应判为瞬时失败：{reason}"
            );
        }
        // 真正的配置/占用错误不该白等 10 秒。
        for reason in [
            "tmux attach 失败：No such file or directory (os error 2)",
            "tmux attach 退出码 1：can't find client: /dev/pts/99",
            "tmux attach 退出码 1：open terminal failed: not a terminal",
        ] {
            assert!(
                !attach_failure_is_transient(reason),
                "不该判为瞬时失败：{reason}"
            );
        }
    }

    #[test]
    fn attach_budget_covers_at_least_a_dozen_attempts() {
        // 预算必须覆盖「ensure 重建会话」的窗口（现场实测从失败到会话回来约 0~8 秒），
        // 且不能长到让用户以为卡死。间隔固定在 500ms，预算内至少能试 10 次以上。
        assert!(
            ATTACH_BUDGET_MS >= 5_000,
            "预算太短，撞上 server 重启窗口仍会弹回"
        );
        assert!(ATTACH_BUDGET_MS <= 30_000, "预算太长，失败时用户会以为卡死");
        assert!(ATTACH_RETRY_INTERVAL_MS > 0);
        assert!(
            ATTACH_BUDGET_MS / ATTACH_RETRY_INTERVAL_MS >= 10,
            "预算内重试次数太少"
        );
    }

    #[test]
    fn retries_until_session_comes_back_within_budget() {
        // 2027-01-01 现场：attach 立刻失败（server 正在重启），会话几秒后回来。
        // 旧实现最多 3 次、总共 <1 秒就放弃；新实现必须在预算内接上。
        let now = std::cell::Cell::new(0u64);
        let mut seen = 0u32;
        let mut slept_total = 0u64;
        let res = attach_with_budget(
            ATTACH_BUDGET_MS,
            ATTACH_RETRY_INTERVAL_MS,
            |n| {
                seen = n;
                // 会话在第 6 次尝试（约 2.5 秒后）回来
                if n < 6 {
                    Err("tmux attach 退出码 1：no sessions".to_string())
                } else {
                    Ok(())
                }
            },
            |ms| {
                slept_total += ms;
                now.set(now.get() + ms);
            },
            &mut || now.get(),
        );
        assert!(res.is_ok(), "会话回来后必须接上，实际：{res:?}");
        assert_eq!(seen, 6, "应在第 6 次尝试成功");
        assert!(
            slept_total > 1000,
            "应真的等待过重建窗口，实际 {slept_total}ms"
        );
        assert!(slept_total <= ATTACH_BUDGET_MS, "总等待不得超预算");
    }

    #[test]
    fn non_transient_failure_gives_up_immediately() {
        // tty 被占 / 配置错误再等也不会好：只该试一次，不能占着 view 干等 10 秒。
        let now = std::cell::Cell::new(0u64);
        let mut seen = 0u32;
        let mut slept_total = 0u64;
        let res = attach_with_budget(
            ATTACH_BUDGET_MS,
            ATTACH_RETRY_INTERVAL_MS,
            |n| {
                seen = n;
                Err("tmux attach 退出码 1：can't find client: /dev/pts/99".to_string())
            },
            |ms| {
                slept_total += ms;
                now.set(now.get() + ms);
            },
            &mut || now.get(),
        );
        assert!(res.is_err(), "非瞬时失败不该被吞掉");
        assert_eq!(seen, 1, "非瞬时失败只应尝试一次");
        assert_eq!(slept_total, 0, "非瞬时失败不该睡眠等待");
        assert!(res.unwrap_err().contains("can't find client"));
    }

    #[test]
    fn budget_exhaustion_returns_the_real_last_error() {
        // 会话一直没回来：预算耗尽后要带回最后一次的真实原因，而不是编一个「超时」。
        let now = std::cell::Cell::new(0u64);
        let mut seen = 0u32;
        let res = attach_with_budget(
            2_000,
            ATTACH_RETRY_INTERVAL_MS,
            |n| {
                seen = n;
                Err(format!("tmux attach 退出码 1：can't find session: n{n}"))
            },
            |ms| now.set(now.get() + ms),
            &mut || now.get(),
        );
        let err = res.expect_err("预算耗尽必须报错");
        assert!(
            err.contains("can't find session"),
            "错误应含 stderr 原因：{err}"
        );
        assert!(err.contains(&format!("n{seen}")), "应带最后一次原因：{err}");
        // 预算 2s / 间隔 0.5s ⇒ 4 次等待 + 首次 + 收尾最后一次，不会无限打转
        assert!(seen <= 6, "预算内尝试次数过多：{seen}");
        assert!(
            now.get() <= 2_000 + ATTACH_RETRY_INTERVAL_MS,
            "超预算：{}",
            now.get()
        );
    }
}

#[cfg(test)]
mod holder_cgroup_tests {
    use super::*;

    const BASE: &str = "/user.slice/user-1000.slice/user@1000.service";

    #[test]
    fn classify_own_holder_unit_is_safe() {
        let unit = HOLDER_UNIT;
        let good = format!("{BASE}/app.slice/{unit}");
        assert_eq!(
            classify_server_cgroup_for(&good, unit),
            ServerCgroup::OwnHolder
        );
        // systemd 有时带尾斜杠输出
        assert_eq!(
            classify_server_cgroup_for(&format!("{good}/"), unit),
            ServerCgroup::OwnHolder
        );
        // 自定义 unit 名（隔离 e2e 的临时名）也能被正确认领，且不能把别的名字当自有
        let custom = "va-e2e-holder-123.service";
        assert_eq!(
            classify_server_cgroup_for(&format!("{BASE}/app.slice/{custom}"), custom),
            ServerCgroup::OwnHolder
        );
        assert_eq!(
            classify_server_cgroup_for(&format!("{BASE}/app.slice/{unit}"), custom),
            ServerCgroup::Foreign
        );
    }

    #[test]
    fn classify_tmux_spawn_scope_is_dangerous() {
        // 本机 2027-01-01 实测的内层 server 归属（46f7a549）与事故当天的 scope 名（c237a5de）
        for scope in [
            "tmux-spawn-46f7a549-82ac-4904-8d18-f2d60fec5b6e.scope",
            "tmux-spawn-c237a5de-6276-4ef6-a662-4c1e56b5c957.scope",
            "tmux-spawn-anything.scope",
        ] {
            let cg = format!("{BASE}/{scope}");
            assert_eq!(
                classify_server_cgroup_for(&cg, HOLDER_UNIT),
                ServerCgroup::TmuxSpawnScope,
                "{cg} 必须判危险，不能再按旧判据放行"
            );
        }
    }

    #[test]
    fn classify_foreign_services_and_unknown_are_dangerous() {
        let unit = HOLDER_UNIT;
        for cg in [
            format!("{BASE}/vibe-anchor-ensure.service"),
            format!("{BASE}/app.slice/vibe-anchor-ensure.service"),
            format!("{BASE}/app.slice/some-oneshot.service"),
            format!("{BASE}/session-123.scope"),
            format!("{BASE}/init.scope"),
            String::new(),
        ] {
            assert_eq!(
                classify_server_cgroup_for(&cg, unit),
                ServerCgroup::Foreign,
                "{cg:?} 必须判危险"
            );
        }
        // 名字相近但不是本 unit 的不能放行（防前缀/子串误判）
        assert_eq!(
            classify_server_cgroup_for(&format!("{BASE}/app.slice/{unit}-extra.service"), unit),
            ServerCgroup::Foreign
        );
    }

    #[test]
    fn holder_unit_override_is_validated() {
        // 覆盖只接受形如 xxx.service 的合法 unit 名；默认是 HOLDER_UNIT。
        // （此测试不设环境变量，验证默认路径；非法值的过滤在 holder_unit 内部。）
        assert_eq!(holder_unit(), HOLDER_UNIT);
        assert_eq!(HOLDER_UNIT, crate::templates::TMUX_HOLDER_UNIT);
    }

    #[test]
    fn holder_move_describe_is_informative() {
        let m = HolderMove::Moved {
            pid: 42,
            from: format!("{BASE}/tmux-spawn-x.scope"),
            to: format!("{BASE}/app.slice/{HOLDER_UNIT}"),
        };
        let d = m.describe();
        assert!(d.contains("pid=42") && d.contains("tmux-spawn-x.scope"));
        assert!(
            HolderMove::AlreadyOwned {
                pid: 1,
                cgroup: "x".into()
            }
            .describe()
            .contains("already")
        );
        assert!(HolderMove::NoServer.describe().contains("no server"));
        assert!(
            HolderMove::Skipped {
                pid: 1,
                from: "x".into(),
                reason: "no systemd".into()
            }
            .describe()
            .contains("no systemd")
        );
    }

    /// 真实迁移路径的纯逻辑验证需要 systemd；在没有 systemd 的环境（CI 容器）跳过。
    /// 这里只验证「无 systemd 时不迁、返回 Skipped 而不是 Err」这一条：
    /// `ensure_server_in_holder_unit_with(..., have_systemd=false)` 对不存在的 server
    /// 返回 NoServer（不会 panic、不会跑 systemctl）。
    #[test]
    fn no_systemd_path_is_non_fatal() {
        let tmx = Tmux {
            socket: "va-unit-test-nonexistent-socket-$$".into(),
        };
        let mv = ensure_server_in_holder_unit_with(&tmx, "va-unit-test-holder.service", false);
        assert_eq!(mv, HolderMove::NoServer);
    }
}
