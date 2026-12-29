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

/// goal 模式（现由独立二进制 vibe-goal 提供）需要提高 Stop hook 连续 block 上限
/// （Claude Code 默认只有 3~4 次）。
pub const BLOCK_CAP_ENV: &str = "CLAUDE_CODE_STOP_HOOK_BLOCK_CAP";
pub const DEFAULT_BLOCK_CAP: &str = "1000";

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
pub fn resume_args_for_launcher(
    launcher_name: &str,
    launcher_cmd: &str,
) -> &'static [&'static str] {
    let a = cfg_resume_args(launcher_name);
    if !a.is_empty() {
        return a;
    }
    cfg_resume_args(launcher_cmd)
}

fn cfg_resume_args(name: &str) -> &'static [&'static str] {
    crate::config::resume_args_for(name)
}

/// 纯函数：是否给这个启动器注入 CLAUDE_CODE_AUTO_COMPACT_WINDOW。
/// 只对 Claude Code 家族（claude / cc-*）有意义；codex/opencode/自定义脚本不注入。
pub fn should_inject_auto_compact(launcher_name: &str, launcher_cmd: &str, window: u64) -> bool {
    window > 0 && is_claude_family(launcher_name, launcher_cmd)
}

/// 纯函数：本轮启动脚本是否要输出 `CLAUDE_CODE_AUTO_COMPACT_WINDOW` 及其值。
/// `env_has` 表示 [env] 表里是否已显式配置（或当前环境已有该变量）。
pub fn auto_compact_export(window: u64, env_has: bool) -> Option<u64> {
    if window == 0 || env_has {
        None
    } else {
        Some(window)
    }
}

/// 清理旧启动参数里的续跑标记：`--continue` / `-c` / `--resume <id>` / `--resume=<id>` / `--va-fresh`。
/// 其它用户参数原样保留（如 `--model`、`--dangerously-skip-permissions`）。
pub fn strip_resume_args(args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--va-fresh" || a == "--continue" || a == "-c" {
            i += 1;
            continue;
        }
        if a == "--resume" {
            // `--resume <id>`：后面紧跟的非选项参数是它的值，一并去掉
            if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if a.starts_with("--resume=") {
            i += 1;
            continue;
        }
        out.push(a.clone());
        i += 1;
    }
    out
}

/// 旧启动参数里显式写的 `--resume`：`Id` 带 session id，`Bare` 是不带值的 `--resume`（交互选会话）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplicitResume {
    Id(String),
    Bare,
}

/// 取旧参数里最后一个显式 `--resume`（`--resume <id>` / `--resume=<id>` / 裸 `--resume`）。
pub fn explicit_resume_arg(args: &[String]) -> Option<ExplicitResume> {
    let mut found = None;
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if let Some(rest) = a.strip_prefix("--resume=") {
            let rest = rest.trim();
            found = Some(if rest.is_empty() {
                ExplicitResume::Bare
            } else {
                ExplicitResume::Id(rest.to_string())
            });
        } else if a == "--resume" {
            if i + 1 < args.len() && !args[i + 1].starts_with('-') && !args[i + 1].trim().is_empty()
            {
                found = Some(ExplicitResume::Id(args[i + 1].trim().to_string()));
                i += 1;
            } else {
                found = Some(ExplicitResume::Bare);
            }
        }
        i += 1;
    }
    found
}

