//! 命令行定义（clap derive）。

use clap::{Args, CommandFactory, Parser, Subcommand};

/// 快捷命令名（argv0）到子命令的映射：`vck` → `k`、`vcl` → `l` 等。
/// 安装脚本会把这些名字软链到同一个可执行文件；运行期按自身 basename 自动补上子命令。
///
/// `vcs` 曾是 send（发送文本）的快捷名，现改为 switch（原地换启动脚本）：
/// `vcs <脚本>` = `vc switch <脚本>`，开始一个会话时最常做的「切到别的 cc-* 再继承同一对话」。
/// 发送文本仍可用 `vc s` / `vibe-anchor send`（短别名 + 全名，两条路都在）。
pub fn shortcut_subcommand(prog: &str) -> Option<&'static str> {
    let base = prog.rsplit('/').next().unwrap_or(prog);
    let base = base.strip_suffix(".exe").unwrap_or(base);
    match base {
        "vcl" => Some("l"),
        "vck" => Some("k"),
        "vca" => Some("a"),
        "vcn" => Some("n"),
        "vcr" => Some("r"),
        "vcd" => Some("d"),
        "vcs" => Some("switch"),
        "vcg" => Some("g"),
        "vcp" => Some("p"),
        "vcc" => Some("c"),
        "vce" => Some("events"),
        _ => None,
    }
}

/// 所有快捷命令名（安装软链 / 补全注册共用）。
pub const SHORTCUT_NAMES: &[&str] = &[
    "vcl", "vck", "vca", "vcn", "vcr", "vcd", "vcs", "vcg", "vcp", "vcc", "vce",
];

/// 若 argv0 是快捷命令名，在 argv 开头（prog 之后）插入对应子命令。
/// 例如 `vck va-a-1 va-b-2` → `[vck, k, va-a-1, va-b-2]`。
pub fn apply_shortcut(args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    if args.is_empty() {
        return args;
    }
    let prog = args[0].to_string_lossy();
    let Some(sub) = shortcut_subcommand(&prog) else {
        return args;
    };
    let mut out = Vec::with_capacity(args.len() + 1);
    out.push(args[0].clone());
    // 用户可能显式写了子命令（vck -- k ... 极少见）——快捷名语义始终先补子命令。
    out.push(std::ffi::OsString::from(sub));
    out.extend(args.into_iter().skip(1));
    out
}

/// 把「裸目标」重写为隐式 `attach <目标>`：
///   只需第一个位置参数不是已知子命令/别名/选项时才重写，
///   所以 `vc va-foo-2`、`vc vibe-anchor-2`、`vc 2`、`vc <session-id前缀>` 都等价于 `vc a <...>`。
pub fn normalize_argv(args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let lossy: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match implicit_attach_index(&lossy) {
        Some(idx) => {
            let mut out = args;
            out.insert(idx, std::ffi::OsString::from("attach"));
            out
        }
        None => args,
    }
}

/// 返回需要插入 `attach` 的位置（argv 下标）；无需重写返回 None。
pub(crate) fn implicit_attach_index(args: &[String]) -> Option<usize> {
    if args.is_empty() {
        return None;
    }
    let mut subs: Vec<String> = Vec::new();
    for sc in Cli::command().get_subcommands() {
        subs.push(sc.get_name().to_string());
        subs.extend(sc.get_all_aliases().map(|s| s.to_string()));
    }
    subs.push("help".into());
    for (i, a) in args.iter().enumerate().skip(1) {
        if a == "--" {
            return None;
        }
        if a.starts_with('-') {
            // 顶层全局选项（--json / -t --tui / -h --help / -V --version）都留在原位；
            // help/version 出现时绝不重写，避免把 `vc --help foo` 变成 attach。
            if matches!(a.as_str(), "-h" | "--help" | "-V" | "--version") {
                return None;
            }
            continue;
        }
        if subs.iter().any(|s| s == a) {
            return None;
        }
        return Some(i);
    }
    None
}

