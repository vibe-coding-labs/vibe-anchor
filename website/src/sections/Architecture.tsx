/** 架构分层图（纯 SVG，零外部依赖）：客户端 → tmux → 会话状态 → goal/watchdog 引擎。 */
const LAYERS = [
  {
    y: 18,
    title: '客户端层',
    color: '#38bdf8',
    boxes: [
      { x: 24, w: 120, t: 'SSH 终端' },
      { x: 164, w: 120, t: 'vc / va CLI' },
      { x: 304, w: 120, t: 'TUI 列表' },
      { x: 444, w: 120, t: 'statusbar' },
    ],
  },
  {
    y: 106,
    title: 'tmux 层',
    color: '#7dd3fc',
    boxes: [
      { x: 24, w: 260, t: '独立 socket · tmux -L va' },
      { x: 304, w: 260, t: '会话 pane（Claude / Codex / OpenCode / 脚本）' },
    ],
  },
  {
    y: 194,
    title: '状态层',
    color: '#fbbf24',
    boxes: [
      { x: 24, w: 120, t: 'working' },
      { x: 164, w: 120, t: 'idle' },
      { x: 304, w: 120, t: 'waiting' },
      { x: 444, w: 120, t: 'retrying' },
    ],
  },
  {
    y: 282,
    title: '引擎层',
    color: '#34d399',
    boxes: [
      { x: 24, w: 150, t: 'goal 闭环 · 阶段门控' },
      { x: 194, w: 120, t: 'Stop hook' },
      { x: 334, w: 110, t: 'watchdog' },
      { x: 464, w: 100, t: 'systemd' },
    ],
  },
];

export default function Architecture() {
  return (
    <section className="section section-alt" id="architecture">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">架构</span>
          <h2 className="section-title">四层结构，一眼看懂怎么运作</h2>
          <p className="section-lead">客户端只是可随时进出的入口；会话、状态与自动化引擎各司其职。</p>
        </div>
        <div className="arch-wrap reveal">
          <svg viewBox="0 0 600 390" className="arch-svg" role="img" aria-label="vibe-anchor 四层架构图：客户端层、tmux 层、状态层、引擎层">
            <defs>
              <linearGradient id="archBg" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stopColor="#0e1721" />
                <stop offset="100%" stopColor="#0a1016" />
              </linearGradient>
            </defs>
            <rect x="2" y="2" width="596" height="386" rx="18" fill="url(#archBg)" stroke="#1f2b3b" />
            {LAYERS.map((L, li) => (
              <g key={L.title}>
                <text x="24" y={L.y + 14} fill={L.color} fontSize="12" fontWeight="700" letterSpacing="1.5">
                  {L.title.toUpperCase()}
                </text>
                <line x1="24" y1={L.y + 22} x2="576" y2={L.y + 22} stroke="#1a2635" strokeWidth="1" />
                {L.boxes.map((b) => (
                  <g key={b.t}>
                    <rect
                      x={b.x}
                      y={L.y + 30}
                      width={b.w}
                      height="40"
                      rx="9"
                      fill="#101a24"
                      stroke={L.color}
                      strokeOpacity="0.45"
                    />
                    <text
                      x={b.x + b.w / 2}
                      y={L.y + 55}
                      fill="#d5e1ed"
                      fontSize="11.5"
                      textAnchor="middle"
                      fontWeight="600"
                    >
                      {b.t}
                    </text>
                  </g>
                ))}
                {li < LAYERS.length - 1 ? (
                  <path
                    d={`M300 ${L.y + 72} L300 ${L.y + 86}`}
                    stroke="#2c4a66"
                    strokeWidth="1.5"
                    markerEnd="url(#arrow)"
                  />
                ) : null}
              </g>
            ))}
            <defs>
              <marker id="arrow" markerWidth="8" markerHeight="8" refX="4" refY="4" orient="auto">
                <path d="M0,0 L8,4 L0,8 Z" fill="#2c4a66" />
              </marker>
            </defs>
          </svg>
        </div>
      </div>
    </section>
  );
}
