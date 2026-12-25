//! 启动脚本生成：把「在目录 dir 里用 launcher 起一个 Claude Code」固化成一个
//! 0600 的 sh 脚本，由 tmux pane 执行。重新 `restart` 时复用同一脚本。
//!
//! 关键点：
//! - 清掉当前 Claude 会话注进去的 CLAUDE* / TMUX* 变量，避免子会话互相污染；
//! - PATH 前置 ~/.local/bin，保证 `cc-opencode` 这类快捷启动器在非登录 shell 里也能找到；
//! - 强制 UTF-8 locale（tmux server 环境里可能没有），否则中文界面/输入会出问题。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::util::{home_dir, sh_quote};

/// 子进程里应清理的、由外层 Claude Code / tmux 注入的变量。
pub const STRIP_ENV: &[&str] = &[
    "TMUX",
    "TMUX_PANE",
    "CLAUDECODE",
    "AI_AGENT",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_PERSONS_COREDUMP_FILTER",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_MAX_RETRIES",
    "CLAUDE_CODE_RETRY_WATCHDOG",
];

/// 该目录在 Claude 的 ~/.claude/projects 下是否已有对话记录（用于决定能不能 --continue）。
pub fn has_continue_target(dir: &str) -> bool {
    has_continue_target_in(dir, &home_dir())
}

/// 同上，显式指定 HOME（便于单测不改进程环境）。
pub fn has_continue_target_in(dir: &str, home: &str) -> bool {
    let slug = dir.replace('/', "-");
    let p = PathBuf::from(home)
        .join(".claude")
        .join("projects")
        .join(slug);
    match std::fs::read_dir(&p) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().ends_with(".jsonl")),
        Err(_) => false,
    }
}

pub fn state_dir() -> PathBuf {
    if let Ok(d) = std::env::var("VIBE_ANCHOR_STATE_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    let base = std::env::var("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(home_dir()).join(".local/state"));
    base.join("vibe-anchor")
}

pub fn run_script_path(session: &str) -> PathBuf {
    state_dir().join("run").join(format!("{session}.sh"))
}

/// 计算传给 pane 的 PATH：前置用户 bin 目录，再拼上当前 PATH 与常用兜底。
pub fn anchored_path() -> String {
    let home = home_dir();
    let mut parts: Vec<String> = vec![
        format!("{home}/.local/bin"),
        format!("{home}/bin"),
        format!("{home}/.cargo/bin"),
    ];
    if let Ok(p) = std::env::var("PATH") {
        for seg in p.split(':') {
            if !seg.is_empty() && !parts.iter().any(|x| x == seg) {
                parts.push(seg.to_string());
            }
        }
    }
    for seg in ["/usr/local/bin", "/usr/bin", "/bin"] {
        if !parts.iter().any(|x| x == seg) {
            parts.push(seg.to_string());
        }
    }
    parts.join(":")
}

/// 选一个存在的 UTF-8 locale：优先用户环境里的，其次已知可用的。
pub fn anchored_lang() -> String {
    let cur = std::env::var("LANG").unwrap_or_default();
    let cur_lower = cur.to_lowercase();
    if cur_lower.contains("utf-8") || cur_lower.contains("utf8") {
        return cur;
    }
    for cand in ["en_US.utf8", "en_US.UTF-8", "C.UTF-8"] {
        // 用 setlocale 是否存在来粗判（glibc 名称 C.UTF-8/en_US.utf8 均可用）
        let ok = std::process::Command::new("locale")
            .arg("-a")
            .output()
            .map(|o| {
                let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
                let needle = cand.to_lowercase().replace('-', "");
                s.lines()
                    .any(|l| l.trim().to_lowercase().replace('-', "") == needle)
            })
            .unwrap_or(false);
        if ok {
            return cand.into();
        }
    }
    "C.UTF-8".into()
}

