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

/// 自动更新 service：每分钟跑一次 `va _tick`，由后者按 `[update].interval_hours` 节流。
/// 节流在程序里而不是 systemd 的 `OnUnitActiveSec`，是为了让 CLI 启动时的检查与
/// 定时器共用同一份 `<state>/update-check.json`，不会各查一次。
const UPDATE_SERVICE: &str = r#"[Unit]
Description=vibe-anchor auto-update check (throttled by [update].interval_hours)
After=default.target

[Service]
Type=oneshot
ExecStart=%h/.local/bin/va _tick
Environment=PATH=%h/.local/bin:%h/bin:%h/.cargo/bin:/usr/local/bin:/usr/bin:/bin
"#;

/// `%INTERVAL%` 由 `update_unit_files_with_interval` 按 `[update].interval_hours` 替换：
/// timer 周期与程序内节流用同一份配置，避免「timer 每 60s 醒一次、程序里又判一遍」。
const UPDATE_TIMER: &str = r#"[Unit]
Description=vibe-anchor auto-update timer (period from [update].interval_hours)

[Timer]
OnBootSec=5min
OnUnitActiveSec=%INTERVAL%s
AccuracySec=30s
Unit=vibe-anchor-update.service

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

/// 内层 tmux server 的专用持有单元（2027-01-01 全部 va 会话同时退出事故的根治）。
///
/// 背景：tmux 3.4 给每个 pane 建 `tmux-spawn-<uuid>.scope`（`KillMode=control-group`）；
/// server 本身不建 scope，而是继承**首次触发 `new-session` 的调用者**的 cgroup。
/// 如果那个调用者在外层 pane scope、ensure 的 oneshot 单位或别的临时 scope 里，
/// 该单位一结束/被 stop，整个 cgroup 连同 server 与全部会话一起被 SIGTERM。
///
/// 这里建一个永远活着的用户级 service：`KillMode=process`（停单元只杀 `_tmux-holder`
/// 自己，不连坐控制组里迁进来的 server 与 pane），`Restart=always` 保证持有者崩了
/// 立刻补一个，避免 unit cgroup 被回收导致 server 暴露。运行期由
/// `tmux::ensure_server_in_holder_unit` 把 server pid 写进本单元 cgroup.procs 迁入。
const TMUX_HOLDER_SERVICE: &str = r#"[Unit]
Description=vibe-anchor tmux server holder (keeps the inner -L va tmux server out of transient scope/oneshot control-groups)
After=default.target

[Service]
Type=simple
ExecStart=%h/.local/bin/va _tmux-holder
Environment=PATH=%h/.local/bin:%h/bin:%h/.cargo/bin:/usr/local/bin:/usr/bin:/bin
Environment=VIBE_ANCHOR_INTERNAL=1
KillMode=process
Restart=always
RestartSec=1

[Install]
WantedBy=default.target
"#;

/// 专用持有单元的 unit 名（写死；运行期读 `/proc/<pid>/cgroup` 的路径里认它）。
pub const TMUX_HOLDER_UNIT: &str = "vibe-anchor-tmux.service";

// ---- shell hook（claude 子会话里的 `va` 包装）----

