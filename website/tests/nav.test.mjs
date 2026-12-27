import test from 'node:test';
import assert from 'node:assert/strict';
import { NAV_GROUPS, ALL_SECTION_IDS, groupOfSection } from '../src/lib/nav.ts';

// 首页叙事线：为什么 → 怎么解决（原理+演示）→ Goal 闭环 → 能力 → 上手 → FAQ
const EXPECT_SECTIONS = ['problem', 'how', 'demo', 'goal', 'capabilities', 'quickstart', 'faq'];

test('主导航分组数量收敛（≤7）且标签/锚点唯一', () => {
  assert.ok(NAV_GROUPS.length >= 4 && NAV_GROUPS.length <= 7, `主导航项数应为 4~7，实际 ${NAV_GROUPS.length}`);
  const labels = NAV_GROUPS.map((g) => g.label);
  const hrefs = NAV_GROUPS.map((g) => g.href);
  assert.equal(new Set(labels).size, labels.length, '分组标签不允许重复');
  assert.equal(new Set(hrefs).size, hrefs.length, '分组锚点不允许重复');
  for (const g of NAV_GROUPS) {
    assert.ok(g.href.startsWith('#'), `href 应为锚点: ${g.href}`);
    assert.ok(g.children.length >= 1, `分组 ${g.label} 至少有一个子区块`);
    assert.equal(g.children[0].id, g.href.slice(1), '分组锚点应指向其第一个子区块');
  }
});

test('所有页面区块都被导航覆盖且不重复（叙事线 7 区块）', () => {
  assert.deepEqual([...ALL_SECTION_IDS].sort(), [...EXPECT_SECTIONS].sort());
  assert.equal(new Set(ALL_SECTION_IDS).size, ALL_SECTION_IDS.length);
});

test('叙事顺序：问题在解法之前，演示在 Goal 与上手之前', () => {
  const order = (id) => ALL_SECTION_IDS.indexOf(id);
  assert.ok(order('problem') < order('how'));
  assert.ok(order('how') < order('demo'));
  assert.ok(order('demo') < order('goal'));
  assert.ok(order('goal') < order('capabilities'));
  assert.ok(order('capabilities') < order('quickstart'));
  assert.ok(order('quickstart') < order('faq'));
});

test('groupOfSection：按区块找分组', () => {
  assert.equal(groupOfSection('how')?.href, '#how');
  assert.equal(groupOfSection('demo')?.href, '#how');
  assert.equal(groupOfSection('capabilities')?.href, '#capabilities');
  assert.equal(groupOfSection('faq')?.href, '#quickstart');
  assert.equal(groupOfSection('nope'), undefined);
});
