//! 配置：~/.config/vibe-anchor/config.toml（可选）。
//! 所有字段都有可用的默认值；配置文件不存在时直接使用默认值。
//!
//! [default]
//! launcher = "claude"        # 默认启动器（PATH 上的命令）
//! resume = true              # 默认带 --continue 续跑最近对话（start --fresh 可关）
//! args = ["--dangerously-skip-permissions"]
//!
//! [tmux]
//! socket = "va"              # 独立 tmux server；"" = 用 default server
//! cols = 200                 # 锚定会话固定 200x50，PNG 渲染稳定，接管时按客户端尺寸
//! rows = 50
//! window = "default"         # 仅 default socket 时用于认领已有 session 的 window；"" = 关闭
//!
//! [limits]
//! max_per_dir = 20           # 单目录最多活会话数（0=不限）
//! max_sessions = 200         # 全局最多活会话数（0=不限；支持 100+ 会话）
//! dead_ttl_secs = 3600       # 已退出会话保留秒数（0=不按时间清理）
//! idle_ttl_secs = 0          # 空闲且 detached 会话保留秒数（0=不清理）
//! memory_mb = 0              # 托管 claude 进程 RSS 总和上限 MB（0=不限）
//!
//! [launch]
//! wrap_exit = true           # 启动器退出后包一层 _rescue：记录退出码+重开提示再退出
//! auto_compact_window = 150000 # Claude 家族注入 CLAUDE_CODE_AUTO_COMPACT_WINDOW（0=关闭）
//!
//! [update]
//! enabled = true             # 自动更新开关（默认开）：连 GitHub Releases 检测新版本
//! interval_hours = 24        # 两次自动检查的最小间隔小时数（0 = 关闭自动检查，仅手动 vc up）
//! auto_install = true        # 发现新版本时自动下载安装（false = 只提示，手动 vc up）
//!
//! [launchers]
//! # 名字 = PATH 上的命令，或绝对路径
//! cc-opencode = "cc-opencode"
//! cc-agent = "cc-agent"
//! cc-code = "cc-code"
//!
//! 自动更新的环境变量覆盖（优先级高于配置文件）：
//!   VIBE_ANCHOR_AUTO_UPDATE=0/off/false/no  关闭自动更新
//!   VIBE_ANCHOR_UPDATE_INTERVAL_HOURS=N     覆盖检查间隔

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub default: DefaultLaunch,
    pub tmux: TmuxConfig,
    pub launchers: BTreeMap<String, String>,
    /// 写进启动脚本的环境变量（[env] 表）
    pub env: HashMap<String, String>,
    /// 会话数量与内存管控（[limits] 表）
    pub limits: Limits,
    /// 启动脚本层兜底（[launch] 表）
    pub launch: LaunchLayer,
    /// 自动更新（[update] 表）
    pub update: UpdateConfig,
    /// 日志轮转（[logging] 表）
    pub logging: LoggingConfig,
}

/// `[logging]`：events.log 轮转阈值与保留份数。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LoggingConfig {
    /// events.log 单份大小上限（MB）；0 = 不按大小轮转
    pub events_log_mb: u64,
    /// 轮转后最多保留几份旧文件（events.log.1 .. events.log.N）；0 = 不保留旧份
    pub events_log_keep: usize,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        LoggingConfig {
            events_log_mb: 10,
            events_log_keep: 3,
        }
    }
}

