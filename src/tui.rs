//! 交互 TUI：/dev/tty 原始模式 + ANSI 绘制。
//! 两种视图：行视图（平铺表格）与树形视图（按目录层级分组，目录可折叠/展开），`v` 切换。
//! 表格化列表（表头/对齐列/滚动/过滤）+ 选中会话预览 + 顶部状态统计 + 底部提示栏。
//! 按键：↑↓/jk 选择 · PgUp/PgDn 翻页 · g/G 首尾 · v 切换行/树视图 · ←→/Space 折叠展开（树）· z 全部折叠/展开
//!       Enter 接管 · s 发 continue · h 切 hold/auto · d 分离 · x 关闭(确认) · p 截图 · n 新建
//!       / 过滤 · Esc 清除过滤 · r 刷新 · q 退出

use std::collections::{BTreeMap, HashSet};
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Row,
    Tree,
}

impl ViewMode {
    fn label(self) -> &'static str {
        match self {
            ViewMode::Row => "行视图",
            ViewMode::Tree => "树形视图",
        }
    }
}

/// 当前视图里的一行可选条目。
#[derive(Clone)]
enum Item {
    /// 会话（`row` 是 ui.rows 的下标）
    Session { row: usize, depth: usize },
    /// 目录节点（树形视图）
    Dir {
        path: String,
        name: String,
        depth: usize,
        count: usize,
        collapsed: bool,
    },
}

impl Item {
    fn key(&self, rows: &[ListRow]) -> String {
        match self {
            Item::Session { row, .. } => format!("s:{}", rows[*row].session),
            Item::Dir { path, .. } => format!("d:{path}"),
        }
    }
}

struct UiState {
    view: ViewMode,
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
    /// 树形视图里折叠的目录（完整路径）
    collapsed: HashSet<String>,
    /// 刷新后按 key 恢复选中项（避免 700ms 刷新时选中项跳走）
    sel_key: Option<String>,
    /// 本轮刚刷新过数据：需要按 sel_key 恢复选中项
    pending_restore: bool,
}

