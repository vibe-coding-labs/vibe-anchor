import { useEffect, useState } from 'react';

const STEPS = ['SSH 连接', '跑长任务', '网络断了', '会话仍在', '重连接管', '交还自动'];

/** SSH 断线 → tmux 会话继续跑 → 重连接管 的时序动画。 */
export default function SshDemo() {
  const [active, setActive] = useState(0);

  useEffect(() => {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      setActive(3);
      return;
    }
    const t = window.setInterval(() => setActive((a) => (a + 1) % STEPS.length), 1600);
    return () => window.clearInterval(t);
  }, []);

  const connected = active <= 1 || active >= 4;
  const caption =
    active === 0
      ? '终端连到机器，开始干活'
      : active === 1
        ? 'Claude / Codex 在 tmux 会话里持续输出'
        : active === 2
          ? 'SSH 断了（合盖 / 网络抖动）—— 终端消失了'
          : active === 3
            ? '会话还在跑：tmux server 独立于 SSH 连接'
            : active === 4
              ? '重连后 vc 一把接回：同一屏幕、同一个进程'
              : '离开自动交还 auto，watchdog 继续兜底';

  return (
    <div className="ssh-demo" aria-label="SSH 断线恢复演示动画">
      <div className="ssh-steps">
        {STEPS.map((s, i) => (
          <span key={s} className={`ssh-step ${i === active ? 'on' : i < active ? 'done' : ''}`}>
            {s}
          </span>
        ))}
      </div>
      <div className="ssh-stage">
        <div className={`ssh-node client ${connected ? '' : 'off'}`}>
          <div className="n-title">你的终端</div>
          <div className="n-sub">{connected ? 'SSH 已连接' : '连接断开'}</div>
        </div>
        <div className={`ssh-wire ${connected ? '' : 'down'}`} />
        {connected ? <span className="ssh-pulse" /> : null}
        <div className="ssh-node server">
          <div className="n-title">vibe-anchor</div>
          <div className="n-sub">独立 tmux server</div>
        </div>
        <div className="ssh-node tmux">
          <div className="n-title" style={{ color: 'var(--cyan-soft)' }}>
            va-api-server-1 · running
          </div>
          <div className="n-sub">{active >= 2 && active <= 3 ? 'SSH 断了也在跑' : '持续运行 7×24'}</div>
        </div>
      </div>
      <div className="ssh-caption">{caption}</div>
    </div>
  );
}