/// 启动器是否 Claude Code 家族（claude / cc-* 包装器）：续跑用 --continue，且无历史时不能加。
pub fn is_claude_family(launcher_name: &str, launcher_cmd: &str) -> bool {
    let b = |s: &str| s.rsplit('/').next().unwrap_or(s).to_string();
    let n = format!("{} {}", b(launcher_name), b(launcher_cmd));
    n.split_whitespace()
        .any(|w| w == "claude" || w.starts_with("cc-"))
}

/// 按启动器名/命令给出续跑参数（委托 config::resume_args_for，命令路径优先取 basename）。
pub fn resume_args_for_launcher(launcher_name: &str, launcher_cmd: &str) -> &'static [&'static str] {
    let a = cfg_resume_args(launcher_name);
    if !a.is_empty() {
        return a;
    }
    cfg_resume_args(launcher_cmd)
}

fn cfg_resume_args(name: &str) -> &'static [&'static str] {
    crate::config::resume_args_for(name)
}

/// 生成启动脚本内容。
pub fn render_script(
    cfg: &Config,
    session: &str,
    dir: &str,
    launcher_name: &str,
    launcher_cmd: &str,
    extra_args: &[String],
) -> String {
    // 续跑参数在最前（与启动器自身默认参数不冲突）；不同 AI CLI 的续跑语法不同：
    // claude/cc-* → --continue；codex → resume --last；opencode → --continue；gemini → --resume；
    // 未知 CLI → 不自动加（避免它把 --continue 当未知参数报错）。
    let fresh = extra_args.iter().any(|a| a == "--va-fresh");
    let mut all_args: Vec<String> = Vec::new();
    let wants_continue = extra_args.iter().any(|a| a == "--continue" || a == "-c");
    let explicit_resume = extra_args.iter().any(|a| a == "--resume");
    let has_user_resume = wants_continue || explicit_resume;
    let resume_args = resume_args_for_launcher(launcher_name, launcher_cmd);
    if cfg.default.resume
        && !fresh
        && !has_user_resume
        && !resume_args.is_empty()
        && (wants_continue || has_continue_target(dir))
    {
        // 只有该目录真的存在历史对话时才加续跑参数（claude 无历史会直接报错退出；
        // codex/opencode 同样先要求 has_continue_target 才续，避免首启带错参数）。
        all_args.extend(resume_args.iter().map(|a| a.to_string()));
    }
    all_args.extend(cfg.default.args.iter().cloned());
    all_args.extend(extra_args.iter().filter(|a| *a != "--va-fresh").cloned());
    let mut s = String::new();
    s.push_str("#!/bin/sh\n");
    s.push_str("# 由 vibe-anchor 生成，供 tmux pane 执行。\n");
    s.push_str("unset");
    for v in STRIP_ENV {
        s.push(' ');
        s.push_str(v);
    }
    // render_script 生成时本身可能跑在别的 Claude 会话里（带 CLAUDE_CODE_*），
    // 子进程再启动 Claude 时应断掉与外层会话的关联。
    // 注意：ANTHROPIC_*（API key / BASE_URL / MODEL）是用户 claude 配置的一部分，
    // 不能清掉，否则 `claude` 会变成未登录状态。
    for (k, _) in std::env::vars() {
        if (k.starts_with("CLAUDE") || k.starts_with("AI_AGENT"))
            && !STRIP_ENV.contains(&k.as_str())
        {
            s.push(' ');
            s.push_str(&k);
        }
    }
    s.push_str("\n");
    s.push_str(&format!("export PATH={}\n", sh_quote(&anchored_path())));
    s.push_str(&format!("export LANG={}\n", sh_quote(&anchored_lang())));
    s.push_str("unset LC_ALL LC_CTYPE 2>/dev/null || true\n");
    s.push_str(&format!(
        "export VIBE_ANCHOR_SESSION={}\n",
        sh_quote(session)
    ));
    s.push_str(&format!("export VIBE_ANCHOR_DIR={}\n", sh_quote(dir)));
    s.push_str(&format!(
        "export STATUSBAR_LAUNCHER={}\n",
        sh_quote(launcher_name)
    ));
    // 内置 goal 模式需要提高 Stop hook 连续 block 上限（Claude Code 默认只有 3~4 次）
    if !cfg.env.contains_key(crate::goal::BLOCK_CAP_ENV)
        && std::env::var(crate::goal::BLOCK_CAP_ENV).is_err()
    {
        s.push_str(&format!(
            "export {}={}\n",
            crate::goal::BLOCK_CAP_ENV,
            crate::goal::DEFAULT_BLOCK_CAP
        ));
    }
    for (k, v) in &cfg.env {
        if k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !k.is_empty() {
            s.push_str(&format!("export {k}={}\n", sh_quote(v)));
        }
    }
    s.push_str(&format!("cd {} || exit 1\n", sh_quote(dir)));
    let mut cmd = format!("exec {}", sh_quote(launcher_cmd));
    for a in &all_args {
        cmd.push(' ');
        cmd.push_str(&sh_quote(a));
    }
    s.push_str(&cmd);
    s.push('\n');
    s
}

