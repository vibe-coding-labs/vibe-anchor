//! 小工具：时间、路径归一化、shell 转义、hash。

use std::collections::hash_map::DefaultHasher;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 跨进程文件锁的过期时间（秒）：持锁进程崩溃后，过期锁最多 600 秒即可被回收，
/// 不会永久卡住后续的 tick / update。
pub const LOCK_STALE_SECS: i64 = 600;

/// 跨进程文件锁：O_EXCL 创建锁文件，内容记录 `pid=<pid> token=<token> time=<epoch>`。
/// - 锁被另一个进程持有且未过期：`acquire` 返回 `None`（不修改/不删除别人的锁）；
/// - 超过 `LOCK_STALE_SECS` 的过期锁（崩溃残留）：先原子挪到唯一回收名，
///   核对拿到的确实是刚才看到的旧锁（内容一致且仍过期）才删除，避免误删别人刚建的新锁；
/// - `Drop` 时只删除内容里 token 与自身一致的锁，避免误删别人新建的锁。
pub struct FileLock {
    path: PathBuf,
    token: String,
}

impl FileLock {
    pub fn acquire(path: &Path) -> Option<FileLock> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        for attempt in 0..2 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
            {
                Ok(mut f) => {
                    use std::io::Write as _;
                    let token = new_lock_token();
                    let content = format!(
                        "pid={} token={} time={}\n",
                        std::process::id(),
                        token,
                        now_secs()
                    );
                    if f.write_all(content.as_bytes()).is_err() {
                        let _ = std::fs::remove_file(path);
                        return None;
                    }
                    return Some(FileLock {
                        path: path.to_path_buf(),
                        token,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if attempt == 0 && reclaim_stale_lock(path, now_secs()) {
                        continue;
                    }
                    return None;
                }
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // 只删自己持有的锁：锁可能已过期被回收、随后别人在同一路径新建了锁，
        // 这时内容里的 token 变了，绝不能删。
        if let Ok(content) = std::fs::read_to_string(&self.path)
            && lock_field(&content, "token") == Some(self.token.as_str())
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// 从锁文件内容里取 `key=value` 字段（如 `pid` / `token` / `time`）。
pub fn lock_field<'a>(content: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    content
        .split_whitespace()
        .find_map(|kv| kv.strip_prefix(prefix.as_str()))
}

/// 每次拿锁都生成新 token（pid + 纳秒时间 + 进程内序号），同一进程重复拿锁也不重复。
fn new_lock_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, AtomicOrdering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}-{:x}-{:x}", std::process::id(), nanos, seq)
}

pub fn lock_is_stale(meta: &std::fs::Metadata, now: i64) -> bool {
    // 用「当前时间 - mtime」而不是 `mtime.elapsed()`：后者在 mtime 略早于本地时钟
    // （`touch -d` 造旧文件、或时钟跳变）时会直接报错并落到 0，过期锁就回收不到。
    let Ok(mtime) = meta.modified() else {
        return false;
    };
    let age = match mtime.duration_since(UNIX_EPOCH) {
        Ok(d) => now.saturating_sub(d.as_secs() as i64),
        Err(_) => LOCK_STALE_SECS + 1, // 早于 1970 的时间戳必然过期
    };
    age > LOCK_STALE_SECS
}

/// 回收过期锁（带持有者校验）：`acquire` 的 create_new 失败后调用。
fn reclaim_stale_lock(path: &Path, now: i64) -> bool {
    let Ok(snapshot) = std::fs::read(path) else {
        return false;
    };
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    // 另一进程持有且未过期：绝不回收（调用方 acquire 返回 None）。
    if !lock_is_stale(&meta, now) {
        return false;
    }
    // 原子地挪到唯一回收名：多个进程同时回收只有一个 rename 成功，不会互相踩踏。
    let trash = sibling_with_suffix(
        path,
        &format!(".stale.{}.{}", std::process::id(), new_lock_token()),
    );
    if std::fs::rename(path, &trash).is_err() {
        return false;
    }
    // 核对拿到的确实是刚才看到的过期旧锁：若期间已被回收并换成了别人新建的新锁
    // （内容或 mtime 对不上），就把这把新锁放回原位，绝不误删持有者。
    let verified = std::fs::read(&trash)
        .map(|c| c == snapshot)
        .unwrap_or(false)
        && std::fs::metadata(&trash)
            .map(|m| lock_is_stale(&m, now))
            .unwrap_or(false);
    if verified {
        let _ = std::fs::remove_file(&trash);
        return true;
    }
    // hard_link 目标已存在时失败：说明 path 上已有新的有效锁，不能覆盖，丢弃回收副本即可。
    if std::fs::hard_link(&trash, path).is_ok() {
        let _ = std::fs::remove_file(&trash);
    } else {
        let _ = std::fs::remove_file(&trash);
    }
    false
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.to_path_buf();
    let mut name = p.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    p.set_file_name(name);
    p
}

/// 归一化绝对路径（仅做词法处理，不要求存在）。
/// 解析 `~`、`.`、`..`，去掉多余斜杠；不解析 symlink，保证同一目录的写法唯一。
pub fn normalize_abs(raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("路径为空".into());
    }
    let expanded: PathBuf = if raw == "~" {
        PathBuf::from(home_dir())
    } else if let Some(rest) = raw.strip_prefix("~/") {
        PathBuf::from(home_dir()).join(rest)
    } else {
        PathBuf::from(raw)
    };
    let joined = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()
            .map_err(|e| format!("取当前目录失败：{e}"))?
            .join(expanded)
    };
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for comp in joined.components() {
        match comp {
            Component::RootDir => out.push("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                if out.pop() {
                    depth = depth.saturating_sub(1);
                }
            }
            Component::Normal(part) => {
                out.push(part);
                depth += 1;
            }
            Component::Prefix(p) => out.push(p.as_os_str()),
        }
    }
    if !out.is_absolute() {
        return Err(format!("不是绝对路径：{raw}"));
    }
    Ok(out)
}

