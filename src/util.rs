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

pub fn human_duration(secs: i64) -> String {
    if secs < 0 {
        return "-".into();
    }
    if secs < 60 {
        return format!("{secs}s");
    }
    if secs < 3600 {
        return format!("{}m", secs / 60);
    }
    if secs < 86400 {
        return format!("{}h{}m", secs / 3600, (secs % 3600) / 60);
    }
    format!("{}d{}h", secs / 86400, (secs % 86400) / 3600)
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
        // 优先在 / 后断行
        let w2 = wrap_width("/home/u/github/foo/bar", 24);
        assert_eq!(w2[0], "/home/u/github/");
        assert_eq!(w2.concat(), "/home/u/github/foo/bar");
    }

    #[test]
    fn truncate_cjk() {
        assert_eq!(truncate_width("中文测试", 6), "中文…");
        assert_eq!(display_width("中文"), 4);
    }
}
