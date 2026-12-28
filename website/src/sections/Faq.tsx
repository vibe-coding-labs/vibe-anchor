import { Collapse } from 'antd';

const ITEMS = [
  {
    key: 'tmux',
    label: '和直接 tmux new-session 跑 AI 有什么不同？',
    children: (
      <p>
        直接 tmux 只解决「终端不丢」。vibe-anchor 在其上加了会话层：按目录隔离的命名与 registry、状态识别、
        接管即 hold / 离开交还、ensure 与 watchdog 兜底、内置 goal 自动闭环。一条 <code>vc</code> 命令做完启动与切换。
      </p>
    ),
  },
  {
    key: 'hold',
    label: '我接管会话时，AI 会不会和人抢输入？',
    children: (
      <p>
        不会。<code>vc</code> 进入会话即切 hold，并暂停该目录正在跑的 goal；最后一个客户端离开后自动恢复 pursuing。
        多个客户端共享同一会话时保持暂停。
      </p>
    ),
  },
  {
    key: 'context',
    label: '跑久了上下文撑爆、AI 失忆怎么办？',
    children: (
      <p>
        续跑提示持续观察 transcript 体量，超 rotate 阈值（默认 40 MiB）就提示先落证据再 <code>goal rotate</code>：
        旧记录归档、写出 <code>handoff.md</code>，再用干净上下文重建会话。
      </p>
    ),
  },
  {
    key: 'retrying',
    label: '模型网关 503 重试时，watchdog 会不会乱发消息？',
    children: (
      <p>
        不会。<code>status.rs</code> 只扫屏幕底部活跃区识别 retrying；watchdog 和 keep 对 retrying 会话直接跳过，
        不投递、不打断、不 rotate。
      </p>
    ),
  },
  {
    key: 'tools',
    label: '支持哪些 AI 工具？自定义脚本行不行？',
    children: (
      <p>
        内置 Claude Code、Codex、OpenCode、Gemini 等白名单，续跑参数自动适配；<code>cc-*</code> 包装器和任意脚本
        （<code>vc new ./my-agent.sh</code>）同样可用。
      </p>
    ),
  },
  {
    key: 'security',
    label: '安全吗？会联网上传数据吗？',
    children: (
      <p>
        纯本地运行：无遥测，除右上角 Star 数向 GitHub API 发一次请求外零外部请求。状态存在 <code>.vibe-anchor/</code>
        并默认 gitignore；启动脚本权限 0600，会清掉外层注入的 <code>CLAUDE*</code> / <code>TMUX*</code> 环境变量。
      </p>
    ),
  },
];

export default function Faq() {
  return (
    <section className="section section-alt" id="faq">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">常见问题</span>
          <h2 className="section-title">上手前最常被问到的几件事</h2>
          <p className="section-lead">机制细节在 README 里有完整说明；这里是短答案。</p>
        </div>
        <div className="reveal" style={{ maxWidth: 780, margin: '0 auto' }}>
          <Collapse
            items={ITEMS}
            bordered={false}
            style={{ background: 'var(--card)', borderRadius: 16, border: '1px solid var(--line-soft)' }}
          />
        </div>
      </div>
    </section>
  );
}
