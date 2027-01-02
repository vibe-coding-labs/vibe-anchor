//! 命令实现：list / start / attach / release / send / capture / anchor / run /
//! restart / kill / ensure / rename / install / autostart / recover / doctor / config。
use std::io::IsTerminal;
use std::io::Write as _;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::cli::*;
use crate::config::Config;
use crate::events;
use crate::launch;
use crate::output;
use crate::status::{self, State, Status};
use crate::store::{Registry, SessionRec};
use crate::templates;
use crate::tmux::{self, PaneInfo, Tmux};
use crate::util::{self, now_secs, slug_for_dir, truncate_width};

pub struct Ctx {
    pub cfg: Config,
    pub tmux: Tmux,
    pub registry: Registry,
    pub json: bool,
}

impl Ctx {
    fn load() -> Result<Self, String> {
        let cfg = Config::load()?;
        let tmux = Tmux::from_config(&cfg);
        let registry = Registry::load();
        Ok(Self {
            cfg,
            tmux,
            registry,
            json: false,
        })
    }

    fn reload_registry(&mut self) {
        self.registry = Registry::load();
    }

    fn managed_panes(&self) -> Vec<PaneInfo> {
        self.tmux
            .list_panes()
            .into_iter()
            .filter(|p| p.is_managed())
            .collect()
    }
}

pub fn dispatch_with_error(cli: Cli) -> Result<i32, String> {
    let json = cli.json;
    let tui = cli.tui;
    let cmd = cli.command.clone();
    match cmd {
        None => {
            // 默认行为：
            //   - 当前目录只绑定 1 个会话 → 直接接管它（`vibe-claude` 即可，不用写 attach xxx）
            //   - 否则 → 交互 TUI（非 tty 退化为 list）
            let mut ctx = match Ctx::load() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("vibe-anchor：{e}");
                    return Err(e);
                }
            };
            ctx.json = json;
            if !tui && !json {
                if let Ok(dir) = util::normalize_abs(".") {
                    let d = dir.to_string_lossy().to_string();
                    let mine: Vec<PaneInfo> = ctx
                        .managed_panes()
                        .into_iter()
                        .filter(|p| dir_of(p) == d && !p.pane_dead)
                        .collect();
                    if mine.len() == 1 {
                        let name = mine[0].session.clone();
                        return with_ctx(json, |c| {
                            let cur = c.tmux.get_opt(&name, tmux::OPT_MODE);
                            let prev = if cur.is_empty() {
                                "auto".to_string()
                            } else {
                                cur
                            };
                            attach_session(c, &name, true, false, Some(prev))
                        });
                    }
                }
            }
            Ok(cmd_tui(&mut ctx, tui))
        }
        Some(Command::List(a)) => with_ctx(json, |ctx| cmd_list(ctx, a)),
        Some(Command::Global(a)) => with_ctx(json, |ctx| cmd_global(ctx, a)),
        Some(Command::Start(a)) => with_ctx(json, |ctx| cmd_start(ctx, a)),
        Some(Command::New(a)) => with_ctx(json, |ctx| cmd_new(ctx, a)),
        Some(Command::Attach(a)) => with_ctx(json, |ctx| cmd_attach(ctx, a)),
        Some(Command::Release(a)) => with_ctx(json, |ctx| cmd_release(ctx, a)),
        Some(Command::Detach(a)) => with_ctx(json, |ctx| cmd_detach(ctx, a)),
        Some(Command::Send(a)) => with_ctx(json, |ctx| cmd_send(ctx, a)),
        Some(Command::Capture(a)) => with_ctx(json, |ctx| cmd_capture(ctx, a)),
        Some(Command::Anchor(a)) => with_ctx(json, |ctx| cmd_anchor(ctx, a)),
        Some(Command::Run(a)) => with_ctx(json, |ctx| cmd_run(ctx, a)),
        Some(Command::Restart(a)) => with_ctx(json, |ctx| cmd_restart(ctx, a)),
        Some(Command::Switch(a)) => with_ctx(json, |ctx| cmd_switch(ctx, a)),
        Some(Command::Kill(a)) => with_ctx(json, |ctx| cmd_kill(ctx, a)),
        Some(Command::Prompt(a)) => with_ctx(json, |ctx| cmd_prompt(ctx, a)),
        Some(Command::Ensure(a)) => with_ctx(json, |ctx| cmd_ensure(ctx, a)),
        Some(Command::Rename(a)) => with_ctx(json, |ctx| cmd_rename(ctx, a)),
        Some(Command::Install(a)) => with_ctx(json, |ctx| cmd_install(ctx, a)),
        Some(Command::Autostart(a)) => with_ctx(json, |ctx| cmd_autostart(ctx, a)),
        Some(Command::Recover) => with_ctx(json, |ctx| cmd_recover(ctx)),
        Some(Command::Reconcile(a)) => with_ctx(json, |ctx| cmd_reconcile(ctx, a)),
        Some(Command::Keep(a)) => with_ctx(json, |ctx| cmd_keep(ctx, a)),
        Some(Command::Prune(a)) => with_ctx(json, |ctx| cmd_prune(ctx, a)),
        Some(Command::Goal(a)) => Ok(cmd_goal(a)),
        Some(Command::Doctor(a)) => with_ctx(json, |ctx| cmd_doctor(ctx, a)),
        Some(Command::Events(a)) => with_ctx(json, |ctx| cmd_events(ctx, a)),
        Some(Command::BugReport(a)) => with_ctx(json || a.json, |ctx| cmd_bug_report(ctx, a.json)),
        Some(Command::Config) => with_ctx(json, |ctx| cmd_config(ctx)),
        Some(Command::Update(a)) => {
            let opts = crate::update::UpdateOptions {
                check: a.check,
                force: a.force,
                version: a.version.clone(),
                dry_run: a.dry_run,
                bin: a.bin.clone(),
                json: json || a.json,
            };
            match crate::update::run(&opts) {
                Ok(code) => Ok(code),
                Err(e) => {
                    eprintln!("vibe-anchor update：{e}");
                    Err(e)
                }
            }
        }
        Some(Command::View(a)) => with_ctx(json, |ctx| cmd_view(ctx, a)),
        Some(Command::ViewCleanup(a)) => with_ctx(json, |ctx| cmd_view_cleanup(ctx, a)),
        Some(Command::Rescue(a)) => Ok(cmd_rescue(a)),
        Some(Command::Tick) => with_ctx(json, |ctx| cmd_tick(ctx)),
        Some(Command::TmuxHolder) => Ok(cmd_tmux_holder()),
        Some(Command::Panic) => {
            panic!("vibe-anchor: 触发 _panic（用于验证 panic hook 写入 events.log）")
        }
    }
}

fn with_ctx<F>(json: bool, f: F) -> Result<i32, String>
where
    F: FnOnce(&mut Ctx) -> Result<i32, String>,
{
    let mut ctx = match Ctx::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("vibe-anchor：{e}");
            return Err(e);
        }
    };
    ctx.json = json;
    match f(&mut ctx) {
        Ok(code) => Ok(code),
        Err(e) => {
            if json {
                println!("{}", json!({"ok": false, "error": e}));
            } else {
                eprintln!("vibe-anchor：{e}");
            }
            Err(e)
        }
    }
}

// ---------------------------------------------------------------------------
// 目标解析
// ---------------------------------------------------------------------------

struct Resolved {
    pane: PaneInfo,
    status: Status,
    screen: String,
}

/// 会话匹配用候选：会话名 / 目录 / Claude session_id（拿不到为空串）。
#[derive(Clone)]
pub(crate) struct Candidate {
    pub session: String,
    pub dir: String,
    pub sid: String,
}

pub(crate) enum MatchResult {
    One(usize),
    Many(Vec<usize>),
    None,
}

/// 纯匹配逻辑（不碰 tmux / /proc，便于单测）。按优先级逐级匹配，某一级命中即停：
///   1. 精确会话名（`va-foo-2`；或省略前缀的 `foo-2` / `shop-web-8f11b741`）
///   2. 目录绝对路径
///   3. 短序号：纯数字 `2` → `va-<slug>-2`；`<slug>-<n>` 形式
///   4. Claude session_id 全量或唯一前缀（大小写不敏感）
///   5. 唯一子串（session 或目录，大小写不敏感）
pub(crate) fn match_candidates(
    cands: &[Candidate],
    target: &str,
    abs_dir: Option<&str>,
    cwd: Option<&str>,
) -> MatchResult {
    let raw = target.trim();
    if raw.is_empty() {
        return MatchResult::None;
    }
    let pick = |idx: Vec<usize>| -> MatchResult {
        // 多匹配时优先托管会话（va- 前缀）；只剩 1 个就选它
        if idx.len() > 1 {
            let managed: Vec<usize> = idx
                .iter()
                .copied()
                .filter(|&i| cands[i].session.starts_with(tmux::SESSION_PREFIX))
                .collect();
            if managed.len() == 1 {
                return MatchResult::One(managed[0]);
            }
        }
        // 仍多候选时：当前目录恰好只有 1 个 → 选它（`cd 项目 && vc 2` 的常见意图）
        if idx.len() > 1 {
            if let Some(c) = cwd {
                let here: Vec<usize> = idx
                    .iter()
                    .copied()
                    .filter(|&i| cands[i].dir.as_str() == c)
                    .collect();
                if here.len() == 1 {
                    return MatchResult::One(here[0]);
                }
            }
        }
        match idx.len() {
            0 => MatchResult::None,
            1 => MatchResult::One(idx[0]),
            _ => MatchResult::Many(idx),
        }
    };

    // 1. 精确会话名（不带 va- 前缀也认）
    let with_prefix = if raw.starts_with(tmux::SESSION_PREFIX) {
        raw.to_string()
    } else {
        format!("{}{}", tmux::SESSION_PREFIX, raw)
    };
    let exact: Vec<usize> = cands
        .iter()
        .enumerate()
        .filter(|(_, c)| c.session == raw || c.session == with_prefix)
        .map(|(i, _)| i)
        .collect();
    if !exact.is_empty() {
        return pick(exact);
    }

    // 2. 目录绝对路径
    if let Some(abs) = abs_dir {
        let by_dir: Vec<usize> = cands
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.dir.is_empty() && c.dir == abs)
            .map(|(i, _)| i)
            .collect();
        if !by_dir.is_empty() {
            return pick(by_dir);
        }
    }

    // 3. 短序号：纯数字 n → va-<slug>-n；或 <slug>-<n>
    if let Ok(n) = raw.parse::<usize>() {
        if n > 0 {
            let by_num: Vec<usize> = cands
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    util::parse_session_name(&c.session)
                        .map(|(_, sn)| sn == n)
                        .unwrap_or(false)
                })
                .map(|(i, _)| i)
                .collect();
            if !by_num.is_empty() {
                return pick(by_num);
            }
        }
    }

    // 4. Claude session_id 全量或唯一前缀（大小写不敏感）
    let lower = raw.to_ascii_lowercase();
    if !lower.is_empty() && cands.iter().any(|c| !c.sid.is_empty()) {
        let full: Vec<usize> = cands
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.sid.is_empty() && c.sid == lower)
            .map(|(i, _)| i)
            .collect();
        if !full.is_empty() {
            return pick(full);
        }
        let by_prefix: Vec<usize> = cands
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.sid.is_empty() && c.sid.starts_with(&lower))
            .map(|(i, _)| i)
            .collect();
        if !by_prefix.is_empty() {
            return pick(by_prefix);
        }
    }

    // 5. 唯一子串（大小写不敏感；session 或目录）
    let by_sub: Vec<usize> = cands
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            c.session.to_ascii_lowercase().contains(&lower)
                || c.dir.to_ascii_lowercase().contains(&lower)
        })
        .map(|(i, _)| i)
        .collect();
    pick(by_sub)
}

/// 目标是否含通配符元字符（`*` / `?` / `[`）。
pub(crate) fn is_glob_pattern(s: &str) -> bool {
    s.contains('*') || s.contains('?') || s.contains('[')
}

/// 字符类 `[...]` 匹配：`pat[start]` 必须是 `[`；返回 (结束后的下标, 是否匹配)。
/// 支持 `[abc]`、`[a-z]`、`[!abc]` / `[^abc]` 取反；没有闭合 `]` 时返回 None（按字面 `[` 处理）。
fn match_char_class(pat: &[char], start: usize, ch: char) -> Option<(usize, bool)> {
    let mut i = start + 1;
    if i >= pat.len() {
        return None;
    }
    let negate = pat[i] == '!' || pat[i] == '^';
    if negate {
        i += 1;
    }
    let mut matched = false;
    let mut first = true;
    while i < pat.len() {
        let c = pat[i];
        if c == ']' && !first {
            return Some((i + 1, if negate { !matched } else { matched }));
        }
        first = false;
        if i + 2 < pat.len() && pat[i + 1] == '-' && pat[i + 2] != ']' {
            if c <= ch && ch <= pat[i + 2] {
                matched = true;
            }
            i += 3;
        } else {
            if c == ch {
                matched = true;
            }
            i += 1;
        }
    }
    None
}

/// 通配符匹配：`*` 任意长度、`?` 任意单字符、`[...]` 字符类；其余按字面。
/// 迭代 + 星号回溯，避免递归回溯在 `*****` 上指数爆炸。
pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_ti = 0usize;
    while ti < t.len() {
        if pi < p.len() {
            match p[pi] {
                '*' => {
                    star = Some(pi);
                    star_ti = ti;
                    pi += 1;
                    continue;
                }
                '?' => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                '[' => {
                    if let Some((next, ok)) = match_char_class(&p, pi, t[ti]) {
                        if ok {
                            pi = next;
                            ti += 1;
                            continue;
                        }
                    } else if p[pi] == t[ti] {
                        pi += 1;
                        ti += 1;
                        continue;
                    }
                }
                c if c == t[ti] => {
                    pi += 1;
                    ti += 1;
                    continue;
                }
                _ => {}
            }
        }
        // 失配：回溯到最近一个 `*`，让它多吞一个字符
        if let Some(s) = star {
            pi = s + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// 通配符目标匹配候选会话，返回命中的下标。
/// - `scope_dir = Some(dir)`：只在该目录绑定的会话里匹配（`vck *` 默认范围，避免误杀别的项目）；
///   `None`：全部会话（`--all`）。
/// - 模式含 `/`：按会话的目录绝对路径匹配；否则按会话名匹配（完整 `va-xxx` 或去掉 `va-` 的短名都认）。
pub(crate) fn match_glob_candidates(
    cands: &[Candidate],
    pattern: &str,
    scope_dir: Option<&str>,
) -> Vec<usize> {
    cands
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            if let Some(d) = scope_dir {
                if c.dir != d {
                    return None;
                }
            }
            let hit = if pattern.contains('/') {
                !c.dir.is_empty() && glob_match(pattern, &c.dir)
            } else {
                let short = c
                    .session
                    .strip_prefix(tmux::SESSION_PREFIX)
                    .unwrap_or(&c.session);
                glob_match(pattern, &c.session) || glob_match(pattern, short)
            };
            if hit { Some(i) } else { None }
        })
        .collect()
}

/// 通配符目标 → 展开为多个会话（只匹配 vibe-anchor 托管会话 `va-*`）。
/// `scope_dir = Some(dir)` 只匹配绑定在该目录的会话；`None` = 全部托管会话。
/// 顺序沿用 tmux list-panes 的顺序，方便输出稳定。
fn expand_glob_target(
    ctx: &Ctx,
    pattern: &str,
    scope_dir: Option<&str>,
) -> Result<Vec<Resolved>, String> {
    let panes: Vec<PaneInfo> = ctx
        .tmux
        .list_panes()
        .into_iter()
        .filter(|p| p.is_managed())
        .collect();
    let cands: Vec<Candidate> = panes
        .iter()
        .map(|p| Candidate {
            session: p.session.clone(),
            dir: dir_of(p),
            sid: String::new(),
        })
        .collect();
    let idx = match_glob_candidates(&cands, pattern, scope_dir);
    let mut out = Vec::with_capacity(idx.len());
    for i in idx {
        let pane = panes[i].clone();
        let screen = ctx.tmux.capture(&pane.session).unwrap_or_default();
        let st = status::classify(&pane, &screen);
        out.push(Resolved {
            pane,
            status: st,
            screen,
        });
    }
    Ok(out)
}

/// 把一个 target（会话名 / 短序号 / session_id 前缀 / 目录 / 唯一子串）解析到具体 pane。
/// 找不到时返回带提示的错误（保持原有文案）。
fn resolve_target(ctx: &Ctx, target: &str) -> Result<Resolved, String> {
    match resolve_target_quiet(ctx, target)? {
        Some(r) => Ok(r),
        None => Err(format!(
            "找不到会话 `{target}`（用 `vibe-anchor list` 看有哪些；目标可以是会话名、短序号如 2、<slug>-2、Claude session_id 前缀、目录，或可执行的启动器脚本如 cc-agent-001）"
        )),
    }
}

/// 同 resolve_target，但「找不到」返回 Ok(None)，让调用方决定要不要按启动器脚本处理。
/// 多候选仍然返回 Err。
fn resolve_target_quiet(ctx: &Ctx, target: &str) -> Result<Option<Resolved>, String> {
    let panes = ctx.tmux.list_panes();
    let abs_dir = util::normalize_abs(target)
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    // 只有「像 UUID / UUID 前缀」的目标才去读 /proc 里的 session_id，避免常态开销
    let looks_sid = target.len() >= 4 && target.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    let cands: Vec<Candidate> = panes
        .iter()
        .map(|p| Candidate {
            session: p.session.clone(),
            dir: dir_of(p),
            sid: if looks_sid {
                util::proc_session_id(p.pane_pid).unwrap_or_default()
            } else {
                String::new()
            },
        })
        .collect();
    let cwd = std::env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    let idx = match match_candidates(&cands, target, abs_dir.as_deref(), cwd.as_deref()) {
        MatchResult::None => return Ok(None),
        MatchResult::Many(ids) => {
            let names: Vec<String> = ids.iter().map(|&i| cands[i].session.clone()).collect();
            return Err(format!(
                "`{target}` 匹配到多个会话：{}；请写更精确的名字（如 `vc {}`）或绝对路径",
                names.join(", "),
                names[0]
            ));
        }
        MatchResult::One(i) => i,
    };
    let pane = panes[idx].clone();
    let screen = ctx.tmux.capture(&pane.session).unwrap_or_default();
    let st = status::classify(&pane, &screen);
    Ok(Some(Resolved {
        pane,
        status: st,
        screen,
    }))
}

/// 目标不是已有会话时，判断它是否是一个可执行的「启动器脚本」：
/// `cc-*` 包装器（cc-agent-001 等）、`claude`、配置里的 `@别名`、或可执行文件路径（./run.sh 等）。
/// 判定用 resolve_launcher + PATH/文件可执行检查，与 `vc new <launcher>` 接受的范围一致。
fn launcher_script_for(ctx: &Ctx, target: &str) -> Option<crate::config::Launcher> {
    let l = ctx.cfg.resolve_launcher(target).ok()?;
    if which(&l.command).is_some() {
        Some(l)
    } else {
        None
    }
}

/// 纯函数：目标看起来像未列出的 Claude session id（全量 UUID，或 >=8 位的 hex/连字符前缀），
/// 与「像脚本名」区分开（脚本名常带字母 + 真正单词边界，如 cc-agent-001 里的 open、design）。
/// 用于报错时给更准确的提示：目标没匹配到会话时，提示它可能是 session id 或启动器脚本。
pub(crate) fn looks_like_session_id(target: &str) -> bool {
    let t = target.trim();
    if t.len() < 8 || t.len() > 40 {
        return false;
    }
    if !(t.chars().all(|c| c.is_ascii_hexdigit() || c == '-')) {
        return false;
    }
    // 纯数字不算（短序号/数字名另有语义）；必须至少含一个 a-f 字母才是 hex id 特征
    let has_hex_letter = t
        .chars()
        .any(|c| c.is_ascii_hexdigit() && !c.is_ascii_digit());
    let has_digit = t.chars().any(|c| c.is_ascii_digit());
    has_hex_letter && has_digit
}

/// 防 AI 误踢人：Claude Code 的 Bash 工具派生子 shell（CLAUDECODE / VIBE_ANCHOR_SESSION）
/// 不允许对「有人类客户端连着 / 人工接管中」的会话做破坏性操作（detach/kill/release/restart），
/// 否则会把人正在看的终端踢出会话，表现就是「莫名其妙退出会话」。
fn agent_guard(p: &PaneInfo, action: &str) -> Result<(), String> {
    let force = std::env::var("VIBE_ANCHOR_AGENT_FORCE").ok().as_deref() == Some("1");
    match agent_guard_pure(
        crate::events::role(),
        force,
        p.attached_count,
        &p.va_mode,
        &p.session,
        action,
    ) {
        Ok(()) => Ok(()),
        Err(e) => {
            crate::events::log_with(
                "guard.blocked",
                &p.session,
                &e,
                json!({"action": action, "attached": p.attached_count, "mode": p.va_mode}),
            );
            Err(e)
        }
    }
}

/// 纯函数：AI/Agent 角色（claude）不得对有人连着或处于 hold 的会话做破坏性动作。
pub(crate) fn agent_guard_pure(
    role: &str,
    force: bool,
    attached_count: u32,
    va_mode: &str,
    session: &str,
    action: &str,
) -> Result<(), String> {
    if role != "claude" || force {
        return Ok(());
    }
    if attached_count > 0 || va_mode == "hold" {
        return Err(format!(
            "拒绝 {action} 会话 {session}：当前有客户端连接或处于人工接管（attached={attached_count} mode={va_mode}）；AI/脚本子 shell 不能踢掉人类正在使用的会话（确需强行操作：VIBE_ANCHOR_AGENT_FORCE=1）"
        ));
    }
    Ok(())
}

pub(crate) fn dir_of(p: &PaneInfo) -> String {
    // 目录被重命名/移动时，进程的 cwd 会跟随 inode 改变，但 @va_dir（旧路径）不变。
    // 只有当旧 @va_dir 已经不存在、而进程实际 cwd 变了时，才以实际 cwd 为准；
    // 否则仍以 @va_dir 为准（进程在子目录里 cd 也不该改 key）。
    if !p.va_dir.is_empty() {
        if !p.current_path.is_empty()
            && p.current_path != p.va_dir
            && !std::path::Path::new(&p.va_dir).is_dir()
        {
            return p.current_path.clone();
        }
        return p.va_dir.clone();
    }
    p.current_path.clone()
}

fn is_auto(p: &PaneInfo) -> bool {
    p.va_mode.is_empty() || p.va_mode == "auto"
}

/// 顺手对账（静默）：目录被改名后认领会话，更新 @va_dir / registry。开销很小（只做一次 list-panes）。
fn auto_reconcile(ctx: &Ctx) {
    let panes = ctx.tmux.list_panes();
    let managed: Vec<&PaneInfo> = panes.iter().filter(|p| p.is_managed()).collect();
    if managed.is_empty() {
        return;
    }
    let _ = Registry::update(|reg| {
        for p in &managed {
            // 1) 目录改名认领
            let real = if !p.current_path.is_empty() {
                &p.current_path
            } else {
                &p.va_dir
            };
            if !p.va_dir.is_empty()
                && !real.is_empty()
                && p.va_dir != *real
                && !std::path::Path::new(&p.va_dir).is_dir()
            {
                let _ = ctx.tmux.set_opt(&p.session, tmux::OPT_DIR, real);
                if let Some(rec) = reg.get_mut(&p.session) {
                    rec.dir = real.clone();
                }
            }
            // 2) registry 丢记录时从 tmux @va_* 元数据自愈（并发写/手工 rm 后仍能 ensure 回来）
            if reg.get(&p.session).is_none() && !p.va_dir.is_empty() {
                reg.upsert(SessionRec {
                    session: p.session.clone(),
                    dir: p.va_dir.clone(),
                    launcher: p.va_launcher.clone(),
                    command: if p.va_launcher_cmd.is_empty() {
                        p.va_launcher.clone()
                    } else {
                        p.va_launcher_cmd.clone()
                    },
                    args: vec![],
                    mode: if p.va_mode.is_empty() {
                        "auto".into()
                    } else {
                        p.va_mode.clone()
                    },
                    created_at: if p.va_created > 0 {
                        p.va_created
                    } else {
                        p.created
                    },
                    last_activity: String::new(),
                    last_attached_at: 0,
                    active_secs: 0,
                    last_sample_at: 0,
                    last_state: String::new(),
                });
            }
        }
    });
}

// ---------------------------------------------------------------------------
// list
// ---------------------------------------------------------------------------

fn print_list_human(rows: &[ListRow]) {
    // 按真实终端宽度渲染：每会话严格一行（单元格内截断，不折行）；多会话之间用横线分隔。
    // 不再强制最小 120 列 / DIR 折行——那会在宽终端以外的环境把一行折成多行、看起来像多行挤在一个格子里。
    let term_w = term_columns().max(60);
    print!("{}", format_list_table(rows, term_w));
}

/// 树形展示：按目录层级组织会话（根为 `/`，目录节点按路径分量嵌套，叶子为会话）。
/// 绝对路径完整可见（从 `/` 逐级展开），每个会话叶子显示状态/启动器/模式/连接数/年龄。
fn print_list_tree(rows: &[ListRow]) {
    use std::collections::BTreeMap;
    struct Node<'a> {
        children: BTreeMap<String, Node<'a>>,
        sessions: Vec<&'a ListRow>,
    }
    impl<'a> Node<'a> {
        fn new() -> Self {
            Node {
                children: BTreeMap::new(),
                sessions: Vec::new(),
            }
        }
        fn insert(&mut self, parts: &[&str], row: &'a ListRow) {
            if parts.is_empty() {
                self.sessions.push(row);
                return;
            }
            let head = parts[0];
            let child = self
                .children
                .entry(head.to_string())
                .or_insert_with(Node::new);
            child.insert(&parts[1..], row);
        }
        fn count(&self) -> usize {
            self.sessions.len() + self.children.values().map(|c| c.count()).sum::<usize>()
        }
    }
    let mut root = Node::new();
    for r in rows {
        let parts: Vec<&str> = r
            .dir
            .trim_start_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        root.insert(&parts, r);
    }
    // 根节点：/（完整绝对路径的起点）
    println!("/  ({} 个会话)", rows.len());
    fn render(node: &Node, prefix: &str, out: &mut String) {
        let n_children = node.children.len();
        let n_sessions = node.sessions.len();
        let total = n_children + n_sessions;
        let mut idx = 0usize;
        for (name, child) in &node.children {
            idx += 1;
            let last = idx == total;
            let branch = if last { "└── " } else { "├── " };
            out.push_str(&format!(
                "{prefix}{branch}{}/  ({} 个会话)\n",
                name,
                child.count()
            ));
            let next_prefix = format!("{prefix}{}", if last { "    " } else { "│   " });
            render(child, &next_prefix, out);
        }
        for r in &node.sessions {
            idx += 1;
            let last = idx == total;
            let branch = if last { "└── " } else { "├── " };
            let att = if r.attached_count > 1 {
                format!("attached={}", r.attached_count)
            } else if r.attached {
                "attached".into()
            } else {
                "detached".into()
            };
            let detail = if r.detail.is_empty() {
                String::new()
            } else {
                format!("  {}", r.detail)
            };
            out.push_str(&format!(
                "{prefix}{branch}{}  [{}]{}  {}  mode={}  {}  idle={}  uptime={}  active={}  last={}\n",
                r.session,
                r.state.label(),
                detail,
                r.launcher,
                r.mode,
                att,
                r.age,
                r.duration,
                r.active,
                r.last_active
            ));
        }
    }
    let mut out = String::new();
    render(&root, "", &mut out);
    print!("{out}");
}

/// 列表/TUI 里显示的会话名：只展示会话名本身（不再追加 `· 短号` 别名，避免同一会话看起来展示两遍）。
/// 短号输入（`vc 2` / tab 补全）仍然可用，只是列表里不再重复显示。
pub(crate) fn session_display(session: &str) -> String {
    session.to_string()
}

/// 按终端宽度计算列表表格各列宽度（纯函数，便于单测）。
/// 规则：每列有自然宽度与上限；总宽超出终端时按优先级收缩（DIR → DETAIL → LAST → LAUNCHER →
/// SESSION → 其余），最少保留表头宽度，保证每行正好一行、不折行。
pub(crate) fn list_column_widths(
    headers: &[&str],
    rows: &[Vec<String>],
    term_w: usize,
) -> Vec<usize> {
    let n = headers.len();
    let overhead = n * 3 + 1; // 每列 " " + 内容 + " " + 边界竖线；最后补 1
    let caps: Vec<usize> = {
        let mut c = vec![8usize, 14, 20, 6, 8, 16, 16, 20, 16, 36, 120];
        c.truncate(n);
        c
    };
    let mut widths: Vec<usize> = headers.iter().map(|h| util::display_width(h)).collect();
    for r in rows {
        for (i, v) in r.iter().enumerate().take(n) {
            if i < caps.len() {
                widths[i] = widths[i].max(util::display_width(v)).min(caps[i]);
            }
        }
    }
    // 每列最小可读宽度（最后兜底：不再往下压，宁可表格略宽也不压成 1 个字符）
    let floors: Vec<usize> = {
        let mut f = if n == 6 {
            // 紧凑列集（窄终端）：STATE, SESSION, LAUNCHER, MODE, AGE, DIR
            vec![7usize, 18, 8, 4, 5, 8]
        } else {
            vec![7, 6, 10, 4, 6, 5, 6, 5, 10, 16, 10]
        };
        f.truncate(n);
        f
    };
    let floor_of = |i: usize| -> usize { floors[i].max(util::display_width(headers[i])) };
    let avail = term_w.saturating_sub(overhead);
    let total: usize = widths.iter().sum();
    // 收缩优先级：DIR → DETAIL → LAST → LAUNCHER → SESSION → 其余；TIME/STATE 列尽量不动
    let shrink_order: Vec<usize> = {
        let mut v: Vec<usize> = (0..n).collect();
        let rank = |i: usize| -> usize {
            if n == 6 {
                // 紧凑列集：STATE, SESSION, LAUNCHER, MODE, AGE, DIR
                match i {
                    5 => 0, // DIR
                    2 => 1, // LAUNCHER
                    4 => 2, // AGE
                    3 => 3, // MODE
                    1 => 4, // SESSION
                    _ => 5, // STATE
                }
            } else {
                match i {
                    10 => 0, // DIR
                    1 => 1,  // DETAIL
                    8 => 2,  // LAST
                    2 => 3,  // LAUNCHER
                    9 => 4,  // SESSION
                    7 => 5,  // ACTIVE
                    6 => 6,  // DURATION
                    3 => 7,  // MODE
                    5 => 8,  // AGE
                    4 => 9,  // ATTACHED
                    0 => 10, // STATE
                    _ => 11,
                }
            }
        };
        v.sort_by_key(|&i| rank(i));
        v
    };
    if total > avail {
        let mut deficit = total - avail;
        for &i in &shrink_order {
            if deficit == 0 {
                break;
            }
            let floor = floor_of(i);
            let can = widths[i].saturating_sub(floor);
            if can == 0 {
                continue;
            }
            let cut = can.min(deficit);
            widths[i] -= cut;
            deficit -= cut;
        }
    } else if total < avail && n > 10 {
        // 有余量：给 DIR 补足，绝对路径尽量完整可见
        widths[10] += avail - total;
    }
    widths
}

