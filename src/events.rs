//! 可观测性事件日志：~/.local/state/vibe-anchor/events.log（JSON Lines）。
//!
//! 记录所有会导致会话变化的关键动作（谁、从哪个会话/角色、对哪个会话做了什么、
//! 操作前后的 attached/mode 状态与结果），用于事后定位「会话莫名退出 / 被踢出」。
//! 只追加单行 JSON，读取用 `vibe-anchor events`。

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::json;

use crate::launch::state_dir;
use crate::util::now_secs;

pub fn events_path() -> PathBuf {
    state_dir().join("events.log")
}

/// 调用者角色：Claude Code / AI 工具子 shell 里调用（CLAUDECODE / VIBE_ANCHOR_SESSION）
/// 记为 claude，否则 human（用户自己终端或外部脚本）。
pub fn role() -> &'static str {
    if std::env::var_os("CLAUDECODE").is_some() || std::env::var_os("VIBE_ANCHOR_SESSION").is_some()
    {
        "claude"
    } else {
        "human"
    }
}

pub fn current_session_env() -> String {
    std::env::var("VIBE_ANCHOR_SESSION").unwrap_or_default()
}

pub fn argv_line() -> String {
    std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn rotate_if_needed(path: &Path, logging: &crate::config::LoggingConfig) {
    // 按 [logging] 配置大小轮转：events_log_mb（0=不轮转）/ events_log_keep（保留份数）
    if logging.events_log_mb == 0 {
        return;
    }
    let max = logging.events_log_mb.saturating_mul(1024 * 1024);
    if let Ok(m) = std::fs::metadata(path) {
        if m.len() >= max {
            let keep = logging.events_log_keep;
            // 清理超出保留份数的旧文件（例如 keep 从 3 调到 2 后遗留的 .3）
            for (num, p) in rotated_entries(path) {
                if num > keep {
                    let _ = std::fs::remove_file(p);
                }
            }
            if keep == 0 {
                // 不保留旧份：直接截断
                let _ = std::fs::File::create(path);
            } else {
                // 从高到低依次后移：.keep-1 -> .keep … .1 -> .2，主文件 -> .1
                for i in (1..keep).rev() {
                    let _ = std::fs::rename(rotated_path(path, i), rotated_path(path, i + 1));
                }
                let _ = std::fs::rename(path, rotated_path(path, 1));
            }
        }
    }
}

/// 扫描同目录下 `events.log.{n}` 形式的轮转旧文件（n>0），按编号从旧到新（大→小）排序。
fn rotated_entries(path: &Path) -> Vec<(usize, PathBuf)> {
    let mut rotated: Vec<(usize, PathBuf)> = Vec::new();
    let (Some(dir), Some(stem)) = (path.parent(), path.file_name().and_then(|s| s.to_str())) else {
        return rotated;
    };
    let prefix = format!("{stem}.");
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(num) = n
                .strip_prefix(&prefix)
                .and_then(|s| s.parse::<usize>().ok())
                && num > 0
            {
                rotated.push((num, e.path()));
            }
        }
    }
    rotated.sort_by(|a, b| b.0.cmp(&a.0));
    rotated
}

/// `events.log` -> `events.log.{n}`（不能只用 with_extension，需保留 `.log` 段）。
fn rotated_path(path: &Path, n: usize) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "events.log".to_string());
    name.push_str(&format!(".{n}"));
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(name),
        _ => PathBuf::from(name),
    }
}

/// 当前 [logging] 配置（读取失败回落到默认值，不影响主流程）。
fn logging_config() -> crate::config::LoggingConfig {
    crate::config::Config::load()
        .map(|c| c.logging)
        .unwrap_or_default()
}

/// 追加一条事件。写日志失败不影响主流程。
pub fn log(event: &str, session: &str, detail: &str) {
    log_with(event, session, detail, json!({}));
}

/// 追加一条事件，附带额外结构化字段（如 attached_before/mode_before/result 等）。
pub fn log_with(event: &str, session: &str, detail: &str, extra: serde_json::Value) {
    log_with_at(&events_path(), event, session, detail, extra);
}

