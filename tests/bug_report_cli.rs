//! 集成测试：一键诊断 `va bug-report`（别名 `va diag`）+ doctor 提示。
//!
//! 真跑 `CARGO_BIN_EXE_vibe-anchor`，用临时 `HOME` / `VIBE_ANCHOR_STATE_DIR` /
//! `VIBE_ANCHOR_CONFIG` / `TMUX_TMPDIR` 隔离，不碰真实 state、config 与 tmux。

use std::path::{Path, PathBuf};
use std::process::Command;

fn unique_tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "va-bug-report-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn run_with_env(tmp: &Path, args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
    let tmux_dir = tmp.join("tmux");
    std::fs::create_dir_all(&tmux_dir).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_vibe-anchor"));
    cmd.args(args)
        .env("HOME", tmp)
        .env("VIBE_ANCHOR_STATE_DIR", tmp.join("state"))
        .env("VIBE_ANCHOR_CONFIG", tmp.join("config.toml"))
        .env("VIBE_ANCHOR_AUTO_UPDATE", "0")
        .env("TMUX_TMPDIR", &tmux_dir)
        .env_remove("TMUX")
        .env_remove("TMUX_PANE")
        .env_remove("VIBE_ANCHOR_GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .env("PATH", "/usr/bin:/bin");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("执行 vibe-anchor 失败")
}

fn seed_events(tmp: &Path) {
    let state = tmp.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let lines = [
        r#"{"ts":1700000001,"time":"2026-01-02 10:00:00","event":"cmd","session":"","detail":"list exit=0","sub":"list","exit_code":0,"duration_ms":5,"error":""}"#,
        r#"{"ts":1700000002,"time":"2026-01-02 10:01:00","event":"cmd","session":"","detail":"attach exit=1","sub":"attach","exit_code":1,"duration_ms":9,"error":"no session"}"#,
        r#"{"ts":1700000003,"time":"2026-01-02 10:02:00","event":"cmd","session":"","detail":"send exit=2","sub":"send","exit_code":2,"duration_ms":3,"error":"bad target"}"#,
        r#"{"ts":1700000004,"time":"2026-01-02 10:03:00","event":"panic","session":"","detail":"boom at src/x.rs:1"}"#,
        r#"{"ts":1700000005,"time":"2026-01-02 10:04:00","event":"update.failed","session":"","detail":"download failed","error":"checksum mismatch"}"#,
    ];
    std::fs::write(state.join("events.log"), lines.join("\n") + "\n").unwrap();
}

fn seed_update_check(tmp: &Path) {
    let state = tmp.join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("update-check.json"),
        r#"{"last_check":1700000000,"current":"0.1.0","latest":"v9.9.9","update_available":true,"latest_url":"https://example.invalid/v9.9.9","error":"","checked":true}"#,
    )
    .unwrap();
}