/// 把列表行渲染成表格字符串（每会话严格一行，单元格内不折行；多会话间用横线分隔）。
pub(crate) fn format_list_table(rows: &[ListRow], term_w: usize) -> String {
    // 终端太窄时切到紧凑列集（STATE/SESSION/LAUNCHER/MODE/AGE/DIR），
    // 保证每列仍有可读宽度、每个会话独占一行，而不是把 11 列压成 1 个字符宽。
    let full_headers = [
        "STATE",
        "DETAIL",
        "LAUNCHER",
        "MODE",
        "ATTACHED",
        "IDLE",
        "UPTIME",
        "BUSY",
        "最后活跃",
        "SESSION",
        "DIR",
    ];
    let compact = term_w < 140;
    let headers: Vec<&str> = if compact {
        vec!["STATE", "SESSION", "LAUNCHER", "MODE", "IDLE", "DIR"]
    } else {
        full_headers.to_vec()
    };
    let body: Vec<Vec<String>> = if compact {
        rows.iter()
            .map(|r| {
                let all = row_cells(r);
                vec![
                    all[0].clone(),
                    all[9].clone(),
                    all[2].clone(),
                    all[3].clone(),
                    all[5].clone(),
                    all[10].clone(),
                ]
            })
            .collect()
    } else {
        rows.iter().map(row_cells).collect()
    };
    let widths = list_column_widths(&headers, &body, term_w);
    let border = |left: &str, mid: &str, right: &str| -> String {
        let mut b = String::new();
        b.push_str(left);
        for (i, w) in widths.iter().enumerate() {
            if i > 0 {
                b.push_str(mid);
            }
            b.push_str(&"─".repeat(w + 2));
        }
        b.push_str(right);
        b
    };
    let row_line = |cells: &[String]| -> String {
        let mut line = String::new();
        line.push('│');
        for (i, c) in cells.iter().enumerate() {
            line.push(' ');
            line.push_str(&util::pad_width(c, widths[i]));
            line.push(' ');
            line.push('│');
        }
        line
    };
    let mut out = String::new();
    out.push_str(&border("┌", "┬", "┐"));
    out.push('\n');
    out.push_str(&row_line(
        &headers.iter().map(|h| h.to_string()).collect::<Vec<_>>(),
    ));
    out.push('\n');
    out.push_str(&border("├", "┼", "┤"));
    out.push('\n');
    for (ri, r) in body.iter().enumerate() {
        out.push_str(&row_line(r));
        out.push('\n');
        if ri + 1 < body.len() {
            out.push_str(&border("├", "┼", "┤"));
            out.push('\n');
        }
    }
    out.push_str(&border("└", "┴", "┘"));
    out.push('\n');
    if !compact {
        let legend = "说明：IDLE=当前状态持续多久 · UPTIME=会话已存活多久 · BUSY=累计工作（working）时长 · 最后活跃=距现在多久";
        out.push_str(&util::truncate_width(legend, term_w));
        out.push('\n');
    }
    out
}

fn row_cells(r: &ListRow) -> Vec<String> {
    vec![
        r.state.label().to_string(),
        r.detail.clone(),
        r.launcher.clone(),
        r.mode.clone(),
        if r.attached_count > 1 {
            format!("yes({})", r.attached_count)
        } else if r.attached {
            "yes".into()
        } else {
            "no".into()
        },
        r.age.clone(),
        r.duration.clone(),
        r.active.clone(),
        r.last_active.clone(),
        session_display(&r.session),
        r.dir.clone(),
    ]
}

/// 当前终端列数（非 tty 时返回一个足够大的值，避免把路径折行）。
fn term_columns() -> usize {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0
    {
        return ws.ws_col as usize;
    }
    let w = std::env::var("COLUMNS")
        .ok()
        .and_then(|x| x.parse::<usize>().ok());
    w.unwrap_or(200)
}

pub(crate) struct ListRow {
    pub(crate) state: State,
    pub(crate) detail: String,
    pub(crate) launcher: String,
    pub(crate) mode: String,
    pub(crate) attached: bool,
    pub(crate) attached_count: u32,
    pub(crate) age: String,
    /// 会话持续时间（从创建到现在）
    pub(crate) duration: String,
    /// 累计活跃时间（working 状态累计）
    pub(crate) active: String,
    /// 最后活跃北京时间（YYYY-MM-DD HH:MM:SS）
    pub(crate) last_active: String,
    pub(crate) session: String,
    pub(crate) dir: String,
    pub(crate) status_line: String,
    pub(crate) pane_dead: bool,
    pub(crate) dead_status: Option<i32>,
    pub(crate) activity: i64,
}

pub(crate) fn build_rows(ctx: &Ctx, pm: &[PaneInfo]) -> Vec<ListRow> {
    let mut rows = Vec::new();
    // 一次并发抓所有 pane 的屏幕（几百个会话时把 N 次串行 tmux RTT 压到 1 个量级）
    let ids: Vec<String> = pm.iter().map(|p| p.pane_id.clone()).collect();
    let screens = ctx.tmux.capture_many(&ids);
    // registry 只读写一次（之前每行 load+save 一次，300 会话 = 600 次文件 IO）
    let reg = Registry::load();
    let mut samples: Vec<(String, i64, i64, String)> = Vec::new();
    for p in pm {
        let screen = screens.get(&p.pane_id).cloned().unwrap_or_default();
        let st = status::classify(p, &screen);
        let dir = dir_of(p);
        let launcher = if !p.va_launcher.is_empty() {
            p.va_launcher.clone()
        } else {
            p.current_command.clone()
        };
        let now = now_secs();
        // IDLE：当前状态持续多久（idle/waiting/dead 从上次活动起算；working 从创建起算）
        let age = match st.idle_since {
            Some(t) => util::human_span(now - t),
            None => util::human_span(now - p.created),
        };
        // UPTIME：会话从创建到现在存活多久
        let duration = util::human_span(now - p.created);
        // 累计活跃时间：从 registry 读，按「上次采样到现在的间隔」在 working 时累加
        let (active_secs, last_active) = {
            let rec = reg.get(&p.session);
            let mut active = 0i64;
            let mut last = p.activity;
            if let Some(rec) = rec {
                active = rec.active_secs;
                if rec.last_sample_at > 0 && rec.last_state == "working" {
                    let delta = (now - rec.last_sample_at).max(0);
                    active += delta;
                }
                samples.push((p.session.clone(), active, now, st.state.label().to_string()));
                if rec.last_attached_at > last {
                    last = rec.last_attached_at;
                }
            }
            (active, last)
        };
        // ACTIVE：累计干活时长（不是时间点，不带「前」，如 1天14小时43分钟）
        let active = util::human_span(active_secs.max(0));
        // LAST：最后活跃距现在（刚刚 / x分钟前 / x小时x分钟前 / x天x小时x分钟前）
        let last_active = if last_active > 0 {
            util::human_ago((now - last_active).max(0))
        } else {
            "-".into()
        };
        rows.push(ListRow {
            state: st.state,
            detail: st.detail,
            launcher,
            mode: st.mode,
            attached: p.attached,
            attached_count: p.attached_count,
            age,
            duration,
            active,
            last_active,
            session: p.session.clone(),
            dir,
            status_line: st.status_line,
            pane_dead: p.pane_dead,
            dead_status: p.dead_status,
            activity: p.activity,
        });
    }
    // 采样字段只按会话精确 merge 写回：绝不用进入时读到的旧快照整份覆盖
    // （否则并发进程刚写入的其他项目记录会被抹掉）。
    if !samples.is_empty() {
        let _ = Registry::update(|reg| {
            for (sess, active, at, state) in &samples {
                if let Some(r) = reg.get_mut(sess) {
                    r.active_secs = *active;
                    r.last_sample_at = *at;
                    r.last_state = state.clone();
                }
            }
        });
    }
    rows.sort_by(|a, b| b.activity.cmp(&a.activity));
    rows
}