/// `[update]`：自动更新开关。默认开启——连 GitHub Releases 检测新版本并自更新。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateConfig {
    /// 自动更新总开关（默认 true）；`VIBE_ANCHOR_AUTO_UPDATE=0` 可覆盖为关
    pub enabled: bool,
    /// 两次自动检查之间的最小间隔小时数（默认 24）；0 = 不做定时检查（仍可手动 vc up）
    pub interval_hours: u64,
    /// 发现新版本时直接下载安装（默认 true）；false = 只提示有新版本
    pub auto_install: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        UpdateConfig {
            enabled: true,
            interval_hours: 24,
            auto_install: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    /// 单个目录最多保留的活会话数（0 = 不限）；超过时 start 拒绝
    pub max_per_dir: usize,
    /// 全局最多保留的活会话数（0 = 不限）；超过时 start 拒绝
    pub max_sessions: usize,
    /// 已退出（dead）会话保留多少秒后自动清理（0 = 不按时间清理）
    pub dead_ttl_secs: i64,
    /// 空闲（idle 且 detached）会话保留多少秒后自动清理（0 = 不清理）
    pub idle_ttl_secs: i64,
    /// 所有托管 claude 进程 RSS 总和上限 MB（0 = 不限）；超过时 prune 清理最老的 idle 会话
    pub max_memory_mb: u64,
    /// 为 Claude 家族启动器注入 `CLAUDE_CODE_AUTO_COMPACT_WINDOW`（默认 150000）：
    /// 让 Claude Code 在上下文接近该 token 数时自动 compact，避免上下文一路涨到 300k~500k
    /// 导致每轮 cache_read 成本失控（本机实测 349 轮平均上下文 293k、cache_read 1.02 亿 tokens）。
    /// 0 = 关闭（不注入）；[env] 已显式设置该变量时不覆盖。
    pub auto_compact_window: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_per_dir: 20,
            max_sessions: 200,
            dead_ttl_secs: 3600,
            idle_ttl_secs: 0,
            max_memory_mb: 0,
            auto_compact_window: 150_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DefaultLaunch {
    pub launcher: String,
    /// 默认带 `--continue`：同目录锚定/重建时续跑最近一次 Claude 对话
    pub resume: bool,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TmuxConfig {
    pub socket: String,
    pub cols: u16,
    pub rows: u16,
    pub window: String,
}

/// `[launch]`：启动脚本层兜底开关。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LaunchLayer {
    /// 启动器 exec 之后包一层 `_rescue`：把退出码写进会话、打一行重开提示，
    /// 再以启动器的原退出码退出（pane 照旧变 dead，客户端由 v4 watchdog 救出）。
    /// 关掉恢复旧模板（`exec <launcher>` 直接结束）。
    pub wrap_exit: bool,
}

impl Default for LaunchLayer {
    fn default() -> Self {
        LaunchLayer { wrap_exit: true }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default: DefaultLaunch {
                launcher: "claude".into(),
                resume: true,
                args: vec!["--dangerously-skip-permissions".into()],
            },
            tmux: TmuxConfig {
                // 默认独立 tmux server：不与用户已有的 default server 混在一起，
                // 所有 va 命令都带 -L va；需要接管 default 时再改成 ""。
                socket: "va".into(),
                cols: 200,
                rows: 50,
                window: "default".into(),
            },
            launchers: BTreeMap::new(),
            env: HashMap::new(),
            limits: Limits::default(),
            launch: LaunchLayer::default(),
            update: UpdateConfig::default(),
            logging: LoggingConfig::default(),
        }
    }
}

impl Default for DefaultLaunch {
    fn default() -> Self {
        Config::default().default
    }
}

impl Default for TmuxConfig {
    fn default() -> Self {
        Config::default().tmux
    }
}

pub fn config_path() -> PathBuf {
    if let Ok(p) = std::env::var("VIBE_ANCHOR_CONFIG")
        && !p.trim().is_empty()
    {
        return PathBuf::from(p);
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(crate::util::home_dir()).join(".config"));
    base.join("vibe-anchor").join("config.toml")
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let path = config_path();
        let _ = path;
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                // 空文件 / 全注释也算合法
                toml::from_str(&text)
                    .map_err(|e| format!("配置文件解析失败 {}：{e}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("读取配置文件失败 {}：{e}", path.display())),
        }
    }

    /// 把 `--laser` / `@laser` 解析为启动器命令。
    /// 约定：`@别名` 查 [launchers]；`claude` / 内置 AI CLI（codex / opencode / gemini / …）/
    /// `cc-*` 包装器 / 含 `/` 的可执行路径直接作为 PATH 上的命令；
    /// 其他名字如果 [launchers] 里配了也走别名。
    pub fn resolve_launcher(&self, spec: &str) -> Result<Launcher, String> {
        let spec = spec.trim();
        if spec.is_empty() {
            return Err("启动器为空".into());
        }
        let (raw_name, rest_args) = split_launcher_spec(spec);
        let name = raw_name.strip_prefix('@').unwrap_or(&raw_name).to_string();
        if let Some(cmd) = self.launchers.get(&name) {
            return Ok(Launcher {
                name: name.clone(),
                command: cmd.clone(),
                base_args: rest_args,
            });
        }
        if !raw_name.starts_with('@')
            && (name == "claude"
                || is_builtin_ai_cli(&name)
                || name.starts_with("cc-")
                || name.contains('/'))
        {
            return Ok(Launcher {
                name: name.clone(),
                command: name.clone(),
                base_args: rest_args,
            });
        }
        Err(format!(
            "未知启动器 `{name}`：请用内置 AI CLI（{}）/ claude / cc-xxx 包装器（PATH 上的命令），或写成 @别名，或在 {} 的 [launchers] 里定义",
            BUILTIN_AI_CLIS.join(" / "),
            config_path().display()
        ))
    }
}

