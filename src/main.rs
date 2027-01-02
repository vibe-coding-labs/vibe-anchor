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
use serde_json::json;
use std::time::Instant;

/// 自动更新内部动作（查更新、自替换后刷新 install）会设这个变量；
/// 带它的进程不再触发检查，避免「tick → update → install → tick」的自激循环。
pub const INTERNAL_ENV: &str = "VIBE_ANCHOR_INTERNAL";

fn main() {
    // 裸目标重写必须在 clap 解析之前：`vc <目标>` 等价于 `vc a <目标>`。
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    install_panic_hook();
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
    let sub = subcommand_label(&cli);
    let started = Instant::now();
    let outcome = commands::dispatch_with_error(cli);
    let (code, error) = match outcome {
        Ok(code) => (code, String::new()),
        Err(err) => (1, err),
    };
    // 运行记录：每次 CLI 分发都留一条 cmd 事件（短命命令的耗时与失败原因都在这里）。
    // `_tmux-holder` 是常驻占位进程，不会返回，记录不到也无妨；clap 解析失败在
    // dispatch 之前（走 panic hook/clap 自己的错误输出），不属于命令分发。
    let duration_ms = started.elapsed().as_millis() as u64;
    let err_note = if code != 0 && error.is_empty() {
        "命令以非 0 状态退出"
    } else {
        error.as_str()
    };
    record_cmd_event(&sub, code, duration_ms, err_note);
    std::process::exit(code);
}

/// 记录一条 cmd 事件；写失败静默忽略（不影响主流程退出码）。
fn record_cmd_event(sub: &str, code: i32, duration_ms: u64, error: &str) {
    let session = events::current_session_env();
    let detail = if error.is_empty() {
        format!("{sub} exit={code} ({duration_ms}ms)")
    } else {
        format!("{sub} exit={code} ({duration_ms}ms)：{error}")
    };
    events::log_with(
        "cmd",
        &session,
        &detail,
        json!({
            "sub": sub,
            "exit_code": code,
            "duration_ms": duration_ms,
            "error": error,
        }),
    );
}

/// 从已解析的 Cli 提取子命令名（clap 的主名，如 list / attach / update）；无子命令为 "tui"。
fn subcommand_label(cli: &cli::Cli) -> String {
    match &cli.command {
        None => "tui".to_string(),
        Some(c) => cli_command_name(c).to_string(),
    }
}

/// 把 Command 枚举映射为 CLI 子命令名。新增子命令时记得在这里补一行
/// （`cli::tests::subcommand_labels_cover_all_commands` 会用 Debug 兜底回归提醒）。
fn cli_command_name(cmd: &cli::Command) -> &'static str {
    use cli::Command::*;
    match cmd {
        List(_) => "list",
        Global(_) => "global",
        Start(_) => "start",
        New(_) => "new",
        Attach(_) => "attach",
        Release(_) => "release",
        Detach(_) => "detach",
        Send(_) => "send",
        Capture(_) => "capture",
        Anchor(_) => "anchor",
        Run(_) => "run",
        Restart(_) => "restart",
        Switch(_) => "switch",
        Kill(_) => "kill",
        Prompt(_) => "prompt",
        Ensure(_) => "ensure",
        Rename(_) => "rename",
        Install(_) => "install",
        Autostart(_) => "autostart",
        Recover => "recover",
        Reconcile(_) => "reconcile",
        Keep(_) => "keep",
        Prune(_) => "prune",
        Goal(_) => "goal",
        Doctor(_) => "doctor",
        Events(_) => "events",
        BugReport(_) => "bug-report",
        Config => "config",
        Update(_) => "update",
        View(_) => "_view",
        ViewCleanup(_) => "_view-cleanup",
        Rescue(_) => "_rescue",
        Tick => "_tick",
        TmuxHolder => "_tmux-holder",
        Panic => "_panic",
    }
}

/// 安装 panic hook：在默认的 stderr panic 输出之后，把一条 panic 事件写入 events.log，
/// 供事后按日志定位崩溃点（message / location / thread）。钩子内不做额外分配与 IO 以外的
/// 危险动作，写日志失败静默忽略，绝不在钩子里再次 panic。
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        record_panic_event(info);
    }));
}

/// 从 PanicHookInfo 提取 message/location/thread 并写一条 event=panic 记录。
fn record_panic_event(info: &std::panic::PanicHookInfo<'_>) {
    let (message, location, thread) = panic_summary(info);
    let detail = format!("panic：{message} @ {location}");
    events::log_with(
        "panic",
        &events::current_session_env(),
        &detail,
        json!({
            "message": message,
            "location": location,
            "thread": thread,
        }),
    );
}

/// 把 PanicHookInfo 归结为纯字符串（便于单测）：优先取 &str / String payload。
pub fn panic_summary(info: &std::panic::PanicHookInfo<'_>) -> (String, String, String) {
    let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "（未知 panic payload）".to_string()
    };
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "（未知位置）".to_string());
    let thread = std::thread::current()
        .name()
        .map(str::to_string)
        .unwrap_or_else(|| "<unnamed>".to_string());
    (message, location, thread)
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
