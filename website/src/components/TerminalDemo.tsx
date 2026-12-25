import { useEffect, useMemo, useRef, useState } from 'react';

interface Row {
  state: 'working' | 'idle' | 'retrying' | 'dead';
  detail: string;
  launcher: string;
  mode: string;
  age: string;
  session: string;
  dir: string;
}

const ROWS: Row[] = [
  { state: 'working', detail: '运行中', launcher: 'claude', mode: 'auto', age: '2h14m', session: 'va-vibe-anchor-2', dir: '~/github/vibe-anchor' },
  { state: 'working', detail: '运行中', launcher: 'cc-agent-002', mode: 'auto', age: '5h40m', session: 'va-example-app-1', dir: '~/github/example-app' },
  { state: 'idle', detail: '等待指令', launcher: 'codex', mode: 'auto', age: '18m', session: 'va-api-server-1', dir: '~/github/api-server' },
  { state: 'retrying', detail: 'API 重试中（503 · retrying in 8s）', launcher: 'cc-opencode-001', mode: 'auto', age: '1h02m', session: 'va-data-etl-3', dir: '~/github/data-etl' },
];

const STATE_COLOR: Record<Row['state'], string> = {
  working: 't-amber',
  idle: 't-green',
  retrying: 't-purple',
  dead: 't-red',
};

function useReducedMotion() {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    setReduced(mq.matches);
    const on = () => setReduced(mq.matches);
    mq.addEventListener?.('change', on);
    return () => mq.removeEventListener?.('change', on);
  }, []);
  return reduced;
}

/** Hero 右侧的终端动画：vibe-anchor 列表 + 接管/断线/自动续跑片段循环播放。 */
export default function TerminalDemo() {
  const reduced = useReducedMotion();
  const [step, setStep] = useState(0);
  const timer = useRef<number | null>(null);

  // 循环脚本：每步停留时间不同
  const script = useMemo(
    () => [
      { text: '$ vc list', kind: 'cmd' as const, ms: 1400 },
      { text: 'show-list', kind: 'list' as const, ms: 3200 },
      { text: '$ vc vibe-anchor-2', kind: 'cmd' as const, ms: 1200 },
      { text: '⏸ 接管会话 va-vibe-anchor-2：该目录的 goal 已暂停，离开后自动恢复。', kind: 'note' as const, ms: 2200 },
      { text: 'mode hold -> hold; tmux attach-session -t va-vibe-anchor-2', kind: 'out' as const, ms: 1800 },
      { text: '── 离开（Ctrl-z）会话在后台继续跑 ──', kind: 'note' as const, ms: 1800 },
      { text: '$ vc ls   # SSH 断线重连后', kind: 'cmd' as const, ms: 1400 },
      { text: 'show-list2', kind: 'list' as const, ms: 3000 },
      { text: '$ vc goal status', kind: 'cmd' as const, ms: 1200 },
      { text: 'goal: va-xxx (pursuing)  cursor: T3  turns 7/100  tokens 1.2m/5m', kind: 'out' as const, ms: 2200 },
      { text: '→ Stop hook 自动驱动下一轮；阶段门控 + 证据验收，达标才推进', kind: 'ok' as const, ms: 2600 },
    ],
    [],
  );

  useEffect(() => {
    if (reduced) {
      setStep(script.length - 1);
      return;
    }
    const cur = script[step % script.length];
    timer.current = window.setTimeout(() => setStep((s) => (s + 1) % script.length), cur.ms);
    return () => {
      if (timer.current) window.clearTimeout(timer.current);
    };
  }, [step, reduced, script]);

  const visible = reduced ? script : script.slice(0, (step % script.length) + 1);
  // 只显示最近 8 步，避免高度跳动
  const lines = visible.slice(-8);

  const renderRow = (r: Row, i: number) => (
    <div className="term-line" key={i}>
      <span className={STATE_COLOR[r.state]}>{r.state.padEnd(8)}</span>
      <span className="t-dim"> │ </span>
      <span className="t-cyan">{r.session.padEnd(20)}</span>
      <span className="t-dim">{r.launcher.padEnd(18)} </span>
      <span className="t-dim">{r.mode} </span>
      <span className="t-dim">{r.age}</span>
      {r.state === 'retrying' ? <span className="t-purple"> · 不打扰</span> : null}
    </div>
  );

  return (
    <div className="term" role="img" aria-label="vibe-anchor 列表与接管演示动画">
      <div className="term-bar">
        <span className="term-dots">
          <i />
          <i />
          <i />
        </span>
        <span className="term-title">va — tmux -L va · vibe-anchor</span>
      </div>
      <div className="term-body">
        {lines.map((ln, i) => {
          if (ln.kind === 'list' || (ln as { kind: string }).kind === 'list2') {
            const rows = ln.kind === 'list' ? ROWS : [...ROWS.slice(0, 3), { ...ROWS[2], state: 'working' as const, detail: '运行中', session: 'va-api-server-1' }];
            return (
              <div key={i} className="anim-fade-up" style={{ margin: '6px 0' }}>
                <div className="term-line t-dim">
                  STATE    │ SESSION              LAUNCHER           MODE AGE
                </div>
                {rows.map(renderRow)}
              </div>
            );
          }
          const cls =
            ln.kind === 'cmd' ? 't-cyan t-bold' : ln.kind === 'ok' ? 't-green' : ln.kind === 'note' ? 't-amber' : '';
          return (
            <div className={`term-line anim-fade-up ${cls}`} key={i}>
              {ln.text}
            </div>
          );
        })}
        <div className="term-line t-cyan">
          $ <span className="term-cursor" />
        </div>
      </div>
    </div>
  );
}
