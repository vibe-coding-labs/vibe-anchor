//! 集成测试：CLI 运行记录闭环（cmd / panic 事件写进 events.log）。
//!
//! 用 `CARGO_BIN_EXE_vibe-anchor` 真跑二进制，临时 `VIBE_ANCHOR_STATE_DIR` + `TMUX_TMPDIR`
//! 隔离，不碰用户真实 state 或 tmux server；`VIBE_ANCHOR_AUTO_UPDATE=0` 避免命令顺带派生
//! 后台 tick。

use std::path::{Path, PathBuf};
use std::process::Command;

fn unique_tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "va-cmd-events-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn events(path: &Path) -> Vec<serde_json::Value> {
    let f = path.join("state/events.log");
    let Ok(text) = std::fs::read_to_string(&f) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .collect()
}

fn run(tmp: &Path, args: &[&str]) -> std::process::Output {
    let tmux_dir = tmp.join("tmux");
    std::fs::create_dir_all(&tmux_dir).unwrap();
    Command::new(env!("CARGO_BIN_EXE_vibe-anchor"))
        .args(args)
        .env("HOME", tmp)
        .env("VIBE_ANCHOR_STATE_DIR", tmp.join("state"))
        .env("VIBE_ANCHOR_AUTO_UPDATE", "0")
        .env("TMUX_TMPDIR", &tmux_dir)
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("执行 vibe-anchor 失败")
}

#[test]
fn list_json_records_cmd_event_with_sub_exit_and_duration() {
    let tmp = unique_tmp("list");
    let out = run(&tmp, &["list", "--json"]);
    assert!(
        out.status.success(),
        "list --json 应退出 0：stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let evs = events(&tmp);
    let cmds: Vec<&serde_json::Value> = evs
        .iter()
        .filter(|v| v.get("event").and_then(|e| e.as_str()) == Some("cmd"))
        .collect();
    assert_eq!(cmds.len(), 1, "应恰好记一条 cmd 事件：{evs:#?}");
    let ev = cmds[0];
    assert_eq!(ev.get("sub").and_then(|v| v.as_str()), Some("list"));
    assert_eq!(ev.get("exit_code").and_then(|v| v.as_i64()), Some(0));
    assert!(
        ev.get("duration_ms").and_then(|v| v.as_u64()).is_some(),
        "duration_ms 必须是数字型字段：{ev}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn failed_command_records_cmd_event_with_nonzero_exit_and_error() {
    let tmp = unique_tmp("fail");
    let out = run(&tmp, &["attach", "no-such-va-zzz", "--dry-run"]);
    assert!(!out.status.success(), "attach 不存在的会话应退出非 0");
    let code = out.status.code().unwrap_or(-1);
    assert_ne!(code, 0);
    let evs = events(&tmp);
    let cmds: Vec<&serde_json::Value> = evs
        .iter()
        .filter(|v| v.get("event").and_then(|e| e.as_str()) == Some("cmd"))
        .collect();
    assert_eq!(cmds.len(), 1, "失败命令也应记一条 cmd 事件：{evs:#?}");
    let ev = cmds[0];
    assert_eq!(ev.get("sub").and_then(|v| v.as_str()), Some("attach"));
    assert_eq!(
        ev.get("exit_code").and_then(|v| v.as_i64()),
        Some(code as i64)
    );
    let err = ev.get("error").and_then(|v| v.as_str()).unwrap_or("");
    assert!(!err.trim().is_empty(), "失败命令的 error 不能为空：{ev}");
    assert!(
        ev.get("duration_ms").and_then(|v| v.as_u64()).is_some(),
        "duration_ms 必须是数字型字段：{ev}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn panic_hook_records_panic_event_with_message_and_location_and_exits_nonzero() {
    let tmp = unique_tmp("panic");
    let out = run(&tmp, &["_panic"]);
    assert!(
        !out.status.success(),
        "panic 进程必须退出非 0，实际 {:?}",
        out.status.code()
    );
    assert_ne!(out.status.code(), Some(0));
    let evs = events(&tmp);
    let panics: Vec<&serde_json::Value> = evs
        .iter()
        .filter(|v| v.get("event").and_then(|e| e.as_str()) == Some("panic"))
        .collect();
    assert_eq!(panics.len(), 1, "应恰好记一条 panic 事件：{evs:#?}");
    let ev = panics[0];
    let msg = ev.get("message").and_then(|v| v.as_str()).unwrap_or("");
    let loc = ev.get("location").and_then(|v| v.as_str()).unwrap_or("");
    assert!(!msg.trim().is_empty(), "panic message 不能为空：{ev}");
    assert!(
        loc.contains("src/") && loc.contains(':'),
        "panic location 应形如 file:line:col：{ev}"
    );
    // panic 发生在 dispatch 内部，进程提前 unwind/abort，不应再报一条成功的 cmd。
    assert!(
        !evs.iter().any(|v| {
            v.get("event").and_then(|e| e.as_str()) == Some("cmd")
                && v.get("exit_code").and_then(|c| c.as_i64()) == Some(0)
        }),
        "panic 路径不应记录 exit_code=0 的 cmd：{evs:#?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}
