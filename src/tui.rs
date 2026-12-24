//! 交互 TUI：/dev/tty 原始模式 + ANSI 绘制。
//! 表格化列表（表头/对齐列/滚动/过滤）+ 选中会话预览 + 顶部状态统计 + 底部提示栏。
//! 按键：↑↓/jk 选择 · PgUp/PgDn 翻页 · g/G 首尾 · Enter 接管 · s 发 continue · h 切 hold/auto
//!       d 分离 · x 关闭(确认) · p 截图 · n 新建 · / 过滤 · Esc 清除过滤 · r 刷新 · q 退出

use std::fs::File;
use std::io::Write;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::commands::{self, Ctx, ListRow};
use crate::status::State;
use crate::term;
use crate::tmux;
use crate::util;

const REFRESH_MS: u64 = 700;

pub fn run(ctx: &mut Ctx) -> Result<(), String> {
    let mut tty = term::tty_file()?;
    loop {
        let raw = term::RawMode::enter()?;
        {
            let mut out = std::io::stdout();
            let _ = write!(out, "\x1b[?1049h\x1b[?25l");
            let _ = out.flush();
        }
        let action = inner(ctx, &mut tty);
        {
            let mut out = std::io::stdout();
            let _ = write!(out, "\x1b[?25h\x1b[?1049l");
            let _ = out.flush();
        }
        raw.restore();
        match action? {
            Action::Quit => return Ok(()),
            Action::Attach(name) => {
                let exe = std::env::current_exe().map_err(|e| format!("取可执行文件失败：{e}"))?;
                let _ = Command::new(exe).args(["attach", &name]).status();
            }
            Action::New(dir, launcher) => {
                let exe = std::env::current_exe().map_err(|e| format!("取可执行文件失败：{e}"))?;
                let _ = Command::new(exe)
                    .args(["new", &launcher, "--dir", &dir, "--no-attach"])
                    .status();
            }
        }
    }
}

enum Action {
    Quit,
    Attach(String),
    New(String, String),
}

struct UiState {
    selected: usize,
    offset: usize,
    filter: String,
    message: String,
    confirm_kill: Option<String>,
    rows: Vec<ListRow>,
    last_refresh: Option<Instant>,
    preview: Vec<String>,
    preview_for: String,
    preview_at: Option<Instant>,
}

impl UiState {
    fn new() -> Self {
        UiState {
            selected: 0,
            offset: 0,
            filter: String::new(),
            message: String::new(),
            confirm_kill: None,
            rows: Vec::new(),
            last_refresh: None,
            preview: Vec::new(),
            preview_for: String::new(),
            preview_at: None,
        }
    }
}

fn matches_filter(r: &ListRow, f: &str) -> bool {
    if f.is_empty() {
        return true;
    }
    let f = f.to_lowercase();
    r.session.to_lowercase().contains(&f)
        || r.dir.to_lowercase().contains(&f)
        || r.launcher.to_lowercase().contains(&f)
        || r.state.label().contains(&f)
}