const SHELL_HOOK: &str = r#"#!/bin/bash
# vibe-anchor shell hook（由 `va install --shell-hook` 追加到 ~/.bashrc）。
# 两件事：
# 1) 交互 shell 里的 vck / vc / vibe-anchor / vibe-claude 加 no-glob 包装：
#    `vck *`、`vc k va-*` 的通配符必须原样传给程序，由程序自己匹配会话名——
#    不然 bash 会先把 `*` 展开成当前目录的文件名（Cargo.toml、src、target…），vck
#    根本收不到通配符，还会报「找不到会话 Cargo.toml」。程序执行完（含 Ctrl-C / 报错）
#    立刻恢复 shell 原来的 glob 状态，只影响 vibe-anchor 命令本身，不动别的命令。
# 2) Claude Code 的 Bash 工具子 shell（CLAUDE_CODE_SESSION_ID / CLAUDECODE）里的 `va` 包装：
#    - 这类子 shell 会继承父会话的 TMUX=/tmp/tmux-1000/default,...，但指向的不是 tmux 客户端；
#    - 直接调 vibe-anchor 可能误判「在 tmux 里」或连错 server；
#    - 且非交互子 shell 无法跑 TUI，所以要区分 tty / 非 tty。
_vibe_anchor_noglob_on() {
  case $- in
    *f*) _VIBE_ANCHOR_WAS_NOGLOB=0 ;;
    *) _VIBE_ANCHOR_WAS_NOGLOB=1; set -f ;;
  esac
}
_vibe_anchor_noglob_off() {
  if [[ "${_VIBE_ANCHOR_WAS_NOGLOB:-0}" == "1" ]]; then
    _VIBE_ANCHOR_WAS_NOGLOB=0
    set +f
  fi
  return 0
}
_vibe_anchor_wrap() {
  local bin="$1"; shift
  local is_tty=0
  [[ -t 0 && -t 1 ]] && is_tty=1
  if [[ $# -eq 0 ]]; then
    if [[ $is_tty -eq 1 ]]; then
      # 不带 -t：让程序自己决定（当前目录只有 1 个会话就直接接管，否则进 TUI）
      env -u TMUX -u TMUX_PANE "$bin"
    else
      env -u TMUX -u TMUX_PANE "$bin" --help
    fi
    return
  fi
  case "$1" in
    list|ls|help|--help|-h|install|config|doctor|detach)
      env -u TMUX -u TMUX_PANE "$bin" "$@"
      ;;
    *)
      if [[ $is_tty -eq 1 ]]; then
        env -u TMUX -u TMUX_PANE "$bin" -t "$@"
      else
        env -u TMUX -u TMUX_PANE "$bin" "$@"
      fi
      ;;
  esac
}
_vibe_anchor_run() {
  local name="$1"; shift
  local bin="$HOME/.local/bin/$name"
  local rc=0
  # Ctrl-C 打断时也要把 glob 状态还原：先暂存原有 INT trap，临时接管后还原。
  local prev_int
  prev_int="$(trap -p INT)"
  trap '_vibe_anchor_noglob_off' INT
  if [[ -n "${CLAUDE_CODE_SESSION_ID:-}" || -n "${CLAUDECODE:-}" ]]; then
    _vibe_anchor_wrap "$bin" "$@"
  else
    command "$bin" "$@"
  fi
  rc=$?
  _vibe_anchor_noglob_off
  if [[ -n "$prev_int" ]]; then eval "$prev_int"; else trap - INT; fi
  return $rc
}
if [[ -n "${CLAUDE_CODE_SESSION_ID:-}" || -n "${CLAUDECODE:-}" ]]; then
  va() { _vibe_anchor_wrap "$HOME/.local/bin/va" "$@"; }
  vcl() { _vibe_anchor_wrap "$HOME/.local/bin/vcl" "$@"; }
  vca() { _vibe_anchor_wrap "$HOME/.local/bin/vca" "$@"; }
  vcn() { _vibe_anchor_wrap "$HOME/.local/bin/vcn" "$@"; }
  vcr() { _vibe_anchor_wrap "$HOME/.local/bin/vcr" "$@"; }
  vcd() { _vibe_anchor_wrap "$HOME/.local/bin/vcd" "$@"; }
  vcs() { _vibe_anchor_wrap "$HOME/.local/bin/vcs" "$@"; }
  vcg() { _vibe_anchor_wrap "$HOME/.local/bin/vcg" "$@"; }
  vcp() { _vibe_anchor_wrap "$HOME/.local/bin/vcp" "$@"; }
  vcc() { _vibe_anchor_wrap "$HOME/.local/bin/vcc" "$@"; }
  vce() { _vibe_anchor_wrap "$HOME/.local/bin/vce" "$@"; }
  # 这 4 个还要给交互 alias 复用，走 _vibe_anchor_run（claude 环境内部仍走 _vibe_anchor_wrap）
  vc() { _vibe_anchor_run vc "$@"; }
  vck() { _vibe_anchor_run vck "$@"; }
  vibe-anchor() { _vibe_anchor_run vibe-anchor "$@"; }
  vibe-claude() { _vibe_anchor_run vibe-claude "$@"; }