pub fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/root".into())
}

pub fn base_name(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string())
}

/// 单引号转义，给远端 shell（sh -c）用。
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// 路径的稳定指纹：同一目录永远同一个 key，不同目录不冲突。
/// 负责 shell 转义避免会话名里出现 `:` / `.` 等 tmux 语义字符。
pub fn dir_hash(dir: &str) -> String {
    let mut h = DefaultHasher::new();
    dir.hash(&mut h);
    let hex = format!("{:016x}", h.finish());
    hex[..8].to_string()
}

/// tmux 会话名前缀（目录名只保留 [a-z0-9-]，其余折叠成 `-`）。
pub fn slug_for_dir(dir: &str) -> String {
    let base = base_name(dir).to_lowercase();
    let mut slug = String::new();
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    let slug: String = slug.chars().take(24).collect();
    let slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        return format!("dir-{}", dir_hash(dir));
    }
    format!("{slug}-{}", dir_hash(dir))
}

/// 短会话名用的目录 slug：只保留 [a-z0-9-]，最多 12 个字符（方便手敲）。
pub fn short_slug_for_dir(dir: &str) -> String {
    let base = base_name(dir).to_lowercase();
    let mut slug = String::new();
    for ch in base.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    let slug: String = slug.chars().take(12).collect();
    let slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        "dir".to_string()
    } else {
        slug
    }
}

