import { useEffect, useMemo, useRef, useState } from 'react';
import { displayWidth, padDisplay, renderTable, STATE_CLASS, type SessionState } from '../lib/terminal';

interface Row {
  state: SessionState;
  launcher: string;
  mode: string;
  idle: string;
  session: string;
}

/** 与真实 `vc list`（紧凑列集：终端 <140 列时）同列的示例数据。 */
const ROWS: Row[] = [
  { state: 'working', launcher: 'claude', mode: 'auto', idle: '2分钟', session: 'va-vibe-anchor-2' },
  { state: 'working', launcher: 'cc-agent-002', mode: 'auto', idle: '5分钟', session: 'va-example-app-1' },
  { state: 'idle', launcher: 'codex', mode: 'auto', idle: '18分钟', session: 'va-api-server-1' },
  { state: 'retrying', launcher: 'cc-opencode-001', mode: 'auto', idle: '1分钟', session: 'va-data-etl-3' },
];

// 紧凑列集：与真实 `vc list` 紧凑模式同列语义；移动端再省掉 LAUNCHER 列保证不截断
const HEADERS_DESKTOP = ['STATE', 'SESSION', 'LAUNCHER', 'MODE', 'IDLE'];
const HEADERS_MOBILE = ['STATE', 'SESSION', 'MODE', 'IDLE'];
const WIDTHS_DESKTOP = [8, 16, 16, 4, 7];
const WIDTHS_MOBILE = [8, 16, 4, 7];
const LEGEND = '说明：IDLE=当前状态持续多久 · 终端 ≥140 列显示完整 11 列';

/** 渲染一张与真实 CLI 等宽对齐的列表（box-drawing 边框 + 状态着色）。compact=true 时省略 LAUNCHER 列。 */
function ListTable({ rows, compact }: { rows: Row[]; compact: boolean }) {
  const headers = compact ? HEADERS_MOBILE : HEADERS_DESKTOP;
  const widths = compact ? WIDTHS_MOBILE : WIDTHS_DESKTOP;
  const lines = useMemo(
    () =>
      renderTable(
        headers,
        rows.map((r) =>
          compact ? [r.state, r.session, r.mode, r.idle] : [r.state, r.session, r.launcher, r.mode, r.idle],
        ),
        { widths },
      ),
    [rows, compact, headers, widths],
  );
  // 行索引：0 顶框 / 1 表头 / 2 分隔 / 3.. 数据行（行间以 ├┼┤ 分隔） / 末行底框
  return (
    <div className="term-table">
      {lines.map((ln, i) => {
        const isData = i >= 3 && (i - 3) % 2 === 0 && i < lines.length - 1;
        const rowIdx = isData ? (i - 3) / 2 : -1;
        if (rowIdx < 0) {
          return (
            <div className="term-line t-dim" key={i}>
              {ln}
            </div>
          );
        }
        const r = rows[rowIdx];
        const borderW = 2; // "│ "
        const stateCell = padDisplay(r.state, widths[0]);
        const rest = ln.slice(borderW + stateCell.length);
        return (
          <div className="term-line" key={i}>
            <span className="t-dim">│ </span>
            <span className={STATE_CLASS[r.state]}>{stateCell}</span>
            {rest}
          </div>
        );
      })}
    </div>
  );
}

type ScriptStep =
  | { kind: 'cmd'; text: string; ms: number }
  | { kind: 'list'; rows: Row[]; ms: number }
  | { kind: 'out'; text: string; cls?: string; ms: number }
  | { kind: 'note'; text: string; ms: number }
  | { kind: 'ok'; text: string; ms: number };