#[test]
fn plain_report_exits_zero_without_state_and_shows_all_fields() {
    // 1) 无状态文件：不报错、退出 0，包含版本号、events.log 路径、失败 cmd 条数、update-check 状态
    let tmp = unique_tmp("fresh");
    let out = run_with_env(&tmp, &["bug-report"], &[]);
    assert!(
        out.status.success(),
        "无状态文件时 bug-report 应退出 0：stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(s.contains(env!("CARGO_PKG_VERSION")), "缺版本号：{s}");
    assert!(s.contains("版本："), "缺版本字段：{s}");
    let events_path = tmp.join("state/events.log");
    assert!(
        s.contains(&events_path.display().to_string()),
        "缺 events.log 路径：{s}"
    );
    assert!(s.contains("最近失败 cmd 条数：0"), "缺失败 cmd 条数：{s}");
    assert!(
        s.contains("update-check 状态：尚未检查"),
        "缺 update-check 状态：{s}"
    );

    // 别名 diag 同样可用
    let alias = run_with_env(&tmp, &["diag"], &[]);
    assert!(
        alias.status.success(),
        "diag 别名应退出 0：stderr={}",
        String::from_utf8_lossy(&alias.stderr)
    );
    assert!(String::from_utf8_lossy(&alias.stdout).contains(env!("CARGO_PKG_VERSION")));

    // 2) 有状态文件：统计失败 cmd=2、panic=1、update.failed=1，并显示 update-check latest
    let tmp2 = unique_tmp("seeded");
    seed_events(&tmp2);
    seed_update_check(&tmp2);
    let out2 = run_with_env(&tmp2, &["bug-report"], &[]);
    assert!(
        out2.status.success(),
        "bug-report 应退出 0：stderr={}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let s2 = String::from_utf8_lossy(&out2.stdout).to_string();
    assert!(s2.contains(&tmp2.join("state/events.log").display().to_string()));
    assert!(
        s2.contains("最近失败 cmd 条数：2"),
        "失败 cmd 计数不对：{s2}"
    );
    assert!(s2.contains("panic 条数：1"), "panic 计数不对：{s2}");
    assert!(
        s2.contains("自动更新失败条数（update.failed）：1"),
        "update.failed 计数不对：{s2}"
    );
    assert!(s2.contains("v9.9.9"), "缺 update-check latest：{s2}");
    assert!(
        s2.contains("update_available=true"),
        "缺 update_available：{s2}"
    );
}

#[test]
fn json_report_is_valid_json_with_required_top_level_keys() {
    let tmp = unique_tmp("json");
    seed_events(&tmp);
    seed_update_check(&tmp);
    for args in [vec!["bug-report", "--json"], vec!["--json", "bug-report"]] {
        let out = run_with_env(&tmp, &args, &[]);
        assert!(
            out.status.success(),
            "bug-report --json 应退出 0：{:?} stderr={}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("输出不是合法 JSON（{args:?}）：{e}"));
        for key in ["version", "events", "update", "doctor"] {
            assert!(v.get(key).is_some(), "缺顶层键 {key}：{v}");
        }
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(v["events"]["failed_cmd"], 2);
        assert_eq!(v["events"]["panics"], 1);
        assert_eq!(v["events"]["update_failed"], 1);
        assert_eq!(v["update"]["state"]["latest"], "v9.9.9");
        assert!(v["doctor"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(v["doctor"][0].get("name").is_some());
        assert!(v["doctor"][0].get("ok").is_some());
        assert!(v["doctor"][0].get("detail").is_some());
    }
}

#[test]
fn report_output_never_contains_token_values_from_env_or_config() {
    let tmp = unique_tmp("redact");
    std::fs::write(
        tmp.join("config.toml"),
        "[env]\nMY_API_KEY = \"cfg-secret-value-123\"\nGITHUB_TOKEN = \"cfg-gh-token-456\"\n",
    )
    .unwrap();
    let envs = [
        ("VIBE_ANCHOR_GITHUB_TOKEN", "env-token-abc-789"),
        ("GH_TOKEN", "gh-token-xyz-000"),
        ("GITHUB_TOKEN", "plain-gh-token-111"),
    ];
    let secrets = [
        "cfg-secret-value-123",
        "cfg-gh-token-456",
        "env-token-abc-789",
        "gh-token-xyz-000",
        "plain-gh-token-111",
    ];
    for args in [
        vec!["bug-report"],
        vec!["bug-report", "--json"],
        vec!["diag", "--json"],
    ] {
        let out = run_with_env(&tmp, &args, &envs);
        assert!(
            out.status.success(),
            "{args:?} 应退出 0：stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        for sec in secrets {
            assert!(
                !stdout.contains(sec),
                "{args:?} 输出泄露了密钥值 {sec}：{stdout}"
            );
            assert!(
                !stderr.contains(sec),
                "{args:?} stderr 泄露了密钥值 {sec}：{stderr}"
            );
        }
        // 但键名与 token 是否已设置（长度）应保留
        assert!(stdout.contains("MY_API_KEY"), "应列出 [env] 键名：{stdout}");
        assert!(
            stdout.contains("已设置（长度 17）"),
            "应报告 VIBE_ANCHOR_GITHUB_TOKEN 已设置（长度 17）：{stdout}"
        );
    }
}

#[test]
fn doctor_hints_bug_report_and_help_lists_bug_report_and_diag() {
    let tmp = unique_tmp("doctor");
    let out = run_with_env(&tmp, &["doctor"], &[]);
    assert!(
        out.status.success(),
        "doctor 应退出 0：stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        s.contains("va bug-report"),
        "doctor 缺 bug-report 提示：{s}"
    );
    assert!(s.contains("va diag"), "doctor 缺 diag 别名提示：{s}");

    let help = run_with_env(&tmp, &["--help"], &[]);
    assert!(help.status.success());
    let hs = String::from_utf8_lossy(&help.stdout).to_string();
    assert!(hs.contains("bug-report"), "--help 缺 bug-report：{hs}");
    assert!(hs.contains("diag"), "--help 缺 diag 别名：{hs}");
}