/// 原地切换启动器（restart --launcher B）时，为新启动器组装传给 `render_script` 的参数。
///
/// - 旧参数先去掉旧启动器 spec 里的 `base_args` 前缀（cmd_start 当初把它们放在最前），
///   再去掉续跑标记（`--continue`/`--resume`/`--va-fresh`），保留用户其它参数；
/// - 新启动器的 `base_args` 放在最前；
/// - 续跑策略：
///   - `fresh` → `--va-fresh`（render_script 不再自动补续跑）；
///   - `resume_id` → `--resume <id>`（显式指定）；
///   - 否则若旧会话属 Claude 家族（`claude` / `cc-*`）：
///     1. 活进程的 session id 拿得到 → `--resume <旧 session_id>`，保持同一对话；
///     2. 拿不到（例如 pane 已死）但旧参数里显式写了 `--resume <id>` / `--resume` → 原样保留；
///     3. 旧参数里是显式 `--continue` → 保持 `--continue`；
///   - 非 Claude 家族不传 Claude UUID（由 render_script 按新启动器自己的续跑语法处理）；
/// - 最后追加本次 `--arg` 透传参数。
#[allow(clippy::too_many_arguments)]
pub fn restart_extra_args(
    old_args: &[String],
    old_base_args: &[String],
    new_base_args: &[String],
    new_claude_family: bool,
    old_sid: Option<&str>,
    fresh: bool,
    resume_id: Option<&str>,
    extra_args: &[String],
) -> Vec<String> {
    let old = old_args.to_vec();
    let had_continue = old.iter().any(|a| a == "--continue" || a == "-c");
    let old_resume = explicit_resume_arg(&old);
    let mut old = old;
    if !old_base_args.is_empty() && old.starts_with(old_base_args) {
        old.drain(..old_base_args.len());
    }
    let old = strip_resume_args(&old);
    let mut out: Vec<String> = new_base_args.to_vec();
    if fresh {
        out.push("--va-fresh".into());
    } else if let Some(id) = resume_id {
        out.push("--resume".into());
        out.push(id.to_string());
    } else if new_claude_family {
        if let Some(sid) = old_sid.map(str::trim).filter(|s| !s.is_empty()) {
            out.push("--resume".into());
            out.push(sid.to_string());
        } else if let Some(explicit) = old_resume {
            match explicit {
                ExplicitResume::Id(id) => {
                    out.push("--resume".into());
                    out.push(id);
                }
                ExplicitResume::Bare => out.push("--resume".into()),
            }
        } else if had_continue {
            // 旧参数本来就是显式 --continue（且拿不到旧 sid）：保持原续跑行为
            out.push("--continue".into());
        }
    }
    out.extend(old);
    out.extend(extra_args.iter().cloned());
    out
}

/// 生成启动脚本内容（不带额外环境变量）。
pub fn render_script(
    cfg: &Config,
    session: &str,
    dir: &str,
    launcher_name: &str,
    launcher_cmd: &str,
    extra_args: &[String],
) -> String {
    render_script_env(
        cfg,
        session,
        dir,
        launcher_name,
        launcher_cmd,
        extra_args,
        &[],
    )
}

