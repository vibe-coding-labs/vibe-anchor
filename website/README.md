# vibe-anchor 官网

TypeScript + React 18 + Ant Design 5 + Vite 的产品官网：亮色主题（白底 / 墨黑字 / 可乐红强调），
用一条清晰叙事线讲清 vibe-anchor 解决什么问题、怎么解决、证据是什么、怎么上手。

## 本地开发

```bash
cd website
npm install
npm run dev        # http://127.0.0.1:41733/vibe-anchor/
npm run build      # 类型检查 + 打包到 dist/
npm run preview    # http://127.0.0.1:41734/vibe-anchor/ 预览构建产物
npm test           # node --test 纯逻辑单测（Star 缓存 / 导航数据源 / 终端宽度表格）
```

## 右上角 GitHub 徽标与 Star 数

- `src/components/GitHubBadge.tsx`：`position: fixed; top: 12px; right: 12px` 紧贴视口右上角，点击新标签打开
  <https://github.com/vibe-coding-labs/vibe-anchor>。
- `src/lib/githubStars.ts`：Star 数走 GitHub API（`/repos/vibe-coding-labs/vibe-anchor`）实时获取，
  `localStorage` 缓存 1 小时（key `va:github-stars:vibe-coding-labs/vibe-anchor`），1 小时内刷新不重复请求；
  请求失败（网络/限流/坏 JSON）回退上次缓存结果且不覆盖缓存，无缓存显示 `—`。
- 这是官网唯一的外部请求；其余资源全部本地打包。

## 导航

- `src/lib/nav.ts` 是单一数据源：5 个分组覆盖 7 个区块
  （`problem` / `how` / `demo` / `goal` / `capabilities` / `quickstart` / `faq`），
  顶部主导航（`SiteNav`）、右侧细目录（≥1400px）、移动端汉堡菜单（≤960px，展开后点击跳转自动收起、Esc/遮罩关闭）全部从它派生。

## 排版与文案原则（去密集化）

- **短句优先**：Hero 副标题 ≤ 2 句（`max-width: 520px`）；各节 `section-lead` ≤ 2 行（`max-width: 600px`）。
- **卡片限行**：Problem / How / Goal / Capabilities 每张卡片描述 ≤ 3 行（约 70 中文字），长机制细节留 FAQ / README。
- **留白与节奏**：`section` 上下 96px、`section-head` 下 52px、卡片 gap 20px；卡片正文行高 1.75，速查项加独立卡片底。
- **FAQ 短答案**：每个折叠面板答案约 2~3 行（容器宽 780px）。
- 验证方式：`scripts/smoke.py` 之外，用 Playwright evaluate 断言 `.hero-sub` ≤ 2 句、`.section-lead` ≤ 2 行、卡片描述 ≤ 3 行。

## 页面结构（叙事线：问题 → 怎么解决 → 证据 → 上手）