#[derive(Parser, Debug, Clone)]
#[command(
    name = "vibe-anchor",
    version,
    about = "把 Claude Code 会话锚在 tmux 里——SSH 断了照常 7x24 跑，随时列出、接管、交还",
    long_about = "vibe-anchor 管理「锚定」在 tmux 中的 Claude Code 会话。\n\n\
日常流程：\n  vibe-anchor new cc-opencode     # 在当前目录用 cc-opencode 起会话并进入\n  Ctrl-b d 离开（会话继续在后台跑，mode 自动恢复）\n  vibe-anchor                    # 当前目录只绑定了 1 个会话时直接接管；否则进 TUI\n  vibe-anchor list                # 当前目录绑定的会话（--all 全部）\n  vibe-anchor attach <目标>       # 人类接管（进入即 hold，离开恢复）；或直接 vibe-anchor attach 当前目录\n  vibe-anchor <目标>              # 同上，裸目标简写（等价 attach；vc va-foo-2 / vc vibe-anchor-2 / vc 2 / vc <session-id前缀> / vc 目录）\n  vibe-anchor prompt <文本>       # 不动终端，直接在当前目录的会话里投一句话\n  vibe-anchor reconcile           # 目录改名后认领会话、报告孤儿会话（自动在每次命令前执行）\n\n约定：\n  • 隔离键是目录的绝对路径（同一目录只允许一个锚定会话，除非 --force）。\n  • 启动器直接用你 PATH 上的命令：claude、cc-opencode、cc-agent、cc-code…\n  • 会话名形如 va-<目录名>-<hash8>，断开终端不影响运行。\n  • 在 Claude Code 子会话里用 `va` 会自动清 TMUX 并进交互 TUI（见 `va install`）。"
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
    /// 列出当前目录绑定的会话（单行表格）；--all 看全部（树形）
    #[command(alias = "ls", alias = "l")]
    List(ListArgs),
    /// 全局视图：树形列出所有锚定会话（不受当前目录限制）
    #[command(alias = "g")]
    Global(GlobalArgs),
    /// 启动一个新锚定会话（或用 --resume/--continue 续跑该目录最近的 Claude 会话）
    #[command(alias = "st")]
    Start(StartArgs),
    /// 日常入口：在当前目录用某个快捷启动器起会话；同目录已有会话则直接接管
    /// 例：vibe-anchor new cc-opencode-001
    #[command(alias = "n")]
    New(NewArgs),
    /// 接管 / 进入某个会话：自动切到「人工接管」hold，退出后可选交还自动。
    /// 可省略子命令：`vc <目标>` 等价 `vc a <目标>`（会话名 / 短号 2 或 vibe-anchor-2 / Claude session-id 前缀 / 目录 / 唯一子串）；
    /// 未匹配到会话时自动识别为可执行启动器脚本（如 cc-agent-001）并在当前目录新建（会话优先于脚本）
    #[command(alias = "a")]
    Attach(AttachArgs),
    /// 把会话切回自动模式（交给外部驱动/继续无人值守）
    #[command(alias = "r")]
    Release(ReleaseArgs),
    /// 从外面把所有已连接的客户端踢出该会话（等价于在 attach 里按 Ctrl-b d）
    #[command(alias = "d")]
    Detach(DetachArgs),
    /// 向会话发送文本（自动回车；默认短延迟）
    #[command(alias = "s")]
    Send(SendArgs),
    /// 查看会话最近 N 行输出（不进入）
    #[command(alias = "c")]
    Capture(CaptureArgs),
    /// 把会话当前屏幕渲染成 PNG 并打印路径
    #[command(alias = "an")]
    Anchor(AnchorArgs),
    /// 先发 /compact 压缩会话，再在空闲时发任务文本
    #[command(alias = "ru")]
    Run(RunArgs),
    /// 让会话在原 tmux 会话内重新拉起（同目录 key 不变；--launcher 可原地切换启动脚本并续跑同一对话）
    #[command(alias = "re")]
    Restart(RestartArgs),
    /// 原地换启动脚本：`vc switch cc-opendesign-004` 直接在当前会话上换成 004 并接管
    /// （等价 `restart <当前会话> --launcher 004`；目标省略 = 当前目录唯一会话，给了目标就换那个会话；
    /// 目标不是已有会话时在当前目录用该启动器新建）
    #[command(alias = "sw")]
    Switch(SwitchArgs),
    /// 关闭并移除某个锚定会话
    #[command(alias = "k")]
    Kill(KillArgs),
    /// 在当前目录的会话里直接投入一句话（目录无会话则用启动器新建）
    #[command(alias = "p")]
    Prompt(PromptArgs),
    /// 确保每个有 registry 记录的目录都有会话活着（systemd timer 调用；幂等）
    #[command(alias = "en")]
    Ensure(EnsureArgs),
    /// 重命名会话（只改展示，不改目录 key）
    #[command(alias = "mv")]
    Rename(RenameArgs),
    /// 安装别名（va → 当前程序）、shell hook、systemd ensure timer
    #[command(alias = "i")]
    Install(InstallArgs),
    /// 把某目录的会话做成「开机自动 detached attach」systemd unit（进程重启后仍在 Tmux）
    #[command(alias = "as")]
    Autostart(AutostartArgs),
    /// 查看重启后的现场：registry 中记录 vs tmux 中实际存活
    #[command(alias = "rec")]
    Recover,
    /// 对账：目录改名后自动认领会话（@va_dir 更新为进程实际 cwd）；报告/清理孤儿会话
    #[command(alias = "rc")]
    Reconcile(ReconcileArgs),
    /// 保活：检测会话是否停摆（/goal paused、长时间无输出）并重新发提示继续跑
    #[command(alias = "kp")]
    Keep(KeepArgs),
    /// 清理：按 [limits] 配置清理已退出/空闲过久/超内存的会话（ensure 也会自动执行）
    #[command(alias = "pr")]
    Prune(PruneArgs),
    /// goal 模式（委托独立二进制 vibe-goal）：plan/approve/start/status/evidence/achieve/block/pause/resume/extend/abandon/clear/hook/install
    #[command(alias = "go")]
    Goal(GoalArgs),
    /// 环境体检：tmux、claude、快捷启动器、systemd linger、Pillow 等
    #[command(alias = "doc")]
    Doctor(DoctorArgs),
    /// 查看可观测性事件日志（谁在什么时候做了什么导致会话变化）
    #[command(alias = "e")]
    Events(EventsArgs),
    /// 一键诊断报告：汇总版本、events.log 摘要、自动更新状态、config 摘要与 doctor 体检
    /// （不含任何 token/密钥；出问题时整段贴给维护者即可定位）
    #[command(visible_alias = "diag")]
    BugReport(BugReportArgs),
    /// 打印当前生效的配置路径与内容
    #[command(alias = "cfg")]
    Config,
    /// 自动更新：检查 GitHub Releases 的新版本（--check 只看）、下载当前平台归档、
    /// 校验 SHA256 后替换本地安装的二进制并自动刷新软链/补全
    #[command(alias = "up")]
    Update(UpdateArgs),
    /// 内部：外层 tmux 里的临时 view 会话入口（由 attach 自动调用）
    #[command(name = "_view", hide = true)]
    View(ViewArgs),
    /// 内部：view 会话自行销毁前的兜底收尾（由 view 内的 pane-died hook 调用）
    #[command(name = "_view-cleanup", hide = true)]
    ViewCleanup(ViewCleanupArgs),
    /// 内部：启动脚本里 exec 启动器之后的兜底（launcher 退出后先把退出码写进会话，
    /// 再以它的状态退出，让 pane 变成 dead 画面，而不是让客户端贴着空 pane）
    #[command(name = "_rescue", hide = true)]
    Rescue(RescueArgs),
    /// 自动更新检查（内部：由后台 timer 每分钟驱动，按间隔节流）
    #[command(name = "_tick", hide = true)]
    Tick,
    /// 内部：内层 tmux server 的专用持有单元里常驻的占位进程（见 templates::TMUX_HOLDER_SERVICE）。
    /// 它只负责让 unit cgroup 一直存在；server 与 pane 被迁入同一个 cgroup 后，
    /// 即使该进程被替换，迁入的进程也不受影响（systemd 的 KillMode=process 只杀主进程）。
    #[command(name = "_tmux-holder", hide = true)]
    TmuxHolder,
    /// 内部：故意触发一次 panic（仅用于回归验证 panic hook 把崩溃信息写入 events.log）。
    #[command(name = "_panic", hide = true)]
    Panic,
}

