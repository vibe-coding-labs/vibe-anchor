//! 会话状态识别：完全基于 tmux 捕获的屏幕文本 + tmux 元数据，不依赖 Claude 内部协议。

use crate::tmux::PaneInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Working,
    Idle,
    Waiting,
    Dead,
    Unknown,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Working => "working",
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
        let detail = match pane.dead_status {
            Some(c) => format!("进程已退出（退出码 {c}）"),
            None => "进程已退出".into(),
        };
        return Status {
            state: State::Dead,
            detail,
            mode,
            idle_since: Some(pane.activity),
            status_line,
        };
    }

    if low.contains("esc to interrupt") {
        let detail = if low.contains("/goal active") {
            "/goal 运行中".into()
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
}
