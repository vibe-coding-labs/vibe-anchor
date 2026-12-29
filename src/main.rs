//! vibe-anchor：把 Claude Code 会话锚在 tmux 里，SSH 断了照常 7x24 跑，随时可接管。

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

fn main() {
    // 裸目标重写必须在 clap 解析之前：`vc <目标>` 等价于 `vc a <目标>`。
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let raw = cli::apply_shortcut(raw);
    let cli = cli::Cli::parse_from(cli::normalize_argv(raw));
    let code = commands::dispatch(cli);
    std::process::exit(code);
}
