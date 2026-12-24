//! 交互 TUI：/dev/tty 原始模式 + ANSI 绘制。
//! 不依赖 crossterm/ratatui；按键 j/k/↑↓ 选择，Enter 接管（退出 TUI 后 attach），
//! a 新建会话，s 发 continue，h 切换 hold/auto，p 渲染 PNG，r 刷新，q 退出。

use std::fs::File;
use std::io::Write;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::commands::{self, Ctx, ListRow};
use crate::status::State;
use crate::term;
use crate::tmux;
use crate::util::{self, now_secs};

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
                // 在 restore 后的正常终端里 attach（子进程继承 stdio）；
                // attach 命令自己负责把 mode 切到 hold 并在退出后恢复。
                let exe = std::env::current_exe().map_err(|e| format!("取可执行文件失败：{e}"))?;
                let st = Command::new(exe)
                    .args(["attach", &name])
                    .status()
                    .map_err(|e| format!("启动 attach 失败：{e}"))?;
                let _ = st;
                // 循环回去重新进入 TUI
            }
            Action::New(dir, launcher) => {
                let exe = std::env::current_exe().map_err(|e| format!("取可执行文件失败：{e}"))?;
                let _ = Command::new(exe)
                    .args(["new", &launcher, "--dir", &dir, "--no-attach"])
                    .status();
            }
            Action::Start(dir, launcher) => {
                let exe = std::env::current_exe().map_err(|e| format!("取可执行文件失败：{e}"))?;
                let _ = Command::new(exe)
                    .args([
                        "start",
                        "--dir",
                        &dir,
                        "--launcher",
                        &launcher,
                        "--no-attach",
                    ])
                    .status();
                // 回到 TUI
            }
        }
    }
}

enum Action {
    Quit,
    Attach(String),
    Start(String, String),
    New(String, String),
}

fn inner(ctx: &mut Ctx, tty: &mut File) -> Result<Action, String> {
    let mut selected: usize = 0;
    let mut message = String::new();
    let mut rows: Vec<ListRow> = Vec::new();
    let mut last_refresh: Option<Instant> = None;

    loop {
        if last_refresh
            .map(|t| t.elapsed() >= Duration::from_millis(REFRESH_MS))
            .unwrap_or(true)
        {
            ctx.registry = crate::store::Registry::load();
            let panes = ctx.tmux.list_panes();
            let managed: Vec<_> = panes.into_iter().filter(|p| p.is_managed()).collect();
            rows = commands::build_rows(ctx, &managed);
            if rows.is_empty() {
                selected = 0;
            } else if selected >= rows.len() {
                selected = rows.len() - 1;
            }
            last_refresh = Some(Instant::now());
        }
        draw(&rows, selected, &message)?;
        let Some(key) = term::read_key(tty, 250)? else {
            continue;
        };
        match key.as_str() {
            "q" | "\x03" => return Ok(Action::Quit),
            "k" | "\x1b[A" => {
                selected = selected.saturating_sub(1);
            }
            "j" | "\x1b[B" => {
                if selected + 1 < rows.len() {
                    selected += 1;
                }
            }
            "\r" | "\n" => {
                if let Some(r) = rows.get(selected) {
                    return Ok(Action::Attach(r.session.clone()));
                }
            }
            "s" => {
                if let Some(r) = rows.get(selected) {
                    let name = r.session.clone();
                    let _ = ctx.tmux.send_text(&name, "continue");
                    std::thread::sleep(Duration::from_millis(120));
                    let _ = ctx.tmux.send_enter(&name);
                    message = format!("已发送 continue 到 {name}");
                }
            }
            "h" => {
                if let Some(r) = rows.get(selected) {
                    let name = r.session.clone();
                    let new = if r.mode == "auto" { "hold" } else { "auto" };
                    let _ = ctx.tmux.set_opt(&name, tmux::OPT_MODE, new);
                    if let Some(rec) = ctx.registry.get_mut(&name) {
                        rec.mode = new.into();
                        let _ = ctx.registry.save();
                    }
                    message = format!("{name} -> {new}");
                    last_refresh = None;
                }
            }
            "p" => {
                if let Some(r) = rows.get(selected) {
                    let name = r.session.clone();
                    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                    match Command::new(exe).args(["anchor", &name]).output() {
                        Ok(o) if o.status.success() => {
                            let p = String::from_utf8_lossy(&o.stdout);
                            message = format!("已生成 PNG：{}", p.trim());
                        }
                        Ok(o) => {
                            let e = String::from_utf8_lossy(&o.stderr);
                            message = format!("PNG 失败：{}", e.trim());
                        }
                        Err(e) => message = format!("PNG 失败：{e}"),
                    }
                }
            }
            "n" => {
                let line = prompt_line(tty, "新建会话：<目录> [启动器]（Esc 取消）")?;
                match line {
                    Some(l) if !l.trim().is_empty() => {
                        let mut parts = l.split_whitespace();
                        let dir = parts.next().unwrap_or(".").to_string();
                        let launcher = parts.next().unwrap_or("claude").to_string();
                        let _ = ctx;
                        return Ok(Action::New(dir, launcher));
                    }
                    _ => message = "已取消".into(),
                }
            }
            "a" => {
                // 底部输入一行：目录 [启动器]
                let dir_prompt = prompt_line(
                    tty,
                    "新建会话：目录（可带启动器，如 /path cc-opencode；Esc 取消）",
                )?;
                match dir_prompt {
                    Some(line) if !line.trim().is_empty() => {
                        let mut parts = line.split_whitespace();
                        let dir = parts.next().unwrap_or("").to_string();
                        let launcher = parts.next().unwrap_or("claude").to_string();
                        return Ok(Action::Start(dir, launcher));
                    }
                    _ => {
                        message = "已取消".into();
                    }
                }
            }
            "r" => {
                last_refresh = None;
                message.clear();
            }
            _ => {}
        }
    }
}

