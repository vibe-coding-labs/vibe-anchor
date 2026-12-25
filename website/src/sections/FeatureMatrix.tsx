import { Table, Tag } from 'antd';

interface Row {
  key: string;
  feature: string;
  group: string;
  cmd: string;
  desc: string;
}

const ROWS: Row[] = [
  { key: 'anchor', group: '会话', feature: 'tmux 锚定', cmd: 'vc new <launcher>', desc: '独立 tmux server，断线 7×24 跑；同目录可多会话' },
  { key: 'list', group: '会话', feature: '列表 / TUI 树形', cmd: 'vc list / va', desc: '行/树视图、折叠、过滤、翻页；状态列 working/idle/waiting/retrying' },
  { key: 'target', group: '会话', feature: '裸目标简写', cmd: 'vc <目标>', desc: '会话名/短号/序号/session-id 前缀/目录/启动器脚本（会话优先）' },
  { key: 'hold', group: '会话', feature: '接管即 hold', cmd: 'vc <目标>', desc: '进入 hold 自动暂停该目录 goal，离开自动交还 auto' },
  { key: 'tab', group: '效率', feature: 'tab 补全', cmd: 'vc <TAB>', desc: '会话 + 启动器脚本一起补，会话优先、去重；UUID 前缀只补 id' },
  { key: 'keep', group: '效率', feature: '保活巡检', cmd: 'va keep --all', desc: 'idle 催跑 / working 卡死 Esc+continue / waiting 只提醒 / retrying 不打扰' },
  { key: 'goal', group: 'Goal', feature: '目标拆解 + 自动续跑', cmd: '/vibe-goal <目标>', desc: 'plan→调研→task-add→start；Stop hook 每轮自动续跑' },
  { key: 'budget', group: 'Goal', feature: '预算三维计量', cmd: 'goal start --turns/--tokens/--minutes', desc: 'tokens 含 cache_read；≥80% 预警；耗尽 budget-limited；extend 续' },
  { key: 'gate', group: 'Goal', feature: '阶段门控 + 方法论', cmd: 'goal task-add --methodology tdd', desc: '6 套模板；阶段没过完 achieve 被拒；strict 不可跳阶段' },
  { key: 'verify', group: 'Goal', feature: '证据 + validate 门禁', cmd: 'goal evidence / achieve / verify', desc: '逐条证据可复核；validate 连续 N 轮；goal verify 逐项 PASS/FAIL' },
  { key: 'review', group: 'Goal', feature: '审查新鲜度 + 复盘', cmd: 'goal review / retro / audit', desc: '改动指纹过期即拒；report/audit.json/retro.md 产物' },
  { key: 'rotate', group: '自愈', feature: '上下文自愈 rotate', cmd: 'goal rotate', desc: '归档旧 transcript + handoff.md，干净上下文重建，新会话先读交接' },
  { key: 'watchdog', group: '自愈', feature: 'watchdog 兜底', cmd: 'goal watchdog --auto', desc: '死会话重建 / 空闲催跑去重退避 / 预算耗尽自动停 / retrying 不打扰' },
  { key: 'tools', group: '生态', feature: '多 AI 工具', cmd: 'vc new codex / opencode / gemini', desc: '内置 AI CLI 白名单 + cc-* 包装器 + 任意脚本；续跑参数自动适配' },
];

export default function FeatureMatrix() {
  const columns = [
    {
      title: '分组',
      dataIndex: 'group',
      key: 'group',
      width: 84,
      render: (g: string) => <Tag>{g}</Tag>,
    },
    {
      title: '能力',
      dataIndex: 'feature',
      key: 'feature',
      width: 190,
      render: (f: string) => <strong style={{ color: 'var(--ink)' }}>{f}</strong>,
    },
    {
      title: '命令',
      dataIndex: 'cmd',
      key: 'cmd',
      width: 260,
      render: (c: string) => <code>{c}</code>,
    },
    {
      title: '说明',
      dataIndex: 'desc',
      key: 'desc',
    },
  ];
  return (
    <section className="section section-alt" id="matrix">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">功能矩阵</span>
          <h2 className="section-title">一张表看清全部能力与对应命令</h2>
          <p className="section-lead">从会话锚定到 Goal 闭环、自愈与多工具生态，每项能力都落到可敲的命令。</p>
        </div>
        <div className="reveal" style={{ overflowX: 'auto' }}>
          <Table
            columns={columns}
            dataSource={ROWS}
            pagination={false}
            size="middle"
            rowKey="key"
            style={{ minWidth: 760 }}
          />
        </div>
      </div>
    </section>
  );
}
