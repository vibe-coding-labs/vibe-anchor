//! 集成测试：`vibe-anchor goal ...` 是委托给独立二进制 vibe-goal 的薄桥接层。

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn unique_tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "va-goal-delegate-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write_script(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
    let mut perm = std::fs::metadata(path).unwrap().permissions();
    perm.set_mode(0o755);
    std::fs::set_permissions(path, perm).unwrap();
}

#[test]
fn goal_subcommand_delegates_args_and_exit_code_to_vibe_goal() {
    let tmp = unique_tmp("delegate");
    let script = tmp.join(".local/bin/vibe-goal");
    write_script(&script, "#!/bin/sh\necho \"vg:$*\"\nexit 7\n");
    let out = Command::new(env!("CARGO_BIN_EXE_vibe-anchor"))
        .args(["goal", "status", "--json"])
        .env("HOME", &tmp)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(7),
        "应透传 vibe-goal 的退出码; stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "vg:status --json"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn goal_subcommand_reports_install_hint_when_vibe_goal_missing() {
    let tmp = unique_tmp("missing");
    let out = Command::new(env!("CARGO_BIN_EXE_vibe-anchor"))
        .args(["goal", "status"])
        .env("HOME", &tmp)
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(127), "缺 vibe-goal 应返回 127");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("未找到 vibe-goal 二进制"), "stderr={err}");
    assert!(
        err.contains("vibe-coding-labs/vibe-goal"),
        "应给安装地址; stderr={err}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn goal_subcommand_finds_vibe_goal_on_path_when_not_in_local_bin() {
    let tmp = unique_tmp("path");
    let bindir = tmp.join("custom-bin");
    write_script(
        &bindir.join("vibe-goal"),
        "#!/bin/sh\necho \"path-vg:$1\"\n",
    );
    let path_env = format!("{}:/usr/bin:/bin", bindir.display());
    let out = Command::new(env!("CARGO_BIN_EXE_vibe-anchor"))
        .args(["goal", "help"])
        .env("HOME", &tmp)
        .env("PATH", &path_env)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "path-vg:help");
    let _ = std::fs::remove_dir_all(&tmp);
}