pub fn write_script(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建目录失败 {}：{e}", parent.display()))?;
    }
    std::fs::write(path, content)
        .map_err(|e| format!("写入启动脚本失败 {}：{e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// 组合配置的环境表（目前只有全局 [env]）。
pub fn config_env(cfg: &Config) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for (k, v) in &cfg.env {
        m.insert(k.clone(), v.clone());
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn render_script_resume_args_per_launcher() {
        let cfg = Config::default();
        let tmp = std::env::temp_dir().join(format!("va-launch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let dir = proj.to_string_lossy().to_string();
        // 在 HOME 下建一个假的 claude projects 记录，验证 has_continue_target_in 判据
        let slug = dir.replace('/', "-");
        let hist = tmp.join(".claude").join("projects").join(&slug);
        std::fs::create_dir_all(&hist).unwrap();
        assert!(!has_continue_target_in(&dir, &tmp.to_string_lossy()), "空项目目录不该有历史");
        std::fs::write(hist.join("s.jsonl"), "{}\n").unwrap();
        assert!(has_continue_target_in(&dir, &tmp.to_string_lossy()));

        // 当前进程 HOME 下本项目目录没有 claude 历史（测试临时目录）→ 不应加续跑参数；
        // 续跑参数本身在 render_script 里由 resume_args_for_launcher 决定，这里验证映射与 fresh 行为。
        let r = |name: &str, cmd: &str| render_script(&cfg, "va-t-1", &dir, name, cmd, &[]);
        let s_unk = r("weird-cli", "weird-cli");
        assert!(s_unk.contains("exec 'weird-cli'"), "{s_unk}");
        assert!(!s_unk.contains("--continue"));
        let s_fresh = render_script(&cfg, "va-t-1", &dir, "codex", "codex", &["--va-fresh".to_string()]);
        assert!(!s_fresh.contains("resume"), "{s_fresh}");
        assert!(!s_fresh.contains("--va-fresh"), "{s_fresh}");
        // 直接验证映射表
        assert_eq!(resume_args_for_launcher("claude", "claude"), &["--continue"]);
        assert_eq!(resume_args_for_launcher("cc-opencode-001", "cc-opencode-001"), &["--continue"]);
        assert_eq!(resume_args_for_launcher("codex", "codex"), &["resume", "--last"]);
        assert_eq!(resume_args_for_launcher("opencode", "opencode"), &["--continue"]);
        assert_eq!(resume_args_for_launcher("gemini", "gemini"), &["--resume"]);
        assert!(resume_args_for_launcher("weird-cli", "weird-cli").is_empty());
        assert!(is_claude_family("claude", "claude"));
        assert!(is_claude_family("cc-agent-001", "cc-agent-001"));
        assert!(!is_claude_family("codex", "codex"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
