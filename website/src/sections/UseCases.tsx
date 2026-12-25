const CASES = [
  {
    tag: '过夜长任务',
    title: '整夜跑重构 / 大改，合盖也不怕',
    flow: ['睡前 vc new claude', 'goal 自动拆任务 + 阶段门控', '夜里 validate 连续通过落证据', '早上 goal report 看交付'],
    desc: '目标拆成任务后由 Stop hook 自动推进；预算三维封顶，上下文超阈值自动 rotate 交接，不会跑爆也不会失忆。',
    icon: <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />,
  },
  {
    tag: '多项目并行',
    title: '十几个目录的会话，一张表看完',
    flow: ['vc list / va 树形总览', '看 STATE：working / idle / waiting / retrying', 'vc <短号> 秒切接管', '离开自动交还 auto'],
    desc: '按目录层级分组、单链目录合并；状态由屏幕识别得出，不用猜哪个会话卡住了。',
    icon: <path d="M3 4h18M3 10h18M3 16h18M3 22h18" />,
  },
  {
    tag: 'SSH 偶断',
    title: '网络抖一下，回合不会丢',
    flow: ['SSH 断开', 'tmux server 独立于连接继续跑', '重连 vc 一把接回', '同一屏幕同一进程'],
    desc: '会话锚定在独立 tmux server（socket va），attach 只是客户端；断线/合盖/终端关闭都不影响后台执行。',
    icon: <path d="M4 12a8 8 0 0 1 13-6M20 12a8 8 0 0 1-13 6M17 3v4h-4M7 21v-4h4" />,
  },
  {
    tag: '多工具混用',
    title: 'Claude Code / Codex / OpenCode 一个入口',
    flow: ['vc new codex / opencode / claude', '续跑参数自动适配（resume --last / --continue）', 'vc <TAB> 会话+脚本一起补', 'doctor 体检内置 CLI'],
    desc: '不绑定任何一家：内置 AI CLI 白名单 + cc-* 包装器 + 任意可执行脚本，切换工具不换操作习惯。',
    icon: <path d="M8 3H5a2 2 0 0 0-2 2v3M16 3h3a2 2 0 0 1 2 2v3M8 21H5a2 2 0 0 1-2-2v-3M16 21h3a2 2 0 0 0 2-2v-3M9 12h6" />,
  },
];

export default function UseCases() {
  return (
    <section className="section" id="usecases">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">使用场景</span>
          <h2 className="section-title">这几种时候，vibe-anchor 最顶用</h2>
          <p className="section-lead">从一个人过夜跑重构，到多项目多工具并行——都是「长期、无人值守、要确定性」的活。</p>
        </div>
        <div className="grid-2">
          {CASES.map((c, i) => (
            <div className="cap-card reveal" key={c.title} style={{ '--delay': `${i * 0.05}s` } as React.CSSProperties}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 10 }}>
                <span className="card-icon" style={{ marginBottom: 0 }}>
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                    {c.icon}
                  </svg>
                </span>
                <span className="answer-tag" style={{ marginBottom: 0 }}>{c.tag}</span>
              </div>
              <h3 style={{ fontSize: 18, fontWeight: 700, marginBottom: 10 }}>{c.title}</h3>
              <div className="goal-gates" style={{ marginBottom: 10 }}>
                {c.flow.map((f, fi) => (
                  <span key={f} className={`goal-gate ${fi === c.flow.length - 1 ? 'pass' : 'on'}`}>
                    <span className="t-dim">{fi + 1}.</span> {f}
                  </span>
                ))}
              </div>
              <p style={{ color: 'var(--muted)', fontSize: 14 }}>{c.desc}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
