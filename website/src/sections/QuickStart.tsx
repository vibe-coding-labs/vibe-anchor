import { Button, message } from 'antd';

const SNIPPET = `# 1) 安装（Rust 单文件 CLI，依赖系统 tmux）
./install.sh

# 2) 在当前项目起一个会话（Claude Code / Codex / OpenCode / 自定义脚本）
vc new claude         # 用默认启动器
vc new codex          # 其他 AI CLI 自动适配续跑参数
vc new ./my-agent.sh  # 任意可执行脚本

# 3) 日常接管：会话名 / 短号 / session-id 前缀 / 目录 / 启动器脚本
vc vibe-anchor-2
vc 2
vc cc-agent-001

# 4) 无人值守：goal 模式（拆任务 → 阶段门控 → 证据验收 → 自动续跑）
/vibe-goal 把 todo API 做完
vibe-anchor goal verify        # 逐项 PASS/FAIL 自检
vibe-anchor goal report --print
`;

const SHORTCUTS: [string, string][] = [
  ['vc list / va', '当前目录会话列表 / 交互 TUI（行·树视图）'],
  ['vc <目标>', '接管：会话名 / 短号 2 / 目录 / session-id 前缀'],
  ['Ctrl-z', '安全离开 attach，会话继续后台跑'],
  ['vc new <launcher>', '当前目录起新会话（同目录可多会话）'],
  ['vc k <目标> / vck *', '关闭会话（支持通配符；有客户端连接或 hold 时确认）'],
  ['vc release <目标>', '交还 auto 自动模式'],
  ['va doctor', '体检 tmux / AI CLI / launcher / systemd'],
  ['va keep --all', '保活巡检（retrying 不打扰）'],
  ['vibe-anchor goal verify', '逐项 PASS/FAIL 验收自检'],
  ['vibe-anchor goal rotate', '上下文将满：归档 + handoff + 重建'],
  ['vibe-anchor goal watchdog', 'goal 兜底驱动'],
  ['vibe-anchor goal report --print', '打印交付报告'],
];

export default function QuickStart() {
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(SNIPPET);
      message.success('命令片段已复制');
    } catch {
      message.info('复制失败，请手动选择文本复制');
    }
  };
  return (
    <section className="section section-alt" id="quickstart">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">快速开始</span>
          <h2 className="section-title">一条命令起会话，一个入口管所有</h2>
          <p className="section-lead">Rust 单文件 CLI，除系统 tmux 外零运行时依赖；无外链、无遥测。</p>
        </div>
        <div className="reveal" style={{ position: 'relative' }}>
          <div className="code-block">
            {SNIPPET.split('\n').map((line, i) => (
              <div key={i}>
                {line.split('#').map((part, j) =>
                  j === 0 ? (
                    <span key={j} className="k">
                      {part}
                    </span>
                  ) : (
                    <span key={j}>
                      <span className="c">#{part}</span>
                    </span>
                  ),
                )}
              </div>
            ))}
          </div>
          <div style={{ marginTop: 14, textAlign: 'right' }}>
            <Button onClick={copy}>复制命令片段</Button>
          </div>
        </div>
        <div className="shortcut-grid reveal">
          {SHORTCUTS.map(([cmd, desc]) => (
            <div key={cmd} className="shortcut-item">
              <code>{cmd}</code>
              <span>{desc}</span>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
