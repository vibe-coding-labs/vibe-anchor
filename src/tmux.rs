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

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct PaneInfo {
    pub session: String,
    pub window: String,
    pub pane_id: String,
    pub attached: bool,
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

    pub fn set_opt(&self, target: &str, key: &str, value: &str) -> Result<(), String> {
        self.run(&["set-option", "-q", "-t", target, key, value])
            .map(|_| ())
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
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 20 {
                continue;
            }
            panes.push(PaneInfo {
                session: f[0].into(),
                window: f[1].into(),
                pane_id: f[2].into(),
                attached: f[3] == "1",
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
    /// 返回 Ok(true) 表示调用了 attach（进程被 tmux 接管），Ok(false) 表示 switch。    
    pub fn attach_or_switch(&self, target: &str) -> Result<bool, String> {
        if std::env::var_os("TMUX").is_some() {
            self.run(&["switch-client", "-t", target])?;
            Ok(false)
        } else {
            let mut c = self.cmd();
            c.args(["attach-session", "-t", target]);
            let st = c.status().map_err(|e| format!("tmux attach 失败：{e}"))?;
            if st.success() {
                Ok(true)
            } else {
                Err(format!("tmux attach 退出码 {}", st.code().unwrap_or(-1)))
            }
        }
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

    pub fn send_enter(&self, target: &str) -> Result<(), String> {
        self.run(&["send-keys", "-t", target, "C-m"])?;
        Ok(())
    }
}
