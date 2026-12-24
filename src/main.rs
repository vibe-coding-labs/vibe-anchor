//! vibe-anchor：把 Claude Code 会话锚在 tmux 里，SSH 断了照常 7x24 跑，随时可接管。

mod cli;
mod commands;
mod config;
mod goal;
mod launch;
mod output;
mod status;
mod store;
mod templates;
mod term;
mod tmux;
mod tui;
mod util;

use clap::Parser;

fn main() {
    let cli = cli::Cli::parse();
    let code = commands::dispatch(cli);
    std::process::exit(code);
}
