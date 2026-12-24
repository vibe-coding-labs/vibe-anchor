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
//! [launchers]
//! # 名字 = PATH 上的命令，或绝对路径
//! cc-opencode = "cc-opencode"
//! cc-agent = "cc-agent"
//! cc-code = "cc-code"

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
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_per_dir: 20,
            max_sessions: 200,
            dead_ttl_secs: 3600,
            idle_ttl_secs: 0,
            max_memory_mb: 0,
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
    if let Ok(p) = std::env::var("VIBE_ANCHOR_CONFIG") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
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
    /// 约定：`@别名` 查 [launchers]；`cc-*` / `claude` 直接作为 PATH 上的命令；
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
            && (name == "claude" || name.starts_with("cc-") || name.contains('/'))
        {
            return Ok(Launcher {
                name: name.clone(),
                command: name.clone(),
                base_args: rest_args,
            });
        }
        Err(format!(
            "未知启动器 `{name}`：请用 claude / cc-xxx（PATH 上的命令），或写成 @别名，或在 {} 的 [launchers] 里定义",
            config_path().display()
        ))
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
    fn default_launcher_resolves() {
        let cfg = Config::default();
        let l = cfg.resolve_launcher("claude").unwrap();
        assert_eq!(l.command, "claude");
        let l = cfg.resolve_launcher("cc-opencode").unwrap();
        assert_eq!(l.command, "cc-opencode");
        assert!(cfg.resolve_launcher("nonsense").is_err());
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
