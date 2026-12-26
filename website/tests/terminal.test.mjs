import test from 'node:test';
import assert from 'node:assert/strict';
import {
  charWidth, displayWidth, truncateDisplay, padDisplay, renderTable, STATE_CLASS,
} from '../src/lib/terminal.ts';

test('displayWidth：CJK 全角=2，ASCII=1，emoji=2', () => {
  assert.equal(displayWidth('abc'), 3);
  assert.equal(displayWidth('运行中'), 6);
  assert.equal(displayWidth('va-vibe-anchor-2'), 16);
  assert.equal(displayWidth('43分钟'), 6);
  assert.equal(displayWidth('├── '), 4); // 3 个 box 字符(各1) + 1 空格
  assert.equal(charWidth('中'), 2);
  assert.equal(charWidth('a'), 1);
});

test('truncateDisplay：不超宽、超宽以 … 结尾且保留边界', () => {
  assert.equal(truncateDisplay('hello', 5), 'hello');
  assert.equal(truncateDisplay('hello world', 8), 'hello w…');
  assert.equal(displayWidth(truncateDisplay('hello world', 8)), 8);
  const t = truncateDisplay('中文中文中文', 7);
  assert.ok(displayWidth(t) <= 7);
  assert.ok(t.endsWith('…'));
  assert.equal(truncateDisplay('', 5), '');
  assert.equal(truncateDisplay('abc', 0), '');
});

test('padDisplay：左/右对齐后显示宽度严格等于目标宽度', () => {
  assert.equal(padDisplay('运行中', 8), '运行中  ');
  assert.equal(displayWidth(padDisplay('运行中', 8)), 8);
  assert.equal(padDisplay('42', 5, 'right'), '   42');
  assert.equal(padDisplay('很长的中文内容', 6), '很长… ');
  assert.equal(displayWidth(padDisplay('很长的中文内容', 6)), 6);
});

test('renderTable：每行显示宽度一致、表头/分隔线/数据行齐全', () => {
  const headers = ['STATE', 'SESSION', 'LAUNCHER', 'MODE', 'IDLE', 'DIR'];
  const rows = [
    ['working', 'va-vibe-anchor-2', 'claude', 'auto', '43分钟', '~/github/vibe-anchor'],
    ['idle', 'va-api-server-1', 'codex', 'auto', '2分钟', '~/github/api-server'],
  ];
  const lines = renderTable(headers, rows, { widths: [7, 16, 10, 4, 8, 16] });
  assert.equal(lines.length, 2 + rows.length + 2 + (rows.length - 1));
  const w0 = displayWidth(lines[0]);
  for (const l of lines) assert.equal(displayWidth(l), w0, `行宽不一致: ${l}`);
  assert.equal(w0, 1 + (7 + 2) + 1 + (16 + 2) + 1 + (10 + 2) + 1 + (4 + 2) + 1 + (8 + 2) + 1 + (16 + 2) + 1);
  assert.ok(lines[0].startsWith('┌') && lines[0].endsWith('┐'));
  assert.ok(lines[lines.length - 1].startsWith('└') && lines[lines.length - 1].endsWith('┘'));
  assert.ok(lines[2].startsWith('├') && lines[2].includes('┼'));
  // 单元格内容与表头对齐
  assert.ok(lines[3].includes('working'));
  assert.ok(lines[3].includes('43分钟'));
});

test('renderTable：maxWidth 收缩列宽后仍保持矩形对齐', () => {
  const headers = ['STATE', 'SESSION', 'DIR'];
  const rows = [['retrying', 'va-com-taobao-taobao-androi-1c2dcf7a', '/home/cc11001100/github/vibe-coding-labs/vibe-anchor']];
  const lines = renderTable(headers, rows, { widths: [8, 36, 40], maxWidth: 48 });
  const w0 = displayWidth(lines[0]);
  assert.ok(w0 <= 48, `宽 ${w0} 应 ≤ 48`);
  for (const l of lines) assert.equal(displayWidth(l), w0);
});

test('STATE_CLASS：与真实 TUI 配色映射一致（retrying 青、waiting 紫）', () => {
  assert.equal(STATE_CLASS.working, 'st-working');
  assert.equal(STATE_CLASS.retrying, 'st-retrying');
  assert.equal(STATE_CLASS.idle, 'st-idle');
  assert.equal(STATE_CLASS.waiting, 'st-waiting');
  assert.equal(STATE_CLASS.dead, 'st-dead');
});
