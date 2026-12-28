import GoalDemo from '../components/GoalDemo';
import { Tag } from 'antd';

const PILLARS = [
  { t: '预算三维', d: 'turns / tokens / minutes 精确计量；≥80% 预警、耗尽自动停，extend 可续。' },
  { t: '证据验收', d: '每条标准都要有具体证据；validate 连续通过才放行，敷衍与重复会被拒。' },
  { t: '阶段门控', d: '阶段没走完不能 achieve；高风险 / 修 bug 自动 strict 门控。' },
  { t: '方法论模板', d: '6 套模板：standard / tdd / debug / refactor / review / light。' },
  { t: '上下文自愈', d: 'transcript 超阈值 → rotate：归档旧对话 + 写 handoff，干净上下文重建。' },
  { t: '兜底与交付', d: 'Stop hook 自动续跑 + watchdog 兜底；交付 report / audit / retro / handoff。' },
];

export default function GoalSection() {
  return (
    <section className="section section-alt" id="goal">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">Goal 闭环</span>
          <h2 className="section-title">不是「再喊 AI 继续」，而是有门禁的自动闭环</h2>
          <p className="section-lead">/vibe-goal 拆任务、自动续跑；但「做完了」不算完，阶段、validate、证据都过才放行。</p>
        </div>
        <div className="demo-showcase reveal">
          <div className="demo-copy">
            <h3>任务列表视角</h3>
            <p>真实任务清单：每个任务带阶段进度、validate 轮数、证据条数与运行日志。</p>
            <ul className="demo-points">
              <li>
                <strong>目标拆解</strong>：<code>/vibe-goal 目标</code> → plan → task-add（3~8 个可验收任务）
              </li>
              <li>
                <strong>自动续跑</strong>：Stop hook 每轮返回当前任务 + 验收标准 + 下一步指令
              </li>
              <li>
                <strong>证据门禁</strong>：<code>goal evidence --criterion N</code> 必须带真实锚点
              </li>
            </ul>
          </div>
          <div className="demo-visual">
            <GoalDemo />
          </div>
        </div>
        <div className="grid-3" style={{ marginTop: 22 }}>
          {PILLARS.map((p, i) => (
            <div className="cap-card reveal" key={p.t} style={{ '--delay': `${i * 0.04}s` } as React.CSSProperties}>
              <div style={{ marginBottom: 6 }}>
                <Tag color="red">{p.t}</Tag>
              </div>
              <p style={{ color: 'var(--ink-soft)', fontSize: 14 }}>{p.d}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