fn inner(ctx: &mut Ctx, tty: &mut File) -> Result<Action, String> {
    let mut ui = UiState::new();

    loop {
        if ui
            .last_refresh
            .map(|t| t.elapsed() >= Duration::from_millis(REFRESH_MS))
            .unwrap_or(true)
        {
            ctx.registry = crate::store::Registry::load();
            let panes = ctx.tmux.list_panes();
            let managed: Vec<_> = panes.into_iter().filter(|p| p.is_managed()).collect();
            ui.rows = commands::build_rows(ctx, &managed);
            ui.last_refresh = Some(Instant::now());
        }
        let filtered: Vec<usize> = ui
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches_filter(r, &ui.filter))
            .map(|(i, _)| i)
            .collect();
        if filtered.is_empty() {
            ui.selected = 0;
        } else if ui.selected >= filtered.len() {
            ui.selected = filtered.len() - 1;
        }
        // 选中会话的预览（最多每 1s 刷新一次）
        let sel_row = filtered.get(ui.selected).and_then(|i| ui.rows.get(*i));
        if let Some(r) = sel_row {
            let need = ui.preview_for != r.session
                || ui
                    .preview_at
                    .map(|t| t.elapsed() >= Duration::from_secs(1))
                    .unwrap_or(true);
            if need {
                let screen = ctx.tmux.capture(&r.session).unwrap_or_default();
                let lines: Vec<String> = screen
                    .lines()
                    .map(|l| l.trim_end().to_string())
                    .filter(|l| !l.trim().is_empty())
                    .collect();
                let start = lines.len().saturating_sub(8);
                ui.preview = lines[start..].to_vec();
                ui.preview_for = r.session.clone();
                ui.preview_at = Some(Instant::now());
            }
        } else {
            ui.preview.clear();
            ui.preview_for.clear();
        }

        draw(&ui, &filtered)?;
        let Some(key) = term::read_key(tty, 250)? else {
            continue;
        };
        // 确认 kill 状态：只接受 y/其它
        if let Some(pending) = ui.confirm_kill.clone() {
            if key == "y" || key == "Y" {
                let _ = ctx.tmux.kill_session(&pending);
                let _ = std::fs::remove_file(crate::launch::run_script_path(&pending));
                ctx.registry.remove(&pending);
                let _ = ctx.registry.save();
                ui.message = format!("已关闭 {pending}");
                ui.last_refresh = None;
            } else {
                ui.message = format!("已取消关闭 {pending}");
            }
            ui.confirm_kill = None;
            continue;
        }
        match key.as_str() {
            "q" | "\x03" => return Ok(Action::Quit),
            "k" | "\x1b[A" => {
                ui.selected = ui.selected.saturating_sub(1);
            }
            "j" | "\x1b[B" => {
                if ui.selected + 1 < filtered.len() {
                    ui.selected += 1;
                }
            }
            "\x1b[5~" | "\x1b[6~" => {
                let page = 10usize;
                if key == "\x1b[5~" {
                    ui.selected = ui.selected.saturating_sub(page);
                } else {
                    ui.selected = (ui.selected + page).min(filtered.len().saturating_sub(1));
                }
            }
            "g" => ui.selected = 0,
            "G" => ui.selected = filtered.len().saturating_sub(1),
            "\r" | "\n" => {
                if let Some(r) = sel_row {
                    return Ok(Action::Attach(r.session.clone()));
                }
            }
            "s" => {
                if let Some(r) = sel_row {
                    let name = r.session.clone();
                    let _ = ctx.tmux.send_text(&name, "continue");
                    std::thread::sleep(Duration::from_millis(120));
                    let _ = ctx.tmux.send_enter(&name);
                    ui.message = format!("已发送 continue 到 {name}");
                }
            }
            "h" => {
                if let Some(r) = sel_row {
                    let name = r.session.clone();
                    let new = if r.mode == "auto" { "hold" } else { "auto" };
                    let _ = ctx.tmux.set_opt(&name, tmux::OPT_MODE, new);
                    if let Some(rec) = ctx.registry.get_mut(&name) {
                        rec.mode = new.into();
                        let _ = ctx.registry.save();
                    }
                    ui.message = format!("{name} -> {new}");
                    ui.last_refresh = None;
                }
            }
            "d" => {
                if let Some(r) = sel_row {
                    let name = r.session.clone();
                    let _ = ctx.tmux.run(&["detach-client", "-s", &name]);
                    ui.message = format!("已分离 {name}");
                    ui.last_refresh = None;
                }
            }
            "x" => {
                if let Some(r) = sel_row {
                    ui.confirm_kill = Some(r.session.clone());
                    ui.message = format!("确认关闭 {}？按 y 确认，其它键取消", r.session);
                }
            }
            "p" => {
                if let Some(r) = sel_row {
                    let name = r.session.clone();
                    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                    match Command::new(exe).args(["anchor", &name]).output() {
                        Ok(o) if o.status.success() => {
                            let p = String::from_utf8_lossy(&o.stdout);
                            ui.message = format!("已生成 PNG：{}", p.trim());
                        }
                        Ok(o) => {
                            let e = String::from_utf8_lossy(&o.stderr);
                            ui.message = format!("PNG 失败：{}", e.trim());
                        }
                        Err(e) => ui.message = format!("PNG 失败：{e}"),
                    }
                }
            }
            "n" => {
                let line = prompt_line(tty, "新建会话：<目录> [启动器]（Esc 取消）", &ui.filter)?;
                match line {
                    Some(l) if !l.trim().is_empty() => {
                        let mut parts = l.split_whitespace();
                        let dir = parts.next().unwrap_or(".").to_string();
                        let launcher = parts.next().unwrap_or("claude").to_string();
                        return Ok(Action::New(dir, launcher));
                    }
                    _ => ui.message = "已取消".into(),
                }
            }
            "/" => {
                let line = prompt_line(
                    tty,
                    "过滤（session/dir/launcher/state，Esc 取消）",
                    &ui.filter,
                )?;
                if let Some(l) = line {
                    ui.filter = l.trim().to_string();
                    ui.selected = 0;
                    ui.message = if ui.filter.is_empty() {
                        "已清除过滤".into()
                    } else {
                        format!("过滤：{}", ui.filter)
                    };
                }
            }
            "\x1b" => {
                if !ui.filter.is_empty() {
                    ui.filter.clear();
                    ui.selected = 0;
                    ui.message = "已清除过滤".into();
                }
            }
            "r" => {
                ui.last_refresh = None;
                ui.message.clear();
            }
            _ => {}
        }
    }
}

