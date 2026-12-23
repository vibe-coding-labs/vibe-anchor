//! 命令行定义（clap derive）。

use clap::{Args, Parser, Subcommand};

#[derive(Parser, Debug, Clone)]
#[command(
    name = "vibe-anchor",
    version,
    about = "把 Claude Code 会话锚在 tmux 里——SSH 断了照常 7x24 跑，随时列出、接管、交还",
    long_about = "vibe-anchor 管理「锚定」在 tmux 中的 Claude Code 会话。\n\n\
约定：\n  • 隔离键是目录的绝对路径（同一目录只允许一个锚定会话，除非 --force）。\n  • 启动器直接用你 PATH 上的命令：claude、cc-opencode、cc-agent、cc-code…\n  • 会话名形如 va-<目录名>-<hash8>，断开终端不影响运行。\n  • 在 Claude Code 子会话里用 `va` 时会自动进入交互 TUI（见 `va install --shell-hook`）。"
)]
pub struct Cli {
    /// 输出 JSON（适合脚本；交互模式本身不可用）
    #[arg(long, global = true)]
    pub json: bool,

    /// 在终端里打开交互 TUI（列出会话、回车进入、接管开关等）
    #[arg(short = 't', long, global = true)]
    pub tui: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug, Clone)]
pub enum Command {
    /// 列出所有锚定会话及其状态（状态基于终端捕获 + hook 事件）
    List(ListArgs),
    /// 启动一个新锚定会话（或用 --resume/--continue 续跑该目录最近的 Claude 会话）
    Start(StartArgs),
    /// 接管 / 进入某个会话：自动切到「人工接管」hold，退出后可选交还自动
    Attach(AttachArgs),
    /// 把会话切回自动模式（交给外部驱动/继续无人值守）
    Release(ReleaseArgs),
    /// 向会话发送文本（自动回车；默认短延迟）
    Send(SendArgs),
    /// 查看会话最近 N 行输出（不进入）
    Capture(CaptureArgs),
    /// 把会话当前屏幕渲染成 PNG 并打印路径
    Anchor(AnchorArgs),
    /// 先发 /compact 压缩会话，再在空闲时发任务文本
    Run(RunArgs),
    /// 让已退出/僵死的会话在本目录重新拉起（同目录 key 不变）
    Restart(RestartArgs),
    /// 关闭并移除某个锚定会话
    Kill(KillArgs),
    /// 确保每个有 registry 记录的目录都有会话活着（systemd timer 调用；幂等）
    Ensure(EnsureArgs),
    /// 重命名会话（只改展示，不改目录 key）
    Rename(RenameArgs),
    /// 安装别名（va → 当前程序）、shell hook、systemd ensure timer
    Install(InstallArgs),
    /// 把某目录的会话做成「开机自动 detached attach」systemd unit（进程重启后仍在 Tmux）
    Autostart(AutostartArgs),
    /// 查看重启后的现场：registry 中记录 vs tmux 中实际存活
    Recover,
    /// 环境体检：tmux、claude、快捷启动器、systemd linger、pyte 等
    Doctor,
    /// 打印当前生效的配置路径与内容
    Config,
}

#[derive(Args, Debug, Clone)]
pub struct ListArgs {
    /// 包含所有 tmux session（默认只显示 vibe-anchor 托管的 va-*）
    #[arg(long)]
    pub all: bool,
    /// 显示管道友好的 TSV
    #[arg(long)]
    pub plain: bool,
}

