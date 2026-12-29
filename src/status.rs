//! 会话状态识别：完全基于 tmux 捕获的屏幕文本 + tmux 元数据，不依赖 Claude 内部协议。

use crate::tmux::PaneInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Working,
    /// API 瞬时故障自动重试中（503 / retrying in Ns / attempt N/M / Retrying…）：
    /// 不是真正的干活，也不是用户可以回答的等待——watchdog/keep 不应灌续跑指令。
    Retrying,
    Idle,
    Waiting,
    Dead,
    Unknown,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Working => "working",
            State::Retrying => "retrying",
            State::Idle => "idle",
            State::Waiting => "waiting",
            State::Dead => "dead",
            State::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Status {
    pub state: State,
    pub detail: String,
    pub mode: String,
    pub idle_since: Option<i64>,
    pub status_line: String,
}

/// 判断屏幕是否处于「API 瞬时故障自动重试」状态（Claude Code 自己正在倒计时重试）。
///
/// 只看屏幕底部的**活跃状态区**（输入框分隔线以上的最后 3 行非空行），不能扫整屏历史：
/// 旧输出/工具日志里提过 "retrying" 的一次性文本不能把 idle 会话误判成重试；
/// 活跃行还必须以 UI 状态符号或明确的 API 错误措辞开头（普通日志行不算）。
/// 活跃行形态：
/// - `✻ 503 Service temporarily unavailable · retrying in 28s · attempt 39/100`
/// - `∷ Goal still active · the API was unavailable or the connection dropped · retrying in 15 min (3/3) · send a message to retry now`
/// - `∷ API Error: 503 Service temporarily unavailable. ...`（与 retrying 行同现）
/// - 中文 `API 错误，正在重试 (3/10)`
/// 注意：`Goal paused after 3 automatic retries ... send a message to continue` 是**已停止重试**
/// 的 idle 态，不是 retrying（由 paused 检查挡掉）。
pub fn retry_detail(tail: &str) -> Option<String> {
    // 活跃状态区：跳过输入框/分隔线/底部状态栏，从底部往上取最后 3 行正文
    let all: Vec<&str> = tail
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let mut region: Vec<&str> = Vec::new();
    for l in all.iter().rev() {
        let is_sep = l
            .chars()
            .filter(|c| *c == '─' || *c == '-' || *c == '━')
            .count()
            >= 10
            && l.chars()
                .all(|c| c == '─' || c == '-' || c == '━' || c.is_whitespace());
        let is_input = l.starts_with('❯') || l.starts_with('›');
        let is_statusbar = l.contains("⏵⏵")
            || l.contains("shift+tab")
            || l.contains("bypass permissions")
            || l.contains("esc to interrupt");
        if is_sep || is_input || is_statusbar {
            continue;
        }
        region.push(l);
        if region.len() >= 3 {
            break;
        }
    }
    let clean_of = |l: &str| -> String {
        l.trim_start_matches(['✻', '✽', '✳', '∗', '●', '·', '∷', '⚠', ' '])
            .trim()
            .to_string()
    };
    let hit = region.iter().find(|l| {
        let low = l.to_lowercase();
        // 已停止重试的 paused 提示不是 retrying
        if low.contains("goal paused") || low.contains("send a message to continue") {
            return false;
        }
        let c = clean_of(l);
        let clow = c.to_lowercase();
        // 行首必须是 UI 状态符号（保留在原始 l 上）或明确的 API 错误/重试措辞
        let ui_marked = l
            .chars()
            .next()
            .map(|ch| "✻✽✳∗●·∷⚠".contains(ch))
            .unwrap_or(false);
        let starts_err = [
            "retrying",
            "api error",
            "api 错误",
            "503 ",
            "502 ",
            "529 ",
            "overloaded",
            "rate limit",
            "正在重试",
            "请求失败",
            "service temporarily unavailable",
            "upstream request failed",
        ]
        .iter()
        .any(|p| clow.starts_with(p));
        if !ui_marked && !starts_err {
            return false;
        }
        let countdown =
            clow.contains("retrying in") || clow.contains("正在重试") || clow.contains("重新尝试");
        let progress = clow.contains("attempt ")
            || clow.contains("automatic retries")
            || clow.contains("/100")
            || clow.contains("/10)")
            || clow.contains("(1/")
            || clow.contains("(2/")
            || clow.contains("(3/");
        let api_err = clow.contains("api error")
            || clow.contains("service temporarily unavailable")
            || clow.contains("upstream request failed")
            || clow.contains("overloaded");
        (countdown && (progress || api_err || clow.contains("retrying in")))
            || (api_err && clow.contains("retry"))
    })?;
    let clean: String = clean_of(hit)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some(format!(
        "API 重试中（{}）",
        clean.chars().take(70).collect::<String>()
    ))
}

