//! 集成测试：`va events` 过滤/汇总、[logging] 轮转配置与并发写 events.log 不丢行。
//!
//! 用 `CARGO_BIN_EXE_vibe-anchor` 真跑二进制，临时 `VIBE_ANCHOR_STATE_DIR` + `TMUX_TMPDIR`
//! 隔离，不碰用户真实 state 或 tmux server。

use std::path::{Path, PathBuf};
use std::process::Command;

fn unique_tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "va-events-cli-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn run_with_cfg(tmp: &Path, cfg: Option<&Path>, args: &[&str]) -> std::process::Output {
    let tmux_dir = tmp.join("tmux");
    std::fs::create_dir_all(&tmux_dir).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vibe-anchor"));
    cmd.args(args)
        .env("HOME", tmp)
        .env("VIBE_ANCHOR_STATE_DIR", tmp.join("state"))
        .env("VIBE_ANCHOR_AUTO_UPDATE", "0")
        .env("TMUX_TMPDIR", &tmux_dir)
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .env("PATH", "/usr/bin:/bin");
    if let Some(c) = cfg {
        cmd.env("VIBE_ANCHOR_CONFIG", c);
    } else {
        cmd.env("VIBE_ANCHOR_CONFIG", tmp.join("no-such-config.toml"));
    }
    cmd.output().expect("执行 vibe-anchor 失败")
}

fn run(tmp: &Path, args: &[&str]) -> std::process::Output {
    run_with_cfg(tmp, None, args)
}

fn write_events(tmp: &Path, lines: &[&str]) {
    let dir = tmp.join("state");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("events.log"), lines.join("\n") + "\n").unwrap();
}

fn stdout_str(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

const CRAFTED: &[&str] = &[
    r#"{"ts":100,"time":"2027-01-01 09:00:00","event":"auto-update-check","session":"","detail":"check ok","latest":"v0.2.1"}"#,
    r#"{"ts":200,"time":"2027-01-01 10:00:00","event":"cmd","session":"","detail":"list exit=0","sub":"list","exit_code":0}"#,
    r#"{"ts":300,"time":"2027-01-01 11:00:00","event":"panic","session":"","detail":"boom","message":"boom","location":"src/commands.rs:1:1"}"#,
    r#"{"ts":400,"time":"2027-01-01 12:00:00","event":"cmd","session":"","detail":"attach failed","sub":"attach","exit_code":1,"error":"no session"}"#,
    r#"{"ts":500,"time":"2027-01-01 13:00:00","event":"update.failed","session":"","detail":"bad checksum","error":"SHA256 校验失败"}"#,
];

/// 每次查询都用独立的 state 目录与干净的事件集合，避免 `events` 命令自身记录的 cmd 事件
/// 被后续查询读到而影响计数。
fn query(tag: &str, lines: &[&str], args: &[&str]) -> std::process::Output {
    let tmp = unique_tmp(tag);
    write_events(&tmp, lines);
    let out = run(&tmp, args);
    let _ = std::fs::remove_dir_all(&tmp);
    out
}

fn json_lines(out: &std::process::Output) -> Vec<serde_json::Value> {
    stdout_str(out)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("应输出合法 JSON 行"))
        .collect()
}