#[derive(Args, Debug, Clone)]
pub struct StartArgs {
    /// 隔离 key：目录（默认当前目录）
    #[arg(long, short, default_value = ".")]
    pub dir: String,
    /// 启动器：claude / cc-opencode / cc-agent / cc-code …（默认取配置）
    #[arg(long, short)]
    pub launcher: Option<String>,
    /// 追加给启动器的原始参数（可多次）
    #[arg(long = "arg", allow_hyphen_values = true)]
    pub extra_args: Vec<String>,
    /// 续跑该目录最近一次 Claude 会话（默认已开 resume=true；显式传这个参数也没问题）
    #[arg(long, short)]
    pub resume: bool,
    /// 不续跑，开全新会话（临时取消默认的 --continue）
    #[arg(long)]
    pub fresh: bool,
    /// 续跑指定 session id（claude --resume <id>）
    #[arg(long)]
    pub resume_id: Option<String>,
    /// 不自动 attach（只启动后台）
    #[arg(long)]
    pub no_attach: bool,
    /// 启动后直接由人工接管（mode=hold）
    #[arg(long)]
    pub hold: bool,
    /// 同目录已有会话时强制新建第二个（默认拒绝，除非 --replace）
    #[arg(long)]
    pub force: bool,
    /// 同目录已有休眠/已退出会话时先替换掉（默认复用）
    #[arg(long)]
    pub replace: bool,
    /// 启动前先在 shell 里执行的命令（例如 export 模型）
    #[arg(long = "env", value_name = "K=V", allow_hyphen_values = true)]
    pub envs: Vec<String>,
    /// 覆盖会话名（高级用法）
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct AttachArgs {
    /// 会话名 / 目录绝对路径 / 唯一子串
    pub target: String,
    /// 进入后不切换 mode（默认进入即 hold）
    #[arg(long)]
    pub no_hold: bool,
    /// 退出时直接交还 auto（默认记住进入前的模式）
    #[arg(long)]
    pub release_on_exit: bool,
    /// 不 exec 进 tmux，而是安装 detached attach 服务（给 systemd 用）
    #[arg(long, hide = true)]
    pub no_switch: bool,
    /// 只打印将执行的命令，不做任何事
    #[arg(long)]
    pub dry_run: bool,
    /// 在 tmux 里就以 switch-client 进入
    #[arg(long)]
    pub switch: bool,
}

#[derive(Args, Debug, Clone)]
pub struct ReleaseArgs {
    pub target: String,
}

#[derive(Args, Debug, Clone)]
pub struct SendArgs {
    pub target: String,
    /// 文本；后续所有位置参数都按空格拼接
    #[arg(required = true)]
    pub text: Vec<String>,
    /// 不自动回车
    #[arg(long)]
    pub no_enter: bool,
    /// 回车前的等待秒数
    #[arg(long, default_value_t = 0.15)]
    pub delay: f64,
}

#[derive(Args, Debug, Clone)]
pub struct CaptureArgs {
    pub target: String,
    /// 截取末尾 N 行
    #[arg(long, short, default_value_t = 40)]
    pub lines: usize,
}

#[derive(Args, Debug, Clone)]
pub struct AnchorArgs {
    /// 会话名 / 目录 / 子串；省略则渲染全部托管会话
    pub target: Option<String>,
    /// 输出目录（默认 ~/.local/state/vibe-anchor/outputs）
    #[arg(long)]
    pub out: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct RunArgs {
    pub target: String,
    /// 任务文本（以 - 开头的文本请写在 `--` 之后）
    #[arg(required = true)]
    pub text: Vec<String>,
    /// 发任务前先 /compact
    #[arg(long, default_value_t = false)]
    pub compact: bool,
    /// 等待空闲的最长秒数（默认 120）
    #[arg(long, default_value_t = 120)]
    pub wait: u64,
    /// 等待空闲前先按 Esc 打断正在跑的回合
    #[arg(long)]
    pub interrupt: bool,
}

#[derive(Args, Debug, Clone)]
pub struct RestartArgs {
    /// 会话名 / 目录 / 子串
    pub target: String,
}

#[derive(Args, Debug, Clone)]
pub struct KillArgs {
    /// 会话名 / 目录 / 子串
    pub target: String,
    /// 不询问
    #[arg(long, short)]
    pub yes: bool,
}

#[derive(Args, Debug, Clone)]
pub struct EnsureArgs {
    /// 只检查并打印，不启动
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub struct RenameArgs {
    pub target: String,
    pub new_name: String,
}

#[derive(Args, Debug, Clone)]
pub struct InstallArgs {
    /// 在 ~/.local/bin 建 va / vibe-anchor 软链
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    pub link_aliases: bool,
    /// 追加 ~/.bashrc hook（Claude 子会话里 `va` 自动进 TUI）
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    pub shell_hook: bool,
    /// 安装并启用 systemd user ensure.timer
    #[arg(long)]
    pub systemd: bool,
}

#[derive(Args, Debug, Clone)]
pub struct AutostartArgs {
    pub target: String,
}