const SCRIPT: ScriptStep[] = [
  { kind: 'cmd', text: 'vc list', ms: 1500 },
  { kind: 'list', rows: ROWS, ms: 3600 },
  { kind: 'cmd', text: 'vc vibe-anchor-2', ms: 1300 },
  { kind: 'note', text: '⏸ 接管 va-vibe-anchor-2：该目录 goal 已暂停，离开后自动恢复。', ms: 2600 },
  { kind: 'out', text: 'mode auto -> hold; tmux attach-session -t va-vibe-anchor-2', ms: 2200 },
  { kind: 'note', text: '── Ctrl-z 离开：会话继续后台跑，mode 恢复 auto ──', ms: 2200 },
  { kind: 'cmd', text: 'vc list   # SSH 断线重连后', ms: 1500 },
  { kind: 'list', rows: ROWS, ms: 3400 },
  { kind: 'cmd', text: 'vibe-anchor goal status', ms: 1300 },
  {
    kind: 'out',
    text: 'goal: vibe-anchor-7f3a2c (pursuing)',
    ms: 1800,
  },
  {
    kind: 'out',
    text: 'budget: turns 7/100 7%, tokens 1.28m/5m 25%, minutes 12/240 5%',
    ms: 2400,
  },
  { kind: 'out', text: 'cursor: T2', ms: 1600 },
  { kind: 'ok', text: '→ Stop hook 继续驱动下一轮；阶段门控 + 证据验收，达标才推进', ms: 2800 },
];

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

/** Hero 右侧终端：vibe-anchor 列表 + 接管/离开/断线重连 + goal status 片段循环播放。 */
export default function TerminalDemo() {
  const reduced = useReducedMotion();
  const [step, setStep] = useState(0);
  const timer = useRef<number | null>(null);
  const cur = step % SCRIPT.length;

  useEffect(() => {
    if (reduced) {
      setStep(SCRIPT.length - 1);
      return;
    }
    const t = window.setTimeout(() => setStep((s) => (s + 1) % SCRIPT.length), SCRIPT[cur].ms);
    return () => window.clearTimeout(t);
  }, [cur, reduced]);

  const shown = (reduced ? SCRIPT : SCRIPT.slice(0, cur + 1)).map((s, idx) => ({ s, idx }));
  // 只保留最近 7 步，高度稳定不跳动；key 用脚本绝对下标，旧行不重复淡入
  const lines = shown.slice(-7).map(({ s, idx }) => ({ s, key: idx }));

  return (
    <div className="term" role="img" aria-label="vibe-anchor 列表、接管与 goal 状态演示动画">
      <div className="term-bar">
        <span className="term-dots" aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
        <span className="term-title">vibe-anchor — zsh</span>
        <span className="term-tag">tmux -L va</span>
      </div>
      <div className="term-body">
        {lines.map(({ s, key }, i) => {
          const isLast = i === lines.length - 1;
          if (s.kind === 'list') {
            return (
              <div key={key} className={`${isLast ? 'anim-fade-up' : ''}`} style={{ margin: '4px 0' }}>
                <div className="term-table-wide">
                  <ListTable rows={s.rows} compact={false} />
                </div>
                <div className="term-table-compact">
                  <ListTable rows={s.rows} compact />
                </div>
                <div className="term-line t-dim term-legend">{LEGEND}</div>
              </div>
            );
          }
          if (s.kind === 'cmd') {
            return (
              <div className={`term-line${isLast ? ' anim-fade-up' : ''}`} key={key}>
                <span className="term-prompt">❯</span> <span className="t-cyan t-bold">{s.text}</span>
              </div>
            );
          }
          if (s.kind === 'note') {
            return (
              <div className={`term-line t-amber${isLast ? ' anim-fade-up' : ''}`} key={key}>
                {s.text}
              </div>
            );
          }
          if (s.kind === 'ok') {
            return (
              <div className={`term-line t-green${isLast ? ' anim-fade-up' : ''}`} key={key}>
                {s.text}
              </div>
            );
          }
          return (
            <div className={`term-line${isLast ? ' anim-fade-up' : ''} ${s.cls ?? ''}`} key={key}>
              {s.text}
            </div>
          );
        })}
        <div className="term-line">
          <span className="term-prompt">❯</span> <span className="term-cursor" />
        </div>
      </div>
    </div>
  );
}
