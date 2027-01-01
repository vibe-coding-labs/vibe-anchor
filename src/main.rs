//! vibe-anchor：把 Claude Code 会话锚在 tmux 里，SSH 断了照常 7x24 跑，随时可接管。

mod auto_update;
mod cli;
mod commands;
mod config;
mod events;
mod launch;
mod output;
mod status;
mod store;
mod templates;
mod term;
mod tmux;
mod tui;
mod update;
mod util;

use clap::Parser;

/// 自动更新内部动作（查更新、自替换后刷新 install）会设这个变量；
/// 带它的进程不再触发检查，避免「tick → update → install → tick」的自激循环。
pub const INTERNAL_ENV: &str = "VIBE_ANCHOR_INTERNAL";

fn main() {
    // 裸目标重写必须在 clap 解析之前：`vc <目标>` 等价于 `vc a <目标>`。
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if std::env::var_os(INTERNAL_ENV).is_none() {
        // 自动更新：到期才后台拉起 `vc _tick`（独立进程、输出丢弃），
        // 绝不在用户命令路径上等网络；未到期/开关关闭零 IO。
        // 用户手动敲 `vc up` 时跳过（用户已经在更新，不必再查）；
        // `_tick` 自己也不再拉起（它就是那条后台进程）。
        let cfg_check =
            !is_manual_update(&raw) && !is_internal_tick(&raw) && !is_internal_tmux_holder(&raw);
        if cfg_check && let Ok(cfg) = config::Config::load() {
            auto_update::spawn_background_if_due(&cfg.update);
        }
    }
    let raw = cli::apply_shortcut(raw);
    let cli = cli::Cli::parse_from(cli::normalize_argv(raw));
    let code = commands::dispatch(cli);
    std::process::exit(code);
}

/// 参数里是否已是手动更新（`update` / `up`），这类命令自己就会请求 API。
fn is_manual_update(raw: &[std::ffi::OsString]) -> bool {
    first_subcommand(raw).is_some_and(|s| matches!(s.to_string_lossy().as_ref(), "update" | "up"))
}

/// 是否是内部 `_tick`（它由 CLI 启动或 timer 拉起，自己不再派生后台 tick）。
fn is_internal_tick(raw: &[std::ffi::OsString]) -> bool {
    first_subcommand(raw).is_some_and(|s| s == "_tick")
}

/// 是否是内部 `_tmux-holder` 常驻占位进程（后台长活，不触发自动更新检查）。
fn is_internal_tmux_holder(raw: &[std::ffi::OsString]) -> bool {
    first_subcommand(raw).is_some_and(|s| s == "_tmux-holder")
}

/// 跳过前导全局参数，返回第一个位置参数（子命令名）。
fn first_subcommand(raw: &[std::ffi::OsString]) -> Option<std::ffi::OsString> {
    raw.iter()
        .skip(1)
        .find(|a| !a.to_string_lossy().starts_with('-'))
        .cloned()
}
