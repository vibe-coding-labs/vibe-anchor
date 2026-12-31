//! 把 `tests/*_e2e.sh` 里的隔离端到端脚本挂进 `cargo test`（validate = `cargo test`）。
//!
//! 这些脚本用临时 `TMUX_TMPDIR` + `-L <唯一名>` 完全隔离，不会碰用户真实的 tmux server；
//! 缺 tmux / script 时脚本自己打印 SKIP 并以 0 退出，所以在没有 tmux 的 CI 上也不会红。
//!
//! 2027-01-01「vc 进入会话后立刻退出」的回归就落在 `view_attach_retry_e2e.sh`：
//! 内层 server 重启窗口里 `_view` 必须按时间预算等会话回来，且失败要带 stderr 原因。
//! 见 `docs/audits/2027-01-01-vc-exit-rootcause.md`。

use std::path::PathBuf;
use std::process::Command;

fn script_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name)
}

fn bin_path() -> Option<PathBuf> {
    // cargo test 时没有 release 二进制也能跑：优先 release，其次 debug，都没有就 SKIP。
    for profile in ["release", "debug"] {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(profile)
            .join("vibe-anchor");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn run_e2e(name: &str) {
    let script = script_path(name);
    assert!(script.is_file(), "缺少 e2e 脚本：{}", script.display());
    let Some(bin) = bin_path() else {
        eprintln!("SKIP {name}：找不到 target/{{release,debug}}/vibe-anchor（先 cargo build）");
        return;
    };
    let out = Command::new("bash")
        .arg(&script)
        .arg(&bin)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("执行 e2e 脚本失败");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stdout.contains("SKIP:") {
        eprintln!("SKIP {name}：{}\n{stderr}", stdout.trim());
        return;
    }
    assert!(
        out.status.success(),
        "e2e 脚本 {name} 失败（exit={:?}）\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        out.status.code()
    );
    assert!(
        stdout.contains("PASS:"),
        "e2e 脚本 {name} 没打印 PASS，输出：\n{stdout}"
    );
}

#[test]
fn view_attach_retry_survives_inner_server_restart_window() {
    run_e2e("view_attach_retry_e2e.sh");
}
