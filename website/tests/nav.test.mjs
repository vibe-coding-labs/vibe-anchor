import test from 'node:test';
import assert from 'node:assert/strict';
import { NAV_GROUPS, ALL_SECTION_IDS, groupOfSection } from '../src/lib/nav.ts';

const EXPECT_SECTIONS = [
  'problem', 'capabilities', 'architecture', 'usecases', 'goal', 'methodology',
  'tools', 'compare', 'matrix', 'quickstart', 'cheatsheet', 'faq',
];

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

test('所有页面区块都被导航覆盖且不重复', () => {
  assert.deepEqual([...ALL_SECTION_IDS].sort(), [...EXPECT_SECTIONS].sort());
  assert.equal(new Set(ALL_SECTION_IDS).size, ALL_SECTION_IDS.length);
});

test('groupOfSection：按区块找分组', () => {
  assert.equal(groupOfSection('architecture')?.href, '#capabilities');
  assert.equal(groupOfSection('methodology')?.href, '#goal');
  assert.equal(groupOfSection('cheatsheet')?.href, '#quickstart');
  assert.equal(groupOfSection('nope'), undefined);
});
