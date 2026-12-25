import GoalDemo from '../components/GoalDemo';
import { LazyGoal3D } from '../components/LazyScene';
import { Tag } from 'antd';

const PILLARS = [
  { t: '预算三维', d: 'turns / tokens（含 cache_read）/ minutes 精确计量；≥80% 预警、耗尽自动停，extend 可续。' },
  { t: '证据验收', d: '每条验收标准都要有具体证据（文件:行号/命令/输出），validate 连续通过 N 轮只自动记 #1。' },
  { t: '阶段门控', d: 'standard / tdd / debug / refactor / review / light 模板；当前阶段要求写在续跑提示最前，没过完不能 achieve。' },
  { t: '分级自适应', d: 'kind/risk 决定 strict/standard/light：风险高或修 bug 更严（validate 3 轮 + 审查产物），文档小改更轻。' },
  { t: '上下文自愈', d: 'transcript 超阈值 → rotate：归档旧对话 + 写 handoff.md，干净上下文重建，新会话先读交接记录。' },
  { t: '兜底驱动', d: 'Stop hook 自动续跑；watchdog 定时兜底（死会话重建 / 空闲催跑 / 去重退避 / retrying 不打扰）。' },
];

export default function GoalSection() {
  return (
    <section className="section section-alt" id="goal">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">Goal 模式</span>
          <h2 className="section-title">不是「再喊 AI 继续」，而是有门禁的自动闭环</h2>
          <p className="section-lead">
            /vibe-goal 把目标拆成任务，Stop hook 每轮自动把你带回循环；但「做完了」不算完——阶段、validate、证据、审查都过才放行。
          </p>
        </div>
        <div className="grid-2" style={{ marginBottom: 22 }}>
          <div className="demo-card reveal">
            <LazyGoal3D className="scene3d-tall" />
            <h3>3D · 门控轨道</h3>
            <p>阶段门控 → validate 连续轮次 → 证据 → achieve 依次点亮；未通过的门是红色屏障，全部通过时粒子上升。</p>
          </div>
          <div className="demo-card reveal">
            <GoalDemo />
            <h3>任务列表版</h3>
            <p>真实任务清单视角：阶段进度、validate 轮数、证据条数与运行日志。</p>
          </div>
        </div>
        <div className="grid-3" style={{ marginTop: 22 }}>
          {PILLARS.map((p, i) => (
            <div className="cap-card reveal" key={p.t} style={{ '--delay': `${i * 0.04}s` } as React.CSSProperties}>
              <div style={{ marginBottom: 6 }}>
                <Tag color="gold">{p.t}</Tag>
              </div>
              <p style={{ color: 'var(--ink-soft)', fontSize: 14 }}>{p.d}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
