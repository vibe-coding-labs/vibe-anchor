# vibe-anchor 官网

TypeScript + React 18 + Ant Design 5 + Vite 的产品演示官网：讲清 vibe-anchor 解决什么问题、怎么解决、和裸跑相比的价值；带可循环播放的演示动画。

## 本地开发

```bash
cd website
npm install
npm run dev        # http://127.0.0.1:41733/vibe-anchor/
npm run build      # 类型检查 + 打包到 dist/
npm run preview    # http://127.0.0.1:41734/vibe-anchor/ 预览构建产物
```

## 部署

当前线上地址：<https://vibe-coding-labs.github.io/vibe-anchor/>

GitHub Actions workflow：`.github/workflows/deploy-website.yml`（push main 且改动 `website/**` 时 `npm ci && npm run build` 并部署到 GitHub Pages，也可 `gh workflow run deploy-website.yml` 手动触发）。仓库 Pages 基路径 `/vibe-anchor/` 已在 `vite.config.ts` 的 `base` 配置；Pages 以 `build_type=workflow` 启用。

## 页面结构

| 区块 | 组件 | 内容 |
|---|---|---|
| 首屏 | `sections/Hero.tsx` + `components/TerminalDemo.tsx` | 一句话价值 + 安装命令复制 + **终端动画**（列表/接管/断线重连循环） |
| 解决什么 | `sections/Problem.tsx` | 6 个痛点卡（断线/不敢关/多会话/卡死空转/上下文爆/假验收） |
| 使用场景 | `sections/UseCases.tsx` | 4 个场景（过夜长任务/多项目并行/SSH 偶断/多工具混用） |
| 核心能力 | `sections/Capabilities.tsx` + `components/SshDemo.tsx` | **SSH 断线→tmux 续跑→重连接管**时序动画 + 6 张能力卡 |
| Goal 闭环 | `sections/GoalSection.tsx` + `components/GoalDemo.tsx` | **任务阶段/validate/证据/achieve 闭环动画** + 6 个支柱 |
| 方法论与分级 | `sections/MethodologySection.tsx` | 6 套方法论模板 Tabs + strict/standard/light 三档门控规则 |
| 支持的工具 | `sections/ToolsSection.tsx` | Claude Code / Codex / OpenCode / Gemini / 其他 CLI / 自定义脚本 |
| 价值对比 | `sections/ValueCompare.tsx` | 9 行「裸跑 vs vibe-anchor」对比表 + 4 张「还能展现的价值」卡 |
| 功能矩阵 | `sections/FeatureMatrix.tsx` | 14 行能力×命令×说明表 |
| 快速开始 | `sections/QuickStart.tsx` | 安装/新会话/裸目标/goal 命令片段（可复制） |
| 命令速查 | `sections/CommandCheatsheet.tsx` | 16 条常用命令分组（开工/协同/Goal/排障） |
| 常见问题 | `sections/Faq.tsx` | 6 个 FAQ 折叠面板（tmux 区别/抢占/上下文/retrying/工具/安全） |

## 动画与约束

- 3 个演示动画都是**纯 React + CSS 动画**，无外部视频/GIF/字体/CDN（零外部请求，加载只有 5 个同源请求）。
- `prefers-reduced-motion: reduce`：CSS 关闭动画/过渡，组件 `matchMedia` 切静态帧。
- 响应式：桌面 1280 / 移动 390 均无横向溢出；窄屏自动隐藏顶部导航与侧边 Anchor。

## 验证

```bash
npm run build
# 可选：启 preview 后用 Playwright 冒烟（无 console error / 无外部请求 / 各 section 存在）
```