fi
if [[ $- == *i* ]]; then
  # 交互终端（普通终端与 Claude 子会话交互 shell 都生效）：bash alias 在命令行解析期
  # 阻止 `*` 展开，让通配符原样到达程序；执行完立刻恢复。
  alias vck='_vibe_anchor_noglob_on; _vibe_anchor_run vck'
  alias vc='_vibe_anchor_noglob_on; _vibe_anchor_run vc'
  alias vibe-anchor='_vibe_anchor_noglob_on; _vibe_anchor_run vibe-anchor'
  alias vibe-claude='_vibe_anchor_noglob_on; _vibe_anchor_run vibe-claude'
fi

# bash tab 补全（交互 shell；普通终端与 Claude 子 shell 都生效）
if [[ $- == *i* && -f "$HOME/.local/bin/vibe-anchor-completion.bash" ]]; then
  source "$HOME/.local/bin/vibe-anchor-completion.bash"
fi
"#;

fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("创建目录失败 {}：{e}", p.display()))?;
    }
    std::fs::write(path, content).map_err(|e| format!("写入失败 {}：{e}", path.display()))
}

/// 安装/刷新用户侧文件；`auto_update_enabled` 决定是否写入并启用 update timer，
/// `auto_update_interval_hours` 决定 timer 周期（来自 `[update].interval_hours`）。
pub fn install_with(
    link_aliases: bool,
    shell_hook: bool,
    install_systemd: bool,
    auto_update_enabled: bool,
    auto_update_interval_hours: u64,
) -> Result<Vec<String>, String> {
    let mut msg = Vec::new();
    let self_exe = std::env::current_exe().map_err(|e| format!("取当前可执行文件路径失败：{e}"))?;
    let bin_dir = PathBuf::from(home_dir()).join(".local/bin");
    std::fs::create_dir_all(&bin_dir)
        .map_err(|e| format!("创建目录失败 {}：{e}", bin_dir.display()))?;

    if link_aliases {
        let mut names: Vec<&str> = vec!["va", "vc", "vibe-anchor", "vibe-claude"];
        names.extend(crate::cli::SHORTCUT_NAMES.iter().copied());
        for alias in names {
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
        let _ = std::fs::set_permissions(
            &hook_path,
            std::os::unix::fs::PermissionsExt::from_mode(0o644),
        );
        let rc = PathBuf::from(home_dir()).join(".bashrc");
        let marker = "# vibe-anchor shell hook";
        let cur = std::fs::read_to_string(&rc).unwrap_or_default();
        if !cur.contains("vibe-anchor-shell.sh") {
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
        // 写 bash 补全脚本（shell hook 会 source 它）
        let comp_path = bin_dir.join("vibe-anchor-completion.bash");
        write_file(&comp_path, include_str!("completion.bash"))?;
        let _ = std::fs::set_permissions(
            &comp_path,
            std::os::unix::fs::PermissionsExt::from_mode(0o644),
        );
        msg.push(format!("写入补全脚本 {}", comp_path.display()));
        // 同时装到 bash-completion 的懒加载目录：已经开着的旧 shell 里
        // `complete -D -F _completion_loader` 会在第一次按 Tab 时按命令名加载这里，
        // 不需要重开 shell 也能生效。
        let xdg = std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(home_dir()).join(".local/share"));
        let lazy_dir = xdg.join("bash-completion").join("completions");
        if std::fs::create_dir_all(&lazy_dir).is_ok() {
            let mut comp_names: Vec<&str> = vec!["vc", "va", "vibe-claude", "vibe-anchor"];
            comp_names.extend(crate::cli::SHORTCUT_NAMES.iter().copied());
            for name in comp_names {
                let p = lazy_dir.join(name);
                if write_file(&p, include_str!("completion.bash")).is_ok() {
                    let _ = std::fs::set_permissions(
                        &p,
                        std::os::unix::fs::PermissionsExt::from_mode(0o644),
                    );
                }
            }
            msg.push(format!(
                "写入 bash-completion 懒加载补全：{}/{{vc,va,vibe-claude,vibe-anchor}}",
                lazy_dir.display()
            ));
        }
    }

    if install_systemd {
        // 单元内容由纯函数生成（单测可直接断言「开→写、关→删」与单元里的命令/周期）。
        let unit_dir = PathBuf::from(home_dir()).join(".config/systemd/user");
        let update_units = update_unit_files_with_interval(
            &self_exe.display().to_string(),
            auto_update_enabled,
            auto_update_interval_hours,
        );
        for (name, content) in &update_units {
            write_file(&unit_dir.join(name), content)?;
        }
        if !update_units.is_empty() {
            msg.push(format!(
                "写入 {} 下的 update service/timer（自动更新已开启）",
                unit_dir.display()
            ));
        }
        let update_on = auto_update_enabled;
        if !update_on {
            for name in ["vibe-anchor-update.service", "vibe-anchor-update.timer"] {
                let p = unit_dir.join(name);
                if p.exists() {
                    let _ = std::fs::remove_file(&p);
                    msg.push(format!("移除 {name}（自动更新已关闭）"));
                }
            }
        }
        let svc = ENSURE_SERVICE.replace("%h/.local/bin/va", &self_exe.display().to_string());
        write_file(&unit_dir.join("vibe-anchor-ensure.service"), &svc)?;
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
        // 内层 server 的专用持有单元（幂等：已启用则 enable --now 保持运行，不重启它）。
        write_file(
            &unit_dir.join(TMUX_HOLDER_UNIT),
            &tmux_holder_service(&self_exe.display().to_string()),
        )?;
        msg.push(format!(
            "写入 {} 下的 {TMUX_HOLDER_UNIT}",
            unit_dir.display()
        ));
        let _ = Command::new("systemctl")
            .args(["--user", "daemon-reload"])
            .status();
        match Command::new("systemctl")
            .args(["--user", "enable", "--now", TMUX_HOLDER_UNIT])
            .status()
        {
            Ok(s) if s.success() => msg.push("tmux server 持有单元已启用".into()),
            Ok(s) => msg.push(format!("启用持有单元失败（退出码 {:?}），可手动执行：systemctl --user enable --now {TMUX_HOLDER_UNIT}", s.code())),
            Err(e) => msg.push(format!("systemctl 不可用（{e}），跳过启用持有单元；请手动执行 systemctl --user enable --now {TMUX_HOLDER_UNIT}")),
        }
        if update_on {
            match Command::new("systemctl")
                .args(["--user", "enable", "--now", "vibe-anchor-update.timer"])
                .status()
            {
                Ok(s) if s.success() => msg.push("自动更新 timer 已启用".into()),
                Ok(s) => msg.push(format!("启用自动更新 timer 失败（退出码 {:?}），可手动执行：systemctl --user enable --now vibe-anchor-update.timer", s.code())),
                Err(e) => msg.push(format!("systemctl 不可用（{e}），跳过自动更新 timer")),
            }
        } else {
            let _ = Command::new("systemctl")
                .args(["--user", "disable", "--now", "vibe-anchor-update.timer"])
                .status();
        }
    }
    Ok(msg)
}

/// 专用持有单元内容（`self_exe` 为当前二进制绝对路径；`ExecStart` 跑 `_tmux-holder`）。
pub fn tmux_holder_service(self_exe: &str) -> String {
    TMUX_HOLDER_SERVICE.replace("%h/.local/bin/va", self_exe)
}

/// 自动更新单元文件（纯函数，便于单测）。开关开启返回 service + timer；
/// 关闭返回空列表（调用方据此不写、还要删掉旧单元）。
pub fn update_unit_files(self_exe: &str, enabled: bool) -> Vec<(String, String)> {
    update_unit_files_with_interval(
        self_exe,
        enabled,
        crate::config::UpdateConfig::default().interval_hours,
    )
}

/// 同 `update_unit_files`，周期小时数来自配置（`[update].interval_hours`）。
/// `interval_hours = 0`（关闭定时检查）时用 24h 兜底，避免写非法周期；
/// 真正「不检查」由 `_tick` 内部的 `is_due` 保证。
pub fn update_unit_files_with_interval(
    self_exe: &str,
    enabled: bool,
    interval_hours: u64,
) -> Vec<(String, String)> {
    if !enabled {
        return Vec::new();
    }
    let hours = if interval_hours == 0 {
        24
    } else {
        interval_hours
    };
    let period =
        // 小于 1h 的粒度不支持（配置单位就是小时）；1h 以上按秒渲染，systemd 两种都认。
        format!("{}", hours.saturating_mul(3600));
    vec![
        (
            "vibe-anchor-update.service".to_string(),
            UPDATE_SERVICE.replace("%h/.local/bin/va", self_exe),
        ),
        (
            "vibe-anchor-update.timer".to_string(),
            UPDATE_TIMER.replace("%INTERVAL%", &period),
        ),
    ]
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
            Ok(s) => (if s.success() { "ok" } else { "失败" }).to_string(),
            Err(e) => e.to_string(),
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 自动更新开启：生成 service + timer，service 跑 `_tick` 且执行的是传入的二进制。
    #[test]
    fn update_units_generated_when_enabled() {
        let units = update_unit_files("/opt/x/bin/vibe-anchor", true);
        assert_eq!(units.len(), 2, "开启时必须写 service 与 timer 两个单元");
        let svc = &units[0].1;
        assert_eq!(units[0].0, "vibe-anchor-update.service");
        assert!(
            svc.contains("ExecStart=/opt/x/bin/vibe-anchor _tick"),
            "service 必须执行 _tick：{svc}"
        );
        assert!(svc.contains("Type=oneshot"), "tick 是一次性任务");
        let timer = &units[1].1;
        assert_eq!(units[1].0, "vibe-anchor-update.timer");
        assert!(timer.contains("Unit=vibe-anchor-update.service"));
        // 默认（无配置）周期 24h：86400s
        assert!(
            timer.contains("OnUnitActiveSec=86400s"),
            "timer 周期应来自默认配置 24h：{timer}"
        );
    }

    /// 自动更新关闭：不生成任何单元（调用方因此不会写文件，并会删除旧单元）。
    #[test]
    fn update_units_skipped_when_disabled() {
        assert!(
            update_unit_files("/opt/x/bin/vibe-anchor", false).is_empty(),
            "关闭自动更新时不应生成 update 单元"
        );
    }

    /// 专用持有单元：`_tmux-holder` 前台、KillMode=process（停 unit 不连坐 server）、
    /// Restart=always（持有者崩了自动补）、WantedBy=default.target、执行的是传入二进制。
    #[test]
    fn tmux_holder_service_has_safe_directives() {
        let svc = tmux_holder_service("/opt/x/bin/vibe-anchor");
        assert_eq!(TMUX_HOLDER_UNIT, "vibe-anchor-tmux.service");
        assert!(
            svc.contains("ExecStart=/opt/x/bin/vibe-anchor _tmux-holder"),
            "ExecStart 必须跑 _tmux-holder：{svc}"
        );
        assert!(svc.contains("Type=simple"), "持有者应常驻前台：{svc}");
        assert!(
            svc.contains("KillMode=process"),
            "必须是 KillMode=process，停 unit 时不能杀迁入 cgroup 的 server/pane：{svc}"
        );
        assert!(
            svc.contains("Restart=always"),
            "持有者意外退出要自动补起，避免 unit cgroup 被回收：{svc}"
        );
        assert!(svc.contains("WantedBy=default.target"));
        assert!(
            svc.contains("Environment=VIBE_ANCHOR_INTERNAL=1"),
            "持有者进程是内部进程，不应再触发自动更新 tick：{svc}"
        );
    }
}

#[cfg(test)]
mod red_t2 {
    //! RED：timer 周期必须来自配置（非写死 60s），service 必须跑自动安装模式的 tick。
    use super::*;

    #[test]
    fn timer_period_comes_from_config() {
        let units = update_unit_files_with_interval("/opt/x/bin/vibe-anchor", true, 6);
        let timer = &units[1].1;
        assert!(
            timer.contains("OnUnitActiveSec=21600s"),
            "interval_hours=6 时 timer 周期应为 21600s：{timer}"
        );
        assert!(!timer.contains("OnUnitActiveSec=60s"), "不应写死 60s");
        // 0 = 不做定时检查：周期兜底 24h（真正的「不检查」由 is_due 保证）
        let units = update_unit_files_with_interval("/opt/x/bin/vibe-anchor", true, 0);
        assert!(units[1].1.contains("OnUnitActiveSec=86400s"));
    }

    #[test]
    fn timer_period_follows_default_24h() {
        let units = update_unit_files_with_interval("/opt/x/bin/vibe-anchor", true, 24);
        let timer = &units[1].1;
        assert!(
            timer.contains("OnUnitActiveSec=86400s"),
            "默认 24h=86400s：{timer}"
        );
    }
}
