import { Collapse } from 'antd';

const ITEMS = [
  {
    key: 'tmux',
    label: '和直接 tmux new-session 跑 AI 有什么不同？',
    children: (
      <p>
        直接 tmux 只解决「终端不丢」。vibe-anchor 在 tmux 之上做了会话层：按目录隔离的会话命名与 registry、状态识别（working / idle / waiting / retrying / dead，且不把 API 重试误判成 working）、接管即 hold / 离开自动交还、ensure 定时兜底、watchdog 巡检、以及内置 goal 自动闭环。你用 vc 一条命令即可启动、切换、接管、排障，不用记 tmux 命令。
      </p>
    ),
  },
  {
    key: 'hold',
    label: '我接管会话时，AI 会不会和人抢输入？',
    children: (
      <p>
        不会。vc 进入会话即把该会话切到 hold 模式，并且把该目录正在跑的 goal 自动暂停（paused_by=human-attached），Stop hook 立刻放行不再续跑；最后一个客户端脱离后自动恢复 pursuing 和之前的 mode。多个客户端共用同一会话时保持暂停，直到最后一个离开。
      </p>
    ),
  },
  {
    key: 'context',
    label: '跑久了上下文撑爆、AI 失忆怎么办？',
    children: (
      <p>
        continuation prompt 会持续观察 transcript 体量，超过 rotate 阈值（默认 40 MiB）就提示先落证据再 <code>goal rotate</code>：旧 transcript 归档、写出 handoff.md（目标 / 当前任务 / 验收标准 / 已有证据 / 下一步），然后用干净上下文重建会话（不再 --continue 复灌旧历史）；新会话的 SessionStart / Stop hook 首段要求先读 handoff.md 接上。
      </p>
    ),
  },
  {
    key: 'retrying',
    label: '模型网关 503 重试时，watchdog 会不会乱发消息？',
    children: (
      <p>
        不会。status.rs 只扫屏幕底部活跃区识别 retrying（503 / retrying in / attempt N/M / 中文正在重试），watchdog 和 keep 对 retrying 会话直接跳过：不投递、不打断、不 rotate。已停止重试的 <code>Goal paused after 3 automatic retries …</code> 会被判为 idle 而不是 retrying，避免误判。
      </p>
    ),
  },
  {
    key: 'tools',
    label: '支持哪些 AI 工具？自定义脚本行不行？',
    children: (
      <p>
        内置 Claude Code、Codex、OpenCode、Gemini 等 AI CLI 白名单，续跑参数按工具自动适配（claude → <code>--continue</code>、codex → <code>resume --last</code>、opencode → <code>--continue</code>、gemini → <code>--resume</code>）；<code>cc-*</code> 包装器和任意可执行脚本（<code>vc new ./my-agent.sh</code>）同样可用，<code>vc &lt;启动器脚本&gt;</code> 没匹配到会话时自动新建。
      </p>
    ),
  },
  {
    key: 'security',
    label: '安全吗？会联网上传数据吗？',
    children: (
      <p>
        纯本地运行：单文件 Rust CLI，无遥测、无外部请求（本官网除右上角 Star 数向 GitHub API 发一次请求外，其余资源全部本地打包）。状态存在项目 <code>.vibe-anchor/goal/</code> 目录并默认被 gitignore；启动脚本权限 0600，会清掉外层 Claude 注入的 <code>CLAUDE*</code> / <code>TMUX*</code> 环境变量，只保留你的 <code>ANTHROPIC_*</code> 等模型配置。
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
        <div className="reveal" style={{ maxWidth: 860, margin: '0 auto' }}>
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