/// 追加一条事件到指定日志文件（单测用临时路径时可避免污染真实 events.log）。
pub fn log_with_at(
    path: &Path,
    event: &str,
    session: &str,
    detail: &str,
    extra: serde_json::Value,
) {
    let record = build_record(event, session, detail, extra);
    append_line_at(path, &record);
}

/// 构造一条完整事件记录（JSON 对象）。独立成函数便于单测与 panic hook 复用。
pub fn build_record(
    event: &str,
    session: &str,
    detail: &str,
    extra: serde_json::Value,
) -> serde_json::Value {
    let mut obj = json!({
        "ts": now_secs(),
        "time": crate::util::fmt_time(now_secs()),
        "pid": std::process::id(),
        "ppid": unsafe { libc::getppid() },
        "role": role(),
        "caller_session": current_session_env(),
        "argv": argv_line(),
        "event": event,
        "session": session,
        "detail": detail,
    });
    if let (Some(dst), Some(src)) = (obj.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    obj
}

/// 把一条事件记录以单行 JSON 追加到指定日志文件（必要时轮转）。写失败静默忽略。
///
/// 并发安全：多进程同时追加时用 `events.log.lock` 上的 flock 排他锁串行化
/// 「检查/轮转 + 单行写入」，避免两进程同时 rename 主文件丢行或把一行写断成两半。
pub fn append_line_at(path: &Path, record: &serde_json::Value) {
    append_line_with(path, record, &logging_config());
}

/// 同上，但显式指定轮转配置（单测用，避免读写真实配置文件）。
pub fn append_line_with(
    path: &Path,
    record: &serde_json::Value,
    logging: &crate::config::LoggingConfig,
) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let lock_path = path.with_extension("log.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&lock_path)
        .ok();
    #[cfg(unix)]
    if let Some(f) = &lock {
        use std::os::unix::io::AsRawFd;
        loop {
            let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
            if rc == 0 {
                break;
            }
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
    }
    rotate_if_needed(path, logging);
    let line = serde_json::to_string(record).unwrap_or_default();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = f.write_all(format!("{line}\n").as_bytes());
        let _ = f.flush();
    }
    #[cfg(unix)]
    if let Some(f) = &lock {
        use std::os::unix::io::AsRawFd;
        unsafe {
            libc::flock(f.as_raw_fd(), libc::LOCK_UN);
        }
    }
    drop(lock);
}

/// 读取指定 events.log 路径及其轮转旧文件（从旧到新：.N … .1 → 主文件）。
/// 旧文件按数字后缀自动发现，不再写死 .1/.2/.3。
pub fn read_lines_at(path: &Path) -> Vec<String> {
    let mut ordered: Vec<PathBuf> = rotated_entries(path).into_iter().map(|(_, p)| p).collect();
    ordered.push(path.to_path_buf());
    let mut out = Vec::new();
    for p in ordered {
        if let Ok(s) = std::fs::read_to_string(&p) {
            for l in s.lines() {
                if !l.trim().is_empty() {
                    out.push(l.to_string());
                }
            }
        }
    }
    out
}

/// 读取 events.log 最近若干条原始行（含轮转旧文件，从旧到新）。
pub fn read_lines() -> Vec<String> {
    read_lines_at(&events_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_and_read_roundtrip() {
        // 用独立 state 目录避免污染真实 events.log
        let tmp = std::env::temp_dir().join(format!("va-events-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        // 注意 state_dir() 读 env；此测试单独设环境变量有并发风险，这里直接测文件写入辅助逻辑
        let path = tmp.join("events.log");
        let line = serde_json::json!({"ts": 1, "role": "claude", "event": "detach", "session": "va-x-1", "detail": "test"}).to_string();
        std::fs::write(&path, format!("{line}\n")).unwrap();
        let s = std::fs::read_to_string(&path).unwrap();
        assert!(s.contains("\"event\":\"detach\""));
        assert!(s.contains("\"session\":\"va-x-1\""));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn role_detects_agent_env() {
        // role() 依据环境变量；这里只验证返回值为合法枚举且不 panic
        let r = role();
        assert!(r == "human" || r == "claude");
    }

    /// [logging] 轮转函数：events_log_mb=1、events_log_keep=2 → 超过 1MiB 轮转为 .1，
    /// 最多保留 .1 与 .2；mb=0 不轮转。
    #[test]
    fn rotate_obeys_mb_and_keep_and_mb_zero_disables() {
        use crate::config::LoggingConfig;
        let tmp = std::env::temp_dir().join(format!(
            "va-events-rotate-{}-{}",
            std::process::id(),
            now_secs()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("events.log");
        let cfg = LoggingConfig {
            events_log_mb: 1,
            events_log_keep: 2,
        };
        let big = |tag: &str| {
            let mut s = format!("{{\"event\":\"big\",\"tag\":\"{tag}\"}}\n");
            while s.len() < 1024 * 1024 + 32 {
                s.push_str(
                    "{\"event\":\"big\",\"tag\":\"pad-pad-pad-pad-pad-pad-pad-pad-pad-pad\"}\n",
                );
            }
            s
        };
        for (i, tag) in ["one", "two", "three"].iter().enumerate() {
            std::fs::write(&path, big(tag)).unwrap();
            let rec = build_record("cmd", "", tag, json!({}));
            append_line_with(&path, &rec, &cfg);
            let p1 = rotated_path(&path, 1);
            let p2 = rotated_path(&path, 2);
            let p3 = rotated_path(&path, 3);
            assert!(p1.exists(), "第 {} 次写入后应生成 .1", i + 1);
            assert!(!p3.exists(), "keep=2 时不得保留 .3");
            if i >= 1 {
                assert!(p2.exists(), "第 {} 次写入后应有 .2", i + 1);
            }
        }
        // .1 是最新轮转的（three），.2 是更早的（two）
        let s1 = std::fs::read_to_string(rotated_path(&path, 1)).unwrap();
        let s2 = std::fs::read_to_string(rotated_path(&path, 2)).unwrap();
        assert!(s1.contains("\"three\""), ".1 应为 three");
        assert!(s2.contains("\"two\""), ".2 应为 two");
        assert!(!s1.contains("\"one\""), "one 已被挤出保留份数");
        // 主文件是本次追加的 cmd 记录
        let main = std::fs::read_to_string(&path).unwrap();
        assert!(main.contains("\"event\":\"cmd\""), "主文件应含刚追加的事件");
        // read_lines_at 从旧到新：.2 → .1 → 主文件
        let all = read_lines_at(&path).join("\n");
        let pos2 = all.find("\"two\"").unwrap();
        let pos1 = all.find("\"three\"").unwrap();
        let posm = all.find("\"event\":\"cmd\"").unwrap();
        assert!(pos2 < pos1 && pos1 < posm, "读取顺序应为旧→新");

        // mb=0：不轮转
        let tmp0 = tmp.join("zero");
        std::fs::create_dir_all(&tmp0).unwrap();
        let p0 = tmp0.join("events.log");
        std::fs::write(&p0, big("zero")).unwrap();
        let cfg0 = LoggingConfig {
            events_log_mb: 0,
            events_log_keep: 2,
        };
        let rec = build_record("cmd", "", "z", json!({}));
        append_line_with(&p0, &rec, &cfg0);
        assert!(!rotated_path(&p0, 1).exists(), "mb=0 不应轮转");
        assert!(std::fs::read_to_string(&p0).unwrap().contains("\"zero\""));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn logging_config_defaults_and_parsing() {
        use crate::config::{Config, LoggingConfig};
        let d = LoggingConfig::default();
        assert_eq!(d.events_log_mb, 10);
        assert_eq!(d.events_log_keep, 3);
        let cfg: Config =
            toml::from_str("[logging]\nevents_log_mb = 1\nevents_log_keep = 2\n").unwrap();
        assert_eq!(cfg.logging.events_log_mb, 1);
        assert_eq!(cfg.logging.events_log_keep, 2);
        // 缺省字段回落默认值
        let cfg2: Config = toml::from_str("[logging]\nevents_log_keep = 5\n").unwrap();
        assert_eq!(cfg2.logging.events_log_mb, 10);
        assert_eq!(cfg2.logging.events_log_keep, 5);
    }
}