/// 屏幕是否像 Codex CLI TUI（标志：Ask Codex / /model to change / gpt-* 状态行 / "Codex" 标题）。
pub fn is_codex_screen(tail: &str) -> bool {
    let low = tail.to_lowercase();
    low.contains("ask codex")
        || low.contains("/model to change")
        || low.contains("openai codex")
        || low.contains("? for shortcuts")
        || (low.contains("codex") && (low.contains("esc to ") || low.contains("working")))
}

/// Codex 底部状态行特征：`gpt-<ver>-<name> high · /path` / `codex` 字样。
pub fn looks_like_codex_footer(tail: &str) -> bool {
    let low = tail.to_lowercase();
    low.contains("gpt-") && low.contains(" · /") || low.contains("codex")
}

/// 屏幕是否像 OpenCode TUI（标志：Ask anything / opencode 状态行 / tab agents / ctrl+p commands）。
pub fn is_opencode_screen(tail: &str) -> bool {
    let low = tail.to_lowercase();
    low.contains("ask anything")
        || low.contains("tab agents")
        || low.contains("ctrl+p commands")
        || low.contains("opencode")
}

/// 判断屏幕是否处于「等人操作」的确认界面。
fn matches_waiting(low: &str) -> bool {
    const PATTERNS: &[&str] = &[
        "do you want to proceed",
        "enter to confirm",
        "yes, and don't ask again",
        "no, and tell claude what to do differently",
        "press enter to",
        "allow this tool",
        "allow once",
        "allow always",
        "do you want to make this edit",
        "do you want to create",
        "do you want to allow",
        "esc to cancel · tab to",
        "esc to cancel · enter to",
        // Codex CLI 权限/信任确认
        "do you trust the contents of this directory",
        "press enter to continue",
        "yes, continue",
        "would you like to",
        "approval requested",
        "waiting for approval",
        // OpenCode 权限确认
        "permission required",
        "allow once",
        "allow always",
    ];
    PATTERNS.iter().any(|p| low.contains(p))
}