/// 内置支持的非 Claude AI 编程 CLI（直接敲名字即可当启动器；也可用 cc-* 包装器走自定义网关）。
/// 列表里是常见工具的命令名；实际存在与否由 `which` 决定。
pub const BUILTIN_AI_CLIS: &[&str] = &[
    "claude",
    "codex",
    "opencode",
    "gemini",
    "qwen",
    "aider",
    "cursor-agent",
    "amp",
    "droid",
    "goose",
    "crush",
    "kimi",
    "cline",
];

/// 名字是否是内置支持的 AI CLI 命令名。
pub fn is_builtin_ai_cli(name: &str) -> bool {
    BUILTIN_AI_CLIS.contains(&name)
}

/// 按启动器（命令名或 `cc-*` 包装器名）给出「续跑上一次对话」的参数序列。
/// - claude / cc-*（Claude Code 包装器）→ `["--continue"]`
/// - codex → `["resume", "--last"]`（codex 不接受 --continue；`resume --last` 续最近会话）
/// - opencode → `["--continue"]`（`-c/--continue` 继续上次会话）
/// - gemini → `["--resume"]`（gemini CLI 用 -r/--resume 续最近会话）
/// - 其他未知 CLI → 空（宁可不自动续跑，也不要传一个它会当未知参数报错的 flag）
pub fn resume_args_for(launcher_name: &str) -> &'static [&'static str] {
    let base = launcher_name
        .split('/')
        .next_back()
        .unwrap_or(launcher_name);
    let base = base.split_whitespace().next().unwrap_or(base);
    if base == "claude" || base.starts_with("cc-") {
        return &["--continue"];
    }
    match base {
        "codex" => &["resume", "--last"],
        "opencode" => &["--continue"],
        "gemini" => &["--resume"],
        _ => &[],
    }
}

#[derive(Debug, Clone)]
pub struct Launcher {
    /// 展示名（状态栏、列表里显示）
    pub name: String,
    /// 实际执行的命令
    pub command: String,
    /// 写死在 spec 里的附加参数（少见）
    pub base_args: Vec<String>,
}