/// 某个托管会话对应的 Claude Code session_id（UUID）。
/// 读取路径：/proc/<pid>/fd 里指向 .../<uuid>/ 的目录/文件（claude 打开的任务/输出目录带 UUID）。
/// 扫的是「pid 本身 + 子孙（最多两层）」：`wrap_exit` 模板下 pane_pid 是启动脚本的外层
/// shell、启动器是它的子进程，只看 pane_pid 的 fd 拿不到 claude 打开的 UUID。
/// 收敛规则：某 uuid 出现 ≥2 次、或整棵树只出现一种 uuid → 它就是本会话的 sid；
/// 多个不同 uuid 且都只出现 1 次 → 不猜（None）。
/// 拿不到就返回 None，不影响其他匹配方式。
pub fn proc_session_id(pane_pid: u32) -> Option<String> {
    if pane_pid == 0 {
        return None;
    }
    let mut pids: Vec<u32> = vec![pane_pid];
    // /proc/<pid>/task/<pid>/children 是普通文件（一行空格分隔的 pid），不是目录
    let read_children = |p: u32| -> Vec<u32> {
        std::fs::read_to_string(format!("/proc/{p}/task/{p}/children"))
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|s| s.parse::<u32>().ok())
            .collect()
    };
    pids.extend(read_children(pane_pid));
    // 第一层子进程的子孙（bash 包装/脚本里再 exec 出来的新进程会多一层）
    let first_layer: Vec<u32> = pids.iter().copied().filter(|p| *p != pane_pid).collect();
    for p in first_layer {
        let kids = read_children(p);
        pids.extend(kids);
    }
    let mut hits: Vec<String> = Vec::new();
    for p in pids {
        let Ok(rd) = std::fs::read_dir(format!("/proc/{p}/fd")) else {
            continue;
        };
        for ent in rd.flatten() {
            let Ok(link) = std::fs::read_link(ent.path()) else {
                continue;
            };
            if let Some(u) = uuid_in_path(&link.to_string_lossy()) {
                hits.push(u);
            }
        }
    }
    if hits.is_empty() {
        return None;
    }
    // 按出现次数取最高者；并列第一且不是同一种 → 不猜
    let best = hits
        .iter()
        .map(|u| hits.iter().filter(|x| x == &u).count())
        .max()
        .unwrap_or(0);
    let mut top: Vec<&String> = hits
        .iter()
        .filter(|u| hits.iter().filter(|x| x == u).count() == best)
        .collect();
    top.dedup();
    top.sort();
    top.dedup();
    if top.len() != 1 {
        // 多个不同 uuid 且出现次数并列：若都只出现 1 次则不猜；
        // 若并列 >1 次（同一启动器确实打开了多个 uuid 目录）同样不猜。
        return None;
    }
    Some(top[0].clone())
}

/// 从任意路径字符串里提取第一个 UUID（8-4-4-4-12 十六进制）。
pub fn uuid_in_path(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let is_hex = |c: u8| c.is_ascii_hexdigit();
    let mut i = 0usize;
    while i + 36 <= b.len() {
        let w = &b[i..i + 36];
        let ok = w.iter().enumerate().all(|(j, &c)| match j {
            8 | 13 | 18 | 23 => c == b'-',
            _ => is_hex(c),
        });
        if ok {
            return Some(s[i..i + 36].to_ascii_lowercase());
        }
        i += 1;
    }
    None
}

/// 解析会话名 va-<slug>-<序号>：返回 (slug, 序号)。
/// slug 本身可含 `-`；从末尾取数字段。非该形态返回 None。
pub fn parse_session_name(name: &str) -> Option<(&str, usize)> {
    let rest = name.strip_prefix(crate::tmux::SESSION_PREFIX)?;
    let idx = rest.rfind('-')?;
    let (slug, num) = rest.split_at(idx);
    let n = num.strip_prefix('-')?.parse::<usize>().ok()?;
    if slug.is_empty() || n == 0 {
        return None;
    }
    Some((slug, n))
}

/// 相对时间：x 分钟前 / x 小时 x 分钟前 / x 天 x 小时 x 分钟前。
pub fn human_ago(secs: i64) -> String {
    if secs < 0 {
        return "刚刚".into();
    }
    if secs < 60 {
        return "刚刚".into();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{mins}分钟前");
    }
    let hours = mins / 60;
    let rem_m = mins % 60;
    if hours < 24 {
        if rem_m > 0 {
            return format!("{hours}小时{rem_m}分钟前");
        }
        return format!("{hours}小时前");
    }
    let days = hours / 24;
    let rem_h = hours % 24;
    format!("{days}天{rem_h}小时{rem_m}分钟前")
}

/// 中文时长（不带方向词）：x秒 / x分钟 / x小时x分钟 / x天x小时x分钟。
/// 与 `human_ago` 的区别：不带「前」，用于表示「持续了多久 / 累计多久」。
pub fn human_span(secs: i64) -> String {
    if secs < 0 {
        return "-".into();
    }
    if secs < 60 {
        return format!("{secs}秒");
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{mins}分钟");
    }
    let hours = mins / 60;
    let rem_m = mins % 60;
    if hours < 24 {
        if rem_m > 0 {
            return format!("{hours}小时{rem_m}分钟");
        }
        return format!("{hours}小时");
    }
    let days = hours / 24;
    let rem_h = hours % 24;
    let mut out = format!("{days}天");
    if rem_h > 0 {
        out.push_str(&format!("{rem_h}小时"));
    }
    if rem_m > 0 {
        out.push_str(&format!("{rem_m}分钟"));
    }
    out
}

