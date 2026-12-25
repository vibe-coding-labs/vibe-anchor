const PAINS = [
  {
    tag: '断线',
    title: 'SSH 一断，回合就没了',
    desc: '在 SSH/mosh 里跑 Claude Code，网络一抖、终端一关，正在跑的回合就没了，得从头再来。',
    icon: (
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8">
        <path d="M3 12h4l2-6 4 12 2-6h6" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    ),
  },
  {
    tag: '不敢关',
    title: '终端不敢关、不敢合盖',
    desc: '长任务（跑测试、搬数据、写一整晚）只能挂在终端里等，一关就断。',
    icon: (
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8">
        <rect x="4" y="3" width="16" height="18" rx="2" /><path d="M9 8h6M9 12h6M9 16h3" strokeLinecap="round" />
      </svg>
    ),
  },
  {
    tag: '多会话',
    title: '十几个目录的会话管不过来',
    desc: '项目一多，每个目录一个会话；谁在跑、谁卡住、谁在等确认，靠记忆切窗口根本看不过来。',
    icon: (
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8">
        <rect x="3" y="4" width="7" height="6" rx="1.5" /><rect x="14" y="4" width="7" height="6" rx="1.5" />
        <rect x="3" y="14" width="7" height="6" rx="1.5" /><rect x="14" y="14" width="7" height="6" rx="1.5" />
      </svg>
    ),
  },
  {
    tag: '卡死空转',
    title: '卡在 503 重试 / 空转烧 token',
    desc: '模型网关 503 自动重试、对话卡住不动、连续几十轮没进展——没人盯着就一直烧 token。',
    icon: (
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8">
        <path d="M12 3a9 9 0 1 0 9 9" strokeLinecap="round" /><path d="M12 7v5l3 2" strokeLinecap="round" />
      </svg>
    ),
  },
  {
    tag: '上下文爆',
    title: '跑长了上下文撑爆、失忆',
    desc: '长任务上下文越涨越大，要么爆窗口报错，要么压缩丢前因后果，任务半途而废。',
    icon: (
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8">
        <path d="M4 7V5a1 1 0 0 1 1-1h2M20 7V5a1 1 0 0 0-1-1h-2M4 17v2a1 1 0 0 0 1 1h2M20 17v2a1 1 0 0 1-1 1h-2" strokeLinecap="round" />
        <path d="M8 12h8" strokeLinecap="round" />
      </svg>
    ),
  },
  {
    tag: '假验收',
    title: '「做完了」但测试没跑、证据没有',
    desc: 'AI 说完成了，但测试绿没绿？验收标准逐条达标了吗？没证据的交付经不起复核。',
    icon: (
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8">
        <path d="M12 3l7 3v5c0 4.5-3 8.5-7 10-4-1.5-7-5.5-7-10V6l7-3z" strokeLinejoin="round" />
        <path d="M9.5 11.5l2 2 3.5-4" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    ),
  },
];

export default function Problem() {
  return (
    <section className="section section-alt" id="problem">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">问题</span>
          <h2 className="section-title">AI 编程很猛，但「挂在终端里」很难受</h2>
          <p className="section-lead">
            这些不是边角问题，而是每天都会撞上的：断线、多会话、卡死、上下文、交付质量。
            vibe-anchor 一件事一件事给你兜住。
          </p>
        </div>
        <div className="grid-3">
          {PAINS.map((p, i) => (
            <div className="pain-card reveal" key={p.title} style={{ '--delay': `${i * 0.04}s` } as React.CSSProperties}>
              <span className="card-icon warm">{p.icon}</span>
              <span className="pain-tag">{p.tag}</span>
              <h3>{p.title}</h3>
              <p>{p.desc}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
