// 页面导航：单一数据源。顶部主导航（分组，≤7 项）、侧边目录、移动端菜单全部从这里派生。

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
    children: [{ id: 'problem', label: '解决什么' }],
  },
  {
    label: '核心能力',
    href: '#capabilities',
    children: [
      { id: 'capabilities', label: '核心能力' },
      { id: 'architecture', label: '架构' },
      { id: 'usecases', label: '使用场景' },
    ],
  },
  {
    label: 'Goal 闭环',
    href: '#goal',
    children: [
      { id: 'goal', label: 'Goal 闭环' },
      { id: 'methodology', label: '方法论 & 分级' },
    ],
  },
  {
    label: '生态',
    href: '#tools',
    children: [
      { id: 'tools', label: '支持的工具' },
      { id: 'compare', label: '价值对比' },
      { id: 'matrix', label: '功能矩阵' },
    ],
  },
  {
    label: '上手',
    href: '#quickstart',
    children: [
      { id: 'quickstart', label: '快速开始' },
      { id: 'cheatsheet', label: '命令速查' },
    ],
  },
  {
    label: 'FAQ',
    href: '#faq',
    children: [{ id: 'faq', label: '常见问题' }],
  },
];

/** 页面所有区块 id（按文档顺序）。 */
export const ALL_SECTION_IDS: string[] = NAV_GROUPS.flatMap((g) => g.children.map((c) => c.id));

/** 根据当前激活的 section id 找所属分组。 */
export function groupOfSection(sectionId: string): NavGroup | undefined {
  return NAV_GROUPS.find((g) => g.children.some((c) => c.id === sectionId));
}