/// 按字符宽度截断（近似：CJK 记 2 列）。
pub fn display_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

pub fn char_width(c: char) -> usize {
    let cp = c as u32;
    if cp < 0x20 || (0x7f..0xa0).contains(&cp) {
        return 0;
    }
    if (0x1100..=0x115f).contains(&cp)
        || (0x2e80..=0xa4cf).contains(&cp)
        || (0xac00..=0xd7a3).contains(&cp)
        || (0xf900..=0xfaff).contains(&cp)
        || (0xfe30..=0xfe4f).contains(&cp)
        || (0xff00..=0xff60).contains(&cp)
        || (0xffe0..=0xffe6).contains(&cp)
        || (0x1f300..=0x1faff).contains(&cp)
        || (0x20000..=0x3fffd).contains(&cp)
    {
        2
    } else {
        1
    }
}

/// 按显示宽度截断并加省略号。
pub fn truncate_width(s: &str, max: usize) -> String {
    if display_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0usize;
    let target = max.saturating_sub(1);
    for c in s.chars() {
        let cw = char_width(c);
        if w + cw > target {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

/// 按显示宽度补齐空格（到 max 列）。
pub fn pad_width(s: &str, max: usize) -> String {
    let s = truncate_width(s, max);
    let w = display_width(&s);
    let mut out = s;
    if w < max {
        let _ = write!(out, "{}", " ".repeat(max - w));
    }
    out
}

/// 本地时间字符串 YYYY-MM-DD HH:MM:SS（用 libc localtime_r 避免引入 chrono）。
pub fn fmt_time(secs: i64) -> String {
    if secs <= 0 {
        return "-".into();
    }
    let mut tm: libc_tm = unsafe { std::mem::zeroed() };
    let t = secs as libc_time_t;
    unsafe {
        localtime_r(&t, &mut tm);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

#[allow(non_camel_case_types)]
type libc_time_t = i64;

#[repr(C)]
#[derive(Clone, Copy)]
struct libc_tm {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
    tm_gmtoff: i64,
    tm_zone: *const i8,
}

unsafe extern "C" {
    fn localtime_r(timep: *const libc_time_t, result: *mut libc_tm) -> *mut libc_tm;
}

/// 按显示宽度换行（用于需要完整展示绝对路径的表格单元格）。不限列数，不会截断。
/// 路径优先在 `/` 之后断行，避免把目录名从中间劈开；单个路径段超宽时才硬折。
pub fn wrap_width(s: &str, max: usize) -> Vec<String> {
    if max == 0 {
        return vec![s.to_string()];
    }
    if display_width(s) <= max {
        return vec![s.to_string()];
    }
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut w = 0usize;
    // 记录当前行最后一个可断点（'/' 之后）的字节位置与宽度
    let mut last_break: Option<(usize, usize)> = None;
    for c in s.chars() {
        let cw = char_width(c);
        if w + cw > max && !cur.is_empty() {
            if let Some((bi, bw)) = last_break {
                if bi > 0 && bi < cur.len() {
                    let rest = cur.split_off(bi);
                    out.push(std::mem::take(&mut cur));
                    cur = rest;
                    w -= bw;
                    last_break = None;
                } else {
                    out.push(std::mem::take(&mut cur));
                    w = 0;
                    last_break = None;
                }
            } else {
                out.push(std::mem::take(&mut cur));
                w = 0;
            }
        }
        cur.push(c);
        w += cw;
        if c == '/' {
            last_break = Some((cur.len(), w));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_basic() {
        assert_eq!(
            normalize_abs("/a/b/../c/./d/").unwrap(),
            PathBuf::from("/a/c/d")
        );
        assert_eq!(normalize_abs("/a/../..").unwrap(), PathBuf::from("/"));
        assert!(normalize_abs("").is_err());
    }

    #[test]
    fn short_slug() {
        assert_eq!(short_slug_for_dir("/home/x/My Proj:1"), "my-proj-1");
        assert_eq!(
            short_slug_for_dir("/home/x/very-long-directory-name-here"),
            "very-long-di"
        );
        assert_eq!(short_slug_for_dir("/"), "dir");
    }

    #[test]
    fn slug_sanitizes() {
        let s = slug_for_dir("/home/x/My Proj:1");
        assert!(s.starts_with("my-proj-1-"));
        assert!(!s.contains(':'));
        assert_eq!(dir_hash("/a/b"), dir_hash("/a/b"));
        assert_ne!(dir_hash("/a/b"), dir_hash("/a/c"));
    }

    #[test]
    fn quote_handles_single() {
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn wrap_paths() {
        assert_eq!(wrap_width("/home/a/b", 20), vec!["/home/a/b".to_string()]);
        let w = wrap_width("/home/u/github/a/b", 10);
        assert!(w.len() > 1);
        assert_eq!(w.concat(), "/home/u/github/a/b");
        // 优先在 / 后断行（首段不超过 24 且以 / 结尾）
        let w2 = wrap_width("/home/user000001/github/foo/bar", 24);
        assert_eq!(w2[0], "/home/user000001/github/");
        assert_eq!(w2.concat(), "/home/user000001/github/foo/bar");
    }

    #[test]
    fn truncate_cjk() {
        assert_eq!(truncate_width("中文测试", 6), "中文…");
        assert_eq!(display_width("中文"), 4);
    }

    #[test]
    fn uuid_extract() {
        assert_eq!(
            uuid_in_path(
                "/tmp/claude-1000/-home-x/8A9BD9A6-F1FC-47E4-AEA8-455CAB3FD12A/tasks/a.output"
            ),
            Some("8a9bd9a6-f1fc-47e4-aea8-455cab3fd12a".into())
        );
        assert_eq!(uuid_in_path("/no/uuid/here"), None);
        // 长度不足 / 格式不对不误报
        assert_eq!(
            uuid_in_path("/a/8a9bd9a6-f1fc-47e4-aea8-455cab3fd12z/x"),
            None
        );
    }

    #[test]
    fn parse_session_names() {
        assert_eq!(
            parse_session_name("va-vibe-anchor-2"),
            Some(("vibe-anchor", 2))
        );
        assert_eq!(
            parse_session_name("va-example-shop-example-shop-1c2dcf7a"),
            None
        );
        assert_eq!(parse_session_name("va-shop-web-8f11b741"), None);
        assert_eq!(parse_session_name("va-solo"), None);
        assert_eq!(parse_session_name("va-x-0"), None);
    }
    #[test]
    fn human_span_formats() {
        assert_eq!(human_span(0), "0秒");
        assert_eq!(human_span(33), "33秒");
        assert_eq!(human_span(60), "1分钟");
        assert_eq!(human_span(59 * 60), "59分钟");
        assert_eq!(human_span(3600), "1小时");
        assert_eq!(human_span(3600 + 5 * 60), "1小时5分钟");
        assert_eq!(human_span(24 * 3600), "1天");
        assert_eq!(human_span(24 * 3600 + 20 * 60), "1天20分钟");
        assert_eq!(human_span(24 * 3600 + 2 * 3600), "1天2小时");
        assert_eq!(human_span(3 * 86400 + 4 * 3600 + 5 * 60), "3天4小时5分钟");
    }

    #[test]
    fn human_ago_formats() {
        assert_eq!(human_ago(0), "刚刚");
        assert_eq!(human_ago(59), "刚刚");
        assert_eq!(human_ago(60), "1分钟前");
        assert_eq!(human_ago(59 * 60), "59分钟前");
        assert_eq!(human_ago(60 * 60), "1小时前");
        assert_eq!(human_ago(60 * 60 + 60 * 5), "1小时5分钟前");
        assert_eq!(human_ago(23 * 3600 + 59 * 60), "23小时59分钟前");
        assert_eq!(human_ago(24 * 3600), "1天0小时0分钟前");
        assert_eq!(human_ago(25 * 3600 + 7 * 60), "1天1小时7分钟前");
        assert_eq!(human_ago(3 * 86400 + 4 * 3600 + 5 * 60), "3天4小时5分钟前");
    }
}