#[derive(Args, Debug, Clone)]
pub struct ListArgs {
    /// 只看这个目录绑定的会话（默认当前目录；用 --all 看全部，用 --all-tmux 看 tmux 里所有 session）
    #[arg(long, short)]
    pub dir: Option<String>,
    /// 列出所有 vibe-anchor 托管的会话（忽略当前目录）
    #[arg(long)]
    pub all: bool,
    /// 连同非托管 tmux session 一起列出（隐含 --all）
    #[arg(long = "all-tmux")]
    pub all_tmux: bool,
    /// 显示管道友好的 TSV
    #[arg(long)]
    pub plain: bool,
    /// 树形展示（按目录层级；--all 时默认树形）
    #[arg(long)]
    pub tree: bool,
}

#[derive(Args, Debug, Clone)]
pub struct GlobalArgs {
    /// 显示管道友好的 TSV（默认树形）
    #[arg(long)]
    pub plain: bool,
    /// 连同非托管 tmux session 一起列出
    #[arg(long = "all-tmux")]
    pub all_tmux: bool,
}

#[derive(Args, Debug, Clone)]
pub struct PromptArgs {
    /// 目标目录（默认当前目录）
    #[arg(long, short, default_value = ".")]
    pub dir: String,
    /// 目录里没有会话时用哪个启动器新建（默认取配置）
    #[arg(long, short)]
    pub launcher: Option<String>,
    /// 投递的文本；后续所有位置参数按空格拼接
    #[arg(required = true)]
    pub text: Vec<String>,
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
    /// 即使目录已有活会话也新建第二个（默认拒绝）
    #[arg(long)]
    pub second: bool,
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
pub struct NewArgs {
    /// 启动器（cc-opencode / cc-opencode-001 / cc-agent / cc-code …）；
    /// 省略则用配置里的默认启动器
    pub launcher: Option<String>,
    /// 目标目录（默认当前目录）
    #[arg(long, short)]
    pub dir: Option<String>,
    /// 追加给启动器的原始参数
    #[arg(long = "arg", allow_hyphen_values = true)]
    pub extra_args: Vec<String>,
    /// 强制开新会话，不续跑最近对话
    #[arg(long)]
    pub fresh: bool,
    /// 续跑指定 session id
    #[arg(long)]
    pub resume_id: Option<String>,
    /// 只启动后台，不进入
    #[arg(long)]
    pub no_attach: bool,
    /// 同目录已有会话也强制新建第二个
    #[arg(long)]
    pub second: bool,
    /// 启动后直接处于人工接管（mode=hold）
    #[arg(long)]
    pub hold: bool,
    /// 额外环境变量 K=V（可多次）
    #[arg(long = "env", value_name = "K=V", allow_hyphen_values = true)]
    pub envs: Vec<String>,
    /// 覆盖会话名
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct SwitchArgs {
    /// 会话名 / 短号 / 子串 / 目录（省略 = 当前目录唯一会话）
    pub target: Option<String>,
    /// 新的启动器（cc-opendesign-004 等）；换已有会话时必须给（或用位置参数代替）
    #[arg(long, short)]
    pub launcher: Option<String>,
    /// 追加给新启动器的参数（可多次）
    #[arg(long = "arg", allow_hyphen_values = true)]
    pub extra_args: Vec<String>,
    /// 不接续旧对话，开全新会话（等值于 `restart --launcher <新> --fresh`）
    #[arg(long)]
    pub fresh: bool,
    /// 指定接续的 Claude session id（等值于 `restart --resume-id <id>`）
    #[arg(long)]
    pub resume_id: Option<String>,
    /// 额外环境变量 K=V（可多次）
    #[arg(long = "env", value_name = "K=V", allow_hyphen_values = true)]
    pub envs: Vec<String>,
    /// 只在后台换脚本，不进入会话（默认与 restart 一致：交互终端里换完就接管）
    #[arg(long)]
    pub no_attach: bool,
    /// 换完也强制进入（脚本/管道里也用）
    #[arg(long, short)]
    pub attach: bool,
    /// 只打印会做什么，不改现场
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub struct AttachArgs {
    /// 会话名 / 短号（2 或 slug-2）/ Claude session-id（全量或唯一前缀）/ 目录绝对路径 / 唯一子串 /
    /// 可执行启动器脚本（cc-agent-001 等，未匹配到会话时按 `new` 在当前目录新建）；省略 = 当前目录绑定的会话
    pub target: Option<String>,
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
pub struct DetachArgs {
    pub target: String,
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
    /// 切换到新的启动器（claude / cc-opencode / @别名 …）；省略则沿用当前启动器
    #[arg(long, short)]
    pub launcher: Option<String>,
    /// 追传给启动器的原始参数（可多次）
    #[arg(long = "arg", allow_hyphen_values = true)]
    pub extra_args: Vec<String>,
    /// 不接续旧对话，开全新会话（不自动带 --resume）
    #[arg(long)]
    pub fresh: bool,
    /// 指定接续的 Claude session id（claude --resume <id>）
    #[arg(long)]
    pub resume_id: Option<String>,
    /// 额外环境变量 K=V（可多次）
    #[arg(long = "env", value_name = "K=V", allow_hyphen_values = true)]
    pub envs: Vec<String>,
    /// 重启后立即接管（等价于重启完再 `vc attach <会话>`，一条命令完成「vck + vc」）；
    /// 交互式终端里默认就会接管，这个开关用于脚本/管道里也强制进入
    #[arg(long, short)]
    pub attach: bool,
    /// 与 --attach 相反：即使交互式终端里也只在后台重启，不进入会话
    #[arg(long)]
    pub no_attach: bool,
    /// 只打印将要做的事（含是否会进入会话），不做任何改动
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub struct KillArgs {
    /// 会话名 / 短序号 / session_id 前缀 / 目录 / 子串，可连续传多个，也支持通配符（* ? [...]，如 '*' 关闭当前目录全部）；省略 = 当前目录绑定的会话
    #[arg(num_args = 0..)]
    pub targets: Vec<String>,
    /// 通配符默认只匹配当前目录绑定的会话；加 --all 改为匹配全部托管会话
    #[arg(long)]
    pub all: bool,
    /// 强制关闭：跳过「会话有人连接/人工接管/正在运行」时的选择性确认
    #[arg(long, short)]
    pub force: bool,
    /// 旧参数，等价 -f（兼容旧脚本）
    #[arg(long, short, hide = true)]
    pub yes: bool,
}

#[derive(Args, Debug, Clone)]
pub struct EnsureArgs {
    /// 只检查并打印，不启动
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub struct KeepArgs {
    /// 会话名 / 目录 / 唯一子串；省略则检查当前目录绑定的会话
    pub target: Option<String>,
    /// 检查全部托管会话
    #[arg(long)]
    pub all: bool,
    /// 停摆检测阈值（秒）：空闲或 working 但无屏幕变化超过这个时长就提醒
    #[arg(long, default_value_t = 600)]
    pub stall_secs: u64,
    /// 只报告不停摆，不发提醒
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
pub struct ViewArgs {
    pub target: String,
    pub outer_session: String,
    /// 发起本次 attach 的外层客户端 tty（/dev/pts/N），退出时只切回它
    pub client_tty: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct RescueArgs {
    /// 托管会话名（由启动脚本注入 VIBE_ANCHOR_SESSION 得到，显式给出优先）
    #[arg(long)]
    pub session: Option<String>,
    /// 启动器的退出码；启动脚本会把它原样传回来
    #[arg(long)]
    pub code: i32,
    /// 会话目录（由启动脚本注入 VIBE_ANCHOR_DIR 得到；没传时按 tmux 会话的 @va_dir 取）
    #[arg(long)]
    pub dir: Option<String>,
}

/// `_view-cleanup`：view 会话的 pane（即 `_view` 进程）退出时由 tmux `pane-died` hook 调用。
/// 独立进程做收尾的原因：view 一旦销毁，它自己的 `pane-died` hook 也会跟着被丢弃，
/// 所以「把客户端切回外层会话 / 显示原因」必须在 view 之外执行，否则客户端会被
/// `detach-on-destroy` 直接踢出整个外层 tmux（就是「会话莫名自己退出」）。
#[derive(Args, Debug, Clone)]
pub struct ViewCleanupArgs {
    /// 出问题的 view 会话名（va-view-<target>-<hash>）
    pub view: String,
    /// 该 view 原本要给用户回到的外层会话
    pub outer_session: String,
    /// 发起本次 attach 的外层客户端 tty（/dev/pts/N）；空 = 按外层会话取
    #[arg(long)]
    pub client_tty: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct ReconcileArgs {
    /// 只打印将要做的修正，不落盘
    #[arg(long)]
    pub dry_run: bool,
    /// 清理目录已不存在且进程已退出的死会话（默认保留并报告）
    #[arg(long)]
    pub prune_dead: bool,
}

#[derive(Args, Debug, Clone)]
pub struct GoalArgs {
    /// 子命令与参数（原样透传给 vibe-goal，如 plan "目标" / start --turns 100 --tokens 5m --minutes 240）
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

#[derive(Args, Debug, Clone)]
pub struct PruneArgs {
    /// 只报告将清理的会话，不实际执行
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args, Debug, Clone)]
pub struct EventsArgs {
    /// 只看某个会话（名字 / 目录子串）；省略=全部
    #[arg(long, short)]
    pub session: Option<String>,
    /// 按 event 精确过滤（逗号分隔可多选，如 cmd,panic）
    #[arg(long)]
    pub event: Option<String>,
    /// 关键字过滤（匹配整行 JSON / detail / error）
    #[arg(long)]
    pub grep: Option<String>,
    /// 只看该时间及之后的事件（时间格式 "YYYY-MM-DD HH:MM:SS"，与日志 time 字段同格式）
    #[arg(long)]
    pub since: Option<String>,
    /// 只看该时间之前的事件（左闭右开：[since, until)）
    #[arg(long)]
    pub until: Option<String>,
    /// 输出按 event 的计数汇总（--json 输出单个 JSON 对象）
    #[arg(long)]
    pub summary: bool,
    /// 只看最近 N 条（默认 50）
    #[arg(long, short, default_value_t = 50)]
    pub tail: usize,
    /// 输出 JSON Lines（默认也是 JSONL，便于排查）
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug, Clone)]
pub struct UpdateArgs {
    /// 输出 JSON（覆盖全局 --json，放在别处也是同一效果）
    #[arg(long)]
    pub json: bool,
    /// 只检查是否有新版本（已是最新退出 0，有新版本退出 2；不下载不替换）
    #[arg(long)]
    pub check: bool,
    /// 已是最新也重新下载安装
    #[arg(long)]
    pub force: bool,
    /// 安装指定版本，如 v0.2.0 或 0.2.0
    #[arg(long)]
    pub version: Option<String>,
    /// 只显示将要下载的地址与目标路径，不下载不替换
    #[arg(long)]
    pub dry_run: bool,
    /// 要替换的二进制路径（默认 VIBE_ANCHOR_BIN_PATH 或当前可执行文件）
    #[arg(long)]
    pub bin: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct BugReportArgs {
    /// 输出单个 JSON 对象（顶层键：version / events / update / config / doctor）
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug, Clone)]
pub struct DoctorArgs {
    /// 安装缺失的 tmux 全局 hook（client-detached 自动恢复 mode）
    #[arg(long)]
    pub fix: bool,
}

#[derive(Args, Debug, Clone)]
pub struct AutostartArgs {
    pub target: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// 不变量：每个用户可见子命令都必须有短别名，且主名/别名互不冲突。
    /// 漏加别名、加重复别名（如两个子命令都用 `c`）都会在这里失败。
    #[test]
    fn every_visible_subcommand_has_a_unique_alias() {
        use std::collections::HashSet;
        let mut names: HashSet<String> = HashSet::new();
        let mut aliases: HashSet<String> = HashSet::new();
        for sc in Cli::command().get_subcommands() {
            let name = sc.get_name().to_string();
            if sc.is_hide_set() {
                // 内部子命令（_view/_view-cleanup/_rescue）不要求别名，但也不许和用户命令撞名
                assert!(names.insert(name.clone()), "隐藏命令 `{name}` 重名");
                continue;
            }
            let its = sc.get_all_aliases().collect::<Vec<_>>();
            assert!(
                !its.is_empty(),
                "子命令 `{name}` 没有短别名：给命令加 #[command(alias = \"..\")]"
            );
            assert!(names.insert(name.clone()), "子命令名 `{name}` 重复");
            for a in its {
                assert!(a.len() <= 4, "`{name}` 的别名 `{a}` 太长（最多 4 个字符）");
                assert!(!names.contains(a), "`{name}` 的别名 `{a}` 与子命令名冲突");
                assert!(aliases.insert(a.to_string()), "别名 `{a}` 被多个子命令共用");
            }
        }
        // 最常见的短名不能被隐藏命令或新别名占用
        for core in ["a", "l", "k", "n", "s", "p", "c", "d", "r", "g", "sw"] {
            assert!(!names.contains(core), "短名 `{core}` 被当成了子命令名");
        }
    }

    #[test]
    fn implicit_attach_rewrite() {
        assert_eq!(implicit_attach_index(&v(&["vc", "va-foo-2"])), Some(1));
        assert_eq!(implicit_attach_index(&v(&["vc", "vibe-anchor-2"])), Some(1));
        assert_eq!(implicit_attach_index(&v(&["vc", "2"])), Some(1));
        assert_eq!(
            implicit_attach_index(&v(&["vc", "--json", "va-foo-2"])),
            Some(2)
        );
        assert_eq!(
            implicit_attach_index(&v(&["vc", "--dry-run", "va-foo-2"])),
            Some(2)
        );
        assert_eq!(implicit_attach_index(&v(&["vc", "=="])), Some(1));
        assert_eq!(implicit_attach_index(&v(&["vc", "./some-dir"])), Some(1));
    }

    #[test]
    fn implicit_attach_keeps_known_commands_and_flags() {
        for cmd in [
            "list", "ls", "l", "attach", "a", "new", "n", "start", "kill", "k", "goal", "help",
        ] {
            assert_eq!(
                implicit_attach_index(&v(&["vc", cmd])),
                None,
                "known command {cmd} must not be rewritten"
            );
        }
        assert_eq!(implicit_attach_index(&v(&["vc", "-t"])), None);
        assert_eq!(implicit_attach_index(&v(&["vc", "--help"])), None);
        assert_eq!(implicit_attach_index(&v(&["vc", "--help", "foo"])), None);
        assert_eq!(implicit_attach_index(&v(&["vc", "--json"])), None);
        assert_eq!(implicit_attach_index(&v(&["vc"])), None);
        assert_eq!(implicit_attach_index(&v(&["vc", "--", "foo"])), None);
    }
    #[test]
    fn kill_accepts_multiple_targets() {
        let cli =
            Cli::try_parse_from(["vibe-anchor", "k", "va-a-1", "va-b-2", "cc-agent-003"]).unwrap();
        match cli.command {
            Some(Command::Kill(k)) => {
                assert_eq!(k.targets, vec!["va-a-1", "va-b-2", "cc-agent-003"]);
                assert!(!k.yes);
            }
            other => panic!("expected kill, got {other:?}"),
        }
        // 省略目标 = 空 vec
        let cli0 = Cli::try_parse_from(["vibe-anchor", "k"]).unwrap();
        match cli0.command {
            Some(Command::Kill(k)) => assert!(k.targets.is_empty()),
            other => panic!("expected kill, got {other:?}"),
        }
        // -y 旧兼容
        let cli1 = Cli::try_parse_from(["vibe-anchor", "k", "va-a-1", "-y"]).unwrap();
        match cli1.command {
            Some(Command::Kill(k)) => {
                assert_eq!(k.targets, vec!["va-a-1"]);
                assert!(k.yes);
                assert!(!k.force);
            }
            other => panic!("expected kill, got {other:?}"),
        }
        // -f/--force 跳过选择性确认
        let cli2 = Cli::try_parse_from(["vibe-anchor", "k", "va-a-1", "va-b-2", "-f"]).unwrap();
        match cli2.command {
            Some(Command::Kill(k)) => {
                assert_eq!(k.targets, vec!["va-a-1", "va-b-2"]);
                assert!(k.force);
            }
            other => panic!("expected kill, got {other:?}"),
        }
        let cli3 = Cli::try_parse_from(["vibe-anchor", "k", "--force", "va-a-1"]).unwrap();
        match cli3.command {
            Some(Command::Kill(k)) => assert!(k.force),
            other => panic!("expected kill, got {other:?}"),
        }
        // 通配符与 --all：`k * --all` / `k --all '*'` 都能解析
        let cli4 = Cli::try_parse_from(["vibe-anchor", "k", "*", "--all"]).unwrap();
        match cli4.command {
            Some(Command::Kill(k)) => {
                assert_eq!(k.targets, vec!["*"]);
                assert!(k.all);
            }
            other => panic!("expected kill, got {other:?}"),
        }
        let cli5 = Cli::try_parse_from(["vibe-anchor", "k", "--all", "va-*", "-f"]).unwrap();
        match cli5.command {
            Some(Command::Kill(k)) => {
                assert_eq!(k.targets, vec!["va-*"]);
                assert!(k.all && k.force);
            }
            other => panic!("expected kill, got {other:?}"),
        }
    }

    #[test]
    fn restart_accepts_attach_flags() {
        let cli = Cli::try_parse_from([
            "vibe-anchor",
            "restart",
            "va-x-1",
            "--launcher",
            "cc-opendesign-004",
            "--attach",
        ])
        .unwrap();
        match cli.command {
            Some(Command::Restart(r)) => {
                assert_eq!(r.target, "va-x-1");
                assert_eq!(r.launcher.as_deref(), Some("cc-opendesign-004"));
                assert!(r.attach && !r.no_attach && !r.dry_run);
            }
            other => panic!("expected restart, got {other:?}"),
        }
        let cli = Cli::try_parse_from(["vibe-anchor", "restart", "va-x-1", "--no-attach"]).unwrap();
        match cli.command {
            Some(Command::Restart(r)) => assert!(!r.attach && r.no_attach),
            other => panic!("expected restart, got {other:?}"),
        }
        let cli =
            Cli::try_parse_from(["vibe-anchor", "restart", "va-x-1", "-a", "--dry-run"]).unwrap();
        match cli.command {
            Some(Command::Restart(r)) => assert!(r.attach && r.dry_run),
            other => panic!("expected restart, got {other:?}"),
        }
    }

    #[test]
    fn restart_accepts_launcher_fresh_resume_id_arg_env() {
        let cli = Cli::try_parse_from([
            "vibe-anchor",
            "restart",
            "va-x-1",
            "--launcher",
            "cc-commandcode-003",
            "--fresh",
            "--arg",
            "--model",
            "--arg",
            "x",
            "--env",
            "FOO=bar=baz",
        ])
        .unwrap();
        match cli.command {
            Some(Command::Restart(r)) => {
                assert_eq!(r.target, "va-x-1");
                assert_eq!(r.launcher.as_deref(), Some("cc-commandcode-003"));
                assert!(r.fresh);
                assert_eq!(r.extra_args, vec!["--model", "x"]);
                assert_eq!(r.envs, vec!["FOO=bar=baz"]);
                assert!(r.resume_id.is_none());
            }
            other => panic!("expected restart, got {other:?}"),
        }
        // 兼容旧用法：只给 target
        let cli0 = Cli::try_parse_from(["vibe-anchor", "restart", "va-x-1"]).unwrap();
        match cli0.command {
            Some(Command::Restart(r)) => {
                assert_eq!(r.target, "va-x-1");
                assert!(r.launcher.is_none() && !r.fresh && r.resume_id.is_none());
                assert!(r.extra_args.is_empty() && r.envs.is_empty());
            }
            other => panic!("expected restart, got {other:?}"),
        }
        let cli1 = Cli::try_parse_from([
            "vibe-anchor",
            "restart",
            "va-x-1",
            "--resume-id",
            "8631d46e-57b5-4381-8b7f-c925b8673651",
        ])
        .unwrap();
        match cli1.command {
            Some(Command::Restart(r)) => {
                assert_eq!(
                    r.resume_id.as_deref(),
                    Some("8631d46e-57b5-4381-8b7f-c925b8673651")
                );
            }
            other => panic!("expected restart, got {other:?}"),
        }
    }

    #[test]
    fn shortcut_argv0_maps_to_subcommand() {
        assert_eq!(shortcut_subcommand("/home/u/.local/bin/vcl"), Some("l"));
        assert_eq!(shortcut_subcommand("vck"), Some("k"));
        assert_eq!(shortcut_subcommand("vck.exe"), Some("k"));
        assert_eq!(shortcut_subcommand("/usr/bin/vc"), None);
        let os = |items: &[&str]| -> Vec<std::ffi::OsString> {
            items.iter().map(std::ffi::OsString::from).collect()
        };
        let a = apply_shortcut(os(&["vck", "va-a-1", "va-b-2"]));
        assert_eq!(a, os(&["vck", "k", "va-a-1", "va-b-2"]));
        let b = apply_shortcut(os(&["/home/u/bin/vcl", "--all"]));
        assert_eq!(b, os(&["/home/u/bin/vcl", "l", "--all"]));
        // 非快捷名原样返回
        let c = apply_shortcut(os(&["vc", "va-a-1"]));
        assert_eq!(c, os(&["vc", "va-a-1"]));
        // 补完快捷名后，normalize_argv 不应再把它当裸目标改成 attach
        let d = normalize_argv(apply_shortcut(os(&["vck", "va-a-1"])));
        assert_eq!(d, os(&["vck", "k", "va-a-1"]));
        let e = normalize_argv(apply_shortcut(os(&["vcl", "va-a-1"])));
        assert_eq!(e, os(&["vcl", "l", "va-a-1"]));
    }

    #[test]
    fn vcs_is_switch_not_send() {
        // `vcs` 现为 switch 的快捷名：`vcs <脚本>` 就是原地换启动脚本。
        assert_eq!(shortcut_subcommand("vcs"), Some("switch"));
        assert_eq!(
            shortcut_subcommand("/home/u/.local/bin/vcs"),
            Some("switch")
        );
        assert_eq!(shortcut_subcommand("vcs.exe"), Some("switch"));
        let os = |items: &[&str]| -> Vec<std::ffi::OsString> {
            items.iter().map(std::ffi::OsString::from).collect()
        };
        // 补上 switch 子命令后不会再被 normalize_argv 改写成裸 attach。
        let a = normalize_argv(apply_shortcut(os(&["vcs", "cc-opendesign-004"])));
        assert_eq!(a, os(&["vcs", "switch", "cc-opendesign-004"]));
        // switch 的子命令名/别名在顶层补全与 implicit_attach 判定里都要被识别：
        // 显式 `vc switch ...` 不能因「switch」未被当作子命令而被改写成 attach。
        let b = normalize_argv(os(&["vc", "switch", "cc-opendesign-004"]));
        assert_eq!(b, os(&["vc", "switch", "cc-opendesign-004"]));
        // send 仍可走短别名 s 与全名 send（vcs 不再指向它）。
        let s = normalize_argv(os(&["vc", "s", "va-a-1", "hello"]));
        assert_eq!(s, os(&["vc", "s", "va-a-1", "hello"]));
    }
}