| 区块 | 组件 | 内容 |
|---|---|---|
| 首屏 | `sections/Hero.tsx` + `components/Hero3D.tsx` + `components/TerminalDemo.tsx` | 一句话价值「SSH 断了，AI 编程会话还在跑」+ 2 句副标题 + 安装命令 + **3D 产品结构图**（你的终端 → 独立 tmux server `tmux -L va` → 3 个锚定会话，循环演示 SSH 断线时终端变灰、会话照常跑、重连恢复）+ 对齐真实 `vc list` 的终端动画 |
| 解决什么问题 | `sections/Problem.tsx` | 6 个痛点卡（断线 / 不敢关 / 多会话 / 卡死空转 / 上下文爆 / 假验收），每张 1 行标题 + ≤ 3 行描述 |
| 怎么解决 | `sections/How.tsx` | 结构示意（你的入口 → 独立 tmux server → 自动化层）+ 4 步原理：锚定会话 / 一条命令 / 接管即 hold / 无人值守与证据 |
| 产品演示 | `sections/Demo.tsx` + `components/Pipeline3D.tsx` + `components/Goal3D.tsx` | **3D SSH 断线 → 会话照常跑 → 重连接管** + **3D Goal 门控流水线**，配 2 行说明、3 条要点与图例 |
| Goal 闭环 | `sections/GoalSection.tsx` + `components/GoalDemo.tsx` | 任务列表视角 + 6 个支柱卡片（预算三维 / 证据验收 / 阶段门控 / 方法论模板 / 上下文自愈 / 兜底与交付） |
| 能力与命令 | `sections/Capabilities.tsx` | 8 张能力卡（独立 tmux server / 状态识别 + TUI / 接管即 hold / 裸目标简写 + tab 补全 / ensure+reconcile 自愈 / retrying 不打扰 / 多工具 / rotate），每条落到可敲命令 |
| 快速开始 | `sections/QuickStart.tsx` | 可复制命令片段（安装 / 起会话 / 接管 / goal）+ 12 条常用命令速查卡片 |
| 常见问题 | `sections/Faq.tsx` | 6 个 FAQ 折叠面板（tmux 区别 / 抢占 / 上下文 / retrying / 工具 / 安全），短答案 |

## 主题与 3D

- **亮色主题**：`src/styles/global.css` 定义亮色变量（`--bg #ffffff` / `--bg-alt #f5f6f8` / `--ink #101418` / `--brand #e11d2e`）；
  正文 / 次要文字 / 品牌色对比度均 ≥ WCAG AA（4.5:1）。AntD 在 `src/main.tsx` 用 `theme.defaultAlgorithm` + `colorPrimary #e11d2e`。
- **3 个 3D 场景（Three.js 0.170）**：`src/three/hero3d.ts` / `pipeline3d.ts` / `goal3d.ts`，共用 `src/three/sceneBase.ts` 底座与
  `src/three/canvas.ts` 亮色 2D 绘制工具；纹理全部用 CanvasTexture 现场绘制，不加载任何外部模型/贴图；
  `three` 拆为独立 chunk 并经 `LazyScene` 按需加载。`sceneBase` 支持 `fit` 世界尺寸：窄容器（手机竖屏）自动拉远相机，保证整幅结构图完整可见。
- **2D 动画**：`TerminalDemo`（`vc list` 表格 / 接管 / 离开 / goal status 循环）、`GoalDemo`（任务列表闭环）。
- **降级与性能**：WebGL 失败显示 `.scene3d-fallback` 文案；IntersectionObserver 不可见时暂停 rAF；
  `prefers-reduced-motion` 只渲染静态一帧；终端表格列宽用显示宽度（CJK=2）严格对齐。
- **约束**：零外部请求（GitHub Star API 除外）；响应式 1280/390 无横向溢出。

## 部署

当前线上地址：<https://vibe-coding-labs.github.io/vibe-anchor/>

GitHub Actions workflow：`.github/workflows/deploy-website.yml`（push main 且改动 `website/**` 时 `npm ci && npm run build` 并部署到 GitHub Pages，也可 `gh workflow run deploy-website.yml` 手动触发）。仓库 Pages 基路径 `/vibe-anchor/` 已在 `vite.config.ts` 的 `base` 配置；Pages 以 `build_type=workflow` 启用。

## 验证

```bash
npm run build
npm test
# preview 起在 127.0.0.1:41734 后，Playwright 冒烟（WebGL/swiftshader）：
# 无 console error、无溢出、零外部请求（GitHub Star API 除外）、7 个叙事区块齐全、3 个 3D canvas 均已 ready、2 个 2D 动画
# 另校验：[badge] 徽标位置/跳转/1h 缓存/失败回退/移动端不遮挡；[nav] 主导航与侧边目录同源、移动端菜单展开与跳转
python3 scripts/smoke.py
# 排版断言：1280/390 两个视口下 Hero ≤2 句、section-lead ≤2 行、卡片描述 ≤3 行/≤70 字
python3 scripts/typography.py
```