/// 生成启动脚本内容，并在配置 `[env]` 之后追加 `extra_env`（restart --env 透传；同名覆盖）。
#[allow(clippy::too_many_arguments)]
pub fn render_script_env(
    cfg: &Config,
    session: &str,
    dir: &str,
    launcher_name: &str,
    launcher_cmd: &str,
    extra_args: &[String],
    extra_env: &[(String, String)],
) -> String {
    // 续跑参数在最前（与启动器自身默认参数不冲突）；不同 AI CLI 的续跑语法不同：
    // claude/cc-* → --continue；codex → resume --last；opencode → --continue；gemini → --resume；
    // 未知 CLI → 不自动加（避免它把 --continue 当未知参数报错）。
    let fresh = extra_args.iter().any(|a| a == "--va-fresh");
    let mut all_args: Vec<String> = Vec::new();
    let wants_continue = extra_args.iter().any(|a| a == "--continue" || a == "-c");
    let explicit_resume = extra_args
        .iter()
        .any(|a| a == "--resume" || a.starts_with("--resume="));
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
    // vibe-goal 模式需要提高 Stop hook 连续 block 上限（Claude Code 默认只有 3~4 次）
    if !cfg.env.contains_key(BLOCK_CAP_ENV) && std::env::var(BLOCK_CAP_ENV).is_err() {
        s.push_str(&format!("export {}={}\n", BLOCK_CAP_ENV, DEFAULT_BLOCK_CAP));
    }
    // 限制上下文成本：Claude 家族启动器默认注入 CLAUDE_CODE_AUTO_COMPACT_WINDOW
    // （上下文接近阈值时自动 compact，避免每轮 cache_read 随上下文线性膨胀）。
    if should_inject_auto_compact(launcher_name, launcher_cmd, cfg.limits.auto_compact_window) {
        let env_has = cfg.env.contains_key("CLAUDE_CODE_AUTO_COMPACT_WINDOW")
            || std::env::var("CLAUDE_CODE_AUTO_COMPACT_WINDOW").is_ok();
        if let Some(w) = auto_compact_export(cfg.limits.auto_compact_window, env_has) {
            s.push_str(&format!("export CLAUDE_CODE_AUTO_COMPACT_WINDOW={w}\n"));
        }
    }
    for (k, v) in &cfg.env {
        if k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !k.is_empty() {
            s.push_str(&format!("export {k}={}\n", sh_quote(v)));
        }
    }
    for (k, v) in extra_env {
        if k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !k.is_empty() {
            s.push_str(&format!("export {k}={}\n", sh_quote(v)));
        }
    }
    s.push_str(&format!("cd {} || exit 1\n", sh_quote(dir)));
    // 启动器命令行：命令本身也过 sh_quote（用户可能在 [launchers] 里写了带空格的路径）。
    let mut cmd = sh_quote(launcher_cmd);
    for a in &all_args {
        cmd.push(' ');
        cmd.push_str(&sh_quote(a));
    }
    if cfg.launch.wrap_exit {
        // 尾部兜底（`launch.wrap_exit = true`，默认）：启动器（Claude Code `/exit`、崩溃、
        // Ctrl-C）退出后，pane 不能只剩一块 remain-on-exit 死画面让人不知道发生了什么。
        //
        // 结构：启动器是脚本的**子进程**（不加 exec），脚本拿 `$?`（真实退出码）后再 exec
        // `_rescue`。为什么故意让 pane_pid 指向这个脚本 shell、而不是让启动器 `exec` 占位：
        // - 启动器 `exec` 后它会变成 pane_pid，tmux 随后直接 executor/re-exec 兜底 shell，
        //   `pane_dead_status` 与 `pane_current_command` 的语义都会被打乱；脚本 shell 当
        //   pane_pid 时，退出码经 `exit "$va_code"` 原样透传（实测 tmux 3.4 可正确读到），
        //   且 `_rescue` 运行期间 pane 仍存活（`pane_dead=0`），`_view` 内 watcher 在
        //   那一瞬看到的是「活着的兜底进程」，不会误判成启动器还活着。
        // - 包一层函数 `_va_wrap`：Ctrl-C/Ctrl-\ 打进 pane 的进程组时只中断最外层的
        //   shell 循环，`va_code=130` 照样进入兜底（用户看到的不是一块空白死画面）。
        // - `VIBE_ANCHOR_BIN` 是启动方每次重建脚本注入的绝对路径；缺失/失效时
        //   `${VIBE_ANCHOR_BIN:-vibe-anchor}` 失败后按原码退出，不阻塞收尾。
        s.push_str("_va_wrap() {\n");
        s.push_str("  \"$@\"\n");
        s.push_str("  va_code=$?\n");
        s.push_str(&format!(
            "  exec \"${{VIBE_ANCHOR_BIN:-vibe-anchor}}\" _rescue --session {} --dir {} --code \"$va_code\"\n",
            sh_quote(session),
            sh_quote(dir)
        ));
        s.push_str("}\n");
        s.push_str("_va_wrap ");
        s.push_str(&cmd);
        s.push('\n');
    } else {
        // 旧行为（`[launch] wrap_exit = false`）：直接 exec 启动器，退出后只剩死画面。
        s.push_str("exec ");
        s.push_str(&cmd);
        s.push('\n');
    }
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
        assert!(
            !has_continue_target_in(&dir, &tmp.to_string_lossy()),
            "空项目目录不该有历史"
        );
        std::fs::write(hist.join("s.jsonl"), "{}\n").unwrap();
        assert!(has_continue_target_in(&dir, &tmp.to_string_lossy()));

        // 当前进程 HOME 下本项目目录没有 claude 历史（测试临时目录）→ 不应加续跑参数；
        // 续跑参数本身在 render_script 里由 resume_args_for_launcher 决定，这里验证映射与 fresh 行为。
        let r = |name: &str, cmd: &str| render_script(&cfg, "va-t-1", &dir, name, cmd, &[]);
        let s_unk = r("weird-cli", "weird-cli");
        assert!(s_unk.contains("_va_wrap 'weird-cli'"), "{s_unk}");
        assert!(!s_unk.contains("--continue"));
        let s_fresh = render_script(
            &cfg,
            "va-t-1",
            &dir,
            "codex",
            "codex",
            &["--va-fresh".to_string()],
        );
        assert!(!s_fresh.contains("resume"), "{s_fresh}");
        assert!(!s_fresh.contains("--va-fresh"), "{s_fresh}");
        // 直接验证映射表
        assert_eq!(
            resume_args_for_launcher("claude", "claude"),
            &["--continue"]
        );
        assert_eq!(
            resume_args_for_launcher("cc-opencode-001", "cc-opencode-001"),
            &["--continue"]
        );
        assert_eq!(
            resume_args_for_launcher("codex", "codex"),
            &["resume", "--last"]
        );
        assert_eq!(
            resume_args_for_launcher("opencode", "opencode"),
            &["--continue"]
        );
        assert_eq!(resume_args_for_launcher("gemini", "gemini"), &["--resume"]);
        assert!(resume_args_for_launcher("weird-cli", "weird-cli").is_empty());
        assert!(is_claude_family("claude", "claude"));
        assert!(is_claude_family("cc-agent-001", "cc-agent-001"));
        assert!(!is_claude_family("codex", "codex"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn strip_resume_args_removes_continue_resume_and_fresh() {
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            strip_resume_args(&v(&[
                "--continue",
                "--model",
                "x",
                "-c",
                "--resume",
                "abc-123",
                "--resume=def",
                "--va-fresh",
                "--allow",
                "--resume"
            ])),
            v(&["--model", "x", "--allow"])
        );
        assert_eq!(strip_resume_args(&v(&["--continue"])), Vec::<String>::new());
        assert_eq!(
            strip_resume_args(&v(&["--resume", "--model", "x"])),
            v(&["--model", "x"]),
            "--resume 后紧跟选项时不吞掉它"
        );
    }

    #[test]
    fn restart_extra_args_policy() {
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let sid = "8631d46e-57b5-4381-8b7f-c925b8673651";
        // 换到新 Claude 启动器：去掉旧续跑标记与旧 base_args，默认 --resume 旧 session_id
        assert_eq!(
            restart_extra_args(
                &v(&["--dangerously-skip-permissions", "--continue"]),
                &v(&["--dangerously-skip-permissions"]),
                &v(&["--dangerously-skip-permissions"]),
                true,
                Some(sid),
                false,
                None,
                &v(&["--model", "x"]),
            ),
            v(&[
                "--dangerously-skip-permissions",
                "--resume",
                sid,
                "--model",
                "x"
            ])
        );
        // fresh：不接续，保留旧非续跑参数
        assert_eq!(
            restart_extra_args(
                &v(&["--continue", "--foo"]),
                &[],
                &[],
                true,
                Some(sid),
                true,
                None,
                &[],
            ),
            v(&["--va-fresh", "--foo"])
        );
        // 显式 --resume-id 优先于旧 sid
        assert_eq!(
            restart_extra_args(
                &v(&["--continue"]),
                &[],
                &[],
                true,
                Some(sid),
                false,
                Some("other-id"),
                &[],
            ),
            v(&["--resume", "other-id"])
        );
        // 新启动器非 Claude 家族：不传 Claude UUID（由 render_script 按它自己的续跑语法处理）
        assert_eq!(
            restart_extra_args(
                &v(&["--continue", "--foo"]),
                &[],
                &[],
                false,
                Some(sid),
                false,
                None,
                &[],
            ),
            v(&["--foo"])
        );
        // 拿不到旧 sid：旧参数有 --continue 则保持显式续跑（向后兼容）
        assert_eq!(
            restart_extra_args(
                &v(&["--continue", "--foo"]),
                &[],
                &[],
                true,
                None,
                false,
                None,
                &[],
            ),
            v(&["--continue", "--foo"])
        );
        // 拿不到旧 sid 且旧参数没有 --continue：不加续跑参数，由 render_script 按默认策略处理
        assert_eq!(
            restart_extra_args(&v(&["--foo"]), &[], &[], true, None, false, None, &[]),
            v(&["--foo"])
        );
        // pane 已死拿不到 sid，但旧参数里有显式 --resume <id>：保留（不能丢对话/退化成 --continue）
        assert_eq!(
            restart_extra_args(
                &v(&["--resume", "old-sid", "--foo"]),
                &[],
                &[],
                true,
                None,
                false,
                None,
                &[],
            ),
            v(&["--resume", "old-sid", "--foo"])
        );
        // 显式 --resume=<id> 同样保留
        assert_eq!(
            restart_extra_args(
                &v(&["--resume=old-sid"]),
                &[],
                &[],
                true,
                None,
                false,
                None,
                &[],
            ),
            v(&["--resume", "old-sid"])
        );
        // 裸 --resume（交互选会话）保留原样
        assert_eq!(
            restart_extra_args(
                &v(&["--resume", "--model", "x"]),
                &[],
                &[],
                true,
                None,
                false,
                None,
                &[],
            ),
            v(&["--resume", "--model", "x"])
        );
        // 活进程 sid 优先于旧参数里的显式 --resume
        assert_eq!(
            restart_extra_args(
                &v(&["--resume", "old-sid"]),
                &[],
                &[],
                true,
                Some(sid),
                false,
                None,
                &[],
            ),
            v(&["--resume", sid])
        );
        // 非 Claude 新启动器：旧显式 --resume 也不保留
        assert_eq!(
            restart_extra_args(
                &v(&["--resume", "old-sid"]),
                &[],
                &[],
                false,
                None,
                false,
                None,
                &[],
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn render_script_env_emits_extra_env_and_preserves_resume_id() {
        let mut cfg = Config::default();
        cfg.default.resume = false;
        let dir = std::env::temp_dir().join(format!("va-envtest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let d = dir.to_string_lossy().to_string();
        let s = render_script_env(
            &cfg,
            "va-t-1",
            &d,
            "cc-commandcode-003",
            "cc-commandcode-003",
            &[
                "--resume".into(),
                "8631d46e-57b5-4381-8b7f-c925b8673651".into(),
                "--continue".into(),
            ],
            &[("FOO_BAR".into(), "baz qux".into())],
        );
        assert!(s.contains("export FOO_BAR='baz qux'"), "{s}");
        assert!(
            s.contains("export STATUSBAR_LAUNCHER='cc-commandcode-003'"),
            "{s}"
        );
        assert!(
            s.contains("_va_wrap 'cc-commandcode-003' '--dangerously-skip-permissions' '--resume' '8631d46e-57b5-4381-8b7f-c925b8673651' '--continue'"),
            "{s}"
        );
        assert!(!s.contains("export FOO_BAR=\n"), "非法变量名不应写入，{s}");
        let bad = render_script_env(
            &cfg,
            "va-t-1",
            &d,
            "claude",
            "claude",
            &[],
            &[("bad-name".into(), "1".into())],
        );
        assert!(!bad.contains("bad-name"), "{bad}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_script_injects_auto_compact_window_for_claude_family() {
        assert_eq!(Config::default().limits.auto_compact_window, 150_000);
        assert!(should_inject_auto_compact("claude", "claude", 150_000));
        assert!(should_inject_auto_compact(
            "cc-opendesign-003",
            "cc-opendesign-003",
            150_000
        ));
        assert!(
            !should_inject_auto_compact("codex", "codex", 150_000),
            "非 claude 家族不注入"
        );
        assert!(
            !should_inject_auto_compact("cc-x", "cc-x", 0),
            "窗口 0 关闭"
        );
        assert_eq!(auto_compact_export(150_000, false), Some(150_000));
        assert_eq!(
            auto_compact_export(150_000, true),
            None,
            "[env] 已显式设置不覆盖"
        );
        assert_eq!(auto_compact_export(0, false), None);

        let cfg = Config::default();
        let dir = std::env::temp_dir().join(format!("va-compact-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let d = dir.to_string_lossy().to_string();
        // 清掉当前环境里的变量，避免测试机上有值干扰
        let saved = std::env::var("CLAUDE_CODE_AUTO_COMPACT_WINDOW").ok();
        unsafe { std::env::remove_var("CLAUDE_CODE_AUTO_COMPACT_WINDOW") };
        let s_claude = render_script(&cfg, "va-t-1", &d, "claude", "claude", &[]);
        assert!(
            s_claude.contains("export CLAUDE_CODE_AUTO_COMPACT_WINDOW=150000"),
            "{s_claude}"
        );
        let s_cc = render_script(
            &cfg,
            "va-t-1",
            &d,
            "cc-opendesign-003",
            "cc-opendesign-003",
            &[],
        );
        assert!(
            s_cc.contains("export CLAUDE_CODE_AUTO_COMPACT_WINDOW=150000"),
            "{s_cc}"
        );
        let s_codex = render_script(&cfg, "va-t-1", &d, "codex", "codex", &[]);
        assert!(
            !s_codex.contains("CLAUDE_CODE_AUTO_COMPACT_WINDOW"),
            "{s_codex}"
        );
        let mut cfg_off = Config::default();
        cfg_off.limits.auto_compact_window = 0;
        let s_off = render_script(&cfg_off, "va-t-1", &d, "claude", "claude", &[]);
        assert!(
            !s_off.contains("CLAUDE_CODE_AUTO_COMPACT_WINDOW"),
            "{s_off}"
        );
        let mut cfg_custom = Config::default();
        cfg_custom.limits.auto_compact_window = 200_000;
        let s_custom = render_script(&cfg_custom, "va-t-1", &d, "claude", "claude", &[]);
        assert!(
            s_custom.contains("export CLAUDE_CODE_AUTO_COMPACT_WINDOW=200000"),
            "{s_custom}"
        );
        let mut cfg_env = Config::default();
        cfg_env
            .env
            .insert("CLAUDE_CODE_AUTO_COMPACT_WINDOW".into(), "120000".into());
        let s_env = render_script(&cfg_env, "va-t-1", &d, "claude", "claude", &[]);
        assert!(
            s_env.contains("export CLAUDE_CODE_AUTO_COMPACT_WINDOW='120000'"),
            "{s_env}"
        );
        assert_eq!(
            s_env.matches("CLAUDE_CODE_AUTO_COMPACT_WINDOW").count(),
            1,
            "不重复导出"
        );
        if let Some(v) = saved {
            unsafe { std::env::set_var("CLAUDE_CODE_AUTO_COMPACT_WINDOW", v) };
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 验收 #1（wrap 开）：脚本必须先**真正执行启动器**，再以它的退出码进 `_rescue`；
    /// 启动器不是 pane_pid（是脚本 shell 的子进程），`_rescue` 是脚本尾部唯一的 exec。
    #[test]
    fn wrap_exit_template_runs_launcher_then_rescue() {
        let cfg = Config::default(); // wrap_exit 默认 true
        let tmp = std::env::temp_dir().join(format!("va-wrap-on-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let d = tmp.to_string_lossy().to_string();
        let s = render_script(
            &cfg,
            "va-wrap-1",
            &d,
            "cc-opendesign-008",
            "cc-opendesign-008",
            &["--model".to_string(), "x".to_string()],
        );
        // 启动器行真的在：`_va_wrap '<launcher>' … '--model' 'x'`（默认配置还会注入
        // `--dangerously-skip-permissions`，所以按「行首 + 参数子串」两段断言）。
        assert!(
            s.lines()
                .any(|l| l.starts_with("_va_wrap 'cc-opendesign-008'")
                    && l.ends_with("'--model' 'x'")),
            "启动器行缺失或参数不对：\n{s}"
        );
        // 启动器没有被 exec：它必须是脚本 shell 的子进程（才能拿到真实 $? 写 tombstone）
        assert!(
            !s.contains("exec 'cc-opendesign-008'"),
            "启动器不该被 exec 抢走 pane_pid：\n{s}"
        );
        // 尾部的 _rescue 兜底：会话名 + 目录 + 退出码变量
        assert!(
            s.contains("exec \"${VIBE_ANCHOR_BIN:-vibe-anchor}\" _rescue"),
            "缺少 _rescue 兜底：\n{s}"
        );
        assert!(s.contains("--session 'va-wrap-1'"), "{s}");
        assert!(s.contains(&format!("--dir '{d}'")), "{s}");
        assert!(s.contains("--code \"$va_code\""), "退出码未透传：\n{s}");
        // 只有一条 exec：`_rescue` 之后脚本不可能再跑别的（防有人往尾部追加命令）
        assert_eq!(
            s.lines()
                .filter(|l| l.trim_start().starts_with("exec "))
                .count(),
            1,
            "尾部只应有一个 exec（_rescue）：\n{s}"
        );
        // 旧模板的`先 exec 启动器再兜底`是坏的（启动器根本没执行）：整个脚本文本里
        // 不许出现「启动器的 exec 行」
        assert!(
            !s.contains("exec 'cc-opendesign-008'"),
            "老 bug（启动器被 _rescue 顶替）复发：\n{s}"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// 验收 #1（wrap 关）：`[launch] wrap_exit = false` 恢复旧模板——直接 exec 启动器，
    /// 没有 `_va_wrap`、没有任何 `_rescue` 痕迹（旧行为/旧脚本的 diff 必须保持零）。
    #[test]
    fn wrap_exit_off_restores_legacy_template() {
        let mut cfg = Config::default();
        cfg.launch.wrap_exit = false;
        let tmp = std::env::temp_dir().join(format!("va-wrap-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let d = tmp.to_string_lossy().to_string();
        let s = render_script(&cfg, "va-wrap-2", &d, "cc-agent-001", "cc-agent-001", &[]);
        // 启动器实际命令行带上启动器自身的默认参数（config 里 launcher 定义），
        // 这里只断言 `exec '<launcher>'` 开头与尾部换行。
        assert!(
            s.lines().any(|l| l.starts_with("exec 'cc-agent-001'")),
            "{s}"
        );
        assert!(!s.contains("_rescue"), "关掉开关还有 _rescue：\n{s}");
        assert!(!s.contains("_va_wrap"), "关掉开关还有包装函数：\n{s}");
        assert!(!s.contains("va_code"), "关掉开关还有退出码变量：\n{s}");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
