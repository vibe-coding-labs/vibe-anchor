const ROWS: { dim: string; without: string; with_: string }[] = [
  { dim: 'SSH 断线 / 合盖', without: 'elysia/终端一关回合就没了，重来得从头说', with_: '会话跑在独立 tmux server，断线照常跑，重连 vc 一把接回' },
  { dim: '多项目多会话', without: '十几个终端窗口切来切去，谁卡住不知道', with_: 'vc list / va TUI 一张表：状态、目录、时长、谁在等确认' },
  { dim: '人机协同', without: 'ai 自动跑时你一打字就打架', with_: '接管即 hold（goal 暂停），离开自动交还 auto' },
  { dim: '长任务上下文', without: '越跑越长，爆窗口或压缩失忆', with_: '超阈值 rotate：归档旧对话 + handoff.md，干净上下文续上' },
  { dim: '模型 503 / 空转', without: '重试时被灌消息、卡死了没人管', with_: 'retrying 不打扰不打断；watchdog 定时兜底 + 去重退避 + 停滞告警' },
  { dim: '交付质量', without: 'AI 说「完成了」——测试跑没跑？证据呢？', with_: '阶段门控 + validate 连续 N 轮 + 逐条证据 + strict 审查产物 + 复盘' },
  { dim: '预算控制', without: '跑一夜不关，不知道烧了多少', with_: 'turns/tokens/minutes 三轴计量（含 cache_read）+ 80% 预警 + 超预算自动停' },
  { dim: '接不同 AI 工具', without: '一个工具一套用法，切来切去', with_: 'Claude Code / Codex / OpenCode / 任意脚本统一 vc <目标> 入口 + tab 补全' },
  { dim: '可追溯交付', without: '过程散落在聊天记录里', with_: 'report.md + audit.json + retro.md：任务/证据/预算利用率/卡点复盘' },
];

export default function ValueCompare() {
  return (
    <section className="section section-alt" id="compare">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">价值对比</span>
          <h2 className="section-title">同样跑 AI，多了这些确定性</h2>
          <p className="section-lead">不是替代 AI 工具，而是给「长期、多会话、无人值守地跑 AI」补上基础设施。</p>
        </div>
        <div className="grid-2" style={{ marginBottom: 26 }}>
          {[
            { t: '多会话并行推进', d: '同一项目多个会话、不同目录的会话同时跑；一张表看清谁 working、谁 idle、谁在等确认——不用来回切窗口。' },
            { t: '无人值守的闭环', d: 'goal + watchdog + systemd timer 三层兜底：SSH 断了、会话死了、空闲了、上下文满了，都能自动把 AI 拉回来继续干。' },
            { t: '方法论驱动的质量', d: '把 TDD（先红后绿）、根因调试（复现→假设→修复→回归）、重构基线、审查清单固化成阶段门控；风险越高质量门槛越严。' },
            { t: '可追溯的交付物', d: 'report.md（任务/验收标准/逐条证据）、audit.json（预算利用率/事件统计）、retro.md（卡点与改进）、handoff.md（换会话交接）。' },
          ].map((v, i) => (
            <div className="cap-card reveal" key={v.t} style={{ '--delay': `${i * 0.05}s` } as React.CSSProperties}>
              <span className="answer-tag">还能展现的价值</span>
              <h3 style={{ fontSize: 17, fontWeight: 700, marginBottom: 8 }}>{v.t}</h3>
              <p style={{ color: 'var(--muted)', fontSize: 14 }}>{v.d}</p>
            </div>
          ))}
        </div>
        <div className="reveal" style={{ overflowX: 'auto' }}>
          <table className="compare-table">
            <thead>
              <tr>
                <th style={{ width: '20%' }}>维度</th>
                <th style={{ width: '36%' }}>裸跑在终端里</th>
                <th className="good" style={{ width: '44%' }}>用 vibe-anchor</th>
              </tr>
            </thead>
            <tbody>
              {ROWS.map((r) => (
                <tr key={r.dim}>
                  <td style={{ fontWeight: 700, color: 'var(--ink)' }}>{r.dim}</td>
                  <td className="bad">
                    <span className="cross">✗</span>
                    {r.without}
                  </td>
                  <td className="good">
                    <span className="check">✓</span>
                    {r.with_}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </section>
  );
}