fn state_color(s: State) -> &'static str {
    match s {
        State::Working => "\x1b[33m",
        State::Idle => "\x1b[32m",
        State::Waiting => "\x1b[35m",
        State::Dead => "\x1b[31m",
        State::Unknown => "\x1b[90m",
    }
}

fn draw(ui: &UiState, filtered: &[usize]) -> Result<(), String> {
    let mut out = std::io::stdout();
    let (w, h) = term::size();
    let mut buf = String::new();
    buf.push_str("\x1b[H\x1b[2J");

    // 顶部：标题 + 状态统计 + 过滤
    let mut cnt = [0usize; 5];
    for r in &ui.rows {
        match r.state {
            State::Working => cnt[0] += 1,
            State::Idle => cnt[1] += 1,
            State::Waiting => cnt[2] += 1,
            State::Dead => cnt[3] += 1,
            State::Unknown => cnt[4] += 1,
        }
    }
    let title = format!(
        " vibe-anchor  共 {} 个会话  ● working {}  ● idle {}  ● waiting {}  ● dead {}",
        ui.rows.len(),
        cnt[0],
        cnt[1],
        cnt[2],
        cnt[3]
    );
    let mut title_line = title;
    if !ui.filter.is_empty() {
        title_line.push_str(&format!("  / {}", ui.filter));
    }
    buf.push_str(&format!(
        "\x1b[1m{}\x1b[0m\r\n",
        util::truncate_width(&title_line, w.saturating_sub(1))
    ));

    // 表格列宽（按终端宽自适应）
    let cols = [7usize, 10, 16, 4, 3, 7, 7, 7, 19];
    let fixed: usize = cols.iter().sum::<usize>() + cols.len() + 1;
    let sess_w = w.saturating_sub(fixed + 2).max(16);
    let header = format!(
        " {:<7} {:<10} {:<16} {:<4} {:<3} {:<7} {:<7} {:<7} {:<19} {:<sess_w$}",
        "STATE",
        "DETAIL",
        "LAUNCHER",
        "MODE",
        "ATT",
        "AGE",
        "DUR",
        "ACTIVE",
        "LAST",
        "SESSION",
        sess_w = sess_w
    );
    buf.push_str(&format!(
        "\x1b[7m{}\x1b[0m\r\n",
        util::truncate_width(&header, w.saturating_sub(1))
    ));

    // 布局：顶部 1 行 + 表头 1 行 + 底部提示 1 行 + 预览面板（有选中时 8 行）
    let preview_h = if filtered.is_empty() { 0 } else { 8 };
    let list_h = h.saturating_sub(1 + 1 + 1 + preview_h).max(1);

    // 滚动：保证选中项在可见窗口内
    let mut offset = ui.offset;
    if ui.selected < offset {
        offset = ui.selected;
    }
    if ui.selected >= offset + list_h {
        offset = ui.selected + 1 - list_h;
    }
    let offset = offset.min(filtered.len().saturating_sub(list_h));

    if filtered.is_empty() {
        if ui.rows.is_empty() {
            buf.push_str("  还没有锚定会话。按 n 新建一个。\r\n");
        } else {
            buf.push_str(&format!(
                "  没有匹配 `{}` 的会话（Esc 清除过滤）。\r\n",
                ui.filter
            ));
        }
    }
    for (vis, idx) in filtered.iter().enumerate().skip(offset).take(list_h) {
        let r = &ui.rows[*idx];
        let sel = vis == ui.selected;
        let att = if r.attached_count > 1 {
            format!("AT{}", r.attached_count)
        } else if r.attached {
            "AT".into()
        } else {
            "--".into()
        };
        let line = format!(
            " {:<7} {:<10} {:<16} {:<4} {:<3} {:<7} {:<7} {:<7} {:<19} {:<sess_w$}",
            util::truncate_width(r.state.label(), 7),
            util::truncate_width(&r.detail, 10),
            util::truncate_width(&r.launcher, 16),
            util::truncate_width(&r.mode, 4),
            util::truncate_width(&att, 3),
            util::truncate_width(&r.age, 7),
            util::truncate_width(&r.duration, 7),
            util::truncate_width(&r.active, 7),
            util::truncate_width(&r.last_active, 19),
            util::truncate_width(&r.session, sess_w),
            sess_w = sess_w
        );
        let line = util::truncate_width(&line, w.saturating_sub(1));
        if sel {
            buf.push_str(&format!("\x1b[7m{}\x1b[0m\r\n", line));
        } else {
            buf.push_str(&format!("{}{}\x1b[0m\r\n", state_color(r.state), line));
        }
    }

    // 预览面板：选中会话的最近几行屏幕 + 完整路径
    if let Some(idx) = filtered.get(ui.selected) {
        let r = &ui.rows[*idx];
        buf.push_str(&format!(
            "\x1b[2m{}\x1b[0m\r\n",
            util::truncate_width(
                &format!("── 预览 {}  ({}) ──", r.session, r.dir),
                w.saturating_sub(1)
            )
        ));
        let mut shown = 0usize;
        for l in ui
            .preview
            .iter()
            .rev()
            .take(preview_h.saturating_sub(1))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            buf.push_str(&format!(
                " {}\r\n",
                util::truncate_width(l, w.saturating_sub(2))
            ));
            shown += 1;
        }
        for _ in shown..preview_h.saturating_sub(1) {
            buf.push_str("\r\n");
        }
    }

    // 底部：消息 / 按键提示
    let hint = if let Some(p) = &ui.confirm_kill {
        format!("确认关闭 {p}？y 确认 · 其它键取消")
    } else if !ui.message.is_empty() {
        format!("{}  ·  q 退出 · / 过滤 · r 刷新", ui.message)
    } else {
        "↑↓/jk 选择 · PgUp/PgDn 翻页 · Enter 接管 · s continue · h hold/auto · d 分离 · x 关闭 · p 截图 · n 新建 · / 过滤 · q 退出".to_string()
    };
    buf.push_str(&format!(
        "\x1b[{};1H\x1b[2K\x1b[7m {}\x1b[0m",
        h,
        util::truncate_width(&hint, w.saturating_sub(2))
    ));
    out.write_all(buf.as_bytes())
        .map_err(|e| format!("写屏幕失败：{e}"))?;
    out.flush().map_err(|e| format!("flush 失败：{e}"))?;
    Ok(())
}