fn draw(rows: &[ListRow], selected: usize, message: &str) -> Result<(), String> {
    let mut out = std::io::stdout();
    let (w, h) = term::size();
    let mut buf = String::new();
    buf.push_str("\x1b[H\x1b[2J");
    buf.push_str(
        "\x1b[1m vibe-anchor\x1b[0m   ↑↓/jk 选择 · Enter 接管 · n 新建 · p 截图 · s 发 continue · h 切 hold/auto · p 出图 · r 刷新 · q 退出\r\n\r\n",
    );
    if rows.is_empty() {
        buf.push_str("  还没有锚定会话。按 a 新建一个。\r\n");
    }
    // 行预算：表头 2 行 + 底部状态 1 行；每个会话占 1 行头 + 若干行 DIR（完整路径按整行宽度折行）。
    let avail = h.saturating_sub(4);
    let mut used = 0usize;
    let dir_width = w.saturating_sub(6).max(24);
    for (i, r) in rows.iter().enumerate() {
        let dir_lines = util::wrap_width(&r.dir, dir_width);
        let remain_rows = avail.saturating_sub(used);
        if i != selected && remain_rows <= 0 {
            break;
        }
        // 非选中项最多展示 2 行目录，避免窄屏挤掉其它会话；选中项永远展示完整路径
        let show_dir: Vec<String> = if i == selected {
            dir_lines
        } else {
            dir_lines
                .into_iter()
                .take(remain_rows.max(1).min(2))
                .collect()
        };
        let marker = if i == selected { "▌" } else { " " };
        let state_s = r.state.label();
        let head = format!(
            "{marker} {state_s:7} {}  {:<14} {:<5} {:<4} {}",
            util::truncate_width(&r.detail, 12),
            util::truncate_width(&r.launcher, 14),
            r.mode,
            if r.attached { "AT" } else { "--" },
            util::truncate_width(&r.session, 36),
        );
        let color = match r.state {
            State::Working => "\x1b[33m",
            State::Idle => "\x1b[32m",
            State::Waiting => "\x1b[35m",
            State::Dead => "\x1b[31m",
            State::Unknown => "\x1b[90m",
        };
        let head = util::truncate_width(&head, w.saturating_sub(1));
        if i == selected {
            buf.push_str(&format!("\x1b[7m{}\x1b[0m\r\n", head));
        } else {
            buf.push_str(&format!("{color}{}\x1b[0m\r\n", head));
        }
        used += 1;
        for dl in &show_dir {
            let line = format!("    {}", dl);
            let line = util::truncate_width(&line, w.saturating_sub(1));
            if i == selected {
                buf.push_str(&format!("\x1b[7m{}\x1b[0m\r\n", line));
            } else {
                buf.push_str(&format!("{color}{}\x1b[0m\r\n", line));
            }
            used += 1;
        }
    }
    let status = if message.is_empty() {
        format!("{} 个会话 · {}", rows.len(), util::fmt_time(now_secs()))
    } else {
        format!("{message} · {}", util::fmt_time(now_secs()))
    };
    buf.push_str(&format!(
        "\x1b[{};1H\x1b[2K\x1b[7m {}\x1b[0m",
        h,
        util::truncate_width(&status, w.saturating_sub(2))
    ));
    out.write_all(buf.as_bytes())
        .map_err(|e| format!("写屏幕失败：{e}"))?;
    out.flush().map_err(|e| format!("flush 失败：{e}"))?;
    Ok(())
}

/// 底部单行输入。回车返回 Some，Esc 返回 None。
fn prompt_line(tty: &mut File, label: &str) -> Result<Option<String>, String> {
    let (w, h) = term::size();
    let mut buf = String::new();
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
            k if k.len() == 1 && !k.chars().next().unwrap().is_control() => buf.push_str(k),
            _ => {}
        }
    }
}
