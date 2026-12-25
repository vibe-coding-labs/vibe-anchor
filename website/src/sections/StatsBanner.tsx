const STATS = [
  { n: '4', label: '种会话状态', sub: 'working / idle / waiting / retrying' },
  { n: '6', label: '套方法论模板', sub: 'standard / tdd / debug / refactor / review / light' },
  { n: '3', label: '个 3D 演示场景', sub: 'Hero / SSH 断线 / Goal 门控' },
  { n: '13', label: '个内置 AI CLI', sub: 'claude / codex / opencode / gemini …' },
  { n: '0', label: '外部请求', sub: '零 CDN / 零外链 / 本地渲染' },
];

export default function StatsBanner() {
  return (
    <section className="stats-banner reveal" aria-label="关键数字">
      <div className="stats-inner">
        {STATS.map((s, i) => (
          <div className="stat" key={s.label} style={{ '--delay': `${i * 0.06}s` } as React.CSSProperties}>
            <div className="stat-n">{s.n}</div>
            <div className="stat-label">{s.label}</div>
            <div className="stat-sub">{s.sub}</div>
          </div>
        ))}
      </div>
    </section>
  );
}