fn cmd_list(ctx: &mut Ctx, args: ListArgs) -> Result<i32, String> {
    auto_reconcile(ctx);
    let all_panes = ctx.tmux.list_panes();
    let (panes, scoped_dir): (Vec<PaneInfo>, Option<String>) = if args.all_tmux {
        (all_panes, None)
    } else if args.all {
        (
            all_panes.into_iter().filter(|p| p.is_managed()).collect(),
            None,
        )
    } else {
        // 默认：当前目录（或 --dir 指定目录）绑定的会话
        let dir_path = util::normalize_abs(args.dir.as_deref().unwrap_or("."))?;
        let dir_s = dir_path.to_string_lossy().to_string();
        let filtered: Vec<PaneInfo> = all_panes
            .into_iter()
            .filter(|p| p.is_managed() && dir_of(p) == dir_s)
            .collect();
        (filtered, Some(dir_s))
    };
    let rows = build_rows(ctx, &panes);
    if ctx.json {
        let v: Vec<_> = rows
            .iter()
            .map(|r| {
                json!({
                    "session": r.session,
                    "dir": r.dir,
                    "state": r.state.label(),
                    "detail": r.detail,
                    "launcher": r.launcher,
                    "mode": r.mode,
                    "attached": r.attached,
                    "attached_count": r.attached_count,
                    "age": r.age,
                    "duration": r.duration,
                    "active": r.active,
                    "last_active": r.last_active,
                    "status_line": r.status_line,
                    "pane_dead": r.pane_dead,
                    "dead_status": r.dead_status,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return Ok(0);
    }
    if rows.is_empty() {
        if let Some(d) = &scoped_dir {
            println!("当前目录没有锚定会话：{d}");
            println!(
                "  用 `vibe-anchor new --launcher <cc-opencode|...>` 或 `vibe-anchor new cc-opencode` 新建"
            );
            println!("  看全部：`vibe-anchor list --all`（或 `va` 进 TUI）");
        } else {
            println!(
                "没有锚定会话。用 `vibe-anchor start --dir <目录> --launcher cc-opencode` 或 `vibe-anchor new cc-opencode` 启动一个。"
            );
        }
        return Ok(0);
    }
    if args.plain {
        for r in &rows {
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.session,
                r.state.label(),
                r.detail,
                r.launcher,
                r.mode,
                r.attached,
                r.attached_count,
                r.age,
                r.dir,
                r.duration,
                r.active,
                r.last_active
            );
        }
        return Ok(0);
    }
    // 当前目录（默认）→ 单行表格；全局（--all / --all-tmux）→ 树形；--tree 显式强制树形；--plain/--json 不变。
    let use_tree = args.tree || ((args.all || args.all_tmux) && !args.plain);
    if use_tree {
        print_list_tree(&rows);
    } else {
        print_list_human(&rows);
    }
    Ok(0)
}

fn cmd_global(ctx: &mut Ctx, args: GlobalArgs) -> Result<i32, String> {
    cmd_list(
        ctx,
        ListArgs {
            dir: None,
            all: true,
            all_tmux: args.all_tmux,
            plain: args.plain,
            tree: true,
        },
    )
}

// ---------------------------------------------------------------------------
// start
// ---------------------------------------------------------------------------

/// 为目录生成短会话名：va-<slug>-<n>，n 从 1 递增到第一个未被占用的名字。
fn next_session_name(ctx: &Ctx, dir: &str) -> String {
    let slug = util::short_slug_for_dir(dir);
    let base = format!("{}{}", tmux::SESSION_PREFIX, slug);
    // 用「已存在的最大序号 + 1」，不复用被删除的序号（避免旧脚本/日志/补全缓存指向新会话）
    let mut max_n = 0usize;
    for p in ctx.tmux.list_panes() {
        if let Some(rest) = p.session.strip_prefix(&format!("{base}-")) {
            if let Ok(n) = rest.parse::<usize>() {
                max_n = max_n.max(n);
            }
        }
    }
    let mut n = max_n + 1;
    loop {
        let cand = format!("{base}-{n}");
        if !ctx.tmux.has_session(&cand) {
            return cand;
        }
        n += 1;
    }
}

fn cmd_start(ctx: &mut Ctx, args: StartArgs) -> Result<i32, String> {
    let dir_path = util::normalize_abs(&args.dir)?;
    if !dir_path.is_dir() {
        return Err(format!("目录不存在：{}", dir_path.display()));
    }
    let dir = dir_path.to_string_lossy().to_string();

    // 同目录允许绑定多个会话（每次 new/start 新建一个）；只有显式 --name 冲突才报错。
    // 旧参数 --replace：先清掉同目录已退出的死会话。
    if args.replace {
        let dead: Vec<PaneInfo> = ctx
            .tmux
            .list_panes()
            .into_iter()
            .filter(|p| p.is_managed() && dir_of(p) == dir && p.pane_dead)
            .collect();
        for p in &dead {
            let _ = ctx.tmux.kill_session(&p.session);
            let _ = Registry::update(|reg| reg.remove(&p.session));
        }
        ctx.reload_registry();
    }

    // 数量上限检查（[limits]）：先尝试自动清理可清理的 idle/dead，再判断是否仍超限
    {
        let lim = ctx.cfg.limits.clone();
        let alive_all: Vec<PaneInfo> = ctx
            .tmux
            .list_panes()
            .into_iter()
            .filter(|p| p.is_managed() && !p.pane_dead)
            .collect();
        let alive_dir = alive_all.iter().filter(|p| dir_of(p) == dir).count();
        let over_dir = lim.max_per_dir > 0 && alive_dir >= lim.max_per_dir;
        let over_all = lim.max_sessions > 0 && alive_all.len() >= lim.max_sessions;
        if over_dir || over_all {
            let _ = run_prune(ctx, false);
            let alive_all2: Vec<PaneInfo> = ctx
                .tmux
                .list_panes()
                .into_iter()
                .filter(|p| p.is_managed() && !p.pane_dead)
                .collect();
            let alive_dir2 = alive_all2.iter().filter(|p| dir_of(p) == dir).count();
            if lim.max_per_dir > 0 && alive_dir2 >= lim.max_per_dir {
                return Err(format!(
                    "目录 {} 已有 {} 个活会话，达到上限 max_per_dir={}；先 `vibe-anchor k <会话名>` 或调大 ~/.config/vibe-anchor/config.toml 的 [limits] max_per_dir",
                    dir, alive_dir2, lim.max_per_dir
                ));
            }
            if lim.max_sessions > 0 && alive_all2.len() >= lim.max_sessions {
                return Err(format!(
                    "全局已有 {} 个活会话，达到上限 max_sessions={}；先 `vibe-anchor prune` / `kill` 或调大 [limits] max_sessions",
                    alive_all2.len(),
                    lim.max_sessions
                ));
            }
        }
    }

    // 解析启动器
    let launcher_spec = args
        .launcher
        .clone()
        .unwrap_or_else(|| ctx.cfg.default.launcher.clone());
    let launcher = ctx.cfg.resolve_launcher(&launcher_spec)?;
    if which(&launcher.command).is_none() {
        return Err(format!(
            "启动器不存在：`{}` 不在 PATH 上（用 `vibe-anchor doctor` 看可用启动器）",
            launcher.command
        ));
    }

    // 启动参数的拼装：默认参数在脚本里，这里处理续跑/额外参数
    let mut extra: Vec<String> = launcher.base_args.clone();
    if let Some(id) = &args.resume_id {
        extra.push("--resume".into());
        extra.push(id.clone());
    } else if args.resume {
        extra.push("--continue".into());
    } else if args.fresh || !ctx.cfg.default.resume {
        // fresh：不给 --continue，render_script 也不再补（见 render_script 的 fresh 参数）
        extra.push("--va-fresh".into());
    }
    extra.extend(args.extra_args.iter().cloned());

    // 会话名：va-<短slug>-<序号>（方便手敲）；--name 可覆盖
    let name = match &args.name {
        Some(n) if !n.trim().is_empty() => sanitize_session_name(n),
        _ => next_session_name(ctx, &dir),
    };
    if ctx.tmux.has_session(&name) {
        return Err(format!("tmux 会话已存在：{name}"));
    }

    let script_path = launch::run_script_path(&name);
    let script = launch::render_script(
        &ctx.cfg,
        &name,
        &dir,
        &launcher.name,
        &launcher.command,
        &extra,
    );
    launch::write_script(&script_path, &script)?;

    // 传给 tmux 的环境：只传 PATH/LANG/HOME/USER/SHELL + 用户 @env，不传 Claude 注入的变量
    let mut envs: Vec<(String, String)> = vec![
        ("PATH".into(), launch::anchored_path()),
        ("LANG".into(), launch::anchored_lang()),
        ("TERM".into(), "tmux-256color".into()),
        // 启动脚本尾部的兜底 `_rescue` 靠它找到 vibe-anchor；脚本里用的是
        // `${VIBE_ANCHOR_BIN:-vibe-anchor}`，不注入时可能在 PATH 上找不到二进制，
        // 兜底静默失效（看起来又变回「/exit 后只剩死画面」）。
        ("VIBE_ANCHOR_BIN".into(), va_bin_path()),
    ];
    for k in ["HOME", "USER", "LOGNAME", "SHELL", "COLORTERM"] {
        if let Ok(v) = std::env::var(k) {
            envs.push((k.into(), v));
        }
    }
    for (k, v) in launch::config_env(&ctx.cfg) {
        envs.push((k, v));
    }
    for kv in &args.envs {
        if let Some((k, v)) = kv.split_once('=') {
            envs.push((k.to_string(), v.to_string()));
        } else {
            return Err(format!("--env 需要 K=V 形式：{kv}"));
        }
    }

    let cols = ctx.cfg.tmux.cols.max(60);
    let rows = ctx.cfg.tmux.rows.max(20);
    let pid = tmux_start(
        ctx,
        &name,
        &dir,
        cols,
        rows,
        &envs,
        &launcher.name,
        &launcher.command,
        &extra,
        args.hold,
        &script_path,
    )?;

    // 等待 Claude 界面就绪（最多 8 秒），便于紧接着 attach
    let _ = wait_ready(ctx, &name, Duration::from_secs(8));

    // 这个目录有 pursuing 的 goal、并且刚起来的会话里没有别人在推（detached）：
    // 直接把「立即开工」那一条续跑指令发进去。SessionStart 上下文只在会话启动时注入一次，
    // 交互式 claude 起来后会停在空提示符等输入，不发这一条就永远不动。
    // 人类 attach 不会走到这里（attach 会先 pause_for_human），所以不会和人抢输入。
    if !args.hold && args.no_attach {
        // 传递会话标识：同一项目多个会话各有各的 goal，kickoff 只能读本会话的 state。
        let sid = ctx
            .tmux
            .find_session(&name)
            .and_then(|p| util::proc_session_id(p.pane_pid));
        let kick_args = kickoff_goal_args(&dir, &name, sid.as_deref());
        let prompt = run_vibe_goal(&kick_args).unwrap_or_default();
        let prompt = prompt.trim();
        if !prompt.is_empty() {
            let _ = ctx.tmux.send_text(&name, prompt);
            std::thread::sleep(Duration::from_millis(150));
            let _ = ctx.tmux.send_enter(&name);
            if !ctx.json {
                println!("  ↪ 已向会话投递 vibe-goal 开工指令（该目录有 pursuing 的 goal）");
            }
        }
    }

    if ctx.json {
        println!(
            "{}",
            json!({
                "ok": true,
                "session": name,
                "dir": dir,
                "launcher": launcher.name,
                "mode": if args.hold { "hold" } else { "auto" },
                "pane_pid": pid,
            })
        );
        return Ok(0);
    }
    println!("已锚定会话：{name}");
    println!("  目录：{dir}");
    println!("  启动器：{}（{}）", launcher.name, launcher.command);
    println!(
        "  模式：{}",
        if args.hold {
            "hold（人工接管）"
        } else {
            "auto"
        }
    );
    if args.no_attach {
        println!("  连接：vibe-anchor attach {name}");
        return Ok(0);
    }
    attach_session(ctx, &name, !args.hold, args.hold, None)
}

#[allow(clippy::too_many_arguments)]
/// 传给 `tmux new-session` 的 pane 命令：外层 shell 先在 pane 内同步设好
/// `remain-on-exit`，再 exec 启动脚本。启动器秒退时（脚本报错 / 立刻 /exit / 崩溃）
/// pane 也能留下 dead 画面，避免会话在 `set-option -w` 之前就被 tmux 销毁
/// （那会让 `vc start` 报「解析 pane_pid 失败」，用户也没法 restart/reopen）。
/// 路径里的空格、单引号、`$`、反引号都由 `sh_quote` / 双引号位置参数隔离。
fn launch_pane_command(script: &str) -> String {
    format!(
        "exec sh -c {} sh {}",
        util::sh_quote("tmux set-option -w remain-on-exit on; exec \"$0\" \"$@\""),
        util::sh_quote(script),
    )
}

pub(crate) fn tmux_start(
    ctx: &Ctx,
    name: &str,
    dir: &str,
    cols: u16,
    rows: u16,
    envs: &[(String, String)],
    launcher_name: &str,
    launcher_cmd: &str,
    extra_args: &[String],
    hold: bool,
    script_path: &std::path::Path,
) -> Result<u32, String> {
    // 用脚本文件 + 短命令，避免参数里的 -- 触发 tmux 选项解析。
    // 外层再包一条 shell：先**在 pane 内**同步设好 remain-on-exit，再 exec 启动脚本。
    // 为什么不能只靠上面的 `set-option -g`：tmux server 是异步处理命令的，
    // 启动器秒退（脚本报错、立刻 /exit、崩溃）时 new-session 还没返回，
    // `set-option -g` 排在它后面执行，pane 先用旧值（off）死掉 → 整个会话被销毁，
    // 用户看到 `vc start` 报「解析 pane_pid 失败」。pane 内那条命令一定先于
    // 启动器执行（同一进程串行），所以无论多快退出都能留下 dead 画面供 restart/reopen。
    let script = script_path.to_string_lossy();
    let cmd = launch_pane_command(&script);
    let has_session = ctx.tmux.has_session(name);
    if has_session {
        return Err(format!("tmux 会话已存在：{name}"));
    }
    // history-limit 必须在 new-session 之前设全局：tmux 创建 pane 时读取该值，
    // 之后再 set-option -t 已经来不及（新 pane 仍按旧值 2000 截断）。
    let _ = ctx
        .tmux
        .run(&["set-option", "-g", "history-limit", "50000"]);
    // remain-on-exit 同理必须在 new-session 之前设全局：否则启动器秒退（脚本路径错、
    // 立刻 /exit、崩溃）时 pane 先在内核里死掉，tmux 直接把会话销毁，后面再
    // set-option -w 已经没得设，用户看到的就是「start 报解析 pane_pid 失败」。
    let _ = ctx.tmux.run(&["set-option", "-g", "remain-on-exit", "on"]);
    // tmux 参数
    let mut args: Vec<String> = vec!["new-session".into(), "-d".into(), "-s".into(), name.into()];
    args.extend(["-x".into(), cols.to_string()]);
    args.extend(["-y".into(), rows.to_string()]);
    args.extend(["-c".into(), dir.to_string()]);
    // 注意：tmux 3.0a 的 new-session 不支持 -e；环境变量已由启动脚本自行 export，
    // 这里只在 tmux >= 3.2 且确有额外 env 时才加 -e（经 tmux_supports_env 探测）。
    if tmux_supports_env() {
        for (k, v) in envs {
            args.extend(["-e".into(), format!("{k}={v}")]);
        }
    }
    args.push(cmd);
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    ctx.tmux.run(&a)?;
    set_meta(
        ctx,
        name,
        dir,
        launcher_name,
        launcher_cmd,
        if hold { "hold" } else { "auto" },
    )?;
    // 退出后保留 pane，list 能看到 dead 状态/退出码，restart 也能 respawn
    let _ = ctx
        .tmux
        .run(&["set-option", "-w", "-t", name, "remain-on-exit", "on"]);
    install_terminal_ux(ctx);
    // 像个正常终端（全局 + 会话级都设，新老会话都覆盖）：
    // - status off：底部不要绿色状态条（只保留 Claude 自己的底栏）
    // - history-limit 很大：能回滚看到超过一屏的内容
    // - mouse off：拖选 / 滚轮交给终端（iTerm2 原生选区复制；tmux 不接管鼠标）
    // - window-size latest：接管时按当前客户端尺寸自适应，退出后回到 200x50
    for opt in ["mouse off", "window-size latest", "prefix2 C-a"] {
        let kv: Vec<&str> = opt.split(' ').collect();
        if ctx.tmux.run(&["set-option", "-g", kv[0], kv[1]]).is_err()
            && kv[0] == "window-size"
            && kv[1] == "latest"
        {
            let _ = ctx
                .tmux
                .run(&["set-option", "-g", "window-size", "largest"]);
        }
    }
    let _ = ctx.tmux.run(&["set-option", "-t", name, "status", "off"]);
    let _ = ctx
        .tmux
        .run(&["set-option", "-t", name, "history-limit", "50000"]);
    let _ = ctx.tmux.run(&["set-option", "-t", name, "mouse", "off"]);
    let _ = ctx.tmux.set_opt(name, "window-size", "latest");
    // 记录 registry（锁内 merge，避免覆盖其他进程刚写入的记录）
    Registry::update(|reg| {
        reg.upsert(SessionRec {
            session: name.into(),
            dir: dir.into(),
            launcher: launcher_name.into(),
            command: launcher_cmd.into(),
            args: extra_args.to_vec(),
            mode: if hold { "hold".into() } else { "auto".into() },
            created_at: now_secs(),
            last_activity: String::new(),
            last_attached_at: 0,
            active_secs: 0,
            last_sample_at: 0,
            last_state: String::new(),
        });
    })?;
    // 2027-01-01 根治：刚 new-session 的 server 可能落在调用者 scope 或 tmux-spawn-*.scope 里，
    // 立刻迁入自有持有单元（失败只记事件，不影响本次启动）。
    let _ = ensure_server_cgroup(ctx);
    ctx.tmux.session_pid(name)
}

/// 把内层 server 迁入专用持有单元（`tmux::ensure_server_in_holder_unit`）。
/// 只写 cgroup.procs 迁出，绝不 stop 任何真实 unit/scope；失败记事件、绝不返回错误把主流程带崩。
fn ensure_server_cgroup(ctx: &Ctx) -> tmux::HolderMove {
    if ctx.cfg.tmux.socket.is_empty() {
        return tmux::HolderMove::NoServer;
    }
    let mv = tmux::ensure_server_in_holder_unit(&ctx.tmux);
    match &mv {
        tmux::HolderMove::Moved { pid, from, to } => {
            events::log_with(
                "server.cgroup_moved",
                "",
                &mv.describe(),
                json!({"pid": pid, "from": from, "to": to}),
            );
        }
        tmux::HolderMove::Skipped { pid, from, reason } => {
            events::log_with(
                "server.cgroup_move_skipped",
                "",
                &mv.describe(),
                json!({"pid": pid, "from": from, "reason": reason}),
            );
        }
        tmux::HolderMove::NoServer | tmux::HolderMove::AlreadyOwned { .. } => {}
    }
    mv
}

fn set_meta(
    ctx: &Ctx,
    name: &str,
    dir: &str,
    launcher_name: &str,
    launcher_cmd: &str,
    mode: &str,
) -> Result<(), String> {
    ctx.tmux.set_opt(name, tmux::OPT_DIR, dir)?;
    ctx.tmux.set_opt(name, tmux::OPT_LAUNCHER, launcher_name)?;
    ctx.tmux
        .set_opt(name, tmux::OPT_LAUNCHER_CMD, launcher_cmd)?;
    ctx.tmux.set_opt(name, tmux::OPT_MODE, mode)?;
    ctx.tmux
        .set_opt(name, tmux::OPT_CREATED, &now_secs().to_string())?;
    // 新一轮启动开始 = 上一轮的退出原因作废：清掉 `_rescue` 写的退出码/兜底标记，
    // 否则 `vc l` 在刚起来的活会话上还显示「上次退出码 0」，看起来像它已经死了。
    let _ = ctx.tmux.set_opt(name, tmux::OPT_LAUNCHER_EXIT, "");
    let _ = ctx.tmux.set_opt(name, tmux::OPT_LAUNCHER_RESCUED, "");
    Ok(())
}

fn sanitize_session_name(n: &str) -> String {
    let mut s: String = n
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if !s.starts_with(tmux::SESSION_PREFIX) && s.starts_with("va") {
        s = format!("{}-{}", tmux::SESSION_PREFIX, s);
    }
    if s.is_empty() {
        s = format!("{}session", tmux::SESSION_PREFIX);
    }
    s
}

/// 等会话的屏幕出现 Claude 输入框/底部提示，或进程死掉。
fn wait_ready(ctx: &Ctx, name: &str, timeout: Duration) -> bool {
    let dl = Instant::now() + timeout;
    loop {
        let screen = ctx.tmux.capture(name).unwrap_or_default();
        let pane = ctx.tmux.find_session(name);
        if let Some(p) = &pane {
            if p.pane_dead {
                return false;
            }
            let st = status::classify(p, &screen);
            if st.state != State::Unknown {
                return true;
            }
        }
        if Instant::now() >= dl {
            return false;
        }
        sleep_ms(200);
    }
}

// ---------------------------------------------------------------------------
// new（日常入口：在当前目录用某个快捷启动器起会话；同目录已有则直接接管）
// ---------------------------------------------------------------------------

fn cmd_new(ctx: &mut Ctx, args: NewArgs) -> Result<i32, String> {
    let dir_path = util::normalize_abs(args.dir.as_deref().unwrap_or("."))?;
    if !dir_path.is_dir() {
        return Err(format!("目录不存在：{}", dir_path.display()));
    }
    let dir = dir_path.to_string_lossy().to_string();

    // 每次 `vc new` 都在该目录新建一个会话（同目录可绑定多个）；不再复用已有会话。
    // 若想进入已有会话用 `vc attach <会话名>` 或 `vc a`（单会话时）。
    let _ = &args.second;
    let launcher_spec = args
        .launcher
        .clone()
        .unwrap_or_else(|| ctx.cfg.default.launcher.clone());
    // 先解析一次以便给出清晰的错误
    let _ = ctx.cfg.resolve_launcher(&launcher_spec)?;
    let start_args = StartArgs {
        dir: dir.clone(),
        launcher: Some(launcher_spec),
        extra_args: args.extra_args.clone(),
        resume: false,
        fresh: args.fresh,
        resume_id: args.resume_id.clone(),
        no_attach: args.no_attach,
        second: args.second,
        hold: args.hold,
        force: args.second,
        replace: false,
        envs: args.envs.clone(),
        name: args.name.clone(),
    };
    cmd_start(ctx, start_args)
}

// ---------------------------------------------------------------------------
// prompt（目录级便捷：当前目录已有会话就发，没有就 --launcher 新建再发）
// ---------------------------------------------------------------------------

fn cmd_prompt(ctx: &mut Ctx, args: PromptArgs) -> Result<i32, String> {
    let dir_path = util::normalize_abs(&args.dir)?;
    if !dir_path.is_dir() {
        return Err(format!("目录不存在：{}", dir_path.display()));
    }
    let dir = dir_path.to_string_lossy().to_string();
    let mine: Vec<PaneInfo> = ctx
        .managed_panes()
        .into_iter()
        .filter(|p| dir_of(p) == dir && !p.pane_dead)
        .collect();
    if mine.len() > 1 {
        let names: Vec<String> = mine.iter().map(|p| p.session.clone()).collect();
        return Err(format!(
            "当前目录有 {} 个会话：{}；请用 `vibe-anchor send <会话名> <文本>` 指定目标（支持 tab 补全）",
            mine.len(),
            names.join(", ")
        ));
    }
    let target: Option<String> = mine.first().map(|p| p.session.clone());
    let name = match target {
        Some(n) => n,
        None => {
            let start_args = StartArgs {
                dir: dir.clone(),
                launcher: args.launcher.clone(),
                extra_args: vec![],
                resume: false,
                fresh: false,
                resume_id: None,
                no_attach: true,
                second: false,
                hold: false,
                force: false,
                replace: false,
                envs: vec![],
                name: None,
            };
            ctx.json = false;
            let rc = cmd_start(ctx, start_args)?;
            if rc != 0 {
                return Err("目录没有会话且新建失败（看上面输出）".into());
            }
            // 新建后等就绪
            ctx.managed_panes()
                .into_iter()
                .filter(|p| dir_of(p) == dir && !p.pane_dead)
                .max_by_key(|p| p.created)
                .map(|p| p.session)
                .ok_or("新建的会话不见了")?
        }
    };
    let send_args = SendArgs {
        target: name,
        text: args.text,
        no_enter: false,
        delay: 0.15,
    };
    cmd_send(ctx, send_args)
}

// ---------------------------------------------------------------------------
// attach / release
// ---------------------------------------------------------------------------

/// attach 前给一句怎么安全退出的提示（写到 stderr，attach 接管屏幕前可见）。
fn print_attach_hint(ctx: &Ctx, name: &str) {
    if std::env::var("VIBE_ANCHOR_NO_HINT").is_ok() {
        return;
    }
    if let Some(p) = ctx.tmux.find_session(name) {
        if p.attached_count > 0 {
            eprintln!(
                "\n  该会话当前已有 {} 个终端连接：多个客户端共享同一会话（看到同一屏幕），\n  你输入的内容所有客户端都能看到；离开只分离你自己。\n",
                p.attached_count
            );
        }
    }
    if std::env::var_os("TMUX").is_some() && !ctx.tmux.same_server() {
        // 在用户的其它 tmux（比如 SSH 登录后默认的 tmux）里：外层会开一个 view 会话，
        // prefix 已禁用，按键直接穿透到内层 tmux，所以 Ctrl-b d 照样只分离内层。
        eprintln!(
            "\n  进入会话（你当前在其它 tmux 里，已自动开 view 窗口接入）…\n  离开本会话：按 Ctrl-z（推荐，只分离你自己并回到原来的 tmux 窗口）；Ctrl-b d 也可以\n"
        );
    } else {
        eprintln!(
            "\n  进入会话… 离开：按 Ctrl-z（推荐）或 Ctrl-b d（会话继续在后台跑，恢复进入前的 mode）\n"
        );
    }
    // 复制方式跟终端走：托管 tmux 不再接管鼠标；iTerm2 直接拖选即复制
    eprintln!(
        "  复制：{}",
        if is_iterm2() {
            "iTerm2 原生选区——按住鼠标拖选文字即进剪贴板，Cmd+V 粘贴（tmux 已关闭鼠标接管）"
        } else {
            "终端原生选区——拖选复制（tmux 已关闭鼠标接管），终端自身快捷键粘贴"
        }
    );
    eprintln!("  键盘 copy-mode：C-b [（或 C-a [）进入，y 复制（走 OSC52 进终端剪贴板）");
    eprintln!(
        "  回看多屏：PageUp / PageDown 翻 tmux 历史（滚轮滚的是终端自身回滚缓冲）；C-b [ 进 copy-mode，q 退出"
    );
    eprintln!("  关闭会话：vc k <会话> [<会话2> ...]（可一次关多个；或 TUI 里选中按 x 确认）");
    let _ = std::io::stderr().flush();
}

/// client-detached：最后一个客户端离开后恢复 mode，并在该目录 goal 因人类接管暂停时自动 resume。
const DETACH_HOOK_CMD: &str = r##"run-shell -b 's=#{session_name}; a=$(tmux display-message -p -t "$s" "#{session_attached}"); m=$(tmux show-options -t "$s" -q -v @va_mode); if [ "$a" = 0 ]; then if [ "$m" = hold ]; then p=$(tmux show-options -t "$s" -q -v @va_prev_mode); [ -z "$p" ] && p=auto; tmux set-option -t "$s" @va_mode "$p"; tmux set-option -t "$s" @va_prev_mode ""; fi; d=$(tmux show-options -t "$s" -q -v @va_dir); p=$(tmux display-message -p -t "$s" "#{pane_pid}" 2>/dev/null); [ -n "$d" ] && "'"__VG_BIN__"'" human-detach --dir "$d" --session "$s" ${p:+--pid "$p"} >/dev/null 2>&1 || true; fi'"##;

/// client-attached：客户端进入会话时在底部显示一条操作提示（几秒后自动消失）。
/// 解决「进去之后不知道怎么退出 / 怎么杀会话」的问题。
const ATTACH_HINT_HOOK_CMD: &str = r##"display-message -d 6000 '离开：Ctrl-z 或 Ctrl-b d · 再进：vc <会话|短号|session-id前缀> · 关闭：vc k <会话> [<会话2>] · 回看：PageUp/PageDown' "##;

/// detach hook / 其他 tmux run-shell 里需要调用的 vibe-anchor 可执行文件路径。
/// 启动脚本里 `${VIBE_ANCHOR_BIN:-vibe-anchor}` 的取值：
/// 1. 显式设置了 VIBE_ANCHOR_BIN（测试/打包/自编译场景自己指定）→ 原样透传；
/// 2. 否则优先 `~/.local/bin/vibe-anchor`（用户安装的那一份，升级后仍有效）；
/// 3. 再退回当前可执行文件（cargo run / target/debug 直接跑时就是它）。
///
/// 为什么不再只认 `~/.local/bin/vibe-anchor`：e2e（`target/debug/vibe-anchor`）和
/// 开发环境里这一份往往不存在，而 PATH 是启动脚本自己 export 的 anchored_path（可能
/// 不含 target/debug）——只写名字 `vibe-anchor` 会让兜底 `_rescue` 根本没被执行，
/// 死画面又回到「没有任何解释」的老问题。
fn va_bin_path() -> String {
    if let Ok(p) = std::env::var("VIBE_ANCHOR_BIN") {
        let p = p.trim();
        if !p.is_empty() {
            return p.to_string();
        }
    }
    let local = std::path::PathBuf::from(crate::util::home_dir()).join(".local/bin/vibe-anchor");
    if local.exists() {
        return local.to_string_lossy().to_string();
    }
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "vibe-anchor".into())
}

/// 查找独立二进制 vibe-goal：优先 ~/.local/bin/vibe-goal，其次 PATH。
/// goal 引擎已拆分到独立仓库 https://github.com/vibe-coding-labs/vibe-goal。
fn vibe_goal_bin_path() -> Option<String> {
    let home = crate::util::home_dir();
    let path = std::env::var("PATH").ok();
    find_vibe_goal(&home, path.as_deref())
}

/// 纯函数版查找逻辑（便于单测，不读环境变量）：~/.local/bin/vibe-goal 优先，其次 PATH。
fn find_vibe_goal(home: &str, path_env: Option<&str>) -> Option<String> {
    let local = std::path::PathBuf::from(home).join(".local/bin/vibe-goal");
    if local.is_file() && is_executable(&local) {
        return Some(local.to_string_lossy().to_string());
    }
    for d in path_env?.split(':') {
        if d.is_empty() {
            continue;
        }
        let cand = std::path::PathBuf::from(d).join("vibe-goal");
        if cand.is_file() && is_executable(&cand) {
            return Some(cand.display().to_string());
        }
    }
    None
}

/// client-detached hook / subprocess bridge 使用的 vibe-goal 路径（找不到时退回 "vibe-goal"）。
fn vg_bin_for_hook() -> String {
    vibe_goal_bin_path().unwrap_or_else(|| "vibe-goal".into())
}

/// 以子进程方式调用 vibe-goal（透传参数），返回捕获到的 stdout。
fn run_vibe_goal(args: &[&str]) -> Result<String, String> {
    let bin = vibe_goal_bin_path().ok_or_else(missing_vibe_goal_msg)?;
    let out = std::process::Command::new(&bin)
        .args(args)
        .output()
        .map_err(|e| format!("无法执行 {bin}：{e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// 构造 `vibe-goal kickoff` 参数：总是带 --dir 与 --session（tmux 会话），
/// 能从 pane 进程拿到 Claude 会话 ID 时再带 --session-id 精确定位。
fn kickoff_goal_args<'a>(dir: &'a str, session: &'a str, sid: Option<&'a str>) -> Vec<&'a str> {
    let mut v = vec!["kickoff", "--dir", dir, "--session", session];
    if let Some(s) = sid.map(str::trim).filter(|s| !s.is_empty()) {
        v.push("--session-id");
        v.push(s);
    }
    v
}

/// 构造 `vibe-goal human-attach` 参数：带 --dir/--session/--pid，能取到 Claude 会话 ID 时带 --session-id。
fn human_attach_goal_args(
    dir: &str,
    session: &str,
    sid: Option<&str>,
    pid: u32,
    dry_run: bool,
) -> Vec<String> {
    let mut v = vec![
        "human-attach".to_string(),
        "--dir".into(),
        dir.to_string(),
        "--session".into(),
        session.to_string(),
    ];
    if pid > 0 {
        v.push("--pid".into());
        v.push(pid.to_string());
    }
    if let Some(s) = sid.map(str::trim).filter(|s| !s.is_empty()) {
        v.push("--session-id".into());
        v.push(s.to_string());
    }
    if dry_run {
        v.push("--dry-run".into());
    }
    v
}

/// client-detached hook 是否包含按会话定位 + 自动恢复 goal 的新版动作。
/// 旧版（无 --session / 走 `vibe-anchor goal human-detach`）视为过期，attach 或 doctor --fix 时重装。
fn detach_hook_is_current(hook_cmd: &str) -> bool {
    hook_cmd.contains("va_mode")
        && hook_cmd.contains("human-detach")
        && hook_cmd.contains("--session")
        && !hook_cmd.contains("goal human-detach")
}

fn missing_vibe_goal_msg() -> String {
    "未找到 vibe-goal 二进制：goal 引擎已拆分到独立仓库 vibe-goal。\n请先安装：\
curl -fsSL https://github.com/vibe-coding-labs/vibe-goal/releases/latest/download/install.sh | bash\
（或从源码构建：git clone https://github.com/vibe-coding-labs/vibe-goal.git && cd vibe-goal && ./install.sh）\n\
安装后再运行 `vibe-anchor goal <子命令>`（会委托给 vibe-goal）。"
        .into()
}

/// 当前客户端终端是否 iTerm2（TERM_PROGRAM 由终端自己设置，iTerm2 会透传给 tmux 内进程）。
pub(crate) fn is_iterm2() -> bool {
    std::env::var("TERM_PROGRAM")
        .map(|v| v.to_ascii_lowercase().contains("iterm"))
        .unwrap_or(false)
}

/// 一站式设置：鼠标/复制交给终端原生选区（关掉 tmux 自己的 mouse），保留键盘 copy-mode 与 OSC52 剪贴板。
/// 托管 server 多为多人（mbp 的 iTerm2 / 002 的 tmux），所以在 mouse 的结论上以环境变量为准：
/// 交互 attach 时本机会带 TERM_PROGRAM；脚本 ensure 时为默认 off —— 二者都设 off，避免偷改用户设置。
pub(crate) fn install_terminal_ux(ctx: &Ctx) {
    install_ctrl_z_detach(ctx);
    // 关闭 tmux 自己的鼠标接管：拖选 / 滚轮都交给终端，iTerm2 下就能用原生选区复制。
    // 全局 + 每个托管会话都设（会话级会覆盖全局，老会话可能残留 mouse on）。
    let _ = ctx.tmux.run(&["set-option", "-g", "mouse", "off"]);
    for p in ctx.managed_panes() {
        let _ = ctx
            .tmux
            .run(&["set-option", "-t", &p.session, "mouse", "off"]);
    }
    // tmux 复制经 OSC52 直接进 iTerm2 / 终端剪贴板（3.0a 与 3.4 都支持）
    let _ = ctx.tmux.run(&["set-option", "-g", "set-clipboard", "on"]);
    // macOS 终端的复制能力：让 tmux 认为该终端支持 OSC52 + 剪贴板（对已是默认值的客户端等价）
    if is_iterm2() {
        let _ = ctx.tmux.run(&[
            "set-option",
            "-g",
            "-a",
            "terminal-features",
            "xterm*:clipboard:ccolour:cstyle:focus:title",
        ]);
    }
    // 回看多屏历史：mouse off 后滚轮交给终端，tmux 侧用 PageUp/PageDown（含 Shift 变体）翻页。
    // PPage 在普通模式进 copy-mode 并向上翻一页；NPage 在 copy-mode 里向下翻页，不在则忽略。
    let _ = ctx
        .tmux
        .run(&["bind-key", "-T", "root", "PPage", "copy-mode", "-u"]);
    let _ = ctx.tmux.run(&[
        "bind-key",
        "-T",
        "root",
        "NPage",
        "if-shell",
        "-F",
        "#{pane_in_mode}",
        "send-keys -X page-down",
        "display-message -d 1 \"\"",
    ]);
    let _ = ctx
        .tmux
        .run(&["bind-key", "-T", "root", "S-PPage", "copy-mode", "-u"]);
    let _ = ctx.tmux.run(&[
        "bind-key",
        "-T",
        "root",
        "S-NPage",
        "if-shell",
        "-F",
        "#{pane_in_mode}",
        "send-keys -X page-down",
        "display-message -d 1 \"\"",
    ]);
    // 进入会话时显示操作提示条（离开/关闭/回看），避免「进去出不来」。
    let _ = ctx
        .tmux
        .run(&["set-hook", "-g", "client-attached", ATTACH_HINT_HOOK_CMD]);
    // history-limit 是「创建 pane 时」读取的会话选项：全局设 50000，新会话才有 5 万行回看。
    // （会话级 set-option 对已创建的 pane 不生效，所以必须在 new-session 之前设全局。）
    let _ = ctx
        .tmux
        .run(&["set-option", "-g", "history-limit", "50000"]);
    // 键盘 copy-mode 保留：C-b [（或 prefix2 C-a [）都能进；y 复制并退出 copy-mode。
    // copy-selection-and-cancel 是 tmux 3.4 才有的命令，3.0a 不认 —— 先试它，失败再退回
    // copy-pipe-and-cancel（同样把选区写进粘贴缓冲 / OSC52 剪贴板），避免在 002 上把 y 绑坏。
    if ctx
        .tmux
        .run(&[
            "bind-key",
            "-T",
            "copy-mode",
            "y",
            "send-keys",
            "-X",
            "copy-selection-and-cancel",
        ])
        .is_err()
    {
        let _ = ctx.tmux.run(&[
            "bind-key",
            "-T",
            "copy-mode",
            "y",
            "send-keys",
            "-X",
            "copy-pipe-and-cancel",
        ]);
    }
}

/// 在 va 自己的 tmux server 上把 root 表的 C-z 绑成 detach-client：
/// attach 里按 Ctrl-z 只分离自己这个客户端（会话继续跑，mode 由 hook 恢复）。
/// 只作用于 va 的独立 server，不影响用户 default server 的键位。
fn install_ctrl_z_detach(ctx: &Ctx) {
    let _ = ctx
        .tmux
        .run(&["bind-key", "-T", "root", "C-z", "detach-client"]);
}

/// 在 tmux server 上挂全局 client-detached hook：任何客户端脱离会话时，
/// 若该会话 @va_mode=hold 且记着 @va_prev_mode，就自动恢复成进入前的模式。
/// 这样 Ctrl-b d、断网、kill 客户端、多客户端混合脱离都能兜住。
fn install_detach_hook(ctx: &Ctx, _name: &str) {
    // 每次 attach 都重新应用终端 UX（mouse off / set-clipboard on / copy-mode y）：
    // 老 server 上可能残留 mouse on，或者用户 ~/.tmux.conf 又把它改回去了。
    install_terminal_ux(ctx);
    // 旧版 hook 里写的是 `"<vibe-anchor>" goal human-detach`；拆分后改成直接调 vibe-goal。
    // 只有在缺失或仍是旧命令时才重设，避免每次 attach 都改全局 hook。
    let want = DETACH_HOOK_CMD.replace("__VG_BIN__", &vg_bin_for_hook());
    if let Ok(cur) = ctx.tmux.run(&["show-options", "-g", "client-detached"])
        && cur.contains(&want)
    {
        return; // 已是最新版本
    }
    let _ = ctx.tmux.run(&["set-hook", "-g", "client-detached", &want]);
}

fn attach_session(
    ctx: &mut Ctx,
    name: &str,
    set_hold: bool,
    release_on_exit: bool,
    prev_mode: Option<String>,
) -> Result<i32, String> {
    let cur_mode = ctx.tmux.get_opt(name, tmux::OPT_MODE);
    let prev = prev_mode.unwrap_or_else(|| {
        if cur_mode.is_empty() {
            "auto".into()
        } else {
            cur_mode.clone()
        }
    });
    let before = ctx.tmux.find_session(name);
    events::log_with(
        "attach.begin",
        name,
        &format!(
            "attach_session set_hold={} release_on_exit={} tty={}",
            set_hold,
            release_on_exit,
            std::env::var("TMUX_PANE").unwrap_or_default()
        ),
        json!({
            "attached_before": before.as_ref().map(|p| p.attached_count).unwrap_or(0),
            "mode_before": before.as_ref().map(|p| p.va_mode.clone()).unwrap_or_default(),
        }),
    );
    if set_hold {
        let _ = ctx.tmux.set_opt(name, tmux::OPT_MODE, "hold");
        let now = now_secs();
        let _ = Registry::update(|reg| {
            if let Some(rec) = reg.get_mut(name) {
                rec.mode = "hold".into();
                rec.last_attached_at = now;
            }
        });
        // 记下进入前的模式，供 detached 客户端（autostart unit）退出时恢复。
        // 多客户端同时 attach 时只保留第一个进入前的值，避免第二个客户端把 prev 覆盖成 hold。
        if ctx.tmux.get_opt(name, tmux::OPT_PREV_MODE).is_empty() {
            let _ = ctx.tmux.set_opt(name, tmux::OPT_PREV_MODE, &prev);
        }
    }
    install_detach_hook(ctx, name);
    print_attach_hint(ctx, name);
    let mode = ctx.tmux.attach_or_switch(name)?;
    events::log_with(
        "attach.mode",
        name,
        &format!("attach_or_switch -> {:?}", mode),
        json!({"mode": format!("{:?}", mode)}),
    );
    if mode != tmux::AttachMode::Attached {
        // 同一 server 的 switch-client 或外层 tmux 的 view 会话：mode 由对方/maintain；
        // 这里不能立刻改回，否则刚进入就变回 auto 了。
        return Ok(0);
    }
    // Attached：用户分离后返回。
    // 如果还有别的客户端连着（多 SSH 会话共享同一个 session），保持 hold，由
    // client-detached hook 在最后一个客户端离开时恢复进入前的模式。
    let still = ctx
        .tmux
        .find_session(name)
        .map(|p| p.attached_count > 0)
        .unwrap_or(false);
    if still && !release_on_exit {
        let _ = Registry::update(|reg| {
            if let Some(rec) = reg.get_mut(name) {
                rec.mode = "hold".into();
            }
        });
        return Ok(0);
    }
    let resume = ctx.tmux.get_opt(name, tmux::OPT_PREV_MODE);
    let new_mode = if release_on_exit {
        "auto".to_string()
    } else if !resume.is_empty() {
        let _ = ctx.tmux.set_opt(name, tmux::OPT_PREV_MODE, "");
        resume
    } else {
        prev
    };
    let _ = ctx.tmux.set_opt(name, tmux::OPT_MODE, &new_mode);
    let _ = Registry::update(|reg| {
        if let Some(rec) = reg.get_mut(name) {
            rec.mode = new_mode.clone();
        }
    });
    events::log(
        "attach.end",
        name,
        &format!("detached; mode restored to {new_mode}"),
    );
    Ok(0)
}

fn cmd_attach(ctx: &mut Ctx, args: AttachArgs) -> Result<i32, String> {
    let target = match &args.target {
        Some(t) => t.clone(),
        None => {
            let dir = util::normalize_abs(".")?.to_string_lossy().to_string();
            let mine: Vec<PaneInfo> = ctx
                .managed_panes()
                .into_iter()
                .filter(|p| dir_of(p) == dir && !p.pane_dead)
                .collect();
            if mine.len() > 1 {
                let names: Vec<String> = mine.iter().map(|p| p.session.clone()).collect();
                return Err(format!(
                    "当前目录有 {} 个会话：{}；请指定要进入的会话名（vc attach <会话名>，支持 tab 补全）",
                    mine.len(),
                    names.join(", ")
                ));
            }
            dir
        }
    };
    let r = match resolve_target_quiet(ctx, &target)? {
        Some(r) => r,
        None => {
            // 优先级：Session > 脚本。没匹配到已有会话时，若目标是一个可执行的启动器脚本
            // （如 `vc cc-agent-001`），按 `vc new <launcher>` 在当前目录新建并进入。
            if let Some(l) = launcher_script_for(ctx, &target) {
                if args.dry_run {
                    println!(
                        "[dry-run] 未匹配到会话，`{target}` 识别为启动器脚本（{}）→ 将在当前目录新建会话并进入（等价 `vibe-anchor new {target}`）",
                        l.command
                    );
                    return Ok(0);
                }
                let new_args = NewArgs {
                    launcher: Some(target.clone()),
                    dir: None,
                    extra_args: vec![],
                    fresh: false,
                    resume_id: None,
                    no_attach: false,
                    second: false,
                    hold: false,
                    envs: vec![],
                    name: None,
                };
                return cmd_new(ctx, new_args);
            }
            if looks_like_session_id(&target) {
                return Err(format!(
                    "找不到会话 `{target}`：看起来像 Claude session id（全量或前缀），但当前没有会话匹配它（可用 `vibe-anchor list --all` 确认该会话是否还活着）。"
                ));
            }
            return Err(format!(
                "找不到会话 `{target}`（用 `vibe-anchor list` 看有哪些；目标可以是会话名、短序号如 2、<slug>-2、Claude session_id 前缀、目录，或可执行的启动器脚本如 cc-agent-001）"
            ));
        }
    };
    let name = r.pane.session.clone();
    if !r.pane.is_managed() {
        // 非托管会话也能 attach，但不动元数据
        if args.dry_run {
            println!("tmux attach-session -t {name}");
            return Ok(0);
        }
        let _ = ctx.tmux.attach_session_raw(&name);
        return Ok(0);
    }
    // 人类要接管了：先把这个目录里跑了很久的 goal 暂停，避免 Stop hook 和人在同一个终端里抢输入。
    // goal 引擎在独立二进制 vibe-goal 中，这里通过子进程委托（human-attach 负责 pause_for_human）。
    {
        let dir = dir_of(&r.pane);
        // 传递会话标识（tmux 会话 + pane 进程所属 Claude 会话 ID）：
        // human-attach 只暂停这个会话的 goal，不碰同目录其他会话。
        let sid = util::proc_session_id(r.pane.pane_pid);
        let vg_args =
            human_attach_goal_args(&dir, &name, sid.as_deref(), r.pane.pane_pid, args.dry_run);
        let vg_refs: Vec<&str> = vg_args.iter().map(String::as_str).collect();
        if let Ok(out) = run_vibe_goal(&vg_refs)
            && !out.is_empty()
        {
            print!("{out}");
        }
    }
    let cur_mode = ctx.tmux.get_opt(&name, tmux::OPT_MODE);
    if args.dry_run {
        println!(
            "mode {} -> hold; tmux {} -t {}; 退出后恢复为 {}",
            if cur_mode.is_empty() {
                "auto"
            } else {
                &cur_mode
            },
            if std::env::var_os("TMUX").is_some() {
                "switch-client"
            } else {
                "attach-session"
            },
            name,
            if args.release_on_exit {
                "auto"
            } else {
                if cur_mode.is_empty() {
                    "auto"
                } else {
                    &cur_mode
                }
            },
        );
        return Ok(0);
    }
    if args.no_switch {
        install_detach_hook(ctx, &name);
        // detached 客户端（systemd unit）：进入前让 mode 变 hold，退出时恢复进入前记录
        if !args.no_hold {
            let prev = if cur_mode.is_empty() {
                "auto".to_string()
            } else {
                cur_mode
            };
            let _ = ctx.tmux.set_opt(&name, tmux::OPT_MODE, "hold");
            if ctx.tmux.get_opt(&name, tmux::OPT_PREV_MODE).is_empty() {
                let _ = ctx.tmux.set_opt(&name, tmux::OPT_PREV_MODE, &prev);
            }
        }
        let _ = ctx.tmux.attach_session_raw(&name);
        if !args.no_hold {
            let resume = ctx.tmux.get_opt(&name, tmux::OPT_PREV_MODE);
            let new_mode = if resume.is_empty() {
                "auto".to_string()
            } else {
                resume
            };
            let _ = ctx.tmux.set_opt(&name, tmux::OPT_MODE, &new_mode);
            let _ = ctx.tmux.set_opt(&name, tmux::OPT_PREV_MODE, "");
        }
        return Ok(0);
    }
    let prev = if cur_mode.is_empty() {
        "auto".to_string()
    } else {
        cur_mode
    };
    attach_session(ctx, &name, !args.no_hold, args.release_on_exit, Some(prev))
}

fn cmd_release(ctx: &mut Ctx, args: ReleaseArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    let name = r.pane.session.clone();
    let pane = ctx.tmux.find_session(&name).ok_or("会话消失了")?;
    agent_guard(&pane, "release")?;
    let st = if r.screen.is_empty() {
        r.status.state
    } else {
        status::classify(&pane, &r.screen).state
    };
    let force = std::env::var("VIBE_ANCHOR_FORCE").ok().as_deref() == Some("1");
    if matches!(st, State::Working) && !force {
        return Err(format!(
            "会话 {name} 正在运行（working），现在释放可能和自动回合抢输入；确认要打断请用 VIBE_ANCHOR_FORCE=1 va release {name}"
        ));
    }
    events::log_with(
        "release",
        &name,
        "human/script released session to auto mode",
        json!({"attached_before": pane.attached_count, "mode_before": pane.va_mode}),
    );
    ctx.tmux.set_opt(&name, tmux::OPT_MODE, "auto")?;
    let _ = Registry::update(|reg| {
        if let Some(rec) = reg.get_mut(&name) {
            rec.mode = "auto".into();
        }
    });
    if ctx.json {
        println!("{}", json!({"ok": true, "session": name, "mode": "auto"}));
    } else {
        println!("已交还自动模式：{name}（state={}）", st.label());
    }
    Ok(0)
}

fn cmd_detach(ctx: &mut Ctx, args: DetachArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    agent_guard(&r.pane, "detach")?;
    let name = r.pane.session.clone();
    events::log_with(
        "detach",
        &name,
        &format!(
            "detach-client -s {} (attached={})",
            name, r.pane.attached_count
        ),
        json!({"attached_before": r.pane.attached_count, "mode_before": r.pane.va_mode}),
    );
    let out = ctx.tmux.run(&["detach-client", "-s", &name]);
    match out {
        Ok(_) => {
            if ctx.json {
                println!("{}", json!({"ok": true, "session": name}));
            } else {
                println!("已分离 {name}（会话继续在后台运行）");
            }
            Ok(0)
        }
        Err(e) => {
            if e.contains("no client") || e.contains("can't find") {
                if ctx.json {
                    println!("{}", json!({"ok": true, "session": name, "detached": 0}));
                } else {
                    println!("{name} 当前没有已连接的客户端，无需分离");
                }
                Ok(0)
            } else {
                Err(e)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// send / capture
// ---------------------------------------------------------------------------

fn cmd_send(ctx: &mut Ctx, args: SendArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    let name = r.pane.session.clone();
    if r.pane.pane_dead {
        return Err(format!(
            "会话 {name} 进程已退出，先 `vibe-anchor restart {name}`"
        ));
    }
    let text = args.text.join(" ");
    // 多行文本：逐行发送（避免行间被 shell 吞掉）
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        ctx.tmux.send_text(&name, line)?;
        if i + 1 < lines.len() {
            // 行间用 C-j（插入换行不提交）
            ctx.tmux.send_key(&name, "C-j")?;
        }
    }
    if !args.no_enter {
        sleep_ms((args.delay * 1000.0).max(0.0) as u64);
        ctx.tmux.send_enter(&name)?;
    }
    if ctx.json {
        println!("{}", json!({"ok": true, "session": name, "sent": text}));
    } else {
        println!(
            "已发送到 {name}：{}",
            truncate_width(&text.replace('\n', " "), 100)
        );
    }
    Ok(0)
}

fn cmd_capture(ctx: &mut Ctx, args: CaptureArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    let name = r.pane.session.clone();
    let full = ctx.tmux.capture(&name)?;
    let lines: Vec<&str> = full.lines().collect();
    let start = lines.len().saturating_sub(args.lines);
    let out: String = lines[start..].join("\n");
    if ctx.json {
        println!("{}", json!({"session": name, "text": out}));
    } else {
        println!("{out}");
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// anchor（PNG 快照）
// ---------------------------------------------------------------------------

fn cmd_anchor(ctx: &mut Ctx, args: AnchorArgs) -> Result<i32, String> {
    let panes: Vec<PaneInfo> = if let Some(t) = &args.target {
        vec![resolve_target(ctx, t)?.pane]
    } else {
        ctx.managed_panes()
    };
    if panes.is_empty() {
        return Err("没有锚定会话可渲染".into());
    }
    let out_dir = match &args.out {
        Some(d) => PathBuf::from(d),
        None => {
            let p = launch::state_dir().join("outputs");
            p
        }
    };
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("创建输出目录失败：{e}"))?;

    let mut paths = Vec::new();
    for p in &panes {
        let screen = ctx.tmux.capture(&p.session).unwrap_or_default();
        let path = out_dir.join(if panes.len() == 1 {
            format!("{}.png", slug_for_dir(&dir_of(p)))
        } else {
            format!("{}.png", p.session)
        });
        output::render_png(p, &screen, &path)?;
        paths.push(path);
    }
    if ctx.json {
        println!("{}", json!({"ok": true, "files": paths}));
    } else {
        for p in &paths {
            println!("{}", p.display());
        }
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// run（可选先 /compact，再在空闲时发任务）
// ---------------------------------------------------------------------------

fn cmd_run(ctx: &mut Ctx, args: RunArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    let name = r.pane.session.clone();
    if r.pane.pane_dead {
        return Err(format!("会话 {name} 进程已退出，先 restart"));
    }
    if args.interrupt {
        ctx.tmux.send_key(&name, "Escape")?;
        sleep_ms(300);
    }
    if args.compact {
        ctx.tmux.send_text(&name, "/compact")?;
        sleep_ms(150);
        ctx.tmux.send_enter(&name)?;
        // 等回到提示符
        if !wait_state(
            ctx,
            &name,
            &[State::Idle],
            Duration::from_secs(args.wait.max(10)),
        ) {
            return Err(format!(
                "`{name}` 的 /compact 没有在 {}s 内结束",
                args.wait.max(10)
            ));
        }
    }
    // 等空闲（最多 wait 秒）
    if !wait_state(ctx, &name, &[State::Idle], Duration::from_secs(args.wait)) {
        return Err(format!(
            "等 `{name}` 空闲超时（{}s，状态 {}）；可用 --interrupt 打断或加 --wait",
            args.wait,
            current_state(ctx, &name).label()
        ));
    }
    let text = args.text.join(" ");
    ctx.tmux.send_text(&name, &text)?;
    sleep_ms(150);
    ctx.tmux.send_enter(&name)?;
    if ctx.json {
        println!("{}", json!({"ok": true, "session": name, "sent": text}));
    } else {
        println!("已投递任务到 {name}：{}", truncate_width(&text, 100));
    }
    Ok(0)
}

fn current_state(ctx: &Ctx, name: &str) -> State {
    let pane = ctx.tmux.find_session(name);
    match pane {
        Some(p) => {
            let screen = ctx.tmux.capture(name).unwrap_or_default();
            status::classify(&p, &screen).state
        }
        None => State::Dead,
    }
}

fn wait_state(ctx: &Ctx, name: &str, want: &[State], timeout: Duration) -> bool {
    let dl = Instant::now() + timeout;
    loop {
        let st = current_state(ctx, name);
        if want.contains(&st) {
            return true;
        }
        if Instant::now() >= dl {
            return false;
        }
        sleep_ms(250);
    }
}

// ---------------------------------------------------------------------------
// restart / kill
// ---------------------------------------------------------------------------

/// 把重启后的启动器信息写入 registry 快照（纯函数，便于测试）。
/// 已有记录只更新启动器相关字段（保留 lock 内读到的最新统计）；旧记录里没有的新建一行，
/// 沿用 old 的 created_at 等字段。
#[allow(clippy::too_many_arguments)]
fn apply_restart_registry(
    reg: &mut Registry,
    name: &str,
    dir: &str,
    launcher_name: &str,
    launcher_cmd: &str,
    extra: &[String],
    mode: &str,
    old: Option<&SessionRec>,
) {
    if let Some(rec) = reg.get_mut(name) {
        rec.dir = dir.into();
        rec.launcher = launcher_name.into();
        rec.command = launcher_cmd.into();
        rec.args = extra.to_vec();
        rec.mode = mode.into();
        return;
    }
    let (created_at, last_activity, last_attached_at, active_secs, last_sample_at, last_state) =
        match old {
            Some(r) => (
                r.created_at,
                r.last_activity.clone(),
                r.last_attached_at,
                r.active_secs,
                r.last_sample_at,
                r.last_state.clone(),
            ),
            None => (now_secs(), String::new(), 0, 0, 0, String::new()),
        };
    reg.upsert(SessionRec {
        session: name.into(),
        dir: dir.into(),
        launcher: launcher_name.into(),
        command: launcher_cmd.into(),
        args: extra.to_vec(),
        mode: mode.into(),
        created_at,
        last_activity,
        last_attached_at,
        active_secs,
        last_sample_at,
        last_state,
    });
}

#[allow(clippy::too_many_arguments)]
fn sync_restart_registry(
    name: &str,
    dir: &str,
    launcher_name: &str,
    launcher_cmd: &str,
    extra: &[String],
    mode: &str,
    old: Option<&SessionRec>,
) -> Result<(), String> {
    Registry::update(|reg| {
        apply_restart_registry(
            reg,
            name,
            dir,
            launcher_name,
            launcher_cmd,
            extra,
            mode,
            old,
        )
    })
}

fn cmd_restart(ctx: &mut Ctx, args: RestartArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    agent_guard(&r.pane, "restart")?;
    let p = r.pane.clone();
    if !p.is_managed() {
        return Err(format!(
            "{} 不是 vibe-anchor 托管的会话，无法重启",
            p.session
        ));
    }
    if args.attach && args.no_attach {
        return Err("--attach 和 --no-attach 不能同时使用".into());
    }
    if args.fresh && args.resume_id.is_some() {
        return Err("--fresh 和 --resume-id 不能同时使用".into());
    }
    // 是否顺手接管：--attach 强制进入；--no-attach 强制后台；
    // 都没给时，交互式终端（tty）里默认进入，管道/脚本里保持后台，行为与 `vc <脚本>` 新建的一致。
    let enter = restart_should_attach(
        args.attach,
        args.no_attach,
        std::io::stdin().is_terminal(),
        ctx.json,
    );
    let dir = dir_of(&p);
    let name = p.session.clone();
    let old_launcher_name = if p.va_launcher.is_empty() {
        ctx.cfg.default.launcher.clone()
    } else {
        p.va_launcher.clone()
    };
    let rec = Registry::load().get(&name).cloned();
    let old_args: Vec<String> = rec.as_ref().map(|r| r.args.clone()).unwrap_or_default();
    let old_base_args: Vec<String> = ctx
        .cfg
        .resolve_launcher(&old_launcher_name)
        .map(|l| l.base_args)
        .unwrap_or_default();

    // --env K=V 校验 + 解析
    let mut extra_env: Vec<(String, String)> = Vec::new();
    for kv in &args.envs {
        match kv.split_once('=') {
            Some((k, v)) if !k.trim().is_empty() => {
                extra_env.push((k.trim().to_string(), v.to_string()))
            }
            _ => return Err(format!("--env 需要 K=V 形式：{kv}")),
        }
    }

    // 新启动器：--launcher 指定则切换，否则沿用当前启动器
    let new_launcher_spec = args
        .launcher
        .clone()
        .unwrap_or_else(|| old_launcher_name.clone());
    let launcher = ctx.cfg.resolve_launcher(&new_launcher_spec)?;
    if which(&launcher.command).is_none() {
        return Err(format!(
            "启动器不存在：`{}` 不在 PATH 上（用 `vibe-anchor doctor` 看可用启动器）",
            launcher.command
        ));
    }
    // 进程还活着时先读旧 Claude session_id（kill 前读不到就没了），用于 --resume 接续同一对话
    let old_sid = if p.pane_dead {
        None
    } else {
        util::proc_session_id(p.pane_pid)
    };
    let new_is_claude = launch::is_claude_family(&launcher.name, &launcher.command);
    let old_was_fresh = old_args.iter().any(|a| a == "--va-fresh");
    let effective_fresh =
        args.fresh || (old_was_fresh && args.resume_id.is_none() && old_sid.is_none());
    let extra: Vec<String> = launch::restart_extra_args(
        &old_args,
        &old_base_args,
        &launcher.base_args,
        new_is_claude,
        old_sid.as_deref(),
        effective_fresh,
        args.resume_id.as_deref(),
        &args.extra_args,
    );
    // 实际生效的续跑目标（用于事件与输出）：显式 --resume-id 优先，其次活进程 sid，
    // 最后是旧参数里原样保留的显式 --resume <id>（pane 已死时）。
    let resumed_sid: Option<String> = if effective_fresh {
        None
    } else if let Some(id) = &args.resume_id {
        Some(id.clone())
    } else if new_is_claude {
        match old_sid.clone() {
            Some(sid) => Some(sid),
            None => match launch::explicit_resume_arg(&extra) {
                Some(launch::ExplicitResume::Id(id)) => Some(id),
                _ => None,
            },
        }
    } else {
        None
    };

    // 重新生成脚本（目录可能重新存在/脚本被清理）；STATUSBAR_LAUNCHER 随新启动器更新。
    // --dry-run 不写盘：只报告会做什么，避免「看一眼」也改现场。
    let script_path = launch::run_script_path(&name);
    let script = launch::render_script_env(
        &ctx.cfg,
        &name,
        &dir,
        &launcher.name,
        &launcher.command,
        &extra,
        &extra_env,
    );
    if !args.dry_run {
        launch::write_script(&script_path, &script)?;
    }

    if args.dry_run {
        // 只报告「会做什么」：不写脚本、不动 tmux / registry
        if ctx.json {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "dry_run": true,
                    "session": name,
                    "dir": dir,
                    "launcher": launcher.name,
                    "launcher_from": old_launcher_name,
                    "args": extra,
                    "resumed_session_id": resumed_sid,
                    "fresh": effective_fresh,
                    "attached": enter,
                    "pane_dead": p.pane_dead,
                })
            );
        } else {
            println!(
                "[dry-run] 将重新拉起：{name}（{dir}） 启动器：{old_launcher_name} → {}（pane_dead={}）",
                launcher.name, p.pane_dead
            );
            if let Some(sid) = &resumed_sid {
                println!("  接续对话：--resume {sid}");
            } else if effective_fresh {
                println!("  接续对话：不接续（fresh）");
            }
            println!(
                "  随后{}",
                if enter {
                    "接管会话（hold，退出后恢复进入前模式）"
                } else {
                    "保持后台（不进入）"
                }
            );
        }
        return Ok(0);
    }

    events::log_with(
        "restart",
        &name,
        &format!(
            "restart_session {} launcher {} -> {} (resume={} attached={} mode={} dead={})",
            name,
            old_launcher_name,
            launcher.name,
            resumed_sid
                .as_deref()
                .map(|s| s.to_string())
                .unwrap_or_else(|| if effective_fresh {
                    "fresh".into()
                } else {
                    "auto".into()
                }),
            p.attached_count,
            p.va_mode,
            p.pane_dead
        ),
        json!({
            "attached_before": p.attached_count,
            "mode_before": p.va_mode,
            "launcher_from": old_launcher_name,
            "launcher_to": launcher.name,
            "resumed_session_id": resumed_sid,
            "fresh": effective_fresh,
            "args": extra,
        }),
    );

    let mut envs: Vec<(String, String)> = vec![
        ("PATH".into(), launch::anchored_path()),
        ("LANG".into(), launch::anchored_lang()),
        ("TERM".into(), "tmux-256color".into()),
        // 与 cmd_start 一致：脚本尾部的 `_rescue` 兜底要能找到二进制（详见 cmd_start）。
        ("VIBE_ANCHOR_BIN".into(), va_bin_path()),
    ];
    for k in ["HOME", "USER", "LOGNAME", "SHELL", "COLORTERM"] {
        if let Ok(v) = std::env::var(k) {
            envs.push((k.into(), v));
        }
    }
    for (k, v) in launch::config_env(&ctx.cfg) {
        envs.push((k, v));
    }
    for (k, v) in &extra_env {
        envs.push((k.clone(), v.clone()));
    }
    let mode = if is_auto(&p) { "auto" } else { "hold" };

    if p.pane_dead {
        // 置换已死 pane；tmux >= 3.2 用 respawn-pane -e 透传环境变量
        let cmd = format!("exec sh {}", util::sh_quote(&script_path.to_string_lossy()));
        let mut rargv: Vec<String> = vec![
            "respawn-pane".into(),
            "-k".into(),
            "-t".into(),
            name.clone(),
            "-c".into(),
            dir.clone(),
        ];
        if tmux_supports_env() {
            for (k, v) in &envs {
                rargv.push("-e".into());
                rargv.push(format!("{k}={v}"));
            }
        }
        rargv.push(cmd);
        let refs: Vec<&str> = rargv.iter().map(|s| s.as_str()).collect();
        ctx.tmux.run(&refs)?;
        set_meta(ctx, &name, &dir, &launcher.name, &launcher.command, mode)?;
        sync_restart_registry(
            &name,
            &dir,
            &launcher.name,
            &launcher.command,
            &extra,
            mode,
            rec.as_ref(),
        )?;
        ctx.reload_registry();
    } else {
        // 还活着：杀掉会话，按同 key 重新拉起（tmux metadata 与 Registry 由 tmux_start 同步）
        let _ = ctx.tmux.kill_session(&name);
        sleep_ms(200);
        tmux_start(
            ctx,
            &name,
            &dir,
            ctx.cfg.tmux.cols.max(60),
            ctx.cfg.tmux.rows.max(20),
            &envs,
            &launcher.name,
            &launcher.command,
            &extra,
            !is_auto(&p),
            &script_path,
        )?;
        sync_restart_registry(
            &name,
            &dir,
            &launcher.name,
            &launcher.command,
            &extra,
            mode,
            rec.as_ref(),
        )?;
        ctx.reload_registry();
    }
    // tmux_start / set_meta 会把 @va_created 重置为当前时间；restart 保留原创建时间
    if p.va_created > 0 {
        let _ = ctx
            .tmux
            .set_opt(&name, tmux::OPT_CREATED, &p.va_created.to_string());
    }
    let _ = wait_ready(ctx, &name, Duration::from_secs(8));
    if ctx.json {
        println!(
            "{}",
            json!({
                "ok": true,
                "session": name,
                "dir": dir,
                "launcher": launcher.name,
                "launcher_command": launcher.command,
                "launcher_from": old_launcher_name,
                "args": extra,
                "resumed_session_id": resumed_sid,
                "fresh": effective_fresh,
                "attached": enter,
            })
        );
    } else {
        if args.launcher.is_some() && old_launcher_name != launcher.name {
            println!(
                "已重新拉起：{name}（{dir}） 启动器：{old_launcher_name} → {}",
                launcher.name
            );
        } else {
            println!("已重新拉起：{name}（{dir}） 启动器：{}", launcher.name);
        }
        if let Some(sid) = &resumed_sid {
            println!("  接续对话：--resume {sid}");
        } else if effective_fresh {
            println!("  接续对话：不接续（fresh）");
        }
    }
    if !enter {
        return Ok(0);
    }
    // 与 `cmd_attach` 同一套接管语义：先暂停该会话的 goal（human-attach），
    // 再切 hold、进入 tmux（退出后恢复进入前的模式）。
    let pane = ctx.tmux.find_session(&name).ok_or("重启后的会话不见了")?;
    let sid = util::proc_session_id(pane.pane_pid);
    let vg_args = human_attach_goal_args(&dir, &name, sid.as_deref(), pane.pane_pid, false);
    let vg_refs: Vec<&str> = vg_args.iter().map(String::as_str).collect();
    if let Ok(out) = run_vibe_goal(&vg_refs)
        && !out.is_empty()
    {
        print!("{out}");
    }
    let cur_mode = ctx.tmux.get_opt(&name, tmux::OPT_MODE);
    let prev = if cur_mode.is_empty() {
        "auto".to_string()
    } else {
        cur_mode
    };
    attach_session(ctx, &name, true, false, Some(prev))
}

/// 纯函数：restart 结束后是否立刻接管会话。
/// 显式 --attach / --no-attach 优先；都没给时只在「交互式终端且非 JSON 输出」时进入，
/// 这样脚本/管道里 `vc restart <会话>` 的行为与 `vc k` + `vc <脚本>` 一致，不会卡住。
pub(crate) fn restart_should_attach(
    force_attach: bool,
    force_no_attach: bool,
    stdin_tty: bool,
    json: bool,
) -> bool {
    if force_no_attach || json {
        return false;
    }
    force_attach || stdin_tty
}

/// 解析 `vc switch` 的参数：谁是目标会话、谁是启动器。
/// 纯函数：一律解析成 (会话目标, 启动器)。
/// - `vc switch`（都没有）：会话 = 当前目录（`switch` 默认接管，所以没有启动器可换）
/// - `vc switch 004`：第二个词不像启动器 → 当作会话目标，启动器取配置默认（再要点明）
/// - `vc switch 004 --launcher B`：004 是会话，B 是新启动器
/// - `vc switch cc-opendesign-004`：唯一一个词是可执行启动器 → 会话 = 当前目录
/// - `vc switch 004 cc-opendesign-005`：脚本到脚本（换脚本），会话 = 当前目录
fn switch_targets(
    first: Option<String>,
    launcher: Option<String>,
    is_launcher: impl Fn(&str) -> bool,
) -> Result<(String, Option<String>), String> {
    match (first, launcher) {
        // 明确给了 --launcher：位置参数就是会话目标
        (Some(t), Some(l)) => Ok((t, Some(l))),
        (Some(t), None) if is_launcher(&t) => Ok((".".to_string(), Some(t))),
        (Some(t), None) => Ok((t, None)),
        (None, Some(l)) => Ok((".".into(), Some(l))),
        (None, None) => Ok((".".into(), None)),
    }
}

fn cmd_switch(ctx: &mut Ctx, args: SwitchArgs) -> Result<i32, String> {
    let (target, launcher) = switch_targets(args.target.clone(), args.launcher.clone(), |t| {
        launcher_script_for(ctx, t).is_some()
    })?;

    // 目标已经是会话：直接用 restart 的原地换脚本 + 接管语义（一套实现，不重复）。
    if resolve_target_quiet(ctx, &target)?.is_some() {
        if launcher.is_none() {
            return Err(format!(
                "`vc switch {target}` 少给了新启动器：写成 `vc switch {target} --launcher <启动器>`，\
或直接 `vc switch <启动器>`（在当前会话上换）"
            ));
        }
        let restart = RestartArgs {
            target,
            launcher,
            extra_args: args.extra_args,
            fresh: args.fresh,
            resume_id: args.resume_id,
            envs: args.envs,
            attach: args.attach,
            no_attach: args.no_attach,
            dry_run: args.dry_run,
        };
        return cmd_restart(ctx, restart);
    }

    // 目标不是已有会话：按「用这个启动器在当前目录新建并接管」处理（与 `vc <脚本>` 一致）。
    let Some(l) = launcher else {
        return Err(format!(
            "找不到会话 `{target}`，全仓库也没有启动脚本叫这个名字；\
换现有会话用 `vc switch <会话> --launcher <新启动器>`，新开会话用 `vc switch <启动器名>`"
        ));
    };
    if args.resume_id.is_some() {
        return Err("新开会话不能 --resume-id；先在已有会话上换脚本".into());
    }
    if args.dry_run {
        return Err(format!(
            "[dry-run] 当前目录没有会话，`vc switch` 将用 `{l}` 新建并接管；\
确认现场后用 `vc new {l}`（或去掉 --dry-run）"
        ));
    }
    let new_args = NewArgs {
        launcher: Some(l),
        dir: None,
        extra_args: args.extra_args,
        fresh: args.fresh,
        resume_id: None,
        // --attach/--dry-run 不传给 cmd_new（它没有这两个开关）：dry-run 在新建路径上
        // 直接拒绝，attach 在交互终端里本来就会进入。
        no_attach: args.no_attach || ctx.json,
        second: false,
        hold: false,
        envs: args.envs,
        name: None,
    };
    // 新建路径与 `vc <脚本>` 完全一致（cmd_new 自己决定是否进入）。
    cmd_new(ctx, new_args)?;
    Ok(0)
}

/// 纯函数：关闭这个会话是否需要选择性确认（有人连接或人工接管 hold）。
pub(crate) fn kill_needs_confirm(attached_count: u32, va_mode: &str, force: bool) -> bool {
    !force && (attached_count > 0 || va_mode == "hold")
}

fn cmd_kill(ctx: &mut Ctx, args: KillArgs) -> Result<i32, String> {
    // 支持一次传多个目标（vc k va-a-1 va-b-2 cc-agent-003 ...）；省略目标 = 当前目录绑定的会话。
    let targets: Vec<String> = if args.targets.is_empty() {
        let dir = util::normalize_abs(".")?.to_string_lossy().to_string();
        let mine: Vec<PaneInfo> = ctx
            .managed_panes()
            .into_iter()
            .filter(|p| dir_of(p) == dir)
            .collect();
        if mine.len() > 1 {
            let names: Vec<String> = mine.iter().map(|p| p.session.clone()).collect();
            return Err(format!(
                "当前目录有 {} 个会话：{}；请指定要关闭的会话名（vc k <会话> [<会话> ...]），或用通配符一次关闭全部（vck '*' / vc k '*'；全局加 --all）",
                mine.len(),
                names.join(", ")
            ));
        }
        vec![dir]
    } else {
        args.targets.clone()
    };

    // 先解析并校验全部目标，再统一执行：不会有「关了一半才发现目标非法」。
    let force = args.force || args.yes;
    let mut resolved: Vec<Resolved> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    // 通配符默认范围：当前目录绑定的会话（只关本项目的 `*`）；--all 才放开到全部托管会话。
    // 模式里带 `/`（目录绝对/相对路径的 glob）时自然跨目录，不受当前目录范围限制。
    let cwd_abs = util::normalize_abs(".")?.to_string_lossy().to_string();
    for t in &targets {
        if is_glob_pattern(t) {
            let scope = if args.all || t.contains('/') {
                None
            } else {
                Some(cwd_abs.as_str())
            };
            match expand_glob_target(ctx, t, scope) {
                Ok(rs) => {
                    if rs.is_empty() {
                        errors.push(format!(
                            "通配符 `{t}` 没有匹配到任何会话（{}）",
                            if let Some(d) = scope {
                                format!("范围：当前目录 {d}；要匹配全部托管会话请加 --all")
                            } else {
                                "范围：全部托管会话".to_string()
                            }
                        ));
                        continue;
                    }
                    for r in rs {
                        if force {
                            resolved.push(r);
                        } else if let Err(e) = agent_guard(&r.pane, "kill") {
                            errors.push(e);
                        } else {
                            resolved.push(r);
                        }
                    }
                }
                Err(e) => errors.push(e),
            }
            continue;
        }
        match resolve_target(ctx, t) {
            Ok(r) => {
                if force {
                    // -f/--force：跳过护栏与选择性确认，强制关闭
                    resolved.push(r);
                } else if let Err(e) = agent_guard(&r.pane, "kill") {
                    errors.push(e);
                } else {
                    resolved.push(r);
                }
            }
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        // 任何目标无效/被护栏拒绝：不执行任何 kill，整体报错（原子语义，便于脚本使用）。
        return Err(errors.join("；"));
    }
    if resolved.is_empty() {
        return Err("没有匹配到可关闭的会话".into());
    }
    // 去重（同一会话被多个别名指向时只关一次）
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    resolved.retain(|r| seen.insert(r.pane.session.clone()));

    // 选择性确认：只有存在「有人连接 / 人工接管 hold」的会话且未加 -f 时才询问；
    // 无人连接的普通会话直接关闭（不烦人）；非 tty（脚本/管道）拒绝并提示加 -f。
    // 通配符一次匹配多个会话时也只问一次，并列出所有风险会话。
    if !force {
        let risky: Vec<&Resolved> = resolved
            .iter()
            .filter(|r| kill_needs_confirm(r.pane.attached_count, &r.pane.va_mode, force))
            .collect();
        if !risky.is_empty() {
            let desc: Vec<String> = risky
                .iter()
                .map(|r| {
                    format!(
                        "{}（attached={} mode={}）",
                        r.pane.session, r.pane.attached_count, r.pane.va_mode
                    )
                })
                .collect();
            if std::io::stdin().is_terminal() {
                // 交互终端：问 y/N（只问一次，列出所有风险会话）
                eprintln!(
                    "以下会话有客户端连接或处于人工接管，关闭会踢出正在看的终端：{}",
                    desc.join("；")
                );
                eprint!("确认关闭？[y/N] ");
                let _ = std::io::Write::flush(&mut std::io::stderr());
                let mut line = String::new();
                let _ = std::io::stdin().read_line(&mut line);
                let ans = line.trim().to_ascii_lowercase();
                if ans != "y" && ans != "yes" {
                    println!("已取消关闭");
                    return Ok(1);
                }
            } else {
                return Err(format!(
                    "拒绝关闭：{} 有客户端连接或处于人工接管；如确认强制关闭请加 -f/--force",
                    desc.join("；")
                ));
            }
        }
    }
    let mut killed: Vec<String> = Vec::new();
    for r in &resolved {
        let name = r.pane.session.clone();
        events::log_with(
            "kill",
            &name,
            &format!(
                "kill_session {} (attached={} mode={})",
                name, r.pane.attached_count, r.pane.va_mode
            ),
            json!({"attached_before": r.pane.attached_count, "mode_before": r.pane.va_mode}),
        );
        let _ = ctx.tmux.kill_session(&name);
        let _ = std::fs::remove_file(launch::run_script_path(&name));
        Registry::update(|reg| reg.remove(&name))?;
        killed.push(name);
    }
    ctx.reload_registry();
    if ctx.json {
        let v: Vec<&str> = killed.iter().map(String::as_str).collect();
        println!("{}", json!({"ok": true, "killed": v}));
    } else if killed.len() == 1 {
        println!("已关闭：{}", killed[0]);
    } else {
        println!("已关闭 {} 个会话：{}", killed.len(), killed.join("、"));
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// keep（保活：在 /goal 之外，这是面向「持续工作」的兜底手段）
// ---------------------------------------------------------------------------
//
// 一个会话停摆的常见原因：
//   1. /goal paused（goal 检查超时 / 达到暂停）——屏幕底部有 "Goal paused ... send a message to continue"
//   2. waiting（权限确认弹窗）——不自动填，人工处理，只报告
//   3. idle 超过阈值——发一句 "continue" 推进
//   4. working 但屏幕 over stall_secs 无变化（API 卡死/重试循环）——必要时发 Esc 再 continue
//
// 设计：纯命令行触发，不挂 hook 不自动注入，避免替用户做决定；可配 cron/systemd timer 定时跑。
fn cmd_keep(ctx: &mut Ctx, args: KeepArgs) -> Result<i32, String> {
    let now = now_secs();
    let panes: Vec<PaneInfo> = if args.all {
        ctx.managed_panes()
    } else {
        let t = match &args.target {
            Some(t) => t.clone(),
            None => util::normalize_abs(".")?.to_string_lossy().to_string(),
        };
        vec![resolve_target(ctx, &t)?.pane]
    };
    let mut actions: Vec<(String, String, String)> = Vec::new(); // (session, state, action)
    for p in &panes {
        let name = p.session.clone();
        if p.pane_dead {
            actions.push((name, "dead".into(), "skip（先 restart/ensure）".into()));
            continue;
        }
        let screen = ctx.tmux.capture(&name).unwrap_or_default();
        let st = status::classify(p, &screen);
        let age = now - p.activity.max(p.va_hook_at);
        let last_low = screen
            .lines()
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        // 1) /goal paused：底部明确提示 send a message to continue
        if last_low.contains("goal paused") {
            let act = if args.dry_run {
                "would send: continue（goal paused）"
            } else {
                let _ = ctx.tmux.send_text(&name, "continue");
                sleep_ms(120);
                let _ = ctx.tmux.send_enter(&name);
                "sent: continue（goal paused）"
            };
            actions.push((name, "goal-paused".into(), act.into()));
            continue;
        }
        // 2) 等待确认：不代答，交给人
        if matches!(st.state, State::Waiting) {
            actions.push((
                name,
                "waiting".into(),
                "needs-human（确认弹窗，不自动回答）".into(),
            ));
            continue;
        }
        // 2.5) API 自动重试中：不要打断/不要灌消息（打断反而丢掉正在重试的回合）
        if matches!(st.state, State::Retrying) {
            actions.push((
                name,
                "retrying".into(),
                format!(
                    "ok（{}，不打扰；API 恢复后会自动继续）",
                    if st.detail.is_empty() {
                        "API 重试"
                    } else {
                        st.detail.as_str()
                    }
                ),
            ));
            continue;
        }
        // 3) idle 超过阈值：发 continue
        if matches!(st.state, State::Idle) && age >= args.stall_secs as i64 {
            let act = if args.dry_run {
                format!("would send: continue（idle {}s）", age)
            } else {
                let _ = ctx.tmux.send_text(&name, "continue");
                sleep_ms(120);
                let _ = ctx.tmux.send_enter(&name);
                format!("sent: continue（idle {}s）", age)
            };
            actions.push((name, "idle".into(), act));
            continue;
        }
        // 4) working 但屏幕长时间没动（activity 不更新 = 没有输出）
        if matches!(st.state, State::Working) && age >= args.stall_secs as i64 {
            let act = if args.dry_run {
                format!(
                    "would interrupt + continue（working but screen frozen {}s）",
                    age
                )
            } else {
                let _ = ctx.tmux.send_key(&name, "Escape");
                sleep_ms(300);
                let _ = ctx.tmux.send_text(&name, "continue");
                sleep_ms(120);
                let _ = ctx.tmux.send_enter(&name);
                format!("interrupted + sent continue（frozen {}s）", age)
            };
            actions.push((name, "stuck".into(), act));
            continue;
        }
        actions.push((
            name,
            st.state.label().into(),
            format!("ok（age {}s，阈值 {}s）", age, args.stall_secs),
        ));
    }
    if ctx.json {
        let v: Vec<_> = actions
            .iter()
            .map(|(s, st, a)| json!({"session": s, "state": st, "action": a}))
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for (s, st, a) in &actions {
            println!(
                "{}  {}  {}",
                util::pad_width(s, 36),
                util::pad_width(st, 12),
                a
            );
        }
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// prune（会话数量与内存管控）
// ---------------------------------------------------------------------------

/// 托管会话的 RSS 总和（MB）：单次扫描 /proc 构建 pid→(ppid, rss) 表，再对每个 pane 求进程树。
fn managed_memory_mb(ctx: &Ctx) -> u64 {
    let mut rss: std::collections::HashMap<u32, u64> = std::collections::HashMap::new();
    let mut children: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(pid) = name.parse::<u32>() else {
                continue;
            };
            let statm = match std::fs::read_to_string(format!("/proc/{pid}/statm")) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let pages: u64 = statm
                .split_whitespace()
                .nth(1)
                .and_then(|x| x.parse().ok())
                .unwrap_or(0);
            rss.insert(pid, pages * 4);
            if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                if let Some(rest) = stat.rsplit_once(") ") {
                    let ppid: u32 = rest
                        .1
                        .split_whitespace()
                        .next()
                        .and_then(|x| x.parse().ok())
                        .unwrap_or(0);
                    children.entry(ppid).or_default().push(pid);
                }
            }
        }
    }
    fn tree(
        pid: u32,
        rss: &std::collections::HashMap<u32, u64>,
        children: &std::collections::HashMap<u32, Vec<u32>>,
    ) -> u64 {
        let mut total = *rss.get(&pid).unwrap_or(&0);
        if let Some(cs) = children.get(&pid) {
            for c in cs {
                total += tree(*c, rss, children);
            }
        }
        total
    }
    let mut total_kb = 0u64;
    for p in ctx.managed_panes() {
        if p.pane_dead || p.pane_pid == 0 {
            continue;
        }
        total_kb += tree(p.pane_pid, &rss, &children);
    }
    total_kb / 1024
}

fn proc_tree_rss_kb(pid: u32) -> u64 {
    let mut total = proc_rss_kb(pid);
    for c in proc_children(pid) {
        total += proc_tree_rss_kb(c);
    }
    total
}

fn proc_rss_kb(pid: u32) -> u64 {
    let statm = match std::fs::read_to_string(format!("/proc/{pid}/statm")) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let pages: u64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    pages * 4
}

fn proc_children(pid: u32) -> Vec<u32> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/proc") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(p) = name.parse::<u32>() else { continue };
            if let Ok(stat) = std::fs::read_to_string(format!("/proc/{p}/stat")) {
                if let Some(rest) = stat.rsplit_once(") ") {
                    let ppid: u32 = rest
                        .1
                        .split_whitespace()
                        .next()
                        .and_then(|x| x.parse().ok())
                        .unwrap_or(0);
                    if ppid == pid {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

/// 执行清理：返回 (被清理的会话名, 原因) 列表。dry_run 时只报告不执行。
fn run_prune(ctx: &mut Ctx, dry_run: bool) -> Vec<(String, String)> {
    let lim = ctx.cfg.limits.clone();
    let now = now_secs();
    let panes = ctx.managed_panes();
    let mut victims: Vec<(String, String)> = Vec::new();
    let mut killed: std::collections::HashSet<String> = std::collections::HashSet::new();

    // 1) 已退出（dead）超过 dead_ttl_secs（有人连着/人工接管的不自动清）
    if lim.dead_ttl_secs > 0 {
        for p in &panes {
            if p.pane_dead
                && p.attached_count == 0
                && p.va_mode != "hold"
                && now - p.activity.max(p.created) >= lim.dead_ttl_secs
            {
                victims.push((
                    p.session.clone(),
                    format!("dead 超过 {}s", lim.dead_ttl_secs),
                ));
                killed.insert(p.session.clone());
            }
        }
    }
    // 2) idle 且 detached 超过 idle_ttl_secs（不碰 working / waiting / attached / hold 人工接管）
    if lim.idle_ttl_secs > 0 {
        for p in &panes {
            if killed.contains(&p.session) || p.pane_dead || p.attached_count > 0 {
                continue;
            }
            if p.va_mode == "hold" {
                continue;
            }
            let screen = ctx.tmux.capture(&p.session).unwrap_or_default();
            let st = status::classify(p, &screen);
            if matches!(st.state, State::Idle)
                && now - p.activity.max(p.va_hook_at) >= lim.idle_ttl_secs
            {
                victims.push((
                    p.session.clone(),
                    format!("idle 超过 {}s", lim.idle_ttl_secs),
                ));
                killed.insert(p.session.clone());
            }
        }
    }
    // 3) 内存超限：按最老（activity 最小）的 idle/detached 会话清理，直到低于上限
    if lim.max_memory_mb > 0 {
        let mut mem = managed_memory_mb(ctx);
        if mem > lim.max_memory_mb {
            let mut cands: Vec<&PaneInfo> = panes
                .iter()
                .filter(|p| {
                    !killed.contains(&p.session)
                        && !p.pane_dead
                        && p.attached_count == 0
                        && p.va_mode != "hold"
                })
                .collect();
            cands.sort_by_key(|p| p.activity);
            for p in cands {
                if mem <= lim.max_memory_mb {
                    break;
                }
                let screen = ctx.tmux.capture(&p.session).unwrap_or_default();
                let st = status::classify(p, &screen);
                if matches!(st.state, State::Idle) {
                    let rss = proc_tree_rss_kb(p.pane_pid) / 1024;
                    victims.push((
                        p.session.clone(),
                        format!(
                            "内存 {}MB > 上限 {}MB（该会话约 {}MB）",
                            mem, lim.max_memory_mb, rss
                        ),
                    ));
                    killed.insert(p.session.clone());
                    mem = mem.saturating_sub(rss);
                }
            }
        }
    }
    // 4) 单目录超过 max_per_dir：清理该目录最老的 idle/detached 会话
    if lim.max_per_dir > 0 {
        let mut by_dir: std::collections::BTreeMap<String, Vec<&PaneInfo>> = Default::default();
        for p in &panes {
            if p.pane_dead || killed.contains(&p.session) {
                continue;
            }
            by_dir.entry(dir_of(p)).or_default().push(p);
        }
        for (dir, mut list) in by_dir {
            if list.len() <= lim.max_per_dir {
                continue;
            }
            list.sort_by_key(|p| p.activity);
            let mut excess = list.len() - lim.max_per_dir;
            for p in list {
                if excess == 0 {
                    break;
                }
                if p.attached_count > 0 || p.va_mode == "hold" {
                    continue;
                }
                let screen = ctx.tmux.capture(&p.session).unwrap_or_default();
                let st = status::classify(p, &screen);
                if matches!(st.state, State::Idle) {
                    victims.push((
                        p.session.clone(),
                        format!("目录 {} 超过 {} 个会话", dir, lim.max_per_dir),
                    ));
                    killed.insert(p.session.clone());
                    excess -= 1;
                }
            }
        }
    }
    // 5) 全局超过 max_sessions：清理最老的 idle/detached 会话
    if lim.max_sessions > 0 {
        let alive: Vec<&PaneInfo> = panes
            .iter()
            .filter(|p| !p.pane_dead && !killed.contains(&p.session))
            .collect();
        if alive.len() > lim.max_sessions {
            let mut cands = alive.clone();
            cands.sort_by_key(|p| p.activity);
            let mut excess = alive.len() - lim.max_sessions;
            for p in cands {
                if excess == 0 {
                    break;
                }
                if p.attached_count > 0 || p.va_mode == "hold" {
                    continue;
                }
                let screen = ctx.tmux.capture(&p.session).unwrap_or_default();
                let st = status::classify(p, &screen);
                if matches!(st.state, State::Idle) {
                    victims.push((
                        p.session.clone(),
                        format!("全局超过 {} 个会话", lim.max_sessions),
                    ));
                    killed.insert(p.session.clone());
                    excess -= 1;
                }
            }
        }
    }

    if !dry_run {
        for (name, _) in &victims {
            let _ = ctx.tmux.kill_session(name);
            let _ = std::fs::remove_file(launch::run_script_path(name));
            let _ = Registry::update(|reg| reg.remove(name));
        }
        if !victims.is_empty() {
            ctx.reload_registry();
        }
    }
    victims
}

fn cmd_prune(ctx: &mut Ctx, args: PruneArgs) -> Result<i32, String> {
    let victims = run_prune(ctx, args.dry_run);
    let mem = managed_memory_mb(ctx);
    let alive = ctx.managed_panes().iter().filter(|p| !p.pane_dead).count();
    if ctx.json {
        let v: Vec<_> = victims
            .iter()
            .map(|(s, r)| json!({"session": s, "reason": r}))
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "dry_run": args.dry_run,
                "alive": alive,
                "memory_mb": mem,
                "limits": ctx.cfg.limits,
                "victims": v,
            }))
            .unwrap()
        );
        return Ok(0);
    }
    println!(
        "托管会话：{} 个存活，内存约 {} MB；limits: max_per_dir={} max_sessions={} dead_ttl={}s idle_ttl={}s max_memory={}MB",
        alive,
        mem,
        ctx.cfg.limits.max_per_dir,
        ctx.cfg.limits.max_sessions,
        ctx.cfg.limits.dead_ttl_secs,
        ctx.cfg.limits.idle_ttl_secs,
        ctx.cfg.limits.max_memory_mb
    );
    if victims.is_empty() {
        println!("无需清理。");
    } else {
        for (s, r) in &victims {
            println!(
                "{} {}（{}）",
                if args.dry_run {
                    "[dry-run]"
                } else {
                    "已清理"
                },
                s,
                r
            );
        }
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// ensure（systemd timer / 手动修复）
// ---------------------------------------------------------------------------

fn cmd_ensure(ctx: &mut Ctx, args: EnsureArgs) -> Result<i32, String> {
    auto_reconcile(ctx);
    ctx.reload_registry();
    let mut report = Vec::new();
    // 先把内层 server 迁到专用持有单元（有 server 才做；dry-run 也迁，因为这是安全兜底而非会话变更）。
    if let tmux::HolderMove::Moved { pid, from, to } = ensure_server_cgroup(ctx) {
        report.push(format!(
            "server cgroup 迁入自有持有单元：pid {pid}（{from} → {to}）"
        ));
    }
    let mut started = 0;
    // 0) 给在用的老 view 补「不会被踢出外层 tmux」的护栏。护栏只在新版 `vc a` 那一刻挂上，
    //    而用户手上常有一批旧版创建、正在用的 view；它们一旦 pane 退出就会被 detach 出去。
    //    每分钟（ensure timer）扫一遍，把它们就地修好，不需要用户重新进入。
    let guarded = tmux::guard_existing_views(&ctx.cfg.tmux.socket, &va_bin_path(), args.dry_run);
    for g in &guarded {
        let tail = match g.action.as_str() {
            "stale" => " 无客户端→已清残壳".to_string(),
            "cleanup" => " pane=dead→已主动收尾".to_string(),
            "watchdog_rescue" => format!(
                " target {} 已结束→已救出（view 已清理）",
                if g.target.is_empty() { "?" } else { &g.target }
            ),
            "harden" => " 已补 v4 护栏".to_string(),
            _ => String::new(),
        };
        report.push(format!(
            "{}view 加固 {}（outer={} tty={} attached={}{}）",
            if args.dry_run { "[dry-run] " } else { "" },
            g.view,
            if g.outer.is_empty() { "?" } else { &g.outer },
            if g.tty.is_empty() { "?" } else { &g.tty },
            g.attached,
            tail
        ));
    }
    // 先按 [limits] 清理（dead TTL / idle TTL / 内存 / 数量上限），再拉起缺失会话
    for (s, r) in run_prune(ctx, args.dry_run) {
        report.push(format!(
            "{}prune {}（{}）",
            if args.dry_run { "[dry-run] " } else { "" },
            s,
            r
        ));
    }
    ctx.reload_registry();
    let reg_snapshot = ctx.registry.sessions.clone();
    for rec in &reg_snapshot {
        if ctx.tmux.has_session(&rec.session) {
            let pane = ctx.tmux.find_session(&rec.session);
            let alive = pane.as_ref().map(|p| !p.pane_dead).unwrap_or(false);
            if alive {
                continue;
            }
            // 已死 pane：若还有客户端连着或处于人工接管(hold)，先不动它——
            // kill-session+重建会把正在看它的人踢出终端，看起来就是会话莫名退出。
            // 等人工分离后下一轮 ensure 再处理。
            events::log_with(
                "ensure.dead_session",
                &rec.session,
                &format!(
                    "pane_dead attached={} mode={}",
                    pane.as_ref().map(|p| p.attached_count).unwrap_or(0),
                    pane.as_ref().map(|p| p.va_mode.clone()).unwrap_or_default()
                ),
                json!({"pane_dead": true}),
            );
            if let Some(p) = &pane {
                if p.attached_count > 0 || p.va_mode == "hold" {
                    report.push(format!(
                        "skip {}：进程已退出但仍有客户端/人工接管（attached={} mode={}）",
                        rec.session, p.attached_count, p.va_mode
                    ));
                    continue;
                }
            }
            // 已死 pane：respawn
            if args.dry_run {
                report.push(format!("[dry-run] respawn {}", rec.session));
                continue;
            }
            let launcher = ctx.cfg.resolve_launcher(&rec.command)?;
            let script_path = launch::run_script_path(&rec.session);
            // 按当前记录重建脚本（目录改名后 rec.dir 已更新，旧脚本里的 cd 路径会失效）
            let script = launch::render_script(
                &ctx.cfg,
                &rec.session,
                &rec.dir,
                &rec.launcher,
                &launcher.command,
                &rec.args,
            );
            launch::write_script(&script_path, &script)?;
            // pane_dead 且 remain-on-exit：respawn-pane 不会回到脚本的第一行，
            // 所以 kill-session 后按同 key 重建更稳妥
            let _ = ctx.tmux.kill_session(&rec.session);
            sleep_ms(150);
            let mut envs: Vec<(String, String)> = vec![
                ("PATH".into(), launch::anchored_path()),
                ("LANG".into(), launch::anchored_lang()),
                ("TERM".into(), "tmux-256color".into()),
                // 与 cmd_start 一致：脚本尾部的 `_rescue` 兜底要能找到二进制（详见 cmd_start）。
                ("VIBE_ANCHOR_BIN".into(), va_bin_path()),
            ];
            for k in ["HOME", "USER", "LOGNAME", "SHELL"] {
                if let Ok(v) = std::env::var(k) {
                    envs.push((k.into(), v));
                }
            }
            for (k, v) in launch::config_env(&ctx.cfg) {
                envs.push((k, v));
            }
            match tmux_start(
                ctx,
                &rec.session,
                &rec.dir,
                ctx.cfg.tmux.cols.max(60),
                ctx.cfg.tmux.rows.max(20),
                &envs,
                &rec.launcher,
                &launcher.command,
                &rec.args,
                rec.mode == "hold",
                &script_path,
            ) {
                Ok(_) => {
                    events::log("ensure.respawn", &rec.session, "respawned dead session");
                    started += 1;
                    report.push(format!("respawn {}", rec.session));
                }
                Err(e) => report.push(format!("respawn {} 失败：{e}", rec.session)),
            }
            continue;
        }
        // registry 有记录但 tmux 会话不存在：重建
        if !std::path::Path::new(&rec.dir).is_dir() {
            report.push(format!("skip {}：目录不存在 {}", rec.session, rec.dir));
            continue;
        }
        if args.dry_run {
            report.push(format!("[dry-run] start {}", rec.session));
            continue;
        }
        let launcher = match ctx.cfg.resolve_launcher(&rec.command) {
            Ok(l) => l,
            Err(e) => {
                report.push(format!("skip {}：{e}", rec.session));
                continue;
            }
        };
        let script_path = launch::run_script_path(&rec.session);
        let script = launch::render_script(
            &ctx.cfg,
            &rec.session,
            &rec.dir,
            &rec.launcher,
            &launcher.command,
            &rec.args,
        );
        launch::write_script(&script_path, &script)?;
        let mut envs: Vec<(String, String)> = vec![
            ("PATH".into(), launch::anchored_path()),
            ("LANG".into(), launch::anchored_lang()),
            ("TERM".into(), "tmux-256color".into()),
            // 与 cmd_start 一致：脚本尾部的 `_rescue` 兜底要能找到二进制（详见 cmd_start）。
            ("VIBE_ANCHOR_BIN".into(), va_bin_path()),
        ];
        for k in ["HOME", "USER", "LOGNAME", "SHELL"] {
            if let Ok(v) = std::env::var(k) {
                envs.push((k.into(), v));
            }
        }
        for (k, v) in launch::config_env(&ctx.cfg) {
            envs.push((k, v));
        }
        match tmux_start(
            ctx,
            &rec.session,
            &rec.dir,
            ctx.cfg.tmux.cols.max(60),
            ctx.cfg.tmux.rows.max(20),
            &envs,
            &rec.launcher,
            &launcher.command,
            &rec.args,
            rec.mode == "hold",
            &script_path,
        ) {
            Ok(_) => {
                events::log("ensure.start", &rec.session, "started missing session");
                started += 1;
                report.push(format!("start {}", rec.session));
            }
            Err(e) => report.push(format!("start {} 失败：{e}", rec.session)),
        }
    }
    if ctx.json {
        println!(
            "{}",
            json!({"ok": true, "started": started, "report": report})
        );
    } else if !report.is_empty() {
        for line in &report {
            println!("{line}");
        }
        println!("ensure 完成：处理 {started} 个会话");
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// rename
// ---------------------------------------------------------------------------

fn cmd_rename(ctx: &mut Ctx, args: RenameArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    let old = r.pane.session.clone();
    let new_slug = slug_for_dir(&args.new_name);
    let new_name = format!("{}{}", tmux::SESSION_PREFIX, new_slug);
    if ctx.tmux.has_session(&new_name) && new_name != old {
        return Err(format!("已存在会话：{new_name}"));
    }
    ctx.tmux.run(&["rename-session", "-t", &old, &new_name])?;
    Registry::update(|reg| {
        if let Some(rec) = reg.get_mut(&old) {
            rec.session = new_name.clone();
        }
    })?;
    ctx.reload_registry();
    if ctx.json {
        println!("{}", json!({"ok": true, "from": old, "to": new_name}));
    } else {
        println!("已重命名：{old} -> {new_name}");
    }
    Ok(0)
}

// ---------------------------------------------------------------------------
// install / autostart / recover / doctor / config
// ---------------------------------------------------------------------------

fn cmd_install(ctx: &mut Ctx, args: InstallArgs) -> Result<i32, String> {
    // 自动更新开关从配置/环境变量解析后传进去：关了就只装 ensure.timer，
    // 不再装/启用 update timer（否则用户在配置里关了，后台却还在查）。
    let auto_update = crate::auto_update::is_enabled(&ctx.cfg.update);
    let auto_update_interval = crate::auto_update::interval_hours(&ctx.cfg.update);
    let msgs = templates::install_with(
        args.link_aliases,
        args.shell_hook,
        args.systemd,
        auto_update,
        auto_update_interval,
    )?;
    if ctx.json {
        println!("{}", json!({"ok": true, "steps": msgs}));
    } else {
        for m in &msgs {
            println!("{m}");
        }
    }
    Ok(0)
}

fn cmd_autostart(ctx: &mut Ctx, args: AutostartArgs) -> Result<i32, String> {
    let r = resolve_target(ctx, &args.target)?;
    let name = r.pane.session.clone();
    // 前提：会话已在 tmux 里；systemd 重启后需要 tmux server 还在，
    // 因此先把当前会话的 tmux server 记录进 registry（ensure 会拉起），
    // attach unit 用 detached attach 把客户端挂回。
    let _ = ctx.tmux.set_opt(
        &name,
        tmux::OPT_MODE,
        if is_auto(&r.pane) { "auto" } else { "hold" },
    );
    let msg = templates::install_attach_service(&name)?;
    if ctx.json {
        println!("{}", json!({"ok": true, "session": name, "message": msg}));
    } else {
        println!("{msg}");
        println!(
            "提示：机器重启后 systemd 会执行 `va attach {name} --no-switch` 挂回；配合 ensure.timer 可先拉起会话。"
        );
    }
    Ok(0)
}

fn cmd_recover(ctx: &mut Ctx) -> Result<i32, String> {
    ctx.reload_registry();
    let panes = ctx.tmux.list_panes();
    let mut live = Vec::new();
    let mut missing = Vec::new();
    for rec in &ctx.registry.sessions {
        match panes.iter().find(|p| p.session == rec.session) {
            Some(p) => live.push((rec, p)),
            None => missing.push(rec),
        }
    }
    if ctx.json {
        let v: Vec<_> = ctx
            .registry
            .sessions
            .iter()
            .map(|rec| {
                let p = panes.iter().find(|p| p.session == rec.session);
                json!({
                    "session": rec.session,
                    "dir": rec.dir,
                    "launcher": rec.launcher,
                    "live": p.is_some(),
                    "pane_dead": p.map(|x| x.pane_dead),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return Ok(0);
    }
    println!("registry 记录 {} 个会话：", ctx.registry.sessions.len());
    for rec in &ctx.registry.sessions {
        if let Some(p) = panes.iter().find(|p| p.session == rec.session) {
            let screen = ctx.tmux.capture(&p.session).unwrap_or_default();
            let st = status::classify(p, &screen);
            println!(
                "  [live ] {}  {}  {}  {}",
                rec.session,
                rec.launcher,
                st.state.label(),
                rec.dir
            );
        } else {
            println!("  [gone ] {}  {}  {}", rec.session, rec.launcher, rec.dir);
        }
    }
    let mut orph: Vec<&PaneInfo> = panes
        .iter()
        .filter(|p| p.is_managed() && !ctx.registry.sessions.iter().any(|r| r.session == p.session))
        .collect();
    orph.sort_by(|a, b| a.session.cmp(&b.session));
    if !orph.is_empty() {
        println!("tmux 中有、registry 没有的托管会话（可用于找回）：");
        for p in orph {
            println!("  [orphan] {}  {}  {}", p.session, p.va_launcher, dir_of(p));
        }
    }
    if !missing.is_empty() {
        println!(
            "有 {} 个会话不在 tmux 中；`va ensure` 可按 registry 重新拉起。",
            missing.len()
        );
    }
    Ok(0)
}

/// `_view`：在外层 tmux 的临时会话里，把用户接进目标 va 会话。
/// 流程：进入前记下原 mode → 置 hold → attach（阻塞）→ 分离后恢复 mode → 切回外层原会话 → 退出（临时会话销毁）。
fn cmd_view(ctx: &mut Ctx, args: ViewArgs) -> Result<i32, String> {
    let name = args.target.clone();
    // 本次 _view 所在的 view 会话名（从 TMUX_PANE 所在 session 取，不依赖 display-message -c tty）。
    let my_view = std::env::var("TMUX_PANE").ok().and_then(|pane| {
        let out = std::process::Command::new("tmux")
            .args(["display-message", "-p", "-t", &pane, "#{session_name}"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    });
    if let Some(view) = &my_view {
        ctx.tmux.outer_set_opt(view, tmux::VIEW_PHASE, "starting");
        // 清掉上一轮残留的失败原因，避免把旧错误显示给用户。
        ctx.tmux.outer_set_opt(view, tmux::VIEW_ERR, "");
    }
    events::log_with(
        "view.start",
        &name,
        &format!(
            "_view {} outer={} client_tty={:?} view={:?}",
            name, args.outer_session, args.client_tty, my_view
        ),
        json!({}),
    );
    // 先把本次 attach 预置为 hold（与旧行为一致）；无论 attach 成功/失败/异常，
    // 都要走下面的收尾：恢复 mode + 把外层客户端切回原会话。否则一旦 attach 失败
    // （例如目标会话恰好被 ensure 重建/进程刚退出），客户端会卡在 view 里或直接被
    // destroy-unattached 踢出外层 tmux，表现就是「进入的会话莫名其妙退出」。
    let cur = ctx.tmux.get_opt(&name, tmux::OPT_MODE);
    let prev = if cur.is_empty() {
        "auto".to_string()
    } else {
        cur
    };
    let _ = ctx.tmux.set_opt(&name, tmux::OPT_MODE, "hold");
    if ctx.tmux.get_opt(&name, tmux::OPT_PREV_MODE).is_empty() {
        let _ = ctx.tmux.set_opt(&name, tmux::OPT_PREV_MODE, &prev);
    }
    // 内层 attach 可能撞上目标会话刚被重建 / 内层 server 正在重启的窗口：那时 tmux
    // 立刻以退出码 1 失败（stderr `no sessions` / `can't find session`）。旧实现只做
    // 3 次共 <1 秒的重试就放弃，于是正好落进窗口的 `vc` 会把人弹回外层，用户看到的
    // 就是「进入会话后立刻退出」（2027-01-01 现场：attach 失败与 ensure 跑完同秒）。
    // 现在按 `ATTACH_BUDGET_MS` 的时间预算重试：瞬时失败就等 `ATTACH_RETRY_INTERVAL_MS`
    // 再来一次，目标会话回来即 attach 成功；只有非瞬时失败（配置错/tty 被占）或
    // 预算耗尽才放弃，并在收尾时把真实原因显示给用户而不是「什么都没发生就弹回」。
    let mut attach_err = None;
    let mut attempts = 0;
    let start = std::time::Instant::now();
    // setup 完成（不管后面 attach 成没成，失败也要让 cleanup hook 知道原因）：
    // 阶段改成 running，失败原因写进 view 的 session option，由 _view-cleanup 读到并显示。
    {
        let mut clock = || start.elapsed().as_millis() as u64;
        let res = tmux::attach_with_budget(
            tmux::ATTACH_BUDGET_MS,
            tmux::ATTACH_RETRY_INTERVAL_MS,
            |n| {
                attempts = n;
                let r = ctx.tmux.attach_session_raw(&name);
                if let Err(e) = &r {
                    crate::events::log_with(
                        "view.attach_failed",
                        &name,
                        &format!("attempt {n} failed: {e}"),
                        json!({"attempt": n, "client_tty": args.client_tty}),
                    );
                }
                r
            },
            |ms| std::thread::sleep(Duration::from_millis(ms)),
            &mut clock,
        );
        if let Err(e) = res {
            attach_err = Some(e);
        }
    }
    if let Some(view) = &my_view {
        ctx.tmux.outer_set_opt(view, tmux::VIEW_PHASE, "running");
        if let Some(e) = &attach_err {
            ctx.tmux.outer_set_opt(view, tmux::VIEW_ERR, e);
        }
    }
    // 用户分离了（或 attach 失败）：若还有别的客户端连着（多客户端共享），保持 hold，
    // 由 hook 在最后一个客户端离开时恢复；否则恢复进入前的模式。
    let still = ctx
        .tmux
        .find_session(&name)
        .map(|p| p.attached_count > 0)
        .unwrap_or(false);
    if !still {
        let resume = ctx.tmux.get_opt(&name, tmux::OPT_PREV_MODE);
        let new_mode = if resume.is_empty() { prev } else { resume };
        let _ = ctx.tmux.set_opt(&name, tmux::OPT_MODE, &new_mode);
        let _ = ctx.tmux.set_opt(&name, tmux::OPT_PREV_MODE, "");
        let _ = Registry::update(|reg| {
            if let Some(rec) = reg.get_mut(&name) {
                rec.mode = new_mode.clone();
            }
        });
    }
    // 把发起本次 attach 的那个外层客户端切回它原来的会话；随后本 pane 退出，
    // 临时 view 会话自动销毁。必须带 -c <client_tty>：不带的话 tmux 会切最近活跃的
    // 客户端（多 SSH/mosh 时会切错别人的窗口）。
    // 只在该客户端「仍在本 _view 所在的 view 会话里」时才切：用户可能已经自己
    // 分离回外层、或又进了另一个会话，陈旧收尾不能把人从正在用的界面里拽走。
    let switch_back = if args.outer_session.is_empty() {
        false
    } else if let Some(tty) = args.client_tty.as_deref().filter(|t| !t.is_empty()) {
        // 客户端 tty 正停在本次 view 里才切；不在（已分离/已进别的会话）就不动它。
        let here = std::process::Command::new("tmux")
            .args(["display-message", "-p", "-c", tty, "#{session_name}"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        match my_view.as_deref() {
            Some(view) => here == view,
            None => true,
        }
    } else {
        true
    };
    if switch_back {
        let mut cmd = std::process::Command::new("tmux");
        cmd.args(["switch-client"]);
        if let Some(tty) = &args.client_tty {
            if !tty.is_empty() {
                cmd.args(["-c", tty]);
            }
        }
        cmd.args(["-t", &args.outer_session]);
        let st = cmd.status();
        events::log_with(
            "view.switch_back",
            &name,
            &format!(
                "switch-client -> {} ok={}",
                args.outer_session,
                st.map(|s| s.success()).unwrap_or(false)
            ),
            json!({"outer_session": args.outer_session, "client_tty": args.client_tty}),
        );
    }
    if let Some(e) = attach_err {
        events::log_with(
            "view.attach_failed_final",
            &name,
            &e,
            json!({"attempts": attempts, "client_tty": args.client_tty}),
        );
        eprintln!("vibe-anchor：attach {name} 失败：{e}（已切回外层会话）");
        // 把原因显示到外层客户端屏幕，避免用户只看到「进入会话…」提示后直接弹回无从定位。
        if let Some(tty) = &args.client_tty {
            if !tty.is_empty() {
                let _ = std::process::Command::new("tmux")
                    .args([
                        "display-message",
                        "-c",
                        tty,
                        &format!("vibe-anchor: attach {name} 失败：{e}（已回到外层会话）"),
                    ])
                    .status();
            }
        }
    } else {
        events::log(
            "view.end",
            &name,
            "inner attach returned (user detached or session ended)",
        );
    }
    // 本 _view 的收尾已经走完（无论正常分离还是 attach 失败——失败分支已经在上面
    // 把客户端切回外层并显示了原因）：标记 ended，随后本 pane 退出触发的
    // _view-cleanup 据此只清掉 view 残壳，不再重复切回/弹第二次提示。
    if let Some(view) = &my_view {
        ctx.tmux.outer_set_opt(view, tmux::VIEW_PHASE, "ended");
    }
    Ok(0)
}

/// `_rescue`：启动脚本里 `exec 启动器` 之后、下一个 `exec` 的兜底。
///
/// 为什么需要它（本 bug 的直接现场）：
/// 1. `/exit`、崩溃、Ctrl-C 之后旧模板只剩 `exec <launcher>` —— pane 进程直接消失，
///    `remain-on-exit` 留下的是**不带任何解释**的死画面，用户不知道发生了什么、更不知道
///    怎么重开（本任务之前的 `vc reopen` 还没做，连入口都没有）。
/// 2. tmux 的 `pane_dead_status` 只能拿到 0..255（`exit 300` → 44），且没有任何东西
///    告诉我们这是「正常 /exit」还是崩溃；把退出码写进会话选项 `@va_launcher_exit` 后，
///    `vc l` / `vc reopen` / ensure 都能读到准确值，也能看出「是不是走兜底退出的」。
///
/// 关键设计（与 T2 验收 #2「不阻塞 watcher 判定」相关）：
/// - 本命令**很快就跑完**（只写两个 tmux option + 一行 stderr），不 sleep、不等按键：
///   启动器已经死了，没有任何东西需要人类按键才继续；tmux 会在它退出后把 pane 置 dead，
///   `_view` 里的进程内监视器（`inner_target_state` 只看 pane_dead）随即判定并 detach，
///   用户看到的是「提示行 + 自动回外层」。
/// - 不用 `exec` 包一层启动器、再在 shell 里写退出码：那样 pane_pid 指向 shell，
///   `proc_session_id` / RSS / ensure 的进程语义全变，还会在启动器崩溃时兜底失效。
///   这里启动器仍是原样 `exec`，本命令只处理「它退出之后」的那一瞬间。
/// - 在启动器之后做 `exec`：一旦本命令运行，pane 里就是它而不是启动器，所以
///   `wait_ready` / `status::classify` 看到的底部不再是 Claude 的输入框——这正是我们想要的
///   「明确 dead 结局」，不会让 ensure 误判成 idle 而照常 prune（dead 分支先判 pane_dead）。
fn cmd_rescue(args: RescueArgs) -> i32 {
    // 会话名：启动脚本注入的 VIBE_ANCHOR_SESSION 一定存在；显式 --session 优先。
    let session = args
        .session
        .clone()
        .or_else(|| std::env::var("VIBE_ANCHOR_SESSION").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    // 目录：用于记日志与给 `vc reopen` 提供「在哪个目录重开」（脚本里已 cd 到它）。
    let dir = args
        .dir
        .clone()
        .or_else(|| std::env::var("VIBE_ANCHOR_DIR").ok())
        .unwrap_or_default();
    // 退出码以启动脚本传回的为准；没传（旧模板把 $? 丢了、或 tmux 重写）时退回
    // `pane_dead_status`：pane 已经 dead 就无法用它（rescue 运行时 pane 还活着），
    // 但 tmux 至少把「当前 pane 的活进程」告诉我们，选项**写不上**也不会错。
    let code = args.code;
    let managed = !session.is_empty() && tmux::is_managed_session(&session);
    if session.is_empty() {
        // 没有会话名就无法写 tmux 选项；但退出码仍要原样传回去（否则用户看到的
        // 「为什么退出」连码都没了）。
        eprintln!("{}", rescue_unidentified_message(code));
        return code;
    }
    // 只在托管会话上写选项：脚本理论上只会被托管会话执行，但若有人手工把脚本放进
    // 普通 tmux 会话，别往别人的会话里塞 @va_*。
    if managed {
        if let Some(t) = Config::load().ok().map(|c| Tmux::from_config(&c)) {
            // 写选项失败（会话刚被 kill / server 关闭）不影响退出码传递：兜底的职责
            // 是「让用户知道发生了什么」并「原样退出」，不是保证 tmux 一定活着。
            let _ = t.set_opt(&session, tmux::OPT_LAUNCHER_EXIT, &code.to_string());
            let _ = t.set_opt(&session, tmux::OPT_LAUNCHER_RESCUED, "1");
            // 外层客户端屏幕（status-line message）：内层 pane 的 stderr 在 remain-on-exit
            // 画面里可能被顶出可见区，status-line 是用户离开 view 后唯一能看到的通知。
            // 只做 `display-message`（3 秒），不 sleep、不阻塞 watcher。
            let _ = t.run(&[
                "display-message",
                "-d",
                "3000",
                &rescue_status_line(&session, code),
            ]);
        }
    }
    eprintln!("{}", rescue_message(&rescue_ctx(&session, &dir, code)));
    events::log_with(
        "launcher.exit",
        &session,
        &format!("launcher exited code={code} dir={dir} (rescued by script tail)"),
        json!({"code": code, "dir": dir}),
    );
    // 以**同一退出码**退出：pane 随即 dead，客户端由监视器救回外层；退出码也经
    // `pane_dead_status` 原样可见（修 T1 时用户报的就是 /exit 后「卡死」，
    // 一致语义才能让重启/准确保留退出码）。
    code
}

/// `_tick`：自动更新的显式入口（systemd update.timer 每分钟调它，按 interval 节流）。
/// 无论开关关闭、未到期还是网络失败，都退出 0 —— 它只是节流器，不能因检查失败
/// 让 timer 单元进入 failed 状态。到期且发现新版本时按配置自动安装。
fn cmd_tick(ctx: &mut Ctx) -> Result<i32, String> {
    let enabled = crate::auto_update::is_enabled(&ctx.cfg.update);
    let interval = crate::auto_update::interval_hours(&ctx.cfg.update);
    let checked = crate::auto_update::tick(&ctx.cfg.update);
    if ctx.json {
        let st = crate::auto_update::read_state(&crate::auto_update::check_path());
        println!(
            "{}",
            json!({
                "ok": true,
                "checked": checked,
                "enabled": enabled,
                "interval_hours": interval,
                "current": st.as_ref().map(|s| s.current.clone()),
                "latest": st.as_ref().map(|s| s.latest.clone()),
                "update_available": st.as_ref().map(|s| s.update_available),
            })
        );
    } else if checked {
        match crate::auto_update::read_state(&crate::auto_update::check_path()) {
            Some(s) if !s.error.is_empty() => eprintln!("vibe-anchor _tick：检查失败：{}", s.error),
            Some(s) if s.update_available => {
                println!("自动更新：最新版本 {}", s.latest)
            }
            _ => {}
        }
    }
    Ok(0)
}

/// `_tmux-holder`：专用持有单元（vibe-anchor-tmux.service）里的常驻占位进程。
/// 不做任何事，只是让该 unit 一直 active、它的 cgroup 一直存在，供内层 tmux server
/// 与 pane 迁入；即使它被 systemd 重启（新 PID 进同一 cgroup），已迁入的 server
/// 仍留在该 cgroup 里不受影响。收到 SIGTERM/SIGINT 正常终止。
fn cmd_tmux_holder() -> i32 {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

/// 一行式 status-line 提示（`display-message` 只能显示单行：会话名 + 退出码 + 重开入口）。
fn rescue_status_line(session: &str, code: i32) -> String {
    format!(
        "vibe-anchor: {session} 的启动器已退出（退出码 {code}）· 重开：vc reopen {session} · 列表：vc l"
    )
}

/// 打印前的结构化输入（纯函数 `rescue_message` 的入参）。
struct RescueCtx {
    session: String,
    code: i32,
    reopen_cmd: String,
    list_cmd: String,
    close_cmd: String,
}

/// 纯函数：从原值构造 RescueCtx（做跨平台桌面与脚本共用，同时方便单测）。
fn rescue_ctx(session: &str, dir: &str, code: i32) -> RescueCtx {
    let reopen_cmd = if dir.is_empty() {
        format!("vc reopen {session}")
    } else {
        format!("vc reopen {session}（或 vc start --dir {dir}）")
    };
    RescueCtx {
        session: session.to_string(),
        code,
        reopen_cmd,
        list_cmd: "vc l".to_string(),
        close_cmd: format!("vc k {session}"),
    }
}

/// 纯函数：单个 pane 会话上 `_rescue` 打印的提示文本。
fn rescue_message(c: &RescueCtx) -> String {
    format!(
        "vibe-anchor: 会话 {} 的启动器已退出（退出码 {}）。/exit 或程序退出不是 bug；\n  重开同一个会话：{}\n  看看有哪些会话：{}    关闭这个会话：{}",
        c.session, c.code, c.reopen_cmd, c.list_cmd, c.close_cmd
    )
}

/// 纯函数：`_rescue` 拿不到会话名时的提示（仍把退出码原样报出）。
fn rescue_unidentified_message(code: i32) -> String {
    format!(
        "vibe-anchor: 启动器已退出（退出码 {}）；该进程不在 vibe-anchor 托管的 tmux 会话里，没有会话可重开",
        code
    )
}

/// `_view-cleanup`：view 会话的 pane（`_view` 进程）退出后，由外层 tmux 的 `pane-died` hook
/// 以**独立进程**调用（`run-shell -b`）。为什么不放在 `_view` 里做：view 一销毁，它自己的
/// `pane-died` hook 也被丢弃，所以收尾只能跑到 view 外面来。
///
/// 做三件事：
/// 1. 把「原本在这个 view 里的那个客户端」切回它进入前的外层会话（带 -c tty，不抢别人终端）；
/// 2. 在客户端屏幕上说明 view 为什么没了（并写 events.log，事后可查）；
/// 3. 销毁 view 会话（它只剩一个 dead pane，留着只会在 `vc l` 里显形）。
///
/// 幂等：客户端已不在这个 view（自己先分离走了）、或外层会话已不存在时，只记日志不硬切。
fn cmd_view_cleanup(_ctx: &mut Ctx, args: ViewCleanupArgs) -> Result<i32, String> {
    let view = args.view.clone();
    // 外层会话 / 发起客户端 tty 以「view 自己记下的」为准（spawn 时写过 @va_view_outer /
    // @va_view_tty）。hook 参数来自创建那一刻，同名 view 被复用时可能已过期；
    // 传进来的值只作兜底（例如扫描加固老 view 时只能从 pane_start_command 反解）。
    let opt_outer = _ctx.tmux.outer_get_opt(&view, tmux::VIEW_OUTER);
    let opt_tty = _ctx.tmux.outer_get_opt(&view, tmux::VIEW_TTY);
    let outer = if opt_outer.is_empty() {
        args.outer_session.clone()
    } else {
        opt_outer
    };
    let arg_tty = args
        .client_tty
        .clone()
        .filter(|t| !t.is_empty())
        .filter(|t| tty_still_on_view(t, &view));
    let client_tty = if opt_tty.is_empty() {
        arg_tty
    } else {
        Some(opt_tty)
    };
    // 注意：这里所有 tmux 调用都不带 -L va —— view 与它的外层会话都在用户的 default server 上，
    // 用 Ctx 的 tmux（指向 va socket）会查到一个同名但无关的会话（真实事故：outer_exists 恒 false）。
    // 收尾必须回到「view 所在的那个 server」。
    let outer_has_session = |name: &str| -> bool {
        std::process::Command::new("tmux")
            .args(["has-session", "-t", name])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    // 该 view 上还连着哪些客户端；tty 为空时退回按 view 名找。
    let clients = tmux::outer_list_clients().unwrap_or_default();
    let view_clients: Vec<tmux::OuterClient> = clients
        .iter()
        .filter(|c| c.session == view && client_tty.as_deref().map(|t| c.tty == t).unwrap_or(true))
        .cloned()
        .collect();
    // 收尾目标客户端：优先本次 view 的发起者 tty，其次 view 上还连着的最近活跃客户端。
    let target_tty = client_tty
        .clone()
        .filter(|t| !t.is_empty())
        .or_else(|| view_clients.first().map(|c| c.tty.clone()));
    let outer_exists = !outer.is_empty() && outer_has_session(&outer);
    // `_view` 的收尾阶段：ended = 用户正常分离（自收尾已跑完），不该报「异常结束」；
    // 其它值（starting/running/空）= `_view` 死在 setup 或运行中途，是真异常。
    // 再加一条更硬的判据：pane 的 exit status。`_view` 正常返回是 0。
    let phase = _ctx.tmux.outer_get_opt(&view, tmux::VIEW_PHASE);
    let view_err = _ctx.tmux.outer_get_opt(&view, tmux::VIEW_ERR);
    let dead_status = view_pane_dead_status(&view);
    let abnormal = view_cleanup_is_abnormal_ex(&phase, dead_status);
    // 发起本次 view 的那个客户端现在还停在这个 view 里吗？（自己分离走了就不动它）
    let still_in_view = target_tty
        .as_deref()
        .map(|tty| clients.iter().any(|c| c.tty == tty && c.session == view))
        .unwrap_or(false);
    events::log_with(
        "view.cleanup",
        &view,
        &format!(
            "pane died view={} outer={} outer_exists={} target_tty={:?} view_clients={} phase={:?} abnormal={} still_in_view={} err={:?}",
            view,
            outer,
            outer_exists,
            target_tty,
            view_clients.len(),
            phase,
            abnormal,
            still_in_view,
            view_err
        ),
        json!({"outer_session": outer, "outer_exists": outer_exists, "target_tty": target_tty, "view_clients": view_clients.len(), "phase": phase, "abnormal": abnormal, "still_in_view": still_in_view}),
    );
    let mut switched = false;
    if let Some(tty) = target_tty.as_deref() {
        if outer_exists && view_cleanup_should_switch_ex(&phase, dead_status, still_in_view) {
            let mut cmd = std::process::Command::new("tmux");
            cmd.args(["switch-client", "-c", tty, "-t", &outer]);
            if cmd.status().map(|s| s.success()).unwrap_or(false) {
                switched = true;
            }
        }
        if abnormal {
            // 屏幕上给一句原因：view 消失不该是无声的（用户视角就是「会话自己退出」）。
            let msg = if !view_err.is_empty() {
                format!(
                    "vibe-anchor: 进入会话失败/中断：{view_err}（已切回原窗口，可用 vc l 查看）"
                )
            } else if outer_exists {
                "vibe-anchor: 进入会话的临时窗口异常结束，已切回原窗口（可用 vc l 查看会话 / vc a <会话> 重进）"
                    .to_string()
            } else {
                format!(
                    "vibe-anchor: 进入会话的临时窗口异常结束，进入前的外层会话 {outer} 已不存在；可先 `vc l` 查看会话状态再重进"
                )
            };
            let _ = std::process::Command::new("tmux")
                .args(["display-message", "-c", tty, &msg])
                .status();
        }
    }
    // 销毁 view（只剩 dead pane 的残壳）；pane-exited 之后的会话级 hook 不可用，
    // 所以这里直接 kill-session。若已有新客户端正重新用同名 view（并发重进），
    // 且它不在上面的 view_clients 里，就不动它。
    let still_used = tmux::outer_list_clients()
        .unwrap_or_default()
        .iter()
        .any(|c| c.session == view);
    if !still_used {
        let _ = std::process::Command::new("tmux")
            .args(["kill-session", "-t", &view])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    events::log_with(
        "view.cleanup_done",
        &view,
        &format!("switched={} killed={}", switched, !still_used),
        json!({"switched": switched, "killed": !still_used}),
    );
    Ok(0)
}

/// 该 tty 上的客户端现在还停在这个 view 里吗？（用于判断 hook 参数是否过期）
fn tty_still_on_view(tty: &str, view: &str) -> bool {
    let out = std::process::Command::new("tmux")
        .args(["display-message", "-p", "-c", tty, "#{session_name}"])
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim() == view,
        _ => false,
    }
}

/// view 里那个 pane 的退出码（`_view` 正常结束时是 0）。拿不到返回 None。
/// 必须在 `remain-on-exit on` 下读：pane 一旦被清掉，退出码也就没了。
fn view_pane_dead_status(view: &str) -> Option<i32> {
    let out = std::process::Command::new("tmux")
        .args([
            "display-message",
            "-p",
            "-t",
            view,
            "#{pane_dead}\t#{pane_dead_status}",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let mut f = s.trim().split('\t');
    let dead = f.next().unwrap_or("").trim();
    let status = f.next().unwrap_or("").trim();
    if dead != "1" || status.is_empty() {
        return None;
    }
    status.parse::<i32>().ok()
}

/// 纯函数：view 收尾时该不该把客户端切回外层。
/// - view 已自收尾（phase=ended）：`_view` 自己已经切回去过了，cleanup 只清残壳，不再切；
/// - 客户端 tty 已不在这个 view 里（自己分离走了 / 进了别的会话）：不动它，避免陈旧收尾
///   把用户从正在用的界面里拽走；
/// - 其余（`_view` 死在 setup 或运行中途、客户端还卡在 view 里）：必须切回外层，
///   否则 view 一销毁 `detach-on-destroy` 会把这个终端从外层 tmux 里直接踢掉。
pub(crate) fn view_cleanup_should_switch(phase: &str, still_in_view: bool) -> bool {
    if phase == "ended" {
        return false;
    }
    still_in_view
}

/// 同 `view_cleanup_should_switch`，但按 `_view` 的退出码优先判定：正常退出码 0 说明
/// `_view` 自己已经把客户端切回去了（老版本 view 没有 phase 标记也适用），cleanup 不必再切。
pub(crate) fn view_cleanup_should_switch_ex(
    phase: &str,
    inner_attach_status: Option<i32>,
    still_in_view: bool,
) -> bool {
    if inner_attach_status == Some(0) {
        return false;
    }
    view_cleanup_should_switch(phase, still_in_view)
}

/// 纯函数：view 收尾要不要在用户屏幕上说明原因。只有「异常」才说明，
/// 正常分离（phase=ended）静默，避免每次退出都弹一条提示。
///
/// `inner_attach_status` 是 view 里那个 pane 的 `#{pane_dead_status}`（`_view` 的退出码）：
/// - `0`：`_view` 自己正常走完（它内部已经把客户端切回去了）→ 不是异常，即使 phase 没写上
///   （例如老版本 view / 收尾前一刻被回收）；
/// - `None`：拿不到（pane 已被清掉等）→ 按 phase 判；
/// - 其它：`_view` 异常退出（被 kill / 崩溃 / attach 卡死被判死）。
pub(crate) fn view_cleanup_is_abnormal_ex(phase: &str, inner_attach_status: Option<i32>) -> bool {
    match inner_attach_status {
        Some(0) => false,
        Some(_) => true,
        None => phase != "ended",
    }
}

#[cfg(test)]
pub(crate) fn view_cleanup_is_abnormal(phase: &str) -> bool {
    view_cleanup_is_abnormal_ex(phase, None)
}

/// 目录改名/移动后的对账：
/// - @va_dir 与进程当前 cwd 不一致且旧目录已不存在 → 认领为改名，更新 @va_dir / registry.session.dir
/// - registry 里有记录但 tmux 里没有对应会话（或 pane dead 且目录不存在）→ 报告，可选 --prune-dead 清理
/// - tmux 里的 va-* 会话不在 registry → 报告（孤儿）
fn cmd_reconcile(ctx: &mut Ctx, args: ReconcileArgs) -> Result<i32, String> {
    let panes = ctx.tmux.list_panes();
    let mut report: Vec<String> = Vec::new();
    let mut renamed = 0;
    let mut claims: Vec<(String, String)> = Vec::new();
    for p in panes.iter().filter(|p| p.is_managed()) {
        let real = if !p.current_path.is_empty() {
            p.current_path.clone()
        } else {
            p.va_dir.clone()
        };
        if p.va_dir.is_empty() || real.is_empty() || p.va_dir == real {
            continue;
        }
        let old_exists = std::path::Path::new(&p.va_dir).is_dir();
        if old_exists {
            continue; // 旧目录还在（比如会话里 cd 去了别处 / --add-dir），不认为是改名
        }
        renamed += 1;
        let line = format!("认领改名：{}  {} -> {}", p.session, p.va_dir, real);
        if !args.dry_run {
            let _ = ctx.tmux.set_opt(&p.session, tmux::OPT_DIR, &real);
            claims.push((p.session.clone(), real.clone()));
        }
        report.push(line);
    }
    if !args.dry_run && !claims.is_empty() {
        let _ = Registry::update(|reg| {
            for (sess, real) in &claims {
                if let Some(rec) = reg.get_mut(sess) {
                    rec.dir = real.clone();
                }
            }
        });
        ctx.reload_registry();
    }
    // registry 中记录但 tmux 无会话 / pane dead
    let live_names: Vec<String> = panes.iter().map(|p| p.session.clone()).collect();
    for rec in &ctx.registry.sessions {
        if !live_names.contains(&rec.session) {
            if !std::path::Path::new(&rec.dir).is_dir() {
                report.push(format!(
                    "死会话（目录已不存在）：{}  {}",
                    rec.session, rec.dir
                ));
            } else {
                report.push(format!(
                    "游离记录（tmux 无此会话，ensure 会重建）：{}  {}",
                    rec.session, rec.dir
                ));
            }
        }
    }
    // 孤儿：tmux 有、registry 无
    for p in panes.iter().filter(|p| p.is_managed()) {
        if !ctx.registry.sessions.iter().any(|r| r.session == p.session) {
            report.push(format!(
                "孤儿会话（registry 无记录）：{}  {}",
                p.session,
                dir_of(p)
            ));
        }
    }
    // --prune-dead：目录不存在的死会话直接 kill 并移除记录
    if args.prune_dead {
        let to_prune: Vec<String> = panes
            .iter()
            .filter(|p| {
                p.is_managed()
                    && p.pane_dead
                    && !p.va_dir.is_empty()
                    && !std::path::Path::new(&p.va_dir).is_dir()
                    && p.current_path.is_empty()
            })
            .map(|p| p.session.clone())
            .collect();
        for name in to_prune {
            if !args.dry_run {
                let _ = ctx.tmux.kill_session(&name);
                let _ = Registry::update(|reg| reg.remove(&name));
                ctx.reload_registry();
            }
            report.push(format!("已清理死会话：{name}"));
        }
    }
    if ctx.json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"ok": true, "renamed": renamed, "report": report})
            )
            .unwrap()
        );
    } else if report.is_empty() {
        println!("对账通过：没有改名/游离/孤儿会话");
    } else {
        for l in &report {
            println!("{l}");
        }
    }
    Ok(0)
}

fn cmd_doctor(ctx: &mut Ctx, args: DoctorArgs) -> Result<i32, String> {
    if args.fix {
        let _ = ctx.tmux.run(&[
            "set-hook",
            "-g",
            "client-detached",
            &DETACH_HOOK_CMD.replace("__VG_BIN__", &vg_bin_for_hook()),
        ]);
        install_terminal_ux(ctx);
        if ctx
            .tmux
            .run(&["set-option", "-g", "window-size", "latest"])
            .is_err()
        {
            let _ = ctx
                .tmux
                .run(&["set-option", "-g", "window-size", "largest"]);
        }
        let _ = ctx.tmux.run(&["set-option", "-g", "prefix2", "C-a"]);
        for p in ctx.managed_panes() {
            let _ = ctx
                .tmux
                .run(&["set-option", "-t", &p.session, "status", "off"]);
            let _ = ctx
                .tmux
                .run(&["set-option", "-t", &p.session, "history-limit", "50000"]);
            let _ = ctx
                .tmux
                .run(&["set-option", "-t", &p.session, "mouse", "off"]);
            let _ = ctx
                .tmux
                .run(&["set-option", "-t", &p.session, "window-size", "latest"]);
        }
    }
    let lines = doctor_collect(ctx);
    if ctx.json {
        let v: Vec<_> = lines
            .iter()
            .map(|(n, ok, d)| json!({"name": n, "ok": ok, "detail": d}))
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for (n, ok, d) in &lines {
            println!(
                "{} {}  {}",
                if *ok { "✔" } else { "✘" },
                util::pad_width(n, 16),
                d
            );
        }
        println!(
            "提示：需要排查问题？运行 `va bug-report`（别名 `va diag`）一键收集版本/事件/更新/体检信息。"
        );
    }
    Ok(0)
}

/// 收集 doctor 的体检项（与输出格式解耦，供 `doctor` 与 `bug-report` 共用）。
fn doctor_collect(ctx: &mut Ctx) -> Vec<(String, bool, String)> {
    let mut lines: Vec<(String, bool, String)> = Vec::new();
    // tmux
    match ctx.tmux.run(&["-V"]) {
        Ok(v) => lines.push(("tmux".into(), true, v)),
        Err(e) => lines.push(("tmux".into(), false, e)),
    }
    // 内置 AI CLI（claude/codex/opencode/gemini…）与常用 cc-* 包装器
    for name in crate::config::BUILTIN_AI_CLIS {
        match which(name) {
            Some(p) => lines.push((name.to_string(), true, p)),
            None => lines.push((name.to_string(), false, "不在 PATH（可选）".into())),
        }
    }
    for name in ["cc-opencode", "cc-agent", "cc-code"] {
        match which(name) {
            Some(p) => lines.push((name.into(), true, p)),
            None => lines.push((name.into(), false, "不在 PATH".into())),
        }
    }
    lines.push((
        "systemd-linger".into(),
        std::process::Command::new("loginctl")
            .args([
                "show-user",
                &std::env::var("USER").unwrap_or_default(),
                "--property=Linger",
            ])
            .output()
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .contains("Linger=yes")
            })
            .unwrap_or(false),
        "机器重启后用户 systemd 仍存活的条件".into(),
    ));
    for awk in ["tmux", "python3", "fc-list"] {
        match which(awk) {
            Some(p) => lines.push((awk.into(), true, p)),
            None => lines.push((awk.into(), false, "不在 PATH".into())),
        }
    }
    let pillow_ok = std::process::Command::new("python3")
        .args(["-c", "import PIL"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    lines.push((
        "python3-pillow".into(),
        pillow_ok,
        "anchor PNG 截图用，可选".into(),
    ));
    lines.push((
        "config".into(),
        true,
        crate::config::config_path().display().to_string(),
    ));
    lines.push((
        "state".into(),
        true,
        launch::state_dir().display().to_string(),
    ));
    lines.push((
        "events-log".into(),
        true,
        format!(
            "{}（轮转 {}MB × 保留 {} 份，[logging] events_log_mb / events_log_keep）",
            crate::events::events_path().display(),
            ctx.cfg.logging.events_log_mb,
            ctx.cfg.logging.events_log_keep
        ),
    ));
    // 自动更新：开关、间隔、上次检查结果
    let au_on = crate::auto_update::is_enabled(&ctx.cfg.update);
    let au_interval = crate::auto_update::interval_hours(&ctx.cfg.update);
    let au_last = crate::auto_update::read_state(&crate::auto_update::check_path());
    let au_detail = if !au_on {
        "已关闭（[update].enabled=false 或 VIBE_ANCHOR_AUTO_UPDATE=0）".to_string()
    } else {
        match au_last {
            Some(s) if !s.error.is_empty() => {
                format!("开启（每 {}h 检查；上次失败：{}）", au_interval, s.error)
            }
            Some(s) => format!(
                "开启（每 {}h 检查；最新 {}；{}）",
                au_interval,
                if s.latest.is_empty() { "-" } else { &s.latest },
                if s.update_available {
                    "有新版本，运行 vc up"
                } else {
                    "已是最新"
                }
            ),
            None => format!("开启（每 {}h 检查；尚未检查过）", au_interval),
        }
    };
    lines.push(("auto-update".into(), au_on, au_detail));
    // 老版本只装过「恢复 mode」的 hook；新版还要在最后一个客户端离开时按会话恢复 goal，
    // 缺 human-detach 或未传 --session（旧版按目录、会误恢复同目录其他会话）都视为过期。
    let hook_cmd = ctx
        .tmux
        .run(&["show-options", "-g", "client-detached"])
        .unwrap_or_default();
    // 旧版 hook 写的是 `vibe-anchor goal human-detach`，拆分后必须直接调 vibe-goal。
    let hook_installed = detach_hook_is_current(&hook_cmd);
    lines.push((
        "client-detached-hook".into(),
        hook_installed,
        if hook_installed {
            "已安装：脱离 attach 时自动恢复 mode 与 goal".into()
        } else {
            "未安装/已过期：运行 va doctor --fix 或任意 attach 后自动安装".into()
        },
    ));
    // 鼠标/复制：托管 server 不该接管鼠标（否则终端无法原生拖选复制）
    let mouse_off = ctx
        .tmux
        .run(&["show-options", "-g", "mouse"])
        .map(|v| v.contains("off"))
        .unwrap_or(false);
    let clipboard_on = ctx
        .tmux
        .run(&["show-options", "-g", "set-clipboard"])
        .map(|v| v.contains("on"))
        .unwrap_or(false);
    let mouse_state = if mouse_off && clipboard_on {
        format!(
            "mouse off + set-clipboard on（拖选交给终端；键盘 C-b [ 仍可复制）{}",
            if is_iterm2() {
                "，当前终端 iTerm2"
            } else {
                ""
            }
        )
    } else {
        "mouse/clipboard 未按预期设置：运行 va doctor --fix".to_string()
    };
    lines.push(("mouse-copy".into(), mouse_off && clipboard_on, mouse_state));
    let builtins = ["claude", "cc-opencode", "cc-agent", "cc-code"];
    let path_launchers = find_launchers();
    let mut l: Vec<String> = builtins
        .iter()
        .filter(|n| which(n).is_some())
        .map(|s| s.to_string())
        .collect();
    for x in &path_launchers {
        if !l.contains(x) {
            l.push(x.clone());
        }
    }
    lines.push((
        "launchers".into(),
        !l.is_empty(),
        format!(
            "{} 个：{}",
            l.len(),
            util::truncate_width(&l.join(" "), 120)
        ),
    ));
    let managed = ctx.managed_panes().len();
    let total = ctx.tmux.list_panes().len();
    lines.push((
        "tmux-sessions".into(),
        true,
        format!("托管 {managed} / 全部 {total}"),
    ));
    // 内层 server 的换代与 cgroup 归属（2027-01-01「进入会话后立刻退出」的两个现场判据）：
    // - uptime 很短 ⇒ server 刚重启，attach 若撞在这个窗口里会以 `no sessions` 失败；
    // - cgroup 不在 vibe-anchor 自有的持有单元（vibe-anchor-tmux.service）里 ⇒ server 可能
    //   被别的单位/scope 的 control-group 连带杀掉（tmux 3.4 的 pane scope、ensure 的
    //   oneshot 单位等），运行期自愈（tmux_start / ensure）本应已把它迁走。
    match ctx.tmux.server_pid_and_uptime() {
        Some((pid, uptime)) => {
            let cg = ctx.tmux.server_cgroup().unwrap_or_default();
            let class = tmux::classify_server_cgroup(&cg);
            let ok = class == tmux::ServerCgroup::OwnHolder;
            lines.push((
                "tmux-server".into(),
                ok,
                format!(
                    "pid {pid}，已运行 {}（{}）{}",
                    util::human_span(uptime as i64),
                    if cg.is_empty() { "cgroup 未知" } else { &cg },
                    if uptime < 60 {
                        "；刚重启过，若紧接着进入会话失败属正常，可稍等重进"
                    } else {
                        ""
                    }
                ),
            ));
            match class {
                tmux::ServerCgroup::OwnHolder => {}
                tmux::ServerCgroup::TmuxSpawnScope => lines.push((
                    "tmux-server-cgroup".into(),
                    false,
                    format!(
                        "内层 server 落在 tmux-spawn-*.scope（tmux 3.4 给 pane 建的瞬态 scope，KillMode=control-group）里：该 scope 结束/被停时会连带杀掉 server 与全部 pane；运行 `va ensure` 或 `va install --systemd` 让自愈把它迁入自有持有单元 {}",
                        tmux::HOLDER_UNIT
                    ),
                )),
                tmux::ServerCgroup::Foreign => lines.push((
                    "tmux-server-cgroup".into(),
                    false,
                    format!(
                        "内层 server 绑在非自有的控制组（{}）上：该单位结束时会连带杀掉 server；`va ensure` 会把它迁入自有持有单元 {}，若仍失败请确认用户级 systemd 可用（systemctl --user status {}）",
                        if cg.is_empty() { "cgroup 未知" } else { &cg },
                        tmux::HOLDER_UNIT,
                        tmux::HOLDER_UNIT
                    ),
                )),
            }
        }
        None => lines.push((
            "tmux-server".into(),
            false,
            "内层 tmux server 未运行（`va ensure` 会按 registry 拉起）".into(),
        )),
    }
    lines
}

/// `cmd_bug_report` 与 `events --summary` 共用的「失败事件」判定（panic / update.failed /
/// exit_code!=0 / *-failed / *.failed）。
fn is_failed_event(v: &serde_json::Value) -> bool {
    let ev = v.get("event").and_then(|e| e.as_str()).unwrap_or("");
    ev == "panic"
        || ev == "update.failed"
        || ev == "update-failed"
        || v.get("exit_code")
            .and_then(|c| c.as_i64())
            .map(|c| c != 0)
            .unwrap_or(false)
        || ev.ends_with("-failed")
        || ev.ends_with(".failed")
}

/// 把文本里出现的密钥值替换成 `***REDACTED***`（纯函数，便于单测）。
fn scrub_secrets(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for s in secrets {
        if !s.is_empty() && s != "***REDACTED***" {
            out = out.replace(s.as_str(), "***REDACTED***");
        }
    }
    out
}

/// 需要从 bug-report 输出里抹掉的密钥值：环境变量 token + `[env]` 配置里的所有值。
/// 只用于脱敏匹配，绝不直接打印。
fn secret_values(cfg: &Config) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for k in ["VIBE_ANCHOR_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(v) = std::env::var(k) {
            let v = v.trim().to_string();
            if !v.is_empty() {
                out.push(v);
            }
        }
    }
    for v in cfg.env.values() {
        let v = v.trim().to_string();
        if !v.is_empty() && !out.contains(&v) {
            out.push(v);
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.len()));
    out
}

/// 敏感环境变量的状态（只报是否已设置与长度，绝不输出值）。
fn token_status(name: &str) -> String {
    match std::env::var(name) {
        Ok(v) if !v.trim().is_empty() => format!("已设置（长度 {}）", v.trim().chars().count()),
        _ => "未设置".to_string(),
    }
}

/// 一键诊断报告：版本、events.log 路径与摘要、update-check 状态、config 摘要、doctor 体检。
/// 所有输出都经过 `scrub_secrets` 脱敏；无任何状态文件时不报错（退出 0）。
fn cmd_bug_report(ctx: &mut Ctx, json_flag: bool) -> Result<i32, String> {
    use std::collections::BTreeMap;
    let as_json = ctx.json || json_flag;
    let version = env!("CARGO_PKG_VERSION").to_string();
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    let target = crate::update::host_target().unwrap_or_else(|_| "-".to_string());
    let now = crate::util::fmt_time(crate::util::now_secs());

    // ---- events.log 摘要 ----
    let events_path = crate::events::events_path();
    let raw_lines = crate::events::read_lines();
    let mut by_event: BTreeMap<String, u64> = BTreeMap::new();
    let mut failed: u64 = 0;
    let mut failed_cmd: u64 = 0;
    let mut panics: u64 = 0;
    let mut update_failed: u64 = 0;
    let mut update_installed: u64 = 0;
    let mut recent_failures: Vec<serde_json::Value> = Vec::new();
    for l in &raw_lines {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
            continue;
        };
        let ev = v
            .get("event")
            .and_then(|e| e.as_str())
            .unwrap_or("(unknown)")
            .to_string();
        *by_event.entry(ev.clone()).or_insert(0) += 1;
        let exit_code = v.get("exit_code").and_then(|c| c.as_i64());
        if ev == "cmd" && exit_code.map(|c| c != 0).unwrap_or(false) {
            failed_cmd += 1;
        }
        if ev == "panic" {
            panics += 1;
        }
        if ev == "update.failed" || ev == "update-failed" {
            update_failed += 1;
        }
        if ev == "update.install" {
            update_installed += 1;
        }
        if is_failed_event(&v) {
            failed += 1;
            recent_failures.push(json!({
                "time": v.get("time").and_then(|t| t.as_str()).unwrap_or(""),
                "event": ev,
                "detail": v.get("detail").and_then(|d| d.as_str()).unwrap_or(""),
                "sub": v.get("sub").and_then(|x| x.as_str()).unwrap_or(""),
                "exit_code": exit_code,
            }));
        }
    }
    // 最近失败最多保留 10 条（从旧到新中取最新的 10 条）
    if recent_failures.len() > 10 {
        recent_failures = recent_failures.split_off(recent_failures.len() - 10);
    }

    // ---- update-check 状态 ----
    let check_path = crate::auto_update::check_path();
    let check_state = crate::auto_update::read_state(&check_path);
    let au_enabled = crate::auto_update::is_enabled(&ctx.cfg.update);
    let au_interval = crate::auto_update::interval_hours(&ctx.cfg.update);
    let au_state_json = check_state.as_ref().map(|s| s.to_json());
    let check_state_text = match &check_state {
        Some(s) if !s.error.is_empty() => {
            format!(
                "上次失败：{}（上次检查 {}）",
                s.error,
                crate::util::fmt_time(s.last_check)
            )
        }
        Some(s) => format!(
            "最新 {}（当前 {}，update_available={}，上次检查 {}）",
            if s.latest.is_empty() { "-" } else { &s.latest },
            if s.current.is_empty() {
                "-"
            } else {
                &s.current
            },
            s.update_available,
            crate::util::fmt_time(s.last_check)
        ),
        None => format!("尚未检查（文件不存在或无法解析：{}）", check_path.display()),
    };

    // ---- config 摘要（[env] 只列键名，值已省略） ----
    let config_path = crate::config::config_path();
    let mut env_keys: Vec<String> = ctx.cfg.env.keys().cloned().collect();
    env_keys.sort();
    let logging_json = json!({
        "events_log_mb": ctx.cfg.logging.events_log_mb,
        "events_log_keep": ctx.cfg.logging.events_log_keep,
    });

    // ---- doctor 体检（复用 doctor 的收集逻辑） ----
    let doctor_lines = doctor_collect(ctx);

    let report = json!({
        "version": version,
        "platform": {"os": os, "arch": arch, "target": target},
        "generated_at": now,
        "events": {
            "path": events_path.display().to_string(),
            "total": raw_lines.len(),
            "failed": failed,
            "failed_cmd": failed_cmd,
            "panics": panics,
            "update_failed": update_failed,
            "update_installed": update_installed,
            "by_event": by_event,
            "recent_failures": recent_failures,
        },
        "update": {
            "enabled": au_enabled,
            "interval_hours": au_interval,
            "auto_install": ctx.cfg.update.auto_install,
            "check_path": check_path.display().to_string(),
            "state": au_state_json,
            "github_token": token_status("VIBE_ANCHOR_GITHUB_TOKEN"),
            "gh_token": token_status("GH_TOKEN"),
        },
        "config": {
            "path": config_path.display().to_string(),
            "exists": config_path.exists(),
            "tmux_socket": ctx.cfg.tmux.socket,
            "logging": logging_json,
            "env_keys": env_keys,
        },
        "doctor": doctor_lines.iter().map(|(n, ok, d)| json!({"name": n, "ok": ok, "detail": d})).collect::<Vec<_>>(),
    });

    let secrets = secret_values(&ctx.cfg);
    if as_json {
        let text = serde_json::to_string_pretty(&report).unwrap();
        println!("{}", scrub_secrets(&text, &secrets));
        return Ok(0);
    }

    let mut out = String::new();
    out.push_str(&format!("vibe-anchor 诊断报告（{}）\n", now));
    out.push_str(&format!("版本：{version}\n"));
    out.push_str(&format!("平台：{os} {arch}（target {target}）\n"));
    out.push_str("\n【事件日志】\n");
    out.push_str(&format!("events.log 路径：{}\n", events_path.display()));
    out.push_str(&format!(
        "事件总数：{} 条（失败 {failed} 条）\n",
        raw_lines.len()
    ));
    out.push_str(&format!("最近失败 cmd 条数：{failed_cmd}\n"));
    out.push_str(&format!("panic 条数：{panics}\n"));
    out.push_str(&format!(
        "自动更新失败条数（update.failed）：{update_failed}；成功安装条数（update.install）：{update_installed}\n"
    ));
    if !by_event.is_empty() {
        let parts: Vec<String> = by_event.iter().map(|(k, n)| format!("{k}={n}")).collect();
        out.push_str(&format!("按 event 计数：{}\n", parts.join(" ")));
    }
    if recent_failures.is_empty() {
        out.push_str("最近失败事件：无\n");
    } else {
        out.push_str("最近失败事件（最多 10 条）：\n");
        for f in &recent_failures {
            out.push_str(&format!(
                "  [{}] {} {}：{}\n",
                f["time"].as_str().unwrap_or(""),
                f["event"].as_str().unwrap_or(""),
                f["sub"].as_str().unwrap_or(""),
                crate::util::truncate_width(f["detail"].as_str().unwrap_or(""), 160)
            ));
        }
    }
    out.push_str("\n【自动更新】\n");
    out.push_str(&format!(
        "自动更新：{}（每 {}h 检查；auto_install={}）\n",
        if au_enabled { "开启" } else { "已关闭" },
        au_interval,
        ctx.cfg.update.auto_install
    ));
    out.push_str(&format!("update-check 路径：{}\n", check_path.display()));
    out.push_str(&format!("update-check 状态：{check_state_text}\n"));
    out.push_str(&format!(
        "GitHub Token 环境变量：VIBE_ANCHOR_GITHUB_TOKEN={}；GH_TOKEN={}\n",
        token_status("VIBE_ANCHOR_GITHUB_TOKEN"),
        token_status("GH_TOKEN")
    ));
    out.push_str("\n【配置】\n");
    out.push_str(&format!(
        "配置文件：{}{}\n",
        config_path.display(),
        if config_path.exists() {
            ""
        } else {
            "（不存在，使用默认值）"
        }
    ));
    out.push_str(&format!("tmux socket：{}\n", ctx.cfg.tmux.socket));
    out.push_str(&format!(
        "[logging] events_log_mb={} events_log_keep={}\n",
        ctx.cfg.logging.events_log_mb, ctx.cfg.logging.events_log_keep
    ));
    out.push_str(&format!(
        "[env] 键（值已省略）：{}\n",
        if env_keys.is_empty() {
            "（空）".to_string()
        } else {
            env_keys.join(", ")
        }
    ));
    out.push_str("\n【环境体检（doctor）】\n");
    for (n, ok, d) in &doctor_lines {
        out.push_str(&format!(
            "{} {}  {}\n",
            if *ok { "✔" } else { "✘" },
            util::pad_width(n, 16),
            d
        ));
    }
    print!("{}", scrub_secrets(&out, &secrets));
    Ok(0)
}

fn cmd_config(ctx: &mut Ctx) -> Result<i32, String> {
    let path = crate::config::config_path();
    if ctx.json {
        println!(
            "{}",
            json!({
                "path": path,
                "here": cfg_here(&path),
                "config": {
                    "default": ctx.cfg.default,
                    "tmux": ctx.cfg.tmux,
                    "launchers": ctx.cfg.launchers,
                    "update": {
                        "enabled": crate::auto_update::is_enabled(&ctx.cfg.update),
                        "interval_hours": crate::auto_update::interval_hours(&ctx.cfg.update),
                        "auto_install": ctx.cfg.update.auto_install,
                        "last_check": crate::auto_update::read_state(&crate::auto_update::check_path())
                            .map(|s| s.to_json()),
                    },
                    "logging": {
                        "events_log_mb": ctx.cfg.logging.events_log_mb,
                        "events_log_keep": ctx.cfg.logging.events_log_keep,
                    },
                    // [env] 只露键名，绝不输出值（可能含 token/密钥）
                    "env_keys": ctx.cfg.env.keys().cloned().collect::<Vec<_>>(),
                }
            })
        );
    } else {
        println!(
            "配置文件：{}{}",
            path.display(),
            if path.exists() {
                ""
            } else {
                "（不存在，使用默认值；可创建）"
            }
        );
        println!("{}", render_default_config(&ctx.cfg));
    }
    Ok(0)
}

fn cfg_here(p: &std::path::Path) -> bool {
    p.exists()
}

fn render_default_config(cfg: &Config) -> String {
    format!(
        r#"[default]
launcher = "{}"
resume = {}
args = [{}]

[tmux]
socket = "{}"
cols = {}
rows = {}

[limits]
# Claude 家族启动器注入 CLAUDE_CODE_AUTO_COMPACT_WINDOW（上下文接近该 token 数自动 compact；0=关闭）
auto_compact_window = {}

[update]
# 自动更新（默认开启）：连 GitHub Releases 检测新版本；VIBE_ANCHOR_AUTO_UPDATE=0 可关
enabled = {}
interval_hours = {}
auto_install = {}

[logging]
# events.log 轮转：单份上限 MB（0=不轮转），旧份保留数量（events.log.1 .. .N）
events_log_mb = {}
events_log_keep = {}

[launchers]
# 名字 = PATH 上的命令或绝对路径，可写 @别名 使用
# my-fast = "cc-opencode"
"#,
        cfg.default.launcher,
        cfg.default.resume,
        cfg.default
            .args
            .iter()
            .map(|a| format!("\"{}\"", a))
            .collect::<Vec<_>>()
            .join(", "),
        cfg.tmux.socket,
        cfg.tmux.cols,
        cfg.tmux.rows,
        cfg.limits.auto_compact_window,
        crate::auto_update::is_enabled(&cfg.update),
        cfg.update.interval_hours,
        cfg.update.auto_install,
        cfg.logging.events_log_mb,
        cfg.logging.events_log_keep
    )
}

/// 扫描 PATH 与 ~/.local/bin 下的 cc-* 快捷启动器（去重、排序）。
fn find_launchers() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut dirs: Vec<PathBuf> = vec![PathBuf::from(util::home_dir()).join(".local/bin")];
    if let Ok(p) = std::env::var("PATH") {
        for d in p.split(':') {
            if !d.is_empty() {
                dirs.push(PathBuf::from(d));
            }
        }
    }
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.starts_with("cc-") && !crate::config::is_builtin_ai_cli(&n) {
                continue;
            }
            if n.ends_with(".bak") || n.contains(".bak-") || n.contains(".bak.") {
                continue;
            }
            let p = e.path();
            if !p.is_file() || !is_executable(&p) {
                continue;
            }
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    names.sort();
    names
}

/// tmux 3.2+ 的 new-session 支持 -e K=V；3.0a 不支持（传了会报 unknown option）。
fn tmux_supports_env() -> bool {
    static CACHE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHE.get_or_init(|| {
        let v = std::process::Command::new("tmux")
            .arg("-V")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        let ver = v.trim().strip_prefix("tmux ").unwrap_or("");
        let mut it = ver
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty());
        let major: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        let minor: u32 = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
        (major, minor) >= (3, 2)
    })
}

fn which(name: &str) -> Option<String> {
    if name.contains('/') {
        let p = PathBuf::from(name);
        return if p.is_file() && is_executable(&p) {
            Some(name.into())
        } else {
            None
        };
    }
    let path = std::env::var("PATH").ok()?;
    for d in path.split(':') {
        if d.is_empty() {
            continue;
        }
        let cand = PathBuf::from(d).join(name);
        if cand.is_file() && is_executable(&cand) {
            return Some(cand.display().to_string());
        }
    }
    None
}

fn is_executable(p: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ---------------------------------------------------------------------------
// TUI
// ---------------------------------------------------------------------------

fn cmd_tui(ctx: &mut Ctx, force_tui: bool) -> i32 {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        let _ = cmd_list(
            ctx,
            ListArgs {
                dir: None,
                all: true,
                all_tmux: false,
                plain: false,
                tree: false,
            },
        );
        return 0;
    }
    match crate::tui::run(ctx) {
        Ok(_) => 0,
        Err(e) => {
            if force_tui {
                eprintln!("vibe-anchor TUI：{e}");
                1
            } else {
                eprintln!("vibe-anchor TUI 出错：{e}（退化为 list）");
                let _ = cmd_list(
                    ctx,
                    ListArgs {
                        dir: None,
                        all: true,
                        all_tmux: false,
                        plain: false,
                        tree: false,
                    },
                );
                0
            }
        }
    }
}

/// `vibe-anchor goal ...` 是薄委托层：goal 引擎已拆分到独立二进制 vibe-goal。
/// 找到 vibe-goal（~/.local/bin 优先，其次 PATH）后透传全部参数与退出码。
fn cmd_goal(args: crate::cli::GoalArgs) -> i32 {
    let bin = match vibe_goal_bin_path() {
        Some(b) => b,
        None => {
            eprintln!("vibe-anchor goal：{}", missing_vibe_goal_msg());
            return 127;
        }
    };
    match std::process::Command::new(&bin).args(&args.args).status() {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("vibe-anchor goal：无法执行 {bin}：{e}");
            1
        }
    }
}

#[cfg(test)]
mod list_table_tests {
    use super::*;

    fn mk(session: &str, dir: &str, state: State) -> ListRow {
        ListRow {
            state,
            detail: "等待指令".into(),
            launcher: "cc-agent-003".into(),
            mode: "auto".into(),
            attached: false,
            attached_count: 0,
            age: "12小时3分钟".into(),
            duration: "1天2小时".into(),
            active: "14小时4分钟".into(),
            last_active: "3分钟前".into(),
            session: session.into(),
            dir: dir.into(),
            status_line: String::new(),
            pane_dead: false,
            dead_status: None,
            activity: 0,
        }
    }

    #[test]
    fn session_display_is_single_name() {
        assert_eq!(session_display("va-vibe-anchor-2"), "va-vibe-anchor-2");
        assert_eq!(session_display("va-x-1"), "va-x-1");
        assert!(!session_display("va-vibe-anchor-2").contains('·'));
    }

    #[test]
    fn table_one_line_per_session_and_fits_terminal() {
        let rows = vec![
            mk("va-vibe-anchor-2", "/home/dev/project", State::Working),
            mk("va-vibe-anchor-3", "/home/dev/project", State::Idle),
        ];
        for term_w in [80usize, 120, 140, 160, 200, 240] {
            let out = format_list_table(&rows, term_w);
            // 每行显示宽度不超过终端宽度
            for line in out.lines() {
                assert!(
                    util::display_width(line) <= term_w,
                    "term_w={term_w} 超宽：{}",
                    util::display_width(line)
                );
            }
            // 每个会话恰好占 1 行（不折行）：数据行（非边框/表头/分隔）正好 2 行
            let data_rows: Vec<&str> = out
                .lines()
                .skip(3) // 顶边框 + 表头 + 分隔
                .filter(|l| l.starts_with('│'))
                .collect();
            assert_eq!(
                data_rows.len(),
                2,
                "term_w={term_w}：2 个会话应各占 1 行\n{out}"
            );
            // 宽终端下会话名完整展示、各出现一次；窄终端下每行仍是独立一行（紧凑列集）
            if term_w >= 140 {
                let s1 = out
                    .lines()
                    .filter(|l| l.contains("va-vibe-anchor-2"))
                    .count();
                let s2 = out
                    .lines()
                    .filter(|l| l.contains("va-vibe-anchor-3"))
                    .count();
                assert_eq!(s1, 1, "term_w={term_w}：va-vibe-anchor-2 应独占一行\n{out}");
                assert_eq!(s2, 1, "term_w={term_w}：va-vibe-anchor-3 应独占一行\n{out}");
            } else {
                assert!(
                    out.contains("SESSION"),
                    "窄终端用紧凑列集仍含 SESSION\n{out}"
                );
            }
            // 会话列不含 `· 短号` 重复展示
            assert!(!out.contains("· vibe-anchor-2"), "不应重复展示短号：{out}");
            // 行数 = 顶边框 + 表头 + 分隔 + 2 数据行 + 行间分隔 + 底边框 = 7；宽终端另有 1 行图例
            let expect_lines = if term_w < 140 { 7 } else { 8 };
            assert_eq!(out.lines().count(), expect_lines, "term_w={term_w}\n{out}");
            if term_w >= 140 {
                assert!(out.contains("说明：IDLE="), "宽终端应带列说明：{out}");
            }
        }
        // 很宽的终端：DIR 能完整展示（不截断）
        let out = format_list_table(&rows, 260);
        assert!(out.contains("/home/dev/project"), "{out}");
    }

    #[test]
    fn column_widths_degrade_gracefully() {
        let headers = [
            "STATE",
            "DETAIL",
            "LAUNCHER",
            "MODE",
            "ATTACHED",
            "IDLE",
            "UPTIME",
            "BUSY",
            "最后活跃",
            "SESSION",
            "DIR",
        ];
        let body: Vec<Vec<String>> = vec![
            row_cells(&mk(
                "va-example-app-43e6b1b0",
                "/home/u/apps/example-app",
                State::Working,
            )),
            row_cells(&mk(
                "va-example-app-1",
                "/home/u/apps/example-app",
                State::Idle,
            )),
        ];
        // 足够宽：session 与 dir 名字都能放下（不被截断）
        let w_full = list_column_widths(&headers, &body, 300);
        assert!(w_full[9] >= "va-example-app-43e6b1b0".len(), "{w_full:?}");
        assert!(w_full[10] >= "/home/u/apps/example-app".len(), "{w_full:?}");
        // 窄终端：压到最小可读宽度但 STATE/时间列仍可读
        let w_narrow = list_column_widths(&headers, &body, 100);
        assert!(w_narrow[0] >= 7, "{w_narrow:?}");
        assert!(w_narrow[9] >= 10, "session 至少可读前缀：{w_narrow:?}");
        assert!(w_narrow[10] >= 10, "dir 至少可读前缀：{w_narrow:?}");
    }
}

#[cfg(test)]
mod target_tests {
    use super::*;

    fn c(session: &str, dir: &str, sid: &str) -> Candidate {
        Candidate {
            session: session.into(),
            dir: dir.into(),
            sid: sid.into(),
        }
    }

    fn cands() -> Vec<Candidate> {
        vec![
            c(
                "va-vibe-anchor-1",
                "/home/u/vibe-anchor",
                "11111111-1111-1111-1111-111111111111",
            ),
            c(
                "va-vibe-anchor-2",
                "/home/u/vibe-anchor",
                "c4a49402-fefe-4125-bf6a-8d0eb2812b02",
            ),
            c("va-shop-web-8f11b741", "/home/u/shop-web", ""),
            c(
                "va-example-shop-1c2dcf7a",
                "/home/u/apps/shop",
                "abcd0000-0000-0000-0000-000000000000",
            ),
            c("other-session", "/home/u/other", ""),
        ]
    }

    fn one(r: MatchResult) -> usize {
        match r {
            MatchResult::One(i) => i,
            MatchResult::Many(v) => panic!("multiple: {:?}", v),
            MatchResult::None => panic!("none"),
        }
    }

    #[test]
    fn match_exact_and_short_name() {
        let cs = cands();
        assert_eq!(
            one(match_candidates(&cs, "va-vibe-anchor-2", None, None)),
            1
        );
        // 不带 va- 前缀也认
        assert_eq!(one(match_candidates(&cs, "vibe-anchor-2", None, None)), 1);
        assert_eq!(
            one(match_candidates(&cs, "shop-web-8f11b741", None, None)),
            2
        );
        assert_eq!(one(match_candidates(&cs, "other-session", None, None)), 4);
    }

    #[test]
    fn match_dir_exact() {
        let cs = cands();
        // 多会话同目录时返回多个候选而不是静默选第一个
        match match_candidates(
            &cs,
            "/home/u/vibe-anchor",
            Some("/home/u/vibe-anchor"),
            None,
        ) {
            MatchResult::Many(v) => assert_eq!(v, vec![0, 1]),
            _ => panic!("expected many"),
        }
        assert_eq!(
            one(match_candidates(
                &cs,
                "/home/u/other",
                Some("/home/u/other"),
                None
            )),
            4
        );
    }

    #[test]
    fn match_numeric_short() {
        let cs = cands();
        // 纯数字：全库只有 va-vibe-anchor-2 序号是 2
        assert_eq!(one(match_candidates(&cs, "2", None, None)), 1);
        assert_eq!(one(match_candidates(&cs, "1", None, None)), 0);
        // 不存在的序号不误匹配
        assert!(matches!(
            match_candidates(&cs, "99", None, None),
            MatchResult::None
        ));
        // 两个目录都有序号 2 → 多候选（提示写更精确）
        let mut cs2 = cs.clone();
        cs2.push(c("va-other-2", "/home/u/other2", ""));
        match match_candidates(&cs2, "2", None, None) {
            MatchResult::Many(v) => assert_eq!(v, vec![1, 5]),
            _ => panic!("expected many"),
        }
        // 带 slug 的短名消歧
        assert_eq!(one(match_candidates(&cs2, "other-2", None, None)), 5);
        assert_eq!(one(match_candidates(&cs2, "vibe-anchor-2", None, None)), 1);
    }

    #[test]
    fn match_session_id_and_prefix() {
        let cs = cands();
        assert_eq!(
            one(match_candidates(
                &cs,
                "c4a49402-fefe-4125-bf6a-8d0eb2812b02",
                None,
                None
            )),
            1
        );
        assert_eq!(one(match_candidates(&cs, "C4A49402", None, None)), 1);
        assert_eq!(one(match_candidates(&cs, "c4a4", None, None)), 1);
        // 歧义前缀：两个都以 1111 开头？只有第一个，但去掉...
        assert_eq!(one(match_candidates(&cs, "1111", None, None)), 0);
    }

    #[test]
    fn match_substring_and_miss() {
        let cs = cands();
        // "shop-web" 是唯一子串（session 名 va-shop-web-8f11b741 与目录 /home/u/shop-web 都命中同一候选）
        assert_eq!(one(match_candidates(&cs, "shop-web", None, None)), 2);
        // "shop" 会同时命中 va-shop-web-* 与 va-example-shop-*（多候选）
        assert!(matches!(
            match_candidates(&cs, "shop", None, None),
            MatchResult::Many(_)
        ));
        assert!(matches!(
            match_candidates(&cs, "no-such", None, None),
            MatchResult::None
        ));
        assert!(matches!(
            match_candidates(&cs, "", None, None),
            MatchResult::None
        ));
    }

    #[test]
    fn match_cwd_tiebreak_only_when_single_in_cwd() {
        let cs = cands();
        // 同序号 2 在 two/other2：cwd 在 /home/u/other2 → 选它
        let mut cs2 = cs.clone();
        cs2.push(c("va-other-2", "/home/u/other2", ""));
        assert_eq!(
            one(match_candidates(&cs2, "2", None, Some("/home/u/other2"))),
            5
        );
        // cwd 不在任何候选目录（或候选目录里不止一个）→ 仍报多候选
        assert!(matches!(
            match_candidates(&cs2, "2", None, Some("/tmp")),
            MatchResult::Many(_)
        ));
        // 序号 2 的候选 3 个：cwd 内有 2 个（重复 seq）→ 不唯一，仍报多候选
        let mut cs4 = cs2.clone();
        cs4.push(c("va-zother-2", "/home/u/other2", ""));
        assert!(matches!(
            match_candidates(&cs4, "2", None, Some("/home/u/other2")),
            MatchResult::Many(_)
        ));
        // 但其中一个在 cwd 内且另一个不在 → cwd 消歧
        let mut cs5 = cs2.clone();
        cs5.push(c("va-zother-2", "/home/zother2", ""));
        assert_eq!(
            one(match_candidates(&cs5, "2", None, Some("/home/u/other2"))),
            5
        );
    }

    #[test]
    fn looks_like_session_id_distinguishes_script_names() {
        assert!(looks_like_session_id(
            "c4a49402-fefe-4125-bf6a-8d0eb2812b02"
        ));
        assert!(looks_like_session_id("c4a49402"));
        assert!(looks_like_session_id("c4a49402-fefe"));
        // 脚本名/短号/普通词不是 session id
        assert!(!looks_like_session_id("cc-agent-001"));
        assert!(!looks_like_session_id("2"));
        assert!(!looks_like_session_id("12345678"));
        assert!(!looks_like_session_id("deadbeef")); // 无数字
        assert!(!looks_like_session_id("vibe-anchor-2"));
        assert!(!looks_like_session_id("no-such-zzz"));
        // 真实场景：cc-agent-001 有字母 o/p/n 等非 hex → 不被误当 session id
        assert!(!looks_like_session_id("cc-agent-001"));
    }

    #[test]
    fn glob_match_wildcards() {
        assert!(glob_match("*", "anything"));
        assert!(glob_match("*", ""));
        assert!(glob_match("va-*", "va-foo-1"));
        assert!(!glob_match("va-*", "cc-agent-001"));
        assert!(glob_match("va-*-1", "va-foo-1"));
        assert!(glob_match("va-???-1", "va-foo-1"));
        assert!(!glob_match("va-?-1", "va-foo-1"));
        assert!(!glob_match("va-???-1", "va-foo-11"));
        assert!(glob_match("va-*-[12]", "va-vibe-anchor-2"));
        assert!(!glob_match("va-*-[12]", "va-vibe-anchor-3"));
        assert!(glob_match("va-[!0-9]*", "va-x"));
        assert!(!glob_match("va-[!0-9]*", "va-1x"));
        // 字面量 / 未闭合字符类不当通配
        assert!(glob_match("va-foo-1", "va-foo-1"));
        assert!(glob_match("va-[abc", "va-[abc"));
        assert!(!glob_match("va-[abc", "va-a"));
        // 连续 * 不回溯爆炸
        assert!(glob_match("********************************", "x"));
        assert!(!glob_match(
            "*a*a*a*a*a*a*b",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        ));
    }

    #[test]
    fn glob_matches_only_managed_sessions_and_obeys_dir_scope() {
        let mut cs = cands();
        cs.push(c("va-vibe-anchor-10", "/home/u/vibe-anchor", ""));
        cs.push(c("va-zeta-1", "/home/u/zeta", ""));
        // 只看当目录：vibe-anchor 的 3 个都命中
        let hit = match_glob_candidates(&cs, "*", Some("/home/u/vibe-anchor"));
        assert_eq!(hit, vec![0, 1, 5]);
        // 全局：所有候选
        let all = match_glob_candidates(&cs, "*", None);
        assert_eq!(all, vec![0, 1, 2, 3, 4, 5, 6]);
        // 会话名 glob（完整名 / 去掉 va- 的短名都认）
        let hit = match_glob_candidates(&cs, "va-vibe-anchor-*", None);
        assert_eq!(hit, vec![0, 1, 5]);
        let hit = match_glob_candidates(&cs, "vibe-anchor-?", None);
        assert_eq!(hit, vec![0, 1]);
        // 含 / 的模式按目录路径匹配（可跨目录）
        let hit = match_glob_candidates(&cs, "/home/u/*", None);
        assert_eq!(hit, vec![0, 1, 2, 3, 4, 5, 6]);
        let hit = match_glob_candidates(&cs, "/home/u/vibe-*", None);
        assert_eq!(hit, vec![0, 1, 5]);
        // 不匹配任何会话时返回空
        assert!(match_glob_candidates(&cs, "nope-*", None).is_empty());
    }

    #[test]
    fn match_ambiguous_substring_reports_many() {
        let cs = cands();
        // "vibe-anchor" 是子串，但精确匹配 "vibe-anchor"（= va-vibe-anchor）不存在，
        // 子串命中 1 & 2 → 多候选，提示用户写精确名
        match match_candidates(&cs, "vibe-anchor", None, None) {
            MatchResult::Many(v) => assert_eq!(v, vec![0, 1]),
            _ => panic!("expected many"),
        }
    }
}

fn cmd_events(ctx: &mut Ctx, args: EventsArgs) -> Result<i32, String> {
    let lines = crate::events::read_lines();
    let keep = if args.summary { 0 } else { args.tail };
    let filtered = filter_events(&lines, &args, keep);
    if args.summary {
        return print_events_summary(&filtered, ctx.json || args.json);
    }
    if filtered.is_empty() {
        println!(
            "（没有匹配的事件记录；events.log 路径：{}）",
            crate::events::events_path().display()
        );
        return Ok(0);
    }
    for l in filtered {
        println!("{l}");
    }
    Ok(0)
}

/// 按 --session/--event/--grep/--since/--until 过滤事件行，再取最近 tail 条（保持从旧到新输出）。
/// tail==0 表示不截断（汇总时用）；否则保留最近 tail 条。
fn filter_events(raw: &[String], args: &EventsArgs, tail: usize) -> Vec<String> {
    let want_events: Vec<&str> = args
        .event
        .as_deref()
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let session = args
        .session
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let grep = args
        .grep
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let since = args
        .since
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let until = args
        .until
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut out: Vec<String> = raw
        .iter()
        .filter(|line| {
            if session.is_some_and(|s| !line.contains(s)) || grep.is_some_and(|g| !line.contains(g))
            {
                return false;
            }
            let parsed = serde_json::from_str::<serde_json::Value>(line).ok();
            if !want_events.is_empty() {
                let ev = parsed
                    .as_ref()
                    .and_then(|v| v.get("event"))
                    .and_then(|e| e.as_str())
                    .unwrap_or("");
                if !want_events.contains(&ev) {
                    return false;
                }
            }
            if since.is_some() || until.is_some() {
                let t = event_time(parsed.as_ref());
                if t.is_empty()
                    || since.is_some_and(|s| t.as_str() < s)
                    || until.is_some_and(|u| t.as_str() >= u)
                {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect();
    if tail > 0 && out.len() > tail {
        out = out.split_off(out.len() - tail);
    }
    out
}

/// 取事件时间字符串（优先 `time` 字段，其次 `ts` 转本地时间）。
fn event_time(v: Option<&serde_json::Value>) -> String {
    let Some(v) = v else {
        return String::new();
    };
    if let Some(t) = v.get("time").and_then(|t| t.as_str()) {
        return t.to_string();
    }
    if let Some(ts) = v.get("ts").and_then(|t| t.as_i64()) {
        return crate::util::fmt_time(ts);
    }
    String::new()
}

fn print_events_summary(lines: &[String], json: bool) -> Result<i32, String> {
    use std::collections::BTreeMap;
    let mut by_event: BTreeMap<String, u64> = BTreeMap::new();
    let mut failed: u64 = 0;
    for l in lines {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(l) else {
            continue;
        };
        let ev = v
            .get("event")
            .and_then(|e| e.as_str())
            .unwrap_or("(unknown)")
            .to_string();
        *by_event.entry(ev.clone()).or_insert(0) += 1;
        if is_failed_event(&v) {
            failed += 1;
        }
    }
    if json {
        println!(
            "{}",
            json!({
                "total": lines.len(),
                "failed": failed,
                "by_event": by_event,
            })
        );
    } else {
        println!("事件汇总：共 {} 条（失败 {failed} 条）", lines.len());
        for (k, n) in &by_event {
            println!("  {k:<24} {n}");
        }
    }
    Ok(0)
}

#[cfg(test)]
mod agent_guard_tests {
    use super::*;

    #[test]
    fn agent_guard_blocks_detach_when_human_attached() {
        // Claude 子 shell 试图 detach 人类正连着的会话 → 必须拒绝
        let e = agent_guard_pure("claude", false, 1, "auto", "va-x-1", "detach").unwrap_err();
        assert!(e.contains("拒绝 detach"), "{e}");
        assert!(e.contains("attached=1"), "{e}");
        // hold 模式同样拒绝
        let e2 = agent_guard_pure("claude", false, 0, "hold", "va-x-1", "kill").unwrap_err();
        assert!(e2.contains("mode=hold"), "{e2}");
        // 人类自己操作放行；强制环境变量放行
        assert!(agent_guard_pure("human", false, 1, "hold", "va-x-1", "detach").is_ok());
        assert!(agent_guard_pure("claude", true, 1, "hold", "va-x-1", "detach").is_ok());
        // 无人连接且 auto：AI 允许（脚本正常清理场景）
        assert!(agent_guard_pure("claude", false, 0, "auto", "va-x-1", "detach").is_ok());
    }
}

#[cfg(test)]
mod kill_confirm_tests {
    use super::*;

    #[test]
    fn selective_confirm_only_for_attached_or_hold() {
        // 普通无人会话：直接关，不询问
        assert!(!kill_needs_confirm(0, "auto", false));
        // 有人连接 / 人工接管：需要确认
        assert!(kill_needs_confirm(1, "auto", false));
        assert!(kill_needs_confirm(0, "hold", false));
        assert!(kill_needs_confirm(2, "hold", false));
        // -f 强制：跳过确认
        assert!(!kill_needs_confirm(1, "hold", true));
        assert!(!kill_needs_confirm(0, "hold", true));
    }
}

#[cfg(test)]
mod view_cleanup_tests {
    use super::*;

    #[test]
    fn normal_detach_does_not_switch_or_warn() {
        // _view 自己走完收尾（phase=ended）后 pane 退出：cleanup 只清残壳
        assert!(!view_cleanup_should_switch("ended", true));
        assert!(!view_cleanup_is_abnormal("ended"));
    }

    #[test]
    fn crashed_view_switches_back_and_warns() {
        // _view 死在 setup / 运行中途（phase 还是 starting/running，或根本没写上）：真异常
        for phase in ["starting", "running", ""] {
            assert!(view_cleanup_is_abnormal(phase), "phase={phase:?}");
            assert!(view_cleanup_should_switch(phase, true), "phase={phase:?}");
        }
    }

    #[test]
    fn user_already_left_view_is_not_yanked_back() {
        // 用户已经自己分离回外层 / 进了别的会话：即使 view 异常死亡也不动他的终端
        for phase in ["starting", "running", ""] {
            assert!(!view_cleanup_should_switch(phase, false), "phase={phase:?}");
        }
    }

    #[test]
    fn view_session_name_shape_is_recognizable() {
        // view 名 = va-view-<target>-<tty hash>；收尾按名字 + tty 双重匹配，不能被别的会话误伤
        let view = "va-view-va-demo-1-pts123";
        assert!(view.starts_with("va-view-"));
        assert!(view.contains("-1-"));
    }

    #[test]
    fn normal_exit_code_0_is_not_abnormal_even_without_phase() {
        // 老版本 view 没有 @va_view_phase 标记：靠 pane exit status=0 认出「_view 自己走完了」。
        // 否则每次正常退出都会被当成异常，弹出「进入的临时窗口异常结束」。
        assert!(!view_cleanup_is_abnormal_ex("", Some(0)));
        assert!(!view_cleanup_is_abnormal_ex("running", Some(0)));
        // 异常退出码（被 kill / 崩溃 / tmux attach 退出码 1）一律算异常
        assert!(view_cleanup_is_abnormal_ex("ended", Some(1)));
        assert!(view_cleanup_is_abnormal_ex("", Some(137)));
        // 拿不到退出码时退回按 phase 判
        assert!(!view_cleanup_is_abnormal_ex("ended", None));
        assert!(view_cleanup_is_abnormal_ex("running", None));
    }

    #[test]
    fn normal_exit_does_not_switch_back_again() {
        // _view 正常（exit 0）已经自己切回外层：cleanup 不该再 switch-client，
        // 否则在「用户已经切到别的会话」时把他拽回来。
        assert!(!view_cleanup_should_switch_ex("running", Some(0), true));
        assert!(!view_cleanup_should_switch_ex("", Some(0), true));
        // 异常退出且客户端还卡在 view 里 → 必须切回
        assert!(view_cleanup_should_switch_ex("running", Some(1), true));
        assert!(view_cleanup_should_switch_ex("", None, true));
        // 异常但用户已离开 view → 不动终端
        assert!(!view_cleanup_should_switch_ex("running", Some(1), false));
    }
}

#[cfg(test)]
mod view_guard_tests {
    use crate::tmux::{self, VIEW_GUARD_VERSION, VIEW_SPAWNING_GRACE_SECS};

    #[test]
    fn guard_version_is_at_least_v4() {
        // v2 没关 destroy-unattached，客户端一断线 view 立刻销毁、客户端被踢出外层 tmux。
        // v3 才补齐；v4 加了内层死 pane 的看门狗（启动器 /exit 后自动救出）。
        // 版本号一旦下调，ensure 会把老 view 误当作已加固而跳过。
        assert_eq!(VIEW_GUARD_VERSION, "v4");
        assert!(VIEW_SPAWNING_GRACE_SECS > 0);
    }

    #[test]
    fn view_cleanup_hook_has_no_template_expansion() {
        // hook 命令里绝不能出现 #{...}：tmux 在解析期就按外层会话上下文展开，
        // 会把 view 自己的 1 个窗口 / 会话名替换成外层的，条件判断全失效。
        let hook = tmux::view_cleanup_hook(
            "/home/u/.local/bin/vibe-anchor",
            "va-view-va-demo-1-pts9",
            "l1-outer",
            "/dev/pts/9",
        );
        assert!(!hook.contains("#{"), "hook 不应含 tmux 格式串: {hook}");
        assert!(hook.contains("_view-cleanup"));
        assert!(hook.contains("--client-tty"));
        // 参数按 shell 单引号包起来，空格/特殊字符不会把命令拆坏
        assert!(hook.contains("'va-view-va-demo-1-pts9'"));
    }

    #[test]
    fn parses_legacy_view_start_command() {
        // 老版本 view 只能从 pane_start_command 反解外层会话与 client tty
        let cmd =
            "exec /home/u/.local/bin/vibe-anchor _view va-qimeng-1 l1-1798283781-1695 /dev/pts/27";
        let parsed =
            crate::tmux::parse_view_start_command(cmd).expect("legacy view 启动命令应能反解");
        assert_eq!(parsed.0, "l1-1798283781-1695");
        assert_eq!(parsed.1, "/dev/pts/27");
        // 非 view 会话 / 参数不全 → None（不能把普通会话误加固）
        assert!(crate::tmux::parse_view_start_command("exec bash").is_none());
        assert!(
            crate::tmux::parse_view_start_command(
                "exec /home/u/.local/bin/vibe-anchor _view va-1 outer"
            )
            .is_none()
        );
    }
}

#[cfg(test)]
mod session_bridge_tests {
    use super::*;

    #[test]
    fn kickoff_args_carry_session_identity() {
        let a = kickoff_goal_args(
            "/p/app",
            "va-app-1",
            Some("8631d46e-57b5-4381-8b7f-c925b8673651"),
        );
        assert_eq!(
            a,
            vec![
                "kickoff",
                "--dir",
                "/p/app",
                "--session",
                "va-app-1",
                "--session-id",
                "8631d46e-57b5-4381-8b7f-c925b8673651"
            ]
        );
        // 取不到会话 ID 时仍带 --session，不能退化成整目录
        let b = kickoff_goal_args("/p/app", "va-app-2", None);
        assert_eq!(
            b,
            vec!["kickoff", "--dir", "/p/app", "--session", "va-app-2"]
        );
        let c = kickoff_goal_args("/p/app", "va-app-2", Some("  "));
        assert!(!c.contains(&"--session-id"));
    }

    #[test]
    fn human_attach_args_carry_pid_and_sid() {
        let a = human_attach_goal_args(
            "/p/app",
            "va-app-1",
            Some("8631d46e-57b5-4381-8b7f-c925b8673651"),
            4242,
            true,
        );
        assert_eq!(
            a,
            vec![
                "human-attach",
                "--dir",
                "/p/app",
                "--session",
                "va-app-1",
                "--pid",
                "4242",
                "--session-id",
                "8631d46e-57b5-4381-8b7f-c925b8673651",
                "--dry-run",
            ]
        );
        let b = human_attach_goal_args("/p/app", "va-app-1", None, 0, false);
        assert_eq!(
            b,
            vec!["human-attach", "--dir", "/p/app", "--session", "va-app-1"]
        );
    }

    #[test]
    fn detach_hook_carries_session_and_pid() {
        assert!(DETACH_HOOK_CMD.contains("human-detach"));
        assert!(DETACH_HOOK_CMD.contains("--dir \"$d\""));
        assert!(DETACH_HOOK_CMD.contains("--session \"$s\""));
        assert!(DETACH_HOOK_CMD.contains("--pid"));
        assert!(!DETACH_HOOK_CMD.contains("goal human-detach"));
        assert!(detach_hook_is_current(DETACH_HOOK_CMD));
    }

    #[test]
    fn doctor_detects_stale_detach_hooks() {
        // 旧版（只恢复 mode）
        assert!(!detach_hook_is_current(
            "run-shell 'tmux set-option @va_mode auto'"
        ));
        // 拆分后旧版（按目录 human-detach，无 --session）
        assert!(!detach_hook_is_current(
            "run-shell '/x/vibe-goal human-detach --dir \"$d\"'"
        ));
        // 更旧（走 vibe-anchor goal 委托）
        assert!(!detach_hook_is_current(
            "run-shell '/x/vibe-anchor goal human-detach --dir \"$d\" --session \"$s\"'"
        ));
        // 新版
        assert!(detach_hook_is_current(
            &DETACH_HOOK_CMD.replace("__VG_BIN__", "/home/u/.local/bin/vibe-goal")
        ));
    }
}

#[cfg(test)]
mod restart_registry_tests {
    use super::*;

    #[test]
    fn restart_attach_policy() {
        // 交互终端 + 没加开关：默认接管（等价 vck 后 vc）
        assert!(restart_should_attach(false, false, true, false));
        // 管道/脚本：默认后台，不挂住
        assert!(!restart_should_attach(false, false, false, false));
        // 显式 --attach 在非 tty 里也进入
        assert!(restart_should_attach(true, false, false, false));
        // 显式 --no-attach 在 tty 里也不进入
        assert!(!restart_should_attach(false, true, true, false));
        // JSON 输出只给脚本用，绝不接管
        assert!(!restart_should_attach(true, false, true, true));
    }

    #[test]
    fn switch_targets_parse() {
        let is_l = |s: &str| matches!(s, "cc-opendesign-004" | "claude");
        // 显式 --launcher：位置参数是会话
        let (t, l) = switch_targets(
            Some("va-x-1".into()),
            Some("cc-opendesign-004".into()),
            is_l,
        )
        .unwrap();
        assert_eq!(
            (t.as_str(), l.as_deref()),
            ("va-x-1", Some("cc-opendesign-004"))
        );
        // 唯一词是启动器：在当前目录会话上换
        let (t, l) = switch_targets(Some("cc-opendesign-004".into()), None, is_l).unwrap();
        assert_eq!((t.as_str(), l.as_deref()), (".", Some("cc-opendesign-004")));
        // 唯一词不是启动器：当作会话，缺启动器
        let (t, l) = switch_targets(Some("va-x-1".into()), None, is_l).unwrap();
        assert_eq!((t.as_str(), l.as_deref()), ("va-x-1", None));
        // 什么都没有：当前目录、用配置默认启动器
        let (t, l) = switch_targets(None, None, is_l).unwrap();
        assert_eq!((t.as_str(), l.as_deref()), (".", None));
        // 只给 --launcher：当前目录换
        let (t, l) = switch_targets(None, Some("claude".into()), is_l).unwrap();
        assert_eq!((t.as_str(), l.as_deref()), (".", Some("claude")));
    }

    fn rec(launcher: &str, extra: &[&str], created_at: i64) -> SessionRec {
        SessionRec {
            session: "va-a-1".into(),
            dir: "/proj/a".into(),
            launcher: launcher.into(),
            command: launcher.into(),
            args: extra.iter().map(|s| s.to_string()).collect(),
            mode: "hold".into(),
            created_at,
            last_activity: "2026-12-28".into(),
            last_attached_at: 11,
            active_secs: 22,
            last_sample_at: 33,
            last_state: "idle".into(),
        }
    }

    #[test]
    fn apply_restart_updates_existing_launcher_and_args() {
        let old = rec("claude", &["--continue"], 100);
        let mut reg = Registry {
            sessions: vec![old.clone()],
        };
        apply_restart_registry(
            &mut reg,
            "va-a-1",
            "/proj/a",
            "cc-opencode",
            "cc-opencode",
            &["--resume".into(), "sid-1".into()],
            "auto",
            Some(&old),
        );
        let r = reg.get("va-a-1").unwrap();
        assert_eq!(r.launcher, "cc-opencode");
        assert_eq!(r.command, "cc-opencode");
        assert_eq!(r.args, vec!["--resume".to_string(), "sid-1".to_string()]);
        assert_eq!(r.mode, "auto");
        // 统计字段保持不变
        assert_eq!(r.created_at, 100);
        assert_eq!(r.last_activity, "2026-12-28");
        assert_eq!(r.active_secs, 22);
    }

    #[test]
    fn apply_restart_preserves_newer_stats_written_while_locked() {
        // 重启命令拿到的旧快照只用于补建记录；已存在记录在锁内保留最新统计
        let old = rec("claude", &[], 100);
        let mut live = rec("claude", &["--continue"], 100);
        live.active_secs = 999;
        live.last_state = "working".into();
        let mut reg = Registry {
            sessions: vec![live],
        };
        apply_restart_registry(
            &mut reg,
            "va-a-1",
            "/proj/a",
            "claude-new",
            "claude",
            &["--resume".into(), "sid-2".into()],
            "hold",
            Some(&old),
        );
        let r = reg.get("va-a-1").unwrap();
        assert_eq!(r.launcher, "claude-new");
        assert_eq!(r.active_secs, 999);
        assert_eq!(r.last_state, "working");
    }

    #[test]
    fn apply_restart_recreates_missing_record_from_old_snapshot() {
        let old = rec("claude", &[], 100);
        let mut reg = Registry::default();
        apply_restart_registry(
            &mut reg,
            "va-a-1",
            "/proj/a",
            "cc-opencode",
            "cc-opencode",
            &[],
            "hold",
            Some(&old),
        );
        let r = reg.get("va-a-1").unwrap();
        assert_eq!(r.launcher, "cc-opencode");
        assert_eq!(r.created_at, 100);
        assert_eq!(r.last_attached_at, 11);
        assert_eq!(r.last_sample_at, 33);
    }
}

#[cfg(test)]
mod launch_pane_command_tests {
    use super::*;

    #[test]
    fn pane_command_quotes_simple_path() {
        let c = launch_pane_command("/home/u/.local/state/vibe-anchor/run/va-demo-1.sh");
        assert!(c.starts_with("exec sh -c "), "got {c}");
        assert!(c.contains("tmux set-option -w remain-on-exit on; exec"));
        assert!(
            c.ends_with(" sh '/home/u/.local/state/vibe-anchor/run/va-demo-1.sh'"),
            "got {c}"
        );
    }

    #[test]
    fn pane_command_survives_hostile_path() {
        // 路径里同时带空格、单引号、$、反引号、分号：都必须留在单引号里原样到达启动脚本，
        // 不能被外层 shell 展开成命令（否则等于在 tmux pane 里执行任意注入内容）。
        let p = "/tmp/a b/it's `x` $(y);z.sh";
        let c = launch_pane_command(p);
        assert!(c.contains(r"'/tmp/a b/it'\''s `x` $(y);z.sh'"), "got {c}");
        // 命令里只允许出现两次单引号开头（-c 脚本 + 脚本路径），没有多余未闭合引号
        assert_eq!(c.matches("exec sh -c '").count(), 1, "got {c}");
    }

    #[test]
    fn pane_command_sets_remain_on_exit_before_exec() {
        let c = launch_pane_command("/x/s.sh");
        let set_pos = c
            .find("remain-on-exit on")
            .expect("must set remain-on-exit");
        let exec_pos = c.find("exec \"$0\"").expect("must exec script");
        assert!(set_pos < exec_pos, "remain-on-exit 必须先于启动脚本：{c}");
    }

    #[test]
    fn tmux_server_cgroup_ownership_is_readable_from_doctor() {
        // doctor 的判据改为「server 是否在 vibe-anchor 自有的持有单元（vibe-anchor-tmux.service）里」：
        // 在自有单元里 ⇒ 安全（安全单元 KillMode=process / Restart=always 不连坐控制组）；
        // 在 tmux-spawn-*.scope（tmux 3.4 给 pane 建的瞬态 scope）或别的 service（如 ensure 的
        // oneshot 单位）里 ⇒ 危险，单位一结束/被停就连带杀掉 server 与全部 pane
        // （2027-01-01 事故根因；docs/audits/2027-01-01-vc-all-sessions-exit-incident.md）。
        let unit = tmux::HOLDER_UNIT;
        let base = "/user.slice/user-1000.slice/user@1000.service";
        let good = format!("{base}/app.slice/{unit}");
        let bad_scope = format!("{base}/tmux-spawn-c237a5de-6276-4ef6-a662-4c1e56b5c957.scope");
        let bad_service = format!("{base}/vibe-anchor-ensure.service");
        let assume = |cg: &str| tmux::classify_server_cgroup_for(cg, unit);
        assert_eq!(
            assume(&good),
            tmux::ServerCgroup::OwnHolder,
            "自有持有单元应放行：{good}"
        );
        // 末尾带 `/` 的变体（某些 systemctl 输出形态）也要认
        assert_eq!(assume(&format!("{good}/")), tmux::ServerCgroup::OwnHolder);
        assert_eq!(
            assume(&bad_scope),
            tmux::ServerCgroup::TmuxSpawnScope,
            "tmux-spawn scope 应判危险（tmux 3.4 pane scope 一停就连坐）：{bad_scope}"
        );
        assert_eq!(
            assume(&bad_service),
            tmux::ServerCgroup::Foreign,
            "ensure 的 oneshot 单位应判危险：{bad_service}"
        );
        // 空/未知 cgroup 不能当安全
        assert_eq!(assume(""), tmux::ServerCgroup::Foreign);
        // 旧判据（只放行 tmux-spawn scope、对自有 service 报警）在新语义下是反的：
        // 本机实测的 tmux-spawn scope 必须不再被放行
        let real = "/user.slice/user-1000.slice/user@1000.service/tmux-spawn-46f7a549-82ac-4904-8d18-f2d60fec5b6e.scope";
        assert_ne!(assume(real), tmux::ServerCgroup::OwnHolder);
        assert_eq!(assume(real), tmux::ServerCgroup::TmuxSpawnScope);
    }
}

#[cfg(test)]
mod bug_report_tests {
    use super::scrub_secrets;

    #[test]
    fn scrub_secrets_replaces_all_occurrences() {
        let secrets = vec!["tok-123".to_string(), "ghp_abc".to_string()];
        let text = "a tok-123 b ghp_abc c tok-123";
        assert_eq!(
            scrub_secrets(text, &secrets),
            "a ***REDACTED*** b ***REDACTED*** c ***REDACTED***"
        );
        assert_eq!(scrub_secrets(text, &[]), text);
    }
}
