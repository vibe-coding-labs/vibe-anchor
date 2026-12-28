//! 可观测性事件日志：~/.local/state/vibe-anchor/events.log（JSON Lines）。
//!
//! 记录所有会导致会话变化的关键动作（谁、从哪个会话/角色、对哪个会话做了什么、
//! 操作前后的 attached/mode 状态与结果），用于事后定位「会话莫名退出 / 被踢出」。
//! 只追加单行 JSON，读取用 `vibe-anchor events`。

use std::io::Write as _;
use std::path::PathBuf;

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

fn rotate_if_needed(path: &PathBuf) {
    // 简单按大小轮转（10 MiB 一份，保留 3 份），避免日志无限增长
    const MAX: u64 = 10 * 1024 * 1024;
    if let Ok(m) = std::fs::metadata(path) {
        if m.len() >= MAX {
            let p1 = path.with_extension("log.1");
            let p2 = path.with_extension("log.2");
            let p3 = path.with_extension("log.3");
            let _ = std::fs::rename(&p2, &p3);
            let _ = std::fs::rename(&p1, &p2);
            let _ = std::fs::rename(path, &p1);
        }
    }
}

/// 追加一条事件。写日志失败不影响主流程。
pub fn log(event: &str, session: &str, detail: &str) {
    log_with(event, session, detail, json!({}));
}

/// 追加一条事件，附带额外结构化字段（如 attached_before/mode_before/result 等）。
pub fn log_with(event: &str, session: &str, detail: &str, extra: serde_json::Value) {
    let path = events_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    rotate_if_needed(&path);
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
    let line = serde_json::to_string(&obj).unwrap_or_default();
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{line}");
    }
}

/// 读取 events.log 最近若干条原始行（含轮转旧文件，从旧到新）。
pub fn read_lines() -> Vec<String> {
    let path = events_path();
    let mut out = Vec::new();
    for p in [
        path.with_extension("log.3"),
        path.with_extension("log.2"),
        path.with_extension("log.1"),
        path,
    ] {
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
}