#[test]
fn event_filter_and_grep_since_until_combine() {
    // --event 精确过滤：只输出 event 等于该值的行
    let out = query(
        "f1",
        CRAFTED,
        &["events", "--event", "auto-update-check", "--json"],
    );
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = json_lines(&out);
    assert_eq!(lines.len(), 1, "只应输出 1 条：{lines:?}");
    assert_eq!(lines[0]["event"], "auto-update-check");

    // --event 多个值（逗号分隔）也可以
    let out = query("f2", CRAFTED, &["events", "--event", "cmd,panic"]);
    let n = stdout_str(&out)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    assert_eq!(n, 3, "cmd×2 + panic×1 = 3 行：{}", stdout_str(&out));

    // --grep 关键字
    let out = query("f3", CRAFTED, &["events", "--grep", "SHA256"]);
    let v = json_lines(&out);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["event"], "update.failed");

    // --since / --until 时间窗口（左闭右开：[since, until)）
    let out = query(
        "f4",
        CRAFTED,
        &[
            "events",
            "--since",
            "2027-01-01 10:00:00",
            "--until",
            "2027-01-01 13:00:00",
        ],
    );
    let v = json_lines(&out);
    assert_eq!(
        v.len(),
        3,
        "10:00、11:00、12:00 三条（13:00 为右开不进）：{v:?}"
    );
    assert_eq!(v[0]["event"], "cmd");
    assert_eq!(v[1]["event"], "panic");
    assert_eq!(v[2]["event"], "cmd");

    // 组合：--event cmd + --grep failed + --since 11:00
    let out = query(
        "f5",
        CRAFTED,
        &[
            "events",
            "--event",
            "cmd",
            "--grep",
            "failed",
            "--since",
            "2027-01-01 11:00:00",
            "--json",
        ],
    );
    let v = json_lines(&out);
    assert_eq!(v.len(), 1, "只应剩 12:00 的失败 attach：{v:?}");
    assert_eq!(v[0]["sub"], "attach");
    assert_eq!(v[0]["exit_code"], 1);

    // 无匹配时退出 0 且提示没有匹配
    let out = query("f6", CRAFTED, &["events", "--event", "no-such-event"]);
    assert!(out.status.success());
    assert!(stdout_str(&out).contains("没有匹配"));
}

#[test]
fn summary_json_counts_match_actual_lines() {
    let out = query("s1", CRAFTED, &["events", "--summary", "--json"]);
    assert!(out.status.success());
    let v: serde_json::Value =
        serde_json::from_str(stdout_str(&out).trim()).expect("summary --json 应是单个 JSON 对象");
    assert_eq!(v["total"].as_u64(), Some(CRAFTED.len() as u64));
    let by = v["by_event"].as_object().expect("应有 by_event 对象");
    assert_eq!(by.get("cmd").and_then(|x| x.as_u64()), Some(2));
    assert_eq!(
        by.get("auto-update-check").and_then(|x| x.as_u64()),
        Some(1)
    );
    assert_eq!(by.get("panic").and_then(|x| x.as_u64()), Some(1));
    assert_eq!(by.get("update.failed").and_then(|x| x.as_u64()), Some(1));
    let sum: u64 = by.values().map(|x| x.as_u64().unwrap()).sum();
    assert_eq!(sum, CRAFTED.len() as u64, "分项之和必须等于总数");
    assert_eq!(
        v["failed"].as_u64(),
        Some(3),
        "失败计数 = cmd exit_code!=0(1) + panic(1) + update.failed(1)"
    );

    // 带过滤条件的 summary：只统计匹配行
    let out = query(
        "s2",
        CRAFTED,
        &["events", "--summary", "--json", "--event", "cmd"],
    );
    let v: serde_json::Value = serde_json::from_str(stdout_str(&out).trim()).unwrap();
    assert_eq!(v["total"].as_u64(), Some(2));
    assert_eq!(v["by_event"]["cmd"].as_u64(), Some(2));

    // 文本版 summary
    let out = query("s3", CRAFTED, &["events", "--summary"]);
    let text = stdout_str(&out);
    assert!(text.contains("共 5 条"), "文本汇总应含总数：{text}");
    assert!(text.contains("cmd"), "{text}");
    assert!(text.contains("update.failed"), "{text}");

    // 无匹配时 summary --json 仍输出合法 JSON，total=0
    let out = query(
        "s4",
        CRAFTED,
        &["events", "--summary", "--json", "--event", "no-such-event"],
    );
    let v: serde_json::Value = serde_json::from_str(stdout_str(&out).trim()).unwrap();
    assert_eq!(v["total"].as_u64(), Some(0));
    assert_eq!(v["by_event"].as_object().map(|m| m.len()), Some(0));
}