impl UiState {
    fn new() -> Self {
        UiState {
            view: ViewMode::Row,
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
            collapsed: HashSet::new(),
            sel_key: None,
            pending_restore: false,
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

// ---------------------------------------------------------------------------
// 树形视图：按目录层级分组
// ---------------------------------------------------------------------------

#[derive(Default)]
struct TreeNode {
    children: BTreeMap<String, TreeNode>,
    /// 该目录直接挂的会话（ui.rows 下标）
    sessions: Vec<usize>,
}

impl TreeNode {
    fn count(&self) -> usize {
        self.sessions.len() + self.children.values().map(|c| c.count()).sum::<usize>()
    }
}

fn build_tree(rows: &[ListRow], filtered: &[usize]) -> TreeNode {
    let mut root = TreeNode::default();
    for &i in filtered {
        let parts: Vec<&str> = rows[i]
            .dir
            .trim_start_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        let mut cur = &mut root;
        for p in parts {
            cur = cur.children.entry(p.to_string()).or_default();
        }
        cur.sessions.push(i);
    }
    root
}

fn join_path(path: &str, name: &str) -> String {
    if path == "/" {
        format!("/{name}")
    } else {
        format!("{path}/{name}")
    }
}

fn join_name(name: &str, child: &str) -> String {
    if name == "/" {
        format!("/{child}")
    } else {
        format!("{name}/{child}")
    }
}

/// 展开树节点。**单链目录合并**：当前目录没有直接会话、只有一个子目录、且自身未折叠时，
/// 与子目录合并成一行（如 `/tmp/va5proj/sub/a/`），把屏幕高度留给会话。
fn flatten_tree(
    node: &TreeNode,
    path: &str,
    name: &str,
    depth: usize,
    collapsed: &HashSet<String>,
    out: &mut Vec<Item>,
) {
    let mut cur_node = node;
    let mut cur_path = path.to_string();
    let mut cur_name = name.to_string();
    let mut is_collapsed = collapsed.contains(&cur_path);
    while !is_collapsed && cur_node.sessions.is_empty() && cur_node.children.len() == 1 {
        let (cname, child) = cur_node.children.iter().next().unwrap();
        cur_path = join_path(&cur_path, cname);
        cur_name = join_name(&cur_name, cname);
        cur_node = child;
        is_collapsed = collapsed.contains(&cur_path);
    }
    out.push(Item::Dir {
        path: cur_path.clone(),
        name: cur_name,
        depth,
        count: cur_node.count(),
        collapsed: is_collapsed,
    });
    if is_collapsed {
        return;
    }
    for (cname, child) in &cur_node.children {
        let cpath = join_path(&cur_path, cname);
        flatten_tree(child, &cpath, cname, depth + 1, collapsed, out);
    }
    for &i in &cur_node.sessions {
        out.push(Item::Session {
            row: i,
            depth: depth + 1,
        });
    }
}

fn build_items(ui: &UiState, filtered: &[usize]) -> Vec<Item> {
    match ui.view {
        ViewMode::Row => filtered
            .iter()
            .map(|&i| Item::Session { row: i, depth: 0 })
            .collect(),
        ViewMode::Tree => {
            if filtered.is_empty() {
                return Vec::new();
            }
            let root = build_tree(&ui.rows, filtered);
            let mut out = Vec::new();
            flatten_tree(&root, "/", "/", 0, &ui.collapsed, &mut out);
            out
        }
    }
}

/// 列表可见行数（顶部标题 1 + 表头 1 + 底部提示 1 + 预览面板 8）。
fn list_height(h: usize, has_rows: bool) -> usize {
    let preview_h = if has_rows { 8 } else { 0 };
    h.saturating_sub(1 + 1 + 1 + preview_h).max(1)
}

fn inner(ctx: &mut Ctx, tty: &mut File) -> Result<Action, String> {
    let mut ui = UiState::new();

    loop {
        // 会话多时放慢刷新（每次刷新要抓所有 pane 的屏幕）
        let refresh_ms = if ui.rows.len() > 150 {
            2500
        } else if ui.rows.len() > 60 {
            1500
        } else {
            REFRESH_MS
        };
        if ui
            .last_refresh
            .map(|t| t.elapsed() >= Duration::from_millis(refresh_ms))
            .unwrap_or(true)
        {
            ctx.registry = crate::store::Registry::load();
            let panes = ctx.tmux.list_panes();
            let managed: Vec<_> = panes.into_iter().filter(|p| p.is_managed()).collect();
            ui.rows = commands::build_rows(ctx, &managed);
            ui.last_refresh = Some(Instant::now());
            ui.pending_restore = true;
        }
        let filtered: Vec<usize> = ui
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches_filter(r, &ui.filter))
            .map(|(i, _)| i)
            .collect();
        let items = build_items(&ui, &filtered);
        // 刷新后按 key 恢复选中项（会话按 session 名、目录按路径）；只在刚刷新时恢复一次，
        // 否则用户刚按 PgDn/G 移动的选中项会被旧 key 拉回去。
        if ui.pending_restore {
            ui.pending_restore = false;
            if let Some(k) = &ui.sel_key {
                if let Some(pos) = items.iter().position(|it| it.key(&ui.rows) == *k) {
                    ui.selected = pos;
                }
            }
        }
        if items.is_empty() {
            ui.selected = 0;
        } else if ui.selected >= items.len() {
            ui.selected = items.len() - 1;
        }
        let sel_item = items.get(ui.selected).cloned();
        let sel_row: Option<&ListRow> = match &sel_item {
            Some(Item::Session { row, .. }) => ui.rows.get(*row),
            _ => None,
        };
        // 选中会话的预览（最多每 1s 刷新一次）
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

        draw(&ui, &items)?;
        let Some(key) = term::read_key(tty, 250)? else {
            continue;
        };
        // 确认 kill 状态：只接受 y/其它
        if let Some(pending) = ui.confirm_kill.clone() {
            if key == "y" || key == "Y" {
                let _ = ctx.tmux.kill_session(&pending);
                let _ = std::fs::remove_file(crate::launch::run_script_path(&pending));
                let _ = crate::store::Registry::update(|reg| reg.remove(&pending));
                ctx.registry = crate::store::Registry::load();
                ui.message = format!("已关闭 {pending}");
                ui.last_refresh = None;
            } else {
                ui.message = format!("已取消关闭 {pending}");
            }
            ui.confirm_kill = None;
            continue;
        }
        let (_, term_h) = term::size();
        let page = list_height(term_h, !items.is_empty());
        // 切换视图/过滤/折叠全部时选中项归零，不能被旧 items 的 sel_key 覆盖
        let mut reset_sel_key = false;
        match key.as_str() {
            "q" | "\x03" => return Ok(Action::Quit),
            "v" => {
                ui.view = match ui.view {
                    ViewMode::Row => ViewMode::Tree,
                    ViewMode::Tree => ViewMode::Row,
                };
                ui.selected = 0;
                ui.offset = 0;
                ui.sel_key = None;
                ui.pending_restore = false;
                reset_sel_key = true;
                ui.message = format!("切换到{}", ui.view.label());
            }
            "k" | "\x1b[A" => {
                ui.selected = ui.selected.saturating_sub(1);
            }
            "j" | "\x1b[B" => {
                if ui.selected + 1 < items.len() {
                    ui.selected += 1;
                }
            }
            "\x1b[5~" | "\x1b[6~" => {
                if key == "\x1b[5~" {
                    ui.selected = ui.selected.saturating_sub(page);
                } else {
                    ui.selected = (ui.selected + page).min(items.len().saturating_sub(1));
                }
            }
            "g" => ui.selected = 0,
            "G" => ui.selected = items.len().saturating_sub(1),
            // 树形视图：← 折叠（已折叠/会话则跳到父目录），→ 展开（已展开则进第一个子项）
            "\x1b[D" => {
                if ui.view == ViewMode::Tree {
                    if let Some(Item::Dir {
                        path, collapsed, ..
                    }) = sel_item.clone()
                    {
                        if !collapsed {
                            ui.collapsed.insert(path);
                            ui.message = "已折叠".into();
                        } else if let Some(parent) = parent_path(&path) {
                            if let Some(pos) = items.iter().position(|it| match it {
                                Item::Dir { path: p, .. } => *p == parent,
                                _ => false,
                            }) {
                                ui.selected = pos;
                            }
                        }
                    } else if let Some(Item::Session { depth, .. }) = sel_item.clone() {
                        if depth > 0 {
                            // 跳到所属目录节点
                            if let Some(Item::Dir { path, .. }) = items
                                .iter()
                                .take(ui.selected)
                                .rev()
                                .find(|it| matches!(it, Item::Dir { .. }))
                            {
                                let p = path.clone();
                                if let Some(pos) = items.iter().position(|it| match it {
                                    Item::Dir { path, .. } => *path == p,
                                    _ => false,
                                }) {
                                    ui.selected = pos;
                                }
                            }
                        }
                    }
                }
            }
            "\x1b[C" => {
                if ui.view == ViewMode::Tree {
                    if let Some(Item::Dir {
                        path, collapsed, ..
                    }) = sel_item.clone()
                    {
                        if collapsed {
                            ui.collapsed.remove(&path);
                            ui.message = "已展开".into();
                        } else if ui.selected + 1 < items.len() {
                            // 进第一个子项
                            ui.selected += 1;
                        }
                    }
                }
            }
            " " => {
                if let Some(Item::Dir { path, .. }) = sel_item.clone() {
                    if !ui.collapsed.remove(&path) {
                        ui.collapsed.insert(path);
                    }
                } else if let Some(r) = sel_row {
                    return Ok(Action::Attach(r.session.clone()));
                }
            }
            "z" => {
                if ui.view == ViewMode::Tree {
                    if ui.collapsed.is_empty() {
                        // 全部折叠：只留根节点展开，折叠所有子目录
                        let root = build_tree(&ui.rows, &filtered);
                        for (name, child) in &root.children {
                            collect_dirs(child, &format!("/{name}"), &mut ui.collapsed);
                        }
                        ui.message = "已折叠全部目录".into();
                    } else {
                        ui.collapsed.clear();
                        ui.message = "已展开全部目录".into();
                    }
                    ui.selected = 0;
                    ui.sel_key = None;
                    ui.pending_restore = false;
                    reset_sel_key = true;
                }
            }
            "\r" | "\n" => match &sel_item {
                Some(Item::Dir { path, .. }) => {
                    if !ui.collapsed.remove(path) {
                        ui.collapsed.insert(path.clone());
                    }
                }
                Some(Item::Session { .. }) => {
                    if let Some(r) = sel_row {
                        return Ok(Action::Attach(r.session.clone()));
                    }
                }
                None => {}
            },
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
                    let _ = crate::store::Registry::update(|reg| {
                        if let Some(rec) = reg.get_mut(&name) {
                            rec.mode = new.into();
                        }
                    });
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
                } else if matches!(sel_item, Some(Item::Dir { .. })) {
                    ui.message = "目录节点不能直接关闭：选中里面的会话再按 x".into();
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
                    ui.sel_key = None;
                    ui.pending_restore = false;
                    reset_sel_key = true;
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
                    ui.sel_key = None;
                    ui.pending_restore = false;
                    reset_sel_key = true;
                    ui.message = "已清除过滤".into();
                }
            }
            "r" => {
                ui.last_refresh = None;
                ui.message.clear();
            }
            _ => {}
        }
        // 记录当前选中项，供下一次刷新后恢复（视图/过滤切换时已重置，不覆盖）
        if !reset_sel_key {
            ui.sel_key = items.get(ui.selected).map(|it| it.key(&ui.rows));
        }
    }
}