/// "cc-opencode" -> ("cc-opencode", [])
/// "cc-opencode --foo" -> ("cc-opencode", ["--foo"])
fn split_launcher_spec(spec: &str) -> (String, Vec<String>) {
    let mut parts = spec.split_whitespace();
    let name = parts.next().unwrap_or_default().to_string();
    let args = parts.map(|s| s.to_string()).collect();
    (name, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_examples_config_parses() {
        // examples/config.toml 是文档里让用户复制走的样板，必须能被真实解析器接受，
        // 否则用户照抄就报「配置文件解析失败」。
        let text =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/config.toml"))
                .expect("examples/config.toml 应存在");
        let cfg: Config = toml::from_str(&text).expect("examples/config.toml 应能解析");
        // 样板里列出的值应与默认值一致（样板是「全部默认值」的说明，不是另一套配置）
        let d = Config::default();
        assert_eq!(cfg.limits.max_per_dir, d.limits.max_per_dir);
        assert_eq!(cfg.limits.max_sessions, d.limits.max_sessions);
        assert_eq!(cfg.limits.dead_ttl_secs, d.limits.dead_ttl_secs);
        assert_eq!(cfg.limits.idle_ttl_secs, d.limits.idle_ttl_secs);
        assert_eq!(cfg.limits.max_memory_mb, d.limits.max_memory_mb);
        assert_eq!(
            cfg.limits.auto_compact_window, d.limits.auto_compact_window,
            "examples/config.toml 的 auto_compact_window 应与默认值一致"
        );
        assert_eq!(
            cfg.update, d.update,
            "examples/config.toml 的 [update] 应与默认值一致"
        );
        assert_eq!(
            cfg.logging, d.logging,
            "examples/config.toml 的 [logging] 应与默认值一致"
        );
    }

    /// 自动更新默认开启：配置缺省 / 空 [update] 段都必须落到 enabled=true。
    #[test]
    fn update_defaults_on() {
        let d = UpdateConfig::default();
        assert!(d.enabled, "自动更新默认必须开启");
        assert_eq!(d.interval_hours, 24);
        assert!(d.auto_install);
        // 配置只写 interval 时 enabled 仍默认 true（serde(default) 逐字段填充）
        let cfg: Config = toml::from_str("[update]\ninterval_hours = 6\n").unwrap();
        assert!(cfg.update.enabled);
        assert_eq!(cfg.update.interval_hours, 6);
        // 显式关闭
        let cfg: Config = toml::from_str("[update]\nenabled = false\n").unwrap();
        assert!(!cfg.update.enabled);
        // 老配置文件没有 [update] 段也照样能解析、默认开启
        let cfg: Config = toml::from_str("[default]\nlauncher = \"claude\"\n").unwrap();
        assert!(cfg.update.enabled);
        assert_eq!(cfg.update, UpdateConfig::default());
    }

    #[test]
    fn default_launcher_resolves() {
        let cfg = Config::default();
        let l = cfg.resolve_launcher("claude").unwrap();
        assert_eq!(l.command, "claude");
        let l = cfg.resolve_launcher("cc-opencode").unwrap();
        assert_eq!(l.command, "cc-opencode");
        assert!(cfg.resolve_launcher("nonsense").is_err());
    }

    #[test]
    fn builtin_ai_clis_resolve() {
        let cfg = Config::default();
        for n in [
            "codex",
            "opencode",
            "gemini",
            "claude",
            "cc-opencode-001",
            "./x.sh",
        ] {
            assert!(cfg.resolve_launcher(n).is_ok(), "应接受启动器 {n}");
        }
        // 未知名字被拒绝，错误里列出可用 CLI
        let e = cfg.resolve_launcher("nonsense").unwrap_err();
        assert!(e.contains("codex"), "错误应提示可用 CLI：{e}");
        // @别名 仍优先于内置名单（用户可用别名覆盖）
        let mut cfg2 = Config::default();
        cfg2.launchers
            .insert("codex".into(), "/opt/my-codex".into());
        assert_eq!(
            cfg2.resolve_launcher("codex").unwrap().command,
            "/opt/my-codex"
        );
        assert!(!cfg2.resolve_launcher("@codex").is_err());
        // 续跑参数按启动器映射
        assert_eq!(resume_args_for("claude"), &["--continue"]);
        assert_eq!(resume_args_for("cc-opencode-001"), &["--continue"]);
        assert_eq!(resume_args_for("codex"), &["resume", "--last"]);
        assert_eq!(resume_args_for("opencode"), &["--continue"]);
        assert_eq!(resume_args_for("gemini"), &["--resume"]);
        assert!(resume_args_for("some-unknown-cli").is_empty());
        // 路径形式也能识别 basename
        assert_eq!(
            resume_args_for("/usr/local/bin/codex"),
            &["resume", "--last"]
        );
    }

    #[test]
    fn alias_resolves() {
        let mut cfg = Config::default();
        cfg.launchers.insert("fast".into(), "cc-opencode".into());
        let l = cfg.resolve_launcher("@fast").unwrap();
        assert_eq!(l.command, "cc-opencode");
        assert_eq!(l.name, "fast");
    }
}
