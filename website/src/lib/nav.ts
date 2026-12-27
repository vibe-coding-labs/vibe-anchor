// 页面导航：单一数据源。顶部主导航（分组，≤7 项）、侧边目录、移动端菜单全部从这里派生。
// 叙事线：为什么（问题）→ 怎么解决（原理 + 产品演示）→ Goal 闭环 → 能力 → 上手 → FAQ。

export interface NavChild {
  id: string;
  label: string;
}

export interface NavGroup {
  /** 分组标题（主导航显示） */
  label: string;
  /** 分组锚点（点击滚动到这里） */
  href: string;
  /** 归属该分组的页面区块（侧边目录与移动端菜单展开显示） */
  children: NavChild[];
}

export const NAV_GROUPS: NavGroup[] = [
  {
    label: '为什么',
    href: '#problem',
    children: [{ id: 'problem', label: '解决什么问题' }],
  },
  {
    label: '怎么解决',
    href: '#how',
    children: [
      { id: 'how', label: '锚定原理' },
      { id: 'demo', label: '产品演示' },
    ],
  },
  {
    label: 'Goal 闭环',
    href: '#goal',
    children: [{ id: 'goal', label: 'Goal 自动闭环' }],
  },
  {
    label: '能力',
    href: '#capabilities',
    children: [{ id: 'capabilities', label: '能力与命令' }],
  },
  {
    label: '上手',
    href: '#quickstart',
    children: [
      { id: 'quickstart', label: '快速开始' },
      { id: 'faq', label: '常见问题' },
    ],
  },
];

/** 页面所有区块 id（按文档顺序）。 */
export const ALL_SECTION_IDS: string[] = NAV_GROUPS.flatMap((g) => g.children.map((c) => c.id));

/** 根据当前激活的 section id 找所属分组。 */
export function groupOfSection(sectionId: string): NavGroup | undefined {
  return NAV_GROUPS.find((g) => g.children.some((c) => c.id === sectionId));
}