#[test]
fn logging_config_rotates_and_keeps_configured_copies() {
    let tmp = unique_tmp("rotate");
    let cfg = tmp.join("config.toml");
    std::fs::write(&cfg, "[logging]\nevents_log_mb = 1\nevents_log_keep = 2\n").unwrap();
    let state = tmp.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let big = |tag: &str| {
        let mut s = format!("{{\"event\":\"big\",\"detail\":\"{tag}\"}}\n");
        while s.len() < 1024 * 1024 + 16 {
            s.push_str("{\"event\":\"big\",\"detail\":\"padding-padding-padding-padding\"}\n");
        }
        s
    };
    // 第 1 次超限：events.log -> events.log.1
    std::fs::write(state.join("events.log"), big("one")).unwrap();
    let out = run_with_cfg(&tmp, Some(&cfg), &["list", "--json"]);
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        state.join("events.log.1").exists(),
        "超限后应轮转为 events.log.1"
    );
    assert!(!state.join("events.log.2").exists());
    // 新 events.log 只含本次 cmd 事件（小文件）
    let main_size = std::fs::metadata(state.join("events.log")).unwrap().len();
    assert!(main_size < 1024 * 1024, "轮转后新主文件应很小：{main_size}");

    // 第 2 次超限：旧的 .1 -> .2，新的 -> .1
    let old_marker = std::fs::read_to_string(state.join("events.log.1")).unwrap();
    assert!(old_marker.contains("one"));
    std::fs::write(state.join("events.log"), big("two")).unwrap();
    let out = run_with_cfg(&tmp, Some(&cfg), &["list", "--json"]);
    assert!(out.status.success());
    let one = std::fs::read_to_string(state.join("events.log.2")).unwrap();
    let two = std::fs::read_to_string(state.join("events.log.1")).unwrap();
    assert!(one.contains("one"), ".2 应是更早的一份");
    assert!(two.contains("two"), ".1 应是最新轮转的一份");

    // 第 3 次超限：keep=2，只保留 .1 与 .2，不得出现 .3
    std::fs::write(state.join("events.log"), big("three")).unwrap();
    let out = run_with_cfg(&tmp, Some(&cfg), &["list", "--json"]);
    assert!(out.status.success());
    assert!(state.join("events.log.1").exists());
    assert!(state.join("events.log.2").exists());
    assert!(
        !state.join("events.log.3").exists(),
        "keep=2 时不得保留 events.log.3"
    );
    assert!(
        std::fs::read_to_string(state.join("events.log.1"))
            .unwrap()
            .contains("three")
    );
    assert!(
        std::fs::read_to_string(state.join("events.log.2"))
            .unwrap()
            .contains("two")
    );

    // mb=0：不轮转，大文件原地继续追加
    let cfg0 = tmp.join("config0.toml");
    std::fs::write(&cfg0, "[logging]\nevents_log_mb = 0\nevents_log_keep = 2\n").unwrap();
    let tmp0 = unique_tmp("rotate0");
    let state0 = tmp0.join("state");
    std::fs::create_dir_all(&state0).unwrap();
    std::fs::write(state0.join("events.log"), big("zero")).unwrap();
    let out = run_with_cfg(&tmp0, Some(&cfg0), &["list", "--json"]);
    assert!(out.status.success());
    assert!(!state0.join("events.log.1").exists(), "mb=0 不应轮转");
    assert!(
        std::fs::read_to_string(state0.join("events.log"))
            .unwrap()
            .contains("zero")
    );

    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_dir_all(&tmp0);
}

#[test]
fn concurrent_processes_do_not_lose_or_corrupt_lines() {
    let tmp = unique_tmp("concurrent");
    let n_procs = 6usize;
    let m_each = 8usize;
    let mut handles = Vec::new();
    for _ in 0..n_procs {
        let dir = tmp.clone();
        handles.push(std::thread::spawn(move || {
            for _ in 0..m_each {
                let out = run(&dir, &["list", "--json"]);
                assert!(out.status.success());
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    let text = std::fs::read_to_string(tmp.join("state/events.log")).unwrap();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), n_procs * m_each, "N*M 行一行都不能少");
    for (i, l) in lines.iter().enumerate() {
        let v: serde_json::Value =
            serde_json::from_str(l).unwrap_or_else(|e| panic!("第 {i} 行不是合法 JSON：{e}: {l}"));
        assert_eq!(v["event"], "cmd");
        assert_eq!(v["sub"], "list");
    }
    // events --summary --json 的总数与实际行数一致
    let out = run(&tmp, &["events", "--summary", "--json"]);
    let v: serde_json::Value = serde_json::from_str(stdout_str(&out).trim()).unwrap();
    assert_eq!(v["total"].as_u64(), Some((n_procs * m_each) as u64));

    let _ = std::fs::remove_dir_all(&tmp);
}
