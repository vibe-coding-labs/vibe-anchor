import { Tag } from 'antd';

const TOOLS = [
  {
    name: 'Claude Code',
    cmd: 'vc new claude',
    resume: '--continue',
    state: '完整状态识别（working/idle/waiting/retrying、/goal active）',
    color: 'cyan',
    note: '原生支持；cc-* 包装器（cc-agent-001 等）可接任意网关/模型。',
  },
  {
    name: 'Codex CLI',
    cmd: 'vc new codex',
    resume: 'resume --last',
    state: 'TUI idle/working/waiting 识别（Ask Codex / esc to queue / 信任确认）',
    color: 'green',
    note: 'codex 不接受 --continue，vibe-anchor 按工具映射续跑参数；vc codex 自动建会话。',
  },
  {
    name: 'OpenCode',
    cmd: 'vc new opencode',
    resume: '--continue',
    state: 'idle（Ask anything / tab agents）/ working（esc interrupt）',
    color: 'purple',
    note: '同样支持 --continue 续上次会话。',
  },
  {
    name: 'Gemini CLI',
    cmd: 'vc new gemini',
    resume: '--resume',
    state: '通用 idle/working 判据',
    color: 'blue',
    note: '未在 PATH 时 doctor 标「可选」，装上即用。',
  },
  {
    name: '其他 AI CLI',
    cmd: 'qwen / aider / cursor-agent / amp / droid / goose / crush / kimi / cline',
    resume: '不自动加（--arg 自定义）',
    state: '通用判据',
    color: 'default',
    note: '内置白名单直接可用；不在名单里的用路径或 [launchers] 别名。',
  },
  {
    name: '自定义脚本 / 网关包装器',
    cmd: 'vc ./my-agent.sh 或 vc cc-agent-001',
    resume: '由脚本自己控制',
    state: '通用判据',
    color: 'gold',
    note: '任意可执行脚本都能当启动器；vc <脚本名> 没匹配到会话时自动新建。',
  },
];

export default function ToolsSection() {
  return (
    <section className="section" id="tools">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">支持的工具</span>
          <h2 className="section-title">不绑定 Claude Code，AI CLI 都能锚</h2>
          <p className="section-lead">
            vibe-anchor 的本质是「把任意终端 TUI 程序锚在 tmux 里」；续跑参数、状态识别按工具适配，其他工具走通用兜底。
          </p>
        </div>
        <div className="grid-3">
          {TOOLS.map((t, i) => (
            <div className="tool-card reveal" key={t.name} style={{ '--delay': `${i * 0.04}s` } as React.CSSProperties}>
              <div className="tool-head">
                <h3>{t.name}</h3>
                <Tag color={t.color}>{t.cmd.startsWith('vc ') ? t.cmd : '启动器'}</Tag>
              </div>
              <div className="tool-cmd">$ {t.cmd}</div>
              <p style={{ color: 'var(--ink-soft)', fontSize: 13 }}>
                <strong>续跑：</strong>
                <code>{t.resume}</code>
              </p>
              <p>
                <strong>状态：</strong>
                {t.state}
              </p>
              <p style={{ fontSize: 13 }}>{t.note}</p>
            </div>
          ))}
        </div>
        <p className="reveal" style={{ textAlign: 'center', color: 'var(--muted)', fontSize: 13, marginTop: 18 }}>
          <code>vibe-anchor doctor</code> 会列出内置 AI CLI 是否在 PATH；<code>vc &lt;TAB&gt;</code> 一并补全会话与启动器。
        </p>
      </div>
    </section>
  );
}
