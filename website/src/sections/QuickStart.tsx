import { Button, message } from 'antd';

const SNIPPET = `# 1) 安装（Rust 单文件 CLI，依赖系统 tmux）
./install.sh

# 2) 在当前项目起一个会话（Claude Code / Codex / OpenCode / 自定义脚本）
vibe-anchor new claude         # 用默认启动器
vibe-anchor new codex          # 其他 AI CLI 自动适配续跑参数
vibe-anchor new ./my-agent.sh  # 任意可执行脚本

# 3) 日常接管：目标可以是会话名 / 短号 / session-id 前缀 / 目录 / 启动器脚本
vc va-vibe-anchor-2
vc 2
vc vibe-anchor-2
vc cc-agent-001

# 4) 无人值守：goal 模式（拆任务 → 阶段门控 → 证据验收 → 自动续跑）
/vibe-goal 把 todo API 做完
vibe-anchor goal verify        # 逐项 PASS/FAIL 自检
vibe-anchor goal report --print
`;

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
    <section className="section" id="quickstart">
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
      </div>
    </section>
  );
}