fn parent_path(path: &str) -> Option<String> {
    if path == "/" {
        return None;
    }
    match path.rfind('/') {
        Some(0) => Some("/".into()),
        Some(i) => Some(path[..i].to_string()),
        None => None,
    }
}

fn collect_dirs(node: &TreeNode, path: &str, out: &mut HashSet<String>) {
    for (name, child) in &node.children {
        let cpath = if path == "/" {
            format!("/{name}")
        } else {
            format!("{path}/{name}")
        };
        out.insert(cpath.clone());
        collect_dirs(child, &cpath, out);
    }
}

fn state_color(s: State) -> &'static str {
    match s {
        State::Working => "\x1b[33m",
        State::Retrying => "\x1b[36m",
        State::Idle => "\x1b[32m",
        State::Waiting => "\x1b[35m",
        State::Dead => "\x1b[31m",
        State::Unknown => "\x1b[90m",
    }
}

fn draw(ui: &UiState, items: &[Item]) -> Result<(), String> {
    let mut out = std::io::stdout();
    let (w, h) = term::size();
    let mut buf = String::new();
    buf.push_str("\x1b[H\x1b[2J");

    // 顶部：标题 + 状态统计 + 过滤
    let mut cnt = [0usize; 6];
    for r in &ui.rows {
        match r.state {
            State::Working => cnt[0] += 1,
            State::Idle => cnt[1] += 1,
            State::Waiting => cnt[2] += 1,
            State::Dead => cnt[3] += 1,
            State::Retrying => cnt[4] += 1,
            State::Unknown => cnt[5] += 1,
        }
    }
    let mut title_line = format!(
        " vibe-anchor  共 {} 个会话  ● working {}  ● idle {}  ● waiting {}  ● retrying {}  ● dead {}  [{}]",
        ui.rows.len(),
        cnt[0],
        cnt[1],
        cnt[2],
        cnt[4],
        cnt[3],
        ui.view.label()
    );
    if !ui.filter.is_empty() {
        title_line.push_str(&format!("  / {}", ui.filter));
    }

    // 布局：顶部 1 行 + 表头 1 行 + 底部提示 1 行 + 预览面板（有选中会话时 8 行）
    let has_sel_session = matches!(items.get(ui.selected), Some(Item::Session { .. }));
    let preview_h = if has_sel_session { 8 } else { 0 };
    let list_h = h.saturating_sub(1 + 1 + 1 + preview_h).max(1);

    // 滚动：保证选中项在可见窗口内
    let mut offset = ui.offset;
    if ui.selected < offset {
        offset = ui.selected;
    }
    if ui.selected >= offset + list_h {
        offset = ui.selected + 1 - list_h;
    }
    let offset = offset.min(items.len().saturating_sub(list_h));

    // 位置指示 [start-end/total]
    if !items.is_empty() {
        let end = (offset + list_h).min(items.len());
        title_line.push_str(&format!("  [{}-{}/{}]", offset + 1, end, items.len()));
    }
    buf.push_str(&format!(
        "\x1b[1m{}\x1b[0m\r\n",
        util::truncate_width(&title_line, w.saturating_sub(1))
    ));

    // 表头（行视图：表格列；树形视图：层级说明）
    if ui.view == ViewMode::Row {
        let cols = [7usize, 10, 16, 4, 3, 12, 12, 16, 16];
        let fixed: usize = cols.iter().sum::<usize>() + cols.len() + 1;
        let sess_w = w.saturating_sub(fixed + 2).max(16);
        let header = format!(
            " {:<7} {:<10} {:<16} {:<4} {:<3} {:<12} {:<12} {:<16} {:<16} {:<sess_w$}",
            "STATE",
            "DETAIL",
            "LAUNCHER",
            "MODE",
            "ATT",
            "IDLE",
            "UPTIME",
            "ACTIVE",
            "LAST",
            "SESSION",
            sess_w = sess_w
        );
        buf.push_str(&format!(
            "\x1b[7m{}\x1b[0m\r\n",
            util::truncate_width(&header, w.saturating_sub(1))
        ));
    } else {
        let header = " 目录（←→/Space 折叠展开 · z 全部）  会话（Enter 接管 · x 关闭）";
        buf.push_str(&format!(
            "\x1b[7m{}\x1b[0m\r\n",
            util::truncate_width(header, w.saturating_sub(1))
        ));
    }

    if items.is_empty() {
        if ui.rows.is_empty() {
            buf.push_str("  还没有锚定会话。按 n 新建一个。\r\n");
        } else {
            buf.push_str(&format!(
                "  没有匹配 `{}` 的会话（Esc 清除过滤）。\r\n",
                ui.filter
            ));
        }
    }
    for (vis, idx) in items.iter().enumerate().skip(offset).take(list_h) {
        let sel = vis == ui.selected;
        let line = match idx {
            Item::Session { row, depth } => {
                let r = &ui.rows[*row];
                let att = if r.attached_count > 1 {
                    format!("AT{}", r.attached_count)
                } else if r.attached {
                    "AT".into()
                } else {
                    "--".into()
                };
                if ui.view == ViewMode::Row {
                    let cols = [7usize, 10, 16, 4, 3, 12, 12, 16, 16];
                    let fixed: usize = cols.iter().sum::<usize>() + cols.len() + 1;
                    let sess_w = w.saturating_sub(fixed + 2).max(16);
                    format!(
                        " {:<7} {:<10} {:<16} {:<4} {:<3} {:<12} {:<12} {:<16} {:<16} {:<sess_w$}",
                        util::truncate_width(r.state.label(), 7),
                        util::truncate_width(&r.detail, 10),
                        util::truncate_width(&r.launcher, 16),
                        util::truncate_width(&r.mode, 4),
                        util::truncate_width(&att, 3),
                        util::truncate_width(&r.age, 12),
                        util::truncate_width(&r.duration, 12),
                        util::truncate_width(&r.active, 16),
                        util::truncate_width(&r.last_active, 16),
                        util::truncate_width(&crate::commands::session_display(&r.session), sess_w),
                        sess_w = sess_w
                    )
                } else {
                    let indent = "  ".repeat(*depth);
                    format!(
                        " {indent}· {}  [{}]  {}  mode={}  {}  idle={}  uptime={}  active={}  last={}",
                        r.session,
                        r.state.label(),
                        r.launcher,
                        r.mode,
                        att,
                        r.age,
                        r.duration,
                        r.active,
                        r.last_active
                    )
                }
            }
            Item::Dir {
                name,
                depth,
                count,
                collapsed,
                ..
            } => {
                let indent = "  ".repeat(*depth);
                let arrow = if *collapsed { "▸" } else { "▾" };
                let label = if name == "/" {
                    "/".to_string()
                } else {
                    format!("{name}/")
                };
                format!(" {indent}{arrow} {label}  ({count} 个会话)")
            }
        };
        let line = util::truncate_width(&line, w.saturating_sub(1));
        if sel {
            buf.push_str(&format!("\x1b[7m{}\x1b[0m\r\n", line));
        } else if let Item::Session { row, .. } = idx {
            buf.push_str(&format!(
                "{}{}\x1b[0m\r\n",
                state_color(ui.rows[*row].state),
                line
            ));
        } else {
            buf.push_str(&format!("\x1b[36m{}\x1b[0m\r\n", line));
        }
    }

    // 预览面板：选中会话的最近几行屏幕 + 完整路径
    if let Some(Item::Session { row, .. }) = items.get(ui.selected) {
        let r = &ui.rows[*row];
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
        format!(
            "{}  ·  v 视图 · ←→/Space 折叠展开 · PgUp/PgDn 翻页 · q 退出",
            ui.message
        )
    } else {
        "↑↓/jk 选择 · PgUp/PgDn 翻页 · v 行/树视图 · ←→/Space 折叠展开 · Enter 接管 · s continue · h hold/auto · d 分离 · x 关闭 · p 截图 · n 新建 · / 过滤 · q 退出".to_string()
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

    fn row(session: &str, dir: &str) -> ListRow {
        ListRow {
            state: State::Working,
            detail: "运行中".into(),
            launcher: "cc-opencode-001".into(),
            mode: "auto".into(),
            attached: false,
            attached_count: 0,
            age: "1分钟".into(),
            duration: "1分钟".into(),
            active: "1分钟".into(),
            last_active: "1天2小时前".into(),
            session: session.into(),
            dir: dir.into(),
            status_line: String::new(),
            pane_dead: false,
            dead_status: None,
            activity: 0,
        }
    }

    #[test]
    fn filter_matches() {
        let r = row("va-foo-1", "/home/x/foo");
        assert!(matches_filter(&r, ""));
        assert!(matches_filter(&r, "foo"));
        assert!(matches_filter(&r, "OPENCODE"));
        assert!(matches_filter(&r, "working"));
        assert!(!matches_filter(&r, "zzz"));
    }

    #[test]
    fn tree_groups_and_collapses() {
        let rows = vec![
            row("va-a-1", "/home/x/alpha"),
            row("va-a-2", "/home/x/alpha"),
            row("va-b-1", "/home/x/beta"),
        ];
        let filtered: Vec<usize> = (0..rows.len()).collect();
        let root = build_tree(&rows, &filtered);
        assert_eq!(root.count(), 3);
        let mut out = Vec::new();
        flatten_tree(&root, "/", "/", 0, &HashSet::new(), &mut out);
        // 单链合并：/home/x 合并成一行（根 / 与 home 都被合并掉）+ alpha + 2 会话 + beta + 1 会话 = 6
        assert_eq!(out.len(), 6);
        assert!(
            matches!(&out[0], Item::Dir { path, name, depth: 0, count: 3, collapsed: false, .. }
            if path == "/home/x" && name == "/home/x")
        );
        // 折叠 /home/x：只剩合并后的 1 行
        let mut collapsed = HashSet::new();
        collapsed.insert("/home/x".to_string());
        let mut out2 = Vec::new();
        flatten_tree(&root, "/", "/", 0, &collapsed, &mut out2);
        assert_eq!(out2.len(), 1);
        assert!(
            matches!(&out2[0], Item::Dir { path, collapsed: true, count: 3, .. } if path == "/home/x")
        );
    }

    #[test]
    fn parent_paths() {
        assert_eq!(parent_path("/home/x/alpha").as_deref(), Some("/home/x"));
        assert_eq!(parent_path("/home").as_deref(), Some("/"));
        assert_eq!(parent_path("/"), None);
    }

    #[test]
    fn list_height_accounts_for_preview() {
        assert_eq!(list_height(30, true), 30 - 1 - 1 - 1 - 8);
        assert_eq!(list_height(30, false), 30 - 3);
        assert_eq!(list_height(5, true), 1);
    }
    #[test]
    fn session_display_no_duplicate() {
        // 列表/TUI 只展示会话名一次，不再追加 `· 短号` 别名（避免同一会话看起来展示两遍）
        assert_eq!(
            crate::commands::session_display("va-vibe-anchor-2"),
            "va-vibe-anchor-2"
        );
        assert_eq!(
            crate::commands::session_display("va-com-example-shop-1c2dcf7a"),
            "va-com-example-shop-1c2dcf7a"
        );
    }

}
