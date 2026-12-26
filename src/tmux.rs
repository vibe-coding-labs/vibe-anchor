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

pub const SESSION_PREFIX: &str = "va-";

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
}

impl PaneInfo {
    pub fn is_managed(&self) -> bool {
        self.session.starts_with(SESSION_PREFIX)
    }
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
            while f.len() < 20 {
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
    pub fn attach_session_raw(&self, target: &str) -> Result<(), String> {
        let mut c = self.cmd();
        c.args(["attach-session", "-t", target]);
        c.env_remove("TMUX").env_remove("TMUX_PANE");
        let st = c.status().map_err(|e| format!("tmux attach 失败：{e}"))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("tmux attach 退出码 {}", st.code().unwrap_or(-1)))
        }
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
        crate::events::log_with(
            "view.spawn",
            target,
            &format!("spawn_view_switch outer={} client={} view={} created={}", outer_sess, client_tty, view, !has),
            serde_json::json!({"outer_session": outer_sess, "client_tty": client_tty, "view": view}),
        );
        let ok = tmux_quiet(&["switch-client", "-c", &client_tty, "-t", &view]);
        if !ok {
            crate::events::log("view.spawn_failed", target, &format!("switch-client failed client={} view={}", client_tty, view));
            let _ = tmux_quiet(&["kill-session", "-t", &view]);
            return Err("外层 tmux switch-client 失败（客户端已断开？）".into());
        }
        // 客户端已切进 view，此时打开 destroy-unattached：客户端离开（分离/断线/切回）后
        // 自动销毁 view 会话，连带结束里面的 inner attach。
        // （不能提前设：无客户端时设置会立刻把 view 销毁，switch-client 就会 can't find session。）
        let _ = tmux_quiet(&["set-option", "-t", &view, "destroy-unattached", "on"]);
        Ok(())
    }

    /// 给定 $TMUX 的值是否指向本实例驱动的 tmux server。
    pub fn same_server(&self) -> bool {
        self.current_tmux_socket().is_some()
    }

    pub fn has_session(&self, name: &str) -> bool {
        self.run(&["has-session", "-t", name]).is_ok()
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
