//! 把 `tests/tmux_server_cgroup_e2e.sh` 挂进 `cargo test`（validate = `cargo test`）。
//!
//! 2027-01-01 14:19 全部 `va-*` 会话同时退出事故的根治回归：内层 tmux server 不能待在
//! 自建 scope / `tmux-spawn-*.scope` / oneshot 单位的 control-group 里；`tmux_start` 与
//! `ensure` 要把它迁入专用持有单元，之后 stop 源 scope 不再连坐；doctor 对自有持有单元放行。
//! 见 `docs/audits/2027-01-01-vc-all-sessions-exit-incident.md` 与
//! `docs/audits/2027-01-01-vc-tmux-server-cgroup-fix.md`。
//!
//! 脚本完全隔离（临时 `TMUX_TMPDIR` + 唯一 socket + 唯一临时 holder unit 名），缺 tmux /
//! systemd user / cgroup 写权限时打印 SKIP 并退出 0，所以没有 systemd 的 CI 上也不会红。

use std::path::PathBuf;
use std::process::Command;

fn bin_path() -> Option<PathBuf> {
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

#[test]
fn tmux_server_moves_into_holder_unit_and_survives_source_scope_stop() {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("tmux_server_cgroup_e2e.sh");
    assert!(script.is_file(), "缺少 e2e 脚本：{}", script.display());
    let Some(bin) = bin_path() else {
        eprintln!("SKIP tmux_server_cgroup_e2e：找不到 target/{{release,debug}}/vibe-anchor");
        return;
    };
    let out = Command::new("bash")
        .arg(&script)
        .arg(&bin)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("执行 tmux_server_cgroup_e2e.sh 失败");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stdout.contains("SKIP:") {
        eprintln!("SKIP tmux_server_cgroup_e2e：{}\n{stderr}", stdout.trim());
        return;
    }
    assert!(
        out.status.success(),
        "tmux_server_cgroup_e2e.sh 失败（exit={:?}）\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
        out.status.code()
    );
    assert!(
        stdout.contains("PASS:"),
        "tmux_server_cgroup_e2e.sh 没打印 PASS，输出：\n{stdout}"
    );
}