/// 底部单行输入。回车返回 Some，Esc 返回 None。
fn prompt_line(tty: &mut File, label: &str, initial: &str) -> Result<Option<String>, String> {
    let (w, h) = term::size();
    let mut buf = initial.to_string();
    loop {
        let mut out = std::io::stdout();
        let shown = format!("{label} {buf}");
        let _ = write!(
            out,
            "\x1b[{};1H\x1b[2K\x1b[7m {}\x1b[0m",
            h,
            util::truncate_width(&shown, w.saturating_sub(2))
        );
        let _ = out.flush();
        let Some(key) = term::read_key(tty, 500)? else {
            continue;
        };
        match key.as_str() {
            "\r" | "\n" => return Ok(Some(buf)),
            "\x1b" => return Ok(None),
            "\x7f" | "\x08" => {
                buf.pop();
            }
            "\x03" => return Ok(None),
            k if !k.is_empty() && k.chars().all(|c| !c.is_control()) => buf.push_str(k),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches() {
        let r = ListRow {
            state: State::Working,
            detail: "运行中".into(),
            launcher: "cc-opencode-001".into(),
            mode: "auto".into(),
            attached: false,
            attached_count: 0,
            age: "1m".into(),
            duration: "1m".into(),
            active: "1m".into(),
            last_active: "2026-12-24 00:00:00".into(),
            session: "va-foo-1".into(),
            dir: "/home/x/foo".into(),
            status_line: String::new(),
            pane_dead: false,
            dead_status: None,
            activity: 0,
        };
        assert!(matches_filter(&r, ""));
        assert!(matches_filter(&r, "foo"));
        assert!(matches_filter(&r, "OPENCODE"));
        assert!(matches_filter(&r, "working"));
        assert!(!matches_filter(&r, "zzz"));
    }
}
