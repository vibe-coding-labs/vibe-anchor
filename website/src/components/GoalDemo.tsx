import { useEffect, useState } from 'react';

interface Task {
  id: string;
  title: string;
  phases: string[];
  gates: { name: string; state: 'pending' | 'on' | 'pass' | 'blocked' }[];
  state: 'pending' | 'active' | 'achieved';
  evidence: number;
  validate: string;
}

const TASKS: Task[] = [
  {
    id: 'T1',
    title: '阶段门控：Phase 状态机',
    phases: ['research', 'plan', 'implement', 'review', 'verify'],
    gates: [
      { name: '阶段未过', state: 'blocked' },
      { name: 'validate 1/2 轮', state: 'on' },
      { name: '证据 #1', state: 'pass' },
    ],
    state: 'pending',
    evidence: 0,
    validate: 'cargo test',
  },
  {
    id: 'T2',
    title: '方法论模板 tdd / debug',
    phases: ['red', 'green', 'refactor', 'review'],
    gates: [
      { name: '阶段 4/4 通过', state: 'pending' },
      { name: 'validate 2/2 轮', state: 'pending' },
      { name: '证据 2/2', state: 'pending' },
    ],
    state: 'pending',
    evidence: 0,
    validate: 'cargo test',
  },
  {
    id: 'T3',
    title: '交付报告 + retro 复盘',
    phases: ['research', 'implement', 'review', 'verify'],
    gates: [
      { name: '阶段 4/4 通过', state: 'pending' },
      { name: 'validate 2/2 轮', state: 'pending' },
      { name: '证据 2/2', state: 'pending' },
    ],
    state: 'pending',
    evidence: 0,
    validate: 'cargo test',
  },
];

const STAGES = [
  { t: 'goal start --turns 100 --tokens 5m --minutes 240', ms: 1600 },
  { t: 'phase 1/5 research：读代码/文档/测试，写清现状与影响面', ms: 1700 },
  { t: 'validate 第 1 轮通过（1/2）', ms: 1500 },
  { t: 'validate 第 2 轮通过（2/2）→ 自动记 #1', ms: 1700 },
  { t: 'phase 5/5 verify：证据 #2 → goal achieve', ms: 1700 },
  { t: 'T1 achieved ✓ → 下一个任务 T2', ms: 1900 },
];

/** Goal 自动闭环动画：任务阶段推进 → validate 连续通过 → 证据 → achieve。 */
export default function GoalDemo() {
  const [step, setStep] = useState(0);

  useEffect(() => {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      setStep(4);
      return;
    }
    const cur = STAGES[step % STAGES.length];
    const t = window.setTimeout(() => setStep((s) => (s + 1) % STAGES.length), cur.ms);
    return () => window.clearTimeout(t);
  }, [step]);

  const s = step % STAGES.length;
  // 根据步骤展开动作
  const t1Achieved = s >= 5;
  const validatePassed = s >= 4 ? 2 : s === 2 ? 1 : 0;
  const phasesDone = s >= 4;

  const tasks: Task[] = TASKS.map((t, i) => {
    if (i === 0) {
      return {
        ...t,
        state: t1Achieved ? 'achieved' : 'active',
        phases: t.phases,
        evidence: s >= 4 ? 2 : s === 3 ? 1 : 0,
        gates: [
          { name: phasesDone ? '阶段 5/5 通过' : s >= 1 ? '阶段 3/5' : '阶段 0/5', state: phasesDone ? 'pass' : s >= 1 ? 'on' : 'pending' },
          { name: `validate ${validatePassed}/2 轮`, state: validatePassed >= 2 ? 'pass' : 'on' },
          { name: `证据 ${s >= 4 ? 2 : s === 3 ? 1 : 0}/2`, state: s >= 4 ? 'pass' : 'pending' },
        ],
      };
    }
    return t;
  });

  const feedLines = STAGES.slice(0, s + 1).map((x) => x.t);

  return (
    <div className="goal-demo" aria-label="Goal 自动闭环演示动画">
      <div className="goal-budget">
        <span>turns {Math.min(7 + Math.floor(s / 2), 12)}/100</span>
        <span>tokens 1.2m/5m</span>
        <div className="budget-bar">
          <i style={{ width: `${20 + s * 8}%` }} />
        </div>
        <span>已完成 1/3</span>
      </div>
      {tasks.map((t) => (
        <div key={t.id} className={`goal-task ${t.state}`}>
          <div className="goal-task-head">
            <span className="t-id">{t.id}</span>
            <span>{t.title}</span>
            <span className="t-state">
              {t.state === 'pending' ? 'pending' : t.state === 'active' ? 'active' : 'achieved ✓'}
            </span>
          </div>
          <div className="goal-gates">
            {t.gates.map((g, gi) => (
              <span key={g.name} className={`goal-gate ${g.state === 'pending' ? '' : g.state}`}>
                {g.state === 'blocked' ? '⛔ ' : g.state === 'pass' ? '✓ ' : g.state === 'on' ? '▶ ' : '· '}
                {g.name}

              </span>
            ))}
          </div>
          {t.state === 'active' && s === 1 ? (
            <div className="goal-gates" style={{ marginTop: 6 }}>
              {t.phases.map((p, pi) => (
                <span key={p} className={`goal-gate ${pi < Math.min(3, s + 2) ? 'pass' : pi === Math.min(3, s + 2) ? 'on' : ''}`}>
                  {p}
                </span>
              ))}
            </div>
          ) : null}
        </div>
      ))}
      <div className="goal-feed">
        <div className="term-line t-dim">── goal 运行日志 ──</div>
        {feedLines.map((l, i) => (
          <div className="feed-line anim-fade-up" key={i}>
            <span className="t-dim">{String(i + 1).padStart(2, '0')}</span>{' '}
            <span className="t-cyan">›</span>{' '}
            <span className={i === feedLines.length - 1 ? 't-green' : ''}>{l}</span>
          </div>
        ))}
      </div>
    </div>
  );
}
