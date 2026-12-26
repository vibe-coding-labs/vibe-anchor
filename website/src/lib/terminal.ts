// 终端模拟纯函数：按显示宽度（CJK 全角=2）对齐/截断/画表格，与真实 CLI 的表格样式一致。

/** 单字符显示宽度：CJK / 全角 / emoji 记 2，组合字符记 0，其余记 1。 */
export function charWidth(ch: string): number {
  const cp = ch.codePointAt(0) ?? 0;
  if (cp === 0) return 0;
  if (cp < 0x20 || (cp >= 0x7f && cp < 0xa0)) return 0;
  // 组合变音符
  if (cp >= 0x0300 && cp <= 0x036f) return 0;
  // 零宽连接符 / 变体选择符
  if (cp === 0x200b || cp === 0x200c || cp === 0x200d || (cp >= 0xfe00 && cp <= 0xfe0f)) return 0;
  const wide =
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf && cp !== 0x303f) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe30 && cp <= 0xfe4f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6) ||
    (cp >= 0x1f300 && cp <= 0x1faff) ||
    (cp >= 0x20000 && cp <= 0x3fffd);
  return wide ? 2 : 1;
}

/** 字符串显示宽度。 */
export function displayWidth(s: string): number {
  let w = 0;
  for (const ch of s) w += charWidth(ch);
  return w;
}

/** 截断到不超过 width 列，超长以 … 结尾（总宽仍 ≤ width）。 */
export function truncateDisplay(s: string, width: number): string {
  if (width <= 0) return '';
  if (displayWidth(s) <= width) return s;
  if (width === 1) return '…';
  let out = '';
  let w = 0;
  for (const ch of s) {
    const cw = charWidth(ch);
    if (w + cw > width - 1) break;
    out += ch;
    w += cw;
  }
  return `${out}…`;
}

/** 按显示宽度补齐（左对齐或右对齐）；超长先截断。 */
export function padDisplay(s: string, width: number, align: 'left' | 'right' = 'left'): string {
  const t = truncateDisplay(s, width);
  const gap = Math.max(0, width - displayWidth(t));
  return align === 'right' ? ' '.repeat(gap) + t : t + ' '.repeat(gap);
}

export interface TableOptions {
  widths: number[];
  align?: ('left' | 'right')[];
  /** 表格外最大宽度（含边框）；超出时按 widths 截断 */
  maxWidth?: number;
}

/** 画 box-drawing 表格（与 vibe-anchor list 输出同款：┌─┬─┐ / │ │ / ├─┼─┤ / └─┴─┘）。 */
export function renderTable(headers: string[], rows: string[][], opts: TableOptions): string[] {
  const n = headers.length;
  let widths = opts.widths.slice(0, n).map((w, i) => Math.max(w, Math.min(displayWidth(headers[i] ?? ''), 40)));
  // 若给 maxWidth：框线占 n*3+1 列，按最后列优先收缩
  if (opts.maxWidth) {
    const overhead = n * 3 + 1;
    let total = widths.reduce((a, b) => a + b, 0);
    const limit = opts.maxWidth - overhead;
    // 从最后一列往前收缩，收到底再轮到前一列，直到满足 maxWidth 或无列可收缩
    while (total > limit) {
      let shrank = false;
      for (let li = widths.length - 1; li >= 0 && total > limit; li--) {
        const floor = Math.max(displayWidth(headers[li] ?? ''), 4);
        if (widths[li] > floor) {
          widths[li] -= 1;
          total -= 1;
          shrank = true;
        }
      }
      if (!shrank) break;
    }
    widths = widths.map((w) => Math.max(1, w));
  }
  const border = (l: string, m: string, r: string) =>
    l + widths.map((w) => '─'.repeat(w + 2)).join(m) + r;
  const line = (cells: string[]) =>
    '│' +
    widths
      .map((w, i) => ` ${padDisplay(cells[i] ?? '', w, opts.align?.[i] ?? 'left')} `)
      .join('│') +
    '│';
  const out: string[] = [];
  out.push(border('┌', '┬', '┐'));
  out.push(line(headers));
  out.push(border('├', '┼', '┤'));
  rows.forEach((r, i) => {
    out.push(line(r));
    if (i + 1 < rows.length) out.push(border('├', '┼', '┤'));
  });
  out.push(border('└', '┴', '┘'));
  return out;
}

export type SessionState = 'working' | 'idle' | 'waiting' | 'retrying' | 'dead' | 'unknown';

/** 与 src/tui.rs state_color 一致：working 黄 / retrying 青 / idle 绿 / waiting 紫 / dead 红。 */
export const STATE_CLASS: Record<SessionState, string> = {
  working: 'st-working',
  idle: 'st-idle',
  waiting: 'st-waiting',
  retrying: 'st-retrying',
  dead: 'st-dead',
  unknown: 'st-unknown',
};