/// 从屏幕文本推断状态。`screen` 是 `tmux capture-pane -p` 的输出。
pub fn classify(pane: &PaneInfo, screen: &str) -> Status {
    let mode = if pane.va_mode.is_empty() {
        "auto".to_string()
    } else {
        pane.va_mode.clone()
    };
    let tail: String = screen
        .lines()
        .filter(|l| !l.trim().is_empty())
        .rev()
        .take(14)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    let low = tail.to_lowercase();

    let status_line = screen
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| {
            l.contains('|') && (l.contains("cc-") || l.contains("claude") || l.contains(" | "))
        })
        .unwrap_or("")
        .to_string();

    if pane.pane_dead {
        // 有 `_rescue` 写下的 @va_launcher_exit 时优先用它：tmux 的 pane_dead_status
        // 只有 0..255 且不区分「正常 /exit」和「崩溃」，而 tombstone 是最权威的死因。
        let detail = if let Some(c) = pane.va_launcher_exit {
            if c == 0 {
                "启动器正常退出（/exit）· vc reopen 可重开".into()
            } else {
                format!("启动器异常退出（退出码 {c}）· vc reopen 可重开")
            }
        } else {
            match pane.dead_status {
                Some(c) => format!("进程已退出（退出码 {c}）"),
                None => "进程已退出".into(),
            }
        };
        return Status {
            state: State::Dead,
            detail,
            mode,
            idle_since: Some(pane.activity),
            status_line,
        };
    }

    // API 自动重试：必须在 working 之前判断（屏幕底部同样会有 esc to interrupt）
    if let Some(detail) = retry_detail(&tail) {
        return Status {
            state: State::Retrying,
            detail,
            mode,
            idle_since: None,
            status_line,
        };
    }

    if low.contains("esc to interrupt") {
        let detail = if low.contains("/goal active") {
            "/goal 运行中".into()
        } else if low.contains("ask codex") || low.contains("codex") {
            "运行中（Codex）".into()
        } else if low.contains("opencode") {
            "运行中（OpenCode）".into()
        } else {
            "运行中".into()
        };
        return Status {
            state: State::Working,
            detail,
            mode,
            idle_since: None,
            status_line,
        };
    }
    // Codex TUI 进行中：底部 hint 出现 `esc to cancel · esc to queue`（Codex 独有）或
    // 状态行 "Working" + Codex 特征（gpt-* 模型行 / codex 字样）。
    // 注意：Claude 的 waiting 弹窗也有 `esc to cancel · tab to`，所以这里只认 Codex 专属组合。
    let codex_like = is_codex_screen(&tail) || looks_like_codex_footer(&tail);
    if codex_like
        && (low.contains("esc to queue")
            || low.contains("esc to cancel · esc to queue")
            || (low.contains("working") && (low.contains("thinking") || low.contains("›"))))
    {
        return Status {
            state: State::Working,
            detail: "运行中（Codex）".into(),
            mode,
            idle_since: None,
            status_line,
        };
    }
    // OpenCode 进行中：底部 hint 含 "esc interrupt" / "ctrl+c interrupt" / 状态 "Working"
    if is_opencode_screen(&tail)
        && (low.contains("esc interrupt")
            || low.contains("ctrl+c interrupt")
            || low.contains("esc to interrupt"))
    {
        return Status {
            state: State::Working,
            detail: "运行中（OpenCode）".into(),
            mode,
            idle_since: None,
            status_line,
        };
    }

    if matches_waiting(&low) {
        return Status {
            state: State::Waiting,
            detail: "等待确认".into(),
            mode,
            idle_since: Some(pane.activity.max(pane.va_hook_at)),
            status_line,
        };
    }

    // 空闲：Claude Code 的输入框/底部提示还在
    if low.contains("bypass permissions") || low.contains("shift+tab") || tail.contains('❯') {
        let last = pane.activity.max(pane.va_hook_at);
        return Status {
            state: State::Idle,
            detail: "等待指令".into(),
            mode,
            idle_since: Some(last),
            status_line,
        };
    }
    // Codex TUI 空闲：「› Ask Codex to do anything」输入框 + 底部模型/目录状态行
    if is_codex_screen(&tail)
        && (low.contains("ask codex to do anything")
            || low.contains("? for shortcuts")
            || (tail.contains('›') && low.contains("/model to change")))
    {
        let last = pane.activity.max(pane.va_hook_at);
        return Status {
            state: State::Idle,
            detail: "等待指令（Codex）".into(),
            mode,
            idle_since: Some(last),
            status_line,
        };
    }
    // OpenCode 空闲：「Ask anything」输入框 / 底部 hint（tab agents 等）
    if is_opencode_screen(&tail)
        && (low.contains("ask anything")
            || low.contains("tab agents")
            || low.contains("ctrl+p commands"))
    {
        let last = pane.activity.max(pane.va_hook_at);
        return Status {
            state: State::Idle,
            detail: "等待指令（OpenCode）".into(),
            mode,
            idle_since: Some(last),
            status_line,
        };
    }

    Status {
        state: State::Unknown,
        detail: String::new(),
        mode,
        idle_since: Some(pane.activity),
        status_line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane() -> PaneInfo {
        PaneInfo {
            session: "va-x".into(),
            activity: 1000,
            ..Default::default()
        }
    }

    #[test]
    fn working() {
        let s = "some output\n  ⏵⏵ bypass permissions on · esc to interrupt\n";
        assert_eq!(classify(&pane(), s).state, State::Working);
    }

    #[test]
    fn idle() {
        let s = "❯ \n────────────────────\n  ⏵⏵ bypass permissions on (shift+tab to cycle)\n";
        let st = classify(&pane(), s);
        assert_eq!(st.state, State::Idle);
        assert_eq!(st.idle_since, Some(1000));
    }

    #[test]
    fn waiting() {
        let s = "Do you want to proceed?\n❯ 1. Yes\n  2. No\n";
        assert_eq!(classify(&pane(), s).state, State::Waiting);
    }

    #[test]
    fn dead() {
        let mut p = pane();
        p.pane_dead = true;
        p.dead_status = Some(1);
        let st = classify(&p, "");
        assert_eq!(st.state, State::Dead);
        assert!(st.detail.contains('1'));
    }

    #[test]
    fn dead_uses_rescue_tombstone() {
        // `_rescue` 写下 @va_launcher_exit 后：dead 的 detail 变成人类可读的死因，
        // 并明确指出重开入口（`vc l` 里直接能看到）。
        let mut p = pane();
        p.pane_dead = true;
        p.dead_status = Some(0);
        p.va_launcher_exit = Some(0);
        p.va_launcher_rescued = true;
        let st = classify(&p, "");
        assert_eq!(st.state, State::Dead);
        assert!(st.detail.contains("/exit"), "{}", st.detail);
        assert!(st.detail.contains("vc reopen"), "{}", st.detail);
        // 非零退出码：异常退出也带原因与重开入口
        let mut q = pane();
        q.pane_dead = true;
        q.dead_status = Some(7);
        q.va_launcher_exit = Some(7);
        let st2 = classify(&q, "");
        assert!(
            st2.detail.contains('7') && st2.detail.contains("异常"),
            "{}",
            st2.detail
        );
    }

    #[test]
    fn codex_and_opencode_states() {
        // Codex 空闲：真实探针屏幕（信任目录确认后的主界面）
        let codex_idle = "⚠ MCP startup incomplete (failed: codex_apps)\n\n› Ask Codex to do anything\n\n  gpt-5.6-luna high · /tmp/va-cx-dir\n";
        let st = classify(&pane(), codex_idle);
        assert_eq!(st.state, State::Idle, "{st:?}");
        assert!(st.detail.contains("Codex"), "{}", st.detail);
        // Codex 首屏（loading / model to change）
        let codex_boot = "│ >_ OpenAI Codex (v0.153.4) │\n│ model: loading /model to change │\n› Ask Codex to do anything\n  ? for shortcuts\n";
        assert_eq!(classify(&pane(), codex_boot).state, State::Idle);
        // Codex 信任目录确认弹窗 → waiting
        let codex_trust = "Do you trust the contents of this directory? Working with untrusted contents comes with higher risk of prompt injection.\n› 1. Yes, continue\n  2. No, quit\nPress enter to continue\n";
        assert_eq!(classify(&pane(), codex_trust).state, State::Waiting);
        // Codex 进行中（底部 hint esc to cancel / Working）
        let codex_working = "• Thinking about the request\n  Working\n  esc to cancel · esc to queue\n  gpt-5.6-luna high · /tmp/va-cx-dir\n";
        assert_eq!(classify(&pane(), codex_working).state, State::Working);
        // OpenCode 空闲
        let oc_idle = "  Ask anything...\n\n  tab agents  ctrl+p commands\n";
        let st2 = classify(&pane(), oc_idle);
        assert_eq!(st2.state, State::Idle, "{st2:?}");
        assert!(st2.detail.contains("OpenCode"));
        // OpenCode 进行中
        let oc_working = "  ⠋ Thinking...\n  esc interrupt\n  tab agents  ctrl+p commands\n";
        assert_eq!(classify(&pane(), oc_working).state, State::Working);
        // 普通文本（含 opencode 字样但非 TUI）不误判为 idle
        let junk = "this is just a log line mentioning opencode\nand another line\n";
        assert_ne!(classify(&pane(), junk).state, State::Idle);
        // Codex 的 esc to interrupt 通用路径也认
        let codex_esc = "some output\n  Ask Codex · esc to interrupt\n";
        assert_eq!(classify(&pane(), codex_esc).state, State::Working);
    }

    #[test]
    fn retrying_detected() {
        // 真实屏幕：503 + retrying in + attempt，且底部带 esc to interrupt
        let s = "  ● 正在处理…\n✻ 503 Service temporarily unavailable · retrying in 28s · attempt 39/100\n\
                  ⏵⏵ bypass permissions on (shift+tab to cycle) · esc to interrupt\n";
        let st = classify(&pane(), s);
        assert_eq!(st.state, State::Retrying, "503 重试应优先于 working");
        assert!(
            st.detail.contains("503"),
            "detail 应包含重试行：{}",
            st.detail
        );
        assert_eq!(st.state.label(), "retrying");
        // 中文重试
        let s2 = "API 错误，正在重试 (3/10)\nesc to interrupt\n";
        assert_eq!(classify(&pane(), s2).state, State::Retrying);
        // attempt N/M 形态
        let s3 = "Retrying in 4s (attempt 58/100)\n";
        assert_eq!(classify(&pane(), s3).state, State::Retrying);
        // 正常 working 不误判
        let ok = "● 读取文件\n  ⏵⏵ bypass permissions on · esc to interrupt\n";
        assert_eq!(classify(&pane(), ok).state, State::Working);
        // 普通 idle 不误判
        let idle = "❯ \n  ⏵⏵ bypass permissions on (shift+tab to cycle)\n";
        assert_eq!(classify(&pane(), idle).state, State::Idle);
        // 「Goal paused after 3 automatic retries · send a message to continue」= 已停止重试的 idle，不是 retrying
        let paused = "∷ API Error: 503 Service temporarily unavailable. This is a server-side issue.\n\n\
∷ Goal paused after 3 automatic retries · the API was unavailable or the connection dropped · send a message to continue\n\
────────\n❯ \n  ⏵⏵ bypass permissions on (shift+tab to cycle) · ◎ /goal paused\n";
        assert_eq!(
            classify(&pane(), paused).state,
            State::Idle,
            "paused 不能误判为 retrying"
        );
        // 「Goal still active · retrying in 15 min (3/3) · send a message to retry now」= 正在重试
        let active = "∷ API Error: 502 Upstream request failed.\n\n\
∷ Goal still active · the API was unavailable or the connection dropped · retrying in 15 min (3/3) · send a message to retry now\n────────\n❯ \n  ⏵⏵ bypass permissions on (shift+tab to cycle)\n";
        assert_eq!(classify(&pane(), active).state, State::Retrying);
        assert!(
            classify(&pane(), active)
                .detail
                .contains("Goal still active")
        );
        // 历史输出里提到过 retrying（旧正文）但当前 idle：不能误判（只扫底部活跃区）
        let mut historical = String::new();
        for i in 0..20 {
            historical.push_str(&format!(
                "旧日志行 {i}: curl retrying in 3s attempt 1/3 处理说明\n"
            ));
        }
        historical.push_str("────────\n❯ \n  ⏵⏵ bypass permissions on (shift+tab to cycle)\n");
        assert_eq!(classify(&pane(), &historical).state, State::Idle);
        assert_ne!(classify(&pane(), &historical).state, State::Retrying);
        // 单独的 API Error 行但已 idle（没有 retrying 倒计时）也不误判
        let err_idle = "∷ API Error: 503 Service temporarily unavailable. This is a server-side issue.\n────────\n❯ \n  ⏵⏵ bypass permissions on (shift+tab to cycle)\n";
        assert_eq!(classify(&pane(), err_idle).state, State::Idle);
    }
}
