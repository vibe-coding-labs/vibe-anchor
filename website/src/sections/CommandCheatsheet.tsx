const GROUPS: { title: string; cmds: [string, string][] }[] = [
  {
    title: '开工 & 切换',
    cmds: [
      ['vc new claude', '当前目录起会话（同目录可多会话）'],
      ['vc new codex', '用其他 AI CLI（自动适配续跑参数）'],
      ['vc <目标>', '裸目标接管：会话名 / 短号 2 / vibe-anchor-2 / session-id 前缀 / 目录 / 启动器脚本'],
      ['vc list / va', '列表与 TUI（行/树视图、折叠、过滤）'],
    ],
  },
  {
    title: '人机协同',
    cmds: [
      ['Ctrl-z', '离开 attach（会话继续后台跑，mode 自动恢复）'],
      ['vc detach <目标>', '踢掉所有客户端'],
      ['vc release <目标>', '交还 auto'],
      ['vc kill <目标> -y', '关闭并移除会话'],
    ],
  },
  {
    title: 'Goal 自动闭环',
    cmds: [
      ['/vibe-goal <目标>', '全自动：plan → 调研 → 拆任务 → start → 立刻开工'],
      ['vibe-anchor goal verify', '逐项 PASS/FAIL 验收自检'],
      ['vibe-anchor goal review / retro / audit', '审查产物 / 复盘 / 运行审计'],
      ['vibe-anchor goal rotate', '上下文将满：归档 + handoff.md + 干净重建'],
    ],
  },
  {
    title: '巡检 & 排障',
    cmds: [
      ['va doctor [--fix]', '体检：tmux、AI CLI、launcher、linger、补全'],
      ['va keep --all', '保活巡检（idle 催跑 / working 卡死 / waiting 只提醒 / retrying 不打扰）'],
      ['va ensure', '按 registry 重建消失/死掉的会话（timer 每分钟）'],
      ['vibe-anchor goal watchdog --auto', 'goal 兜底驱动（死会话重建、空闲催跑、超阈值 rotate）'],
    ],
  },
];

export default function CommandCheatsheet() {
  return (
    <section className="section" id="cheatsheet">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">命令速查</span>
          <h2 className="section-title">常用命令一页看完</h2>
          <p className="section-lead">完整的命令、配置、状态判据都在仓库 README；这里是最常用的 16 条。</p>
        </div>
        <div className="grid-2">
          {GROUPS.map((g, i) => (
            <div className="cap-card reveal" key={g.title} style={{ '--delay': `${i * 0.05}s` } as React.CSSProperties}>
              <h3 style={{ fontSize: 16, fontWeight: 700, marginBottom: 12 }}>{g.title}</h3>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                {g.cmds.map(([cmd, desc]) => (
                  <div key={cmd} style={{ display: 'flex', flexDirection: 'column', gap: 2 }}>
                    <code style={{ alignSelf: 'flex-start' }}>{cmd}</code>
                    <span style={{ color: 'var(--muted)', fontSize: 13 }}>{desc}</span>
                  </div>
                ))}
              </div>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}
