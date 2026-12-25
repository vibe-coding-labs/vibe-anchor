import { Card, Tag } from 'antd';
import SshDemo from '../components/SshDemo';
import { LazyPipeline3D } from '../components/LazyScene';

const CAPS = [
  {
    title: '独立 tmux server 锚定',
    tag: '锚定',
    desc: '每个会话跑在独立 socket（va）的 tmux server 里，不和你 default server 上几十个 session 打架。SSH、终端都只是可随时进出的客户端。',
    icon: <path d="M12 3v18M5 8l7-5 7 5M5 16l7 5 7-5" strokeLinecap="round" strokeLinejoin="round" />,
  },
  {
    title: '接管即 hold，离开自动交还',
    tag: '人机协同',
    desc: 'vc 进入会话自动切「人工接管」（hold），该目录的 goal 暂停，不再和人抢输入；最后一个客户端脱离后自动恢复 auto，继续自动跑。',
    icon: <path d="M7 11V8a5 5 0 0 1 10 0v3M5 11h14v9H5z" strokeLinecap="round" strokeLinejoin="round" />,
  },
  {
    title: '裸目标简写 vc <目标>',
    tag: '效率',
    desc: 'vc 2 / vc vibe-anchor-2 / vc <session-id前缀> / vc 目录 / vc cc-agent-001 都能直达；没匹配到会话时自动识别为启动器脚本新建。tab 补全会话+脚本一起补。',
    icon: <path d="M5 7l5 5-5 5M13 17h6" strokeLinecap="round" strokeLinejoin="round" />,
  },
  {
    title: 'TUI 列表 + 树形视图',
    tag: '总览',
    desc: '行视图/树形视图切换（单链目录合并）、折叠展开、过滤、翻页；几百个会话也能一眼看清谁在 working / idle / waiting / retrying。',
    icon: <path d="M4 6h16M4 12h16M4 18h10" strokeLinecap="round" />,
  },
  {
    title: '状态识别 + 不打扰',
    tag: '稳定',
    desc: '识别 working / idle / waiting / retrying（API 503 重试中不打断、不灌消息）/ dead；权限确认弹窗不代答，只提醒。',
    icon: <circle cx="12" cy="12" r="8" />,
  },
  {
    title: '断线重连 / 目录改名自愈',
    tag: '自愈',
    desc: 'ensure 定时器自动拉起死会话；目录改名后认领会话（按旧路径 key 保持会话名）；reconcile 报告孤儿/游离会话。',
    icon: <path d="M4 12a8 8 0 0 1 14-5M20 12a8 8 0 0 1-14 5M18 3v4h-4M6 21v-4h4" strokeLinecap="round" strokeLinejoin="round" />,
  },
];

export default function Capabilities() {
  return (
    <section className="section" id="capabilities">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">核心能力</span>
          <h2 className="section-title">把「终端里跑 AI」变成一件稳的事</h2>
          <p className="section-lead">底层是 tmux + 一个单文件 Rust CLI；上层是状态机、Watchdog、Goal 闭环。</p>
        </div>
        <div className="grid-2" style={{ marginBottom: 22 }}>
          <div className="demo-card reveal">
            <LazyPipeline3D className="scene3d-tall" />
            <h3>3D · SSH 断线 → 会话仍在跑 → 重连接管</h3>
            <p>连线上数据包流动；断线时连线变红闪烁、数据包消失，但锚点里的会话立方体继续自转；重连后恢复。</p>
          </div>
          <div className="demo-card reveal">
            <SshDemo />
            <h3>时序版</h3>
            <p>同一过程的 6 步时间轴版本。</p>
          </div>
        </div>
        <div className="grid-3">
          {CAPS.map((c, i) => (
            <Card key={c.title} className="reveal" style={{ '--delay': `${i * 0.04}s` } as React.CSSProperties} variant="outlined">
              <span className="card-icon">
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                  {c.icon}
                </svg>
              </span>
              <div style={{ marginBottom: 8 }}>
                <Tag color="cyan">{c.tag}</Tag>
              </div>
              <h3 style={{ fontSize: 17, fontWeight: 700, marginBottom: 8 }}>{c.title}</h3>
              <p style={{ color: 'var(--muted)', fontSize: 14 }}>{c.desc}</p>
            </Card>
          ))}
        </div>
      </div>
    </section>
  );
}
