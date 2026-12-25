import { Tabs, Tag } from 'antd';

interface Method {
  key: string;
  label: string;
  desc: string;
  phases: string[];
  when: string;
}

const METHODS: Method[] = [
  {
    key: 'standard',
    label: 'standard 标准',
    desc: '调研 → 方案 → 实现 → 自审 → 验证 → 回顾，中风险任务默认流程。',
    phases: ['research', 'plan', 'implement', 'review', 'verify', 'retro'],
    when: '新功能 feat（medium）',
  },
  {
    key: 'tdd',
    label: 'tdd 测试先行',
    desc: '先写会失败的测试看到红色输出，再写最小实现跑绿，重构仍绿，最后审查。',
    phases: ['red', 'green', 'refactor', 'review'],
    when: '核心逻辑 / 容易回归的功能',
  },
  {
    key: 'debug',
    label: 'debug 根因调试',
    desc: '最小复现 → 验证假设定位根因 → 最小修复 → 加回归测试 → 验证。禁止盲改。',
    phases: ['reproduce', 'hypothesis', 'fix', 'regression', 'verify'],
    when: '修 bug（kind=fix 自动 strict）',
  },
  {
    key: 'refactor',
    label: 'refactor 重构',
    desc: '先确认基线测试绿 + 保护行为清单，小步等价变换每步全绿，不改变外部行为。',
    phases: ['baseline', 'step', 'verify'],
    when: '重构 / 代码整理',
  },
  {
    key: 'review',
    label: 'review 审查',
    desc: '按审查清单逐条检查 → 问题清单（含文件:行号/证据）→ 修复 → 验证。',
    phases: ['checklist', 'findings', 'fix', 'verify'],
    when: '审查 PR / 安全隐患排查',
  },
  {
    key: 'light',
    label: 'light 轻量',
    desc: '实现 → 验证 两步走；低风险任务不必走全套调研/方案。',
    phases: ['implement', 'verify'],
    when: 'docs / chore / risk=low（自动）',
  },
];

const TIERS = [
  {
    tier: 'strict',
    color: 'red',
    trigger: 'risk=high 或 kind=fix / security',
    rules: ['所有阶段不可跳过', 'regression 阶段必须 passed', 'validate 默认连续 3 轮', 'review 阶段必须有审查产物'],
  },
  {
    tier: 'standard',
    color: 'cyan',
    trigger: '默认（medium / feat）',
    rules: ['validate 默认连续 2 轮', 'review / verify 不可跳过', '其余阶段可显式 skip（须写理由）'],
  },
  {
    tier: 'light',
    color: 'green',
    trigger: 'risk=low 或 kind=docs / chore（未显式给 methodology 时自动用 light 模板）',
    rules: ['validate 默认 1 轮', '仅 verify 不可跳过', '自动套用 light 阶段模板'],
  },
];

export default function MethodologySection() {
  return (
    <section className="section" id="methodology">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">方法论 & 分级</span>
          <h2 className="section-title">不同任务，用不同「怎么干」的流程</h2>
          <p className="section-lead">
            task-add --methodology / --kind / --risk 决定阶段门控强度：不是一刀切，该严的严、该轻的轻。
          </p>
        </div>
        <div className="reveal" style={{ marginBottom: 22 }}>
          <Tabs
            defaultActiveKey="standard"
            items={METHODS.map((m) => ({
              key: m.key,
              label: m.label,
              children: (
                <div className="tool-card" style={{ border: 'none', background: 'transparent', padding: 0 }}>
                  <p style={{ color: 'var(--ink-soft)', fontSize: 15, marginBottom: 12 }}>{m.desc}</p>
                  <div className="goal-gates" style={{ marginBottom: 12 }}>
                    {m.phases.map((p, i) => (
                      <span key={p} className={`goal-gate ${i === m.phases.length - 1 ? 'pass' : 'on'}`}>
                        <span className="t-dim">{i + 1}.</span> {p}
                      </span>
                    ))}
                  </div>
                  <p style={{ color: 'var(--muted)', fontSize: 13 }}>
                    <strong>适用：</strong>
                    {m.when}
                  </p>
                </div>
              ),
            }))}
          />
        </div>
        <div className="grid-3">
          {TIERS.map((t, i) => (
            <div className="cap-card reveal" key={t.tier} style={{ '--delay': `${i * 0.05}s` } as React.CSSProperties}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
                <Tag color={t.color}>{t.tier}</Tag>
                <span style={{ fontSize: 12, color: 'var(--muted)' }}>gate tier</span>
              </div>
              <p style={{ color: 'var(--ink-soft)', fontSize: 13, marginBottom: 10 }}>
                <strong>触发：</strong>
                {t.trigger}
              </p>
              <ul style={{ margin: 0, paddingLeft: 18, color: 'var(--muted)', fontSize: 13.5, lineHeight: 1.9 }}>
                {t.rules.map((r) => (
                  <li key={r}>{r}</li>
                ))}
              </ul>
            </div>
          ))}
        </div>
        <p className="reveal" style={{ textAlign: 'center', color: 'var(--muted)', fontSize: 13, marginTop: 18 }}>
          自定义流程：<code>--methodology custom --phases "a;;b;;c"</code>；<code>goal phase list|next|note|skip|reset</code> 控制推进。
        </p>
      </div>
    </section>
  );
}
