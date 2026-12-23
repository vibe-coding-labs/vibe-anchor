//! 服务模板与安装：把当前可执行文件软链为 ~/.local/bin/va 等别名，
//! 把 ensure 挂到用户级 systemd timer（linger=yes 时机器 7x24 在线）。

use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::home_dir;

// ---- systemd user units ----

const ENSURE_SERVICE: &str = r#"[Unit]
Description=vibe-anchor ensure (restore anchored Claude Code sessions)
After=default.target

[Service]
Type=oneshot
ExecStart=%h/.local/bin/va ensure
Environment=PATH=%h/.local/bin:%h/bin:%h/.cargo/bin:/usr/local/bin:/usr/bin:/bin
"#;

const ENSURE_TIMER: &str = r#"[Unit]
Description=vibe-anchor ensure timer (every minute)

[Timer]
OnBootSec=30s
OnUnitActiveSec=60s
AccuracySec=5s
Unit=vibe-anchor-ensure.service

[Install]
WantedBy=timers.target
"#;

const ATTACH_SERVICE: &str = r#"[Unit]
Description=vibe-anchor attach %h %i (detached tmux client)
After=default.target

[Service]
Type=simple
ExecStart=%h/.local/bin/va attach %h --no-switch
Environment=PATH=%h/.local/bin:%h/bin:%h/.cargo/bin:/usr/local/bin:/usr/bin:/bin
Restart=no
"#;

// ---- shell hook（claude 子会话里的 `va` 包装）----

const SHELL_HOOK: &str = r#"#!/bin/bash
# vibe-anchor: 在 Claude Code 子会话里把 `va` 包装成交互式（自动进入 TUI）。
# 由 `va install --shell-hook` 追加到 ~/.bashrc。
if [[ $- == *i* && -n "${CLAUDE_CODE_SESSION_ID:-}" && -x "$HOME/.local/bin/va" ]]; then
  va() {
    if [[ $# -eq 0 || "$1" == "list" || "$1" == "ls" || "$1" == "help" || "$1" == "--help" || "$1" == "-h" ]]; then
      tie=''
    elif [[ "$*" == *' --json'* || "$*" == *' -j'* ]]; then
      tie=''
    else
      tie='-t'
    fi
    if [[ -z "$tie" ]]; then
      command "$HOME/.local/bin/va" "$@"
    else
      if [[ -t 0 && -t 1 ]]; then
        command "$HOME/.local/bin/va" -t "$@"
      else
        command "$HOME/.local/bin/va" "$@"
      fi
    fi
  }
fi
"#;

fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("创建目录失败 {}：{e}", p.display()))?;
    }
    std::fs::write(path, content).map_err(|e| format!("写入失败 {}：{e}", path.display()))
}

pub fn install(
    link_aliases: bool,
    shell_hook: bool,
    install_systemd: bool,
) -> Result<Vec<String>, String> {
    let mut msg = Vec::new();
    let self_exe = std::env::current_exe().map_err(|e| format!("取当前可执行文件路径失败：{e}"))?;
    let bin_dir = PathBuf::from(home_dir()).join(".local/bin");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("创建目录失败 {}：{e}", bin_dir.display()))?;

    if link_aliases {
        for alias in ["va", "vibe-anchor"] {
            let dst = bin_dir.join(alias);
            if dst.exists() || std::fs::symlink_metadata(&dst).is_ok() {
                let meta = std::fs::symlink_metadata(&dst);
                if let Ok(m) = meta {
                    if m.file_type().is_symlink() {
                        let _ = std::fs::remove_file(&dst);
                    } else {
                        // 不覆盖用户自己放的真实文件
                        msg.push(format!("跳过 {}：已存在非软链文件", dst.display()));
                        continue;
                    }
                }
            }
            symlink(&self_exe, &dst).map_err(|e| format!("创建软链失败 {}：{e}", dst.display()))?;
            msg.push(format!("{alias} -> {}", self_exe.display()));
        }
    }

    if shell_hook {
        let hook_path = bin_dir.join("vibe-anchor-shell.sh");
        write_file(&hook_path, SHELL_HOOK)?;
        let rc = PathBuf::from(home_dir()).join(".bashrc");
        let marker = "# vibe-anchor shell hook";
        let cur = std::fs::read_to_string(&rc).unwrap_or_default();
        if !cur.contains(&hook_path.to_string_lossy().to_string()) {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(&rc)
                .map_err(|e| format!("打开 {} 失败：{e}", rc.display()))?;
            writeln!(f, "\n{marker}\n[[ -f \"$HOME/.local/bin/vibe-anchor-shell.sh\" ]] && source \"$HOME/.local/bin/vibe-anchor-shell.sh\"")
                .map_err(|e| format!("写入 {} 失败：{e}", rc.display()))?;
            msg.push(format!("已向 {} 追加 shell hook", rc.display()));
        } else {
            msg.push("shell hook 已存在".into());
        }
    }

    if install_systemd {
        let unit_dir = PathBuf::from(home_dir()).join(".config/systemd/user");
        write_file(&unit_dir.join("vibe-anchor-ensure.service"), ENSURE_SERVICE)?;
        write_file(&unit_dir.join("vibe-anchor-ensure.timer"), ENSURE_TIMER)?;
        msg.push(format!(
            "写入 {} 下的 ensure service/timer",
            unit_dir.display()
        ));
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .status();
        match Command::new("systemctl")
            .args(["--user", "enable", "--now", "vibe-anchor-ensure.timer"])
            .status()
        {
            Ok(s) if s.success() => msg.push("systemd user timer 已启用".into()),
            Ok(s) => msg.push(format!("启用 systemd timer 失败（退出码 {:?}），可手动执行：systemctl --user enable --now vibe-anchor-ensure.timer", s.code())),
            Err(e) => msg.push(format!("systemctl 不可用（{e}），跳过启用；请手动执行 systemctl --user enable --now vibe-anchor-ensure.timer")),
        }
    }
    Ok(msg)
}

/// 为某个会话安装 detached attach 服务（关机重启后把会话重新挂回）。
pub fn install_attach_service(session: &str) -> Result<String, String> {
    let unit_dir = PathBuf::from(home_dir()).join(".config/systemd/user");
    let content = ATTACH_SERVICE.replace("%i", session);
    let unit_path = unit_dir.join(format!("vibe-anchor-attach-{session}.service"));
    write_file(&unit_path, &content)?;
    let _ = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status();
    let st = Command::new("systemctl")
        .args([
            "--user",
            "restart",
            &format!("vibe-anchor-attach-{session}.service"),
        ])
        .status();
    Ok(format!(
        "已安装 {}（restart: {}）",
        unit_path.display(),
        match st {
            Ok(s) => format!("{}", if s.success() { "ok" } else { "失败" }),
            Err(e) => e.to_string(),
        }
    ))
}
