import { Card, Tag } from 'antd';

const CAPS = [
  {
    tag: '锚定',
    title: '独立 tmux server，多会话',
    desc: '会话跑在 socket va 的 tmux server 里；隔离键是目录绝对路径，同目录可绑多个会话，名字形如 va-vibe-anchor-2。',
    cmd: 'vc new claude · vc list',
  },
  {
    tag: '总览',
    title: '状态识别 + TUI 树形列表',
    desc: '从屏幕内容识别 working / idle / waiting / retrying / dead；行视图 / 树形视图切换、折叠、过滤，几百个会话一眼看清谁卡住。',
    cmd: 'vc list --all · va',
  },
  {
    tag: '人机协同',
    title: '接管即 hold，离开交还 auto',
    desc: 'vc 进入即 hold 并暂停该目录 goal，不抢输入；最后一个客户端离开自动恢复 auto。Ctrl-z 安全脱离，会话留在后台。',
    cmd: 'vc <目标> · Ctrl-z',
  },
  {
    tag: '效率',
    title: '裸目标简写 + tab 补全',
    desc: '会话名 / 短号 2 / vibe-anchor-2 / session-id 前缀 / 目录 / 启动器脚本都能直达；vc <TAB> 会话与启动器一起补全。',
    cmd: 'vc 2 · vc vibe-anchor-2',
  },
  {
    tag: '自愈',
    title: 'ensure / reconcile 兜底',
    desc: 'systemd timer 每分钟 ensure：死会话自动重建；目录改名后认领会话；reconcile 报告孤儿会话。',
    cmd: 'va ensure · va reconcile',
  },
  {
    tag: '不打扰',
    title: 'retrying 不打断，waiting 只提醒',
    desc: '模型 503 自动重试期间不投递、不 rotate；权限确认弹窗不代答。watchdog 只在真停滞时催跑，去重退避。',
    cmd: 'va keep --all · goal watchdog',
  },
  {
    tag: '多工具',
    title: 'Claude Code / Codex / OpenCode / 任意脚本',
    desc: '内置 13 个 AI CLI 白名单与 cc-* 包装器，续跑参数按工具自动适配（claude --continue、codex resume --last、opencode --continue、gemini --resume）。',
    cmd: 'vc new codex · vc new ./agent.sh',
  },
  {
    tag: '上下文自愈',
    title: 'rotate：归档 + handoff + 干净重建',
    desc: 'transcript 超过阈值先落证据，再归档旧对话、写 handoff.md，用干净上下文重建会话；新会话首段先读交接记录。',
    cmd: 'goal rotate',
  },
];

/** 能力与命令：前文没展开的独有能力，一屏讲完，每条都落到可敲命令。 */
export default function Capabilities() {
  return (
    <section className="section" id="capabilities">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">能力与命令</span>
          <h2 className="section-title">每个能力，都落到一条能敲的命令</h2>
          <p className="section-lead">
            完整的命令、配置、状态判据都在仓库 README；这里只列高频且和前面叙事互补的能力。
          </p>
        </div>
        <div className="grid-2">
          {CAPS.map((c, i) => (
            <Card
              key={c.title}
              className="cap-card reveal"
              styles={{ body: { padding: 22 } }}
              style={{ '--delay': `${i * 0.04}s` } as React.CSSProperties}
            >
              <div className="cap-card-top">
                <Tag color="red">{c.tag}</Tag>
                <code>{c.cmd}</code>
              </div>
              <h3>{c.title}</h3>
              <p>{c.desc}</p>
            </Card>
          ))}
        </div>
      </div>
    </section>
  );
}
