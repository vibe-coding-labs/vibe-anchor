# vibe-anchor 官网

TypeScript + React 18 + Ant Design 5 + Vite 的产品演示官网：讲清 vibe-anchor 解决什么问题、怎么解决、和裸跑相比的价值；带可循环播放的演示动画。

## 本地开发

```bash
cd website
npm install
npm run dev        # http://127.0.0.1:41733/vibe-anchor/
npm run build      # 类型检查 + 打包到 dist/
npm run preview    # http://127.0.0.1:41734/vibe-anchor/ 预览构建产物
npm test           # node --test 运行纯逻辑单测（Star 缓存/导航数据源/终端宽度表格）
```

## 右上角 GitHub 徽标与 Star 数

- `src/components/GitHubBadge.tsx`：`position: fixed; top: 12px; right: 12px` 紧贴视口右上角，点击新标签打开
  <https://github.com/vibe-coding-labs/vibe-anchor>。
- `src/lib/githubStars.ts`：Star 数走 GitHub API（`/repos/vibe-coding-labs/vibe-anchor`）实时获取，
  `localStorage` 缓存 1 小时（key `va:github-stars:vibe-coding-labs/vibe-anchor`），1 小时内刷新不重复请求；
  请求失败（网络/限流/坏 JSON）回退上次缓存结果且不覆盖缓存，无缓存显示 `—`。
- 这是官网唯一的外部请求；其余资源全部本地打包。

## 导航

- `src/lib/nav.ts` 是单一数据源：6 个分组覆盖 12 个区块，顶部主导航（`SiteNav`）、右侧细目录（≥1400px）、
  移动端汉堡菜单（≤960px，展开后点击跳转自动收起、Esc/遮罩关闭）全部从它派生。

## 部署

当前线上地址：<https://vibe-coding-labs.github.io/vibe-anchor/>

GitHub Actions workflow：`.github/workflows/deploy-website.yml`（push main 且改动 `website/**` 时 `npm ci && npm run build` 并部署到 GitHub Pages，也可 `gh workflow run deploy-website.yml` 手动触发）。仓库 Pages 基路径 `/vibe-anchor/` 已在 `vite.config.ts` 的 `base` 配置；Pages 以 `build_type=workflow` 启用。

## 页面结构

| 区块 | 组件 | 内容 |
|---|---|---|
| 首屏 | `sections/Hero.tsx` + `components/Hero3D.tsx` + `components/TerminalDemo.tsx` | 一句话价值 + 安装命令复制 + **3D 终端锚定世界**（Three.js：锚点装置 + 6 块悬浮终端屏 + 数据流粒子 + 鼠标视差）+ 对齐真实 `vc list` 的终端动画（box 表格按显示宽度对齐、状态配色同 TUI） |
| 数字横幅 | `sections/StatsBanner.tsx` | 4 状态 / 6 方法论 / 3 个 3D 场景 / 13 内置 AI CLI / 0 外部请求 |
| 解决什么 | `sections/Problem.tsx` | 6 个痛点卡（断线/不敢关/多会话/卡死空转/上下文爆/假验收） |
| 使用场景 | `sections/UseCases.tsx` | 4 个场景（过夜长任务/多项目并行/SSH 偶断/多工具混用） |
| 核心能力 | `sections/Capabilities.tsx` + `components/Pipeline3D.tsx` + `components/SshDemo.tsx` | **3D SSH 断线→tmux 续跑→重连接管**（连线断红闪烁 / 数据包消失 / 会话继续自转）+ 时序动画 + 6 张能力卡 |
| 架构 | `sections/Architecture.tsx` | 纯 SVG 四层架构图（客户端 / tmux / 状态 / 引擎） |
| Goal 闭环 | `sections/GoalSection.tsx` + `components/Goal3D.tsx` + `components/GoalDemo.tsx` | **3D 门控轨道**（阶段门控→validate→证据→achieve 依次点亮，红门屏障）+ 任务列表动画 + 6 个支柱 |
| 方法论与分级 | `sections/MethodologySection.tsx` | 6 套方法论模板 Tabs + strict/standard/light 三档门控规则 |
| 支持的工具 | `sections/ToolsSection.tsx` | Claude Code / Codex / OpenCode / Gemini / 其他 CLI / 自定义脚本 |
| 价值对比 | `sections/ValueCompare.tsx` | 9 行「裸跑 vs vibe-anchor」对比表 + 4 张「还能展现的价值」卡 |
| 功能矩阵 | `sections/FeatureMatrix.tsx` | 14 行能力×命令×说明表 |
| 快速开始 | `sections/QuickStart.tsx` | 安装/新会话/裸目标/goal 命令片段（可复制） |
| 命令速查 | `sections/CommandCheatsheet.tsx` | 16 条常用命令分组（开工/协同/Goal/排障） |
| 常见问题 | `sections/Faq.tsx` | 6 个 FAQ 折叠面板（tmux 区别/抢占/上下文/retrying/工具/安全） |

## 动画与 3D

- **3 个 3D 场景（Three.js 0.170）**：`src/three/hero3d.ts` / `pipeline3d.ts` / `goal3d.ts`，共用 `src/three/sceneBase.ts` 底座；
  纹理全部用 CanvasTexture 现场绘制，不加载任何外部模型/贴图；`three` 拆为独立 chunk 并经 `LazyScene` 按需加载。
- **2D 动画**：`TerminalDemo`（列表/接管循环）、`SshDemo`（6 步时序）、`GoalDemo`（任务列表闭环）。
- **质感**：滚动进度条、标题渐变动画、卡片 hover 3D tilt + 光晕、滚动入场 stagger。
- **降级与性能**：WebGL 失败显示 `.scene3d-fallback` 文案；不会卸载页面其他内容；IntersectionObserver 不可见时暂停 rAF；`prefers-reduced-motion` 只渲染静态一帧。
- **约束**：零外部请求；响应式 1280/390 无横向溢出；窄屏隐藏顶部导航与侧边 Anchor。

## 验证

```bash
npm run build
# preview 起在 127.0.0.1:41734 后，Playwright 冒烟（WebGL/swiftshader）：
# 无 console error、无溢出、零外部请求（GitHub Star API 除外）、12+ section、3 个 3D canvas 均已 ready、3 个 2D 动画根
# 另校验：[badge] 徽标位置/跳转/1h 缓存/失败回退/移动端不遮挡；[nav] 主导航与侧边目录同源、移动端菜单展开与跳转
python3 scripts/smoke.py
```
