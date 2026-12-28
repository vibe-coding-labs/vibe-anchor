# 文档与产物组织：引导面审查与统一目录约定

日期：2026-12-29　任务：T1（goal `1vibevibeanchorvibegoala-6b32a4`）
范围：`vibe-goal`（提示/模板/slash/help）与 `vibe-anchor`（README/模板/website）

## 问题：为什么产出的文档总是平铺在 `docs/`

两层原因：

1. **提示层完全没有约定** —— `vibe-goal` 的续跑提示、开工提示、slash 命令、阶段要求、报告/复盘模板里，从头到尾**没有一句**说「文档该放哪、怎么命名」。agent 只能套用行业默认习惯，默认就是 `docs/<topic>.md`，于是每次产出都落在 `docs/` 根目录，越堆越多、互相之间无从发现。
2. **仓库自己也示范了平铺** —— `vibe-anchor/docs/` 根下曾直接平铺一篇 `session-isolation.md`（本轮审计自己产出，已按本约定迁入 `docs/audits/`）；同机的 `vibe-focus/docs/` 已经有 24 个条目平铺（`quality-audit-*.md`、`*-runbook.md`、`design-*.md`、`*-plan.md` 混在一起）。agent 看到仓库现状，自然照抄。

结论：**不是某个模板写错了，而是「组织约定」这件事在所有引导面上系统性缺失**。只改一处没有用，必须同时改「提示」与「仓库示范」。

## 引导面清单（文件:行号）

| # | 引导面 | 位置 | 现状 | 问题 |
|---|--------|------|------|------|
| 1 | 完整续跑提示（SessionStart 首轮） | `vibe-goal/src/goal.rs` `continuation_prompt` :2799（完整版）、`compact_prompt` :2673（每轮） | 只有「调研→方案→实现→跑测试→自审→交付」，无任何产物落盘约定 | agent 自行决定放 `docs/` 根 |
| 2 | 紧凑续跑提示（每轮） | 同上 :2673（紧凑版，硬约束 <900 字符，测试 :10444） | 只讲证据与 finish | 同上 |
| 3 | 开工提示 `kickoff` | 同上 `kickoff_if_pursuing_for` :4729 / 输出文本 :3570 | 「调研→方案→实现→编译→测试→自审→交付」 | 同上 |
| 4 | slash 命令 `/vibe-goal` | 同上 `SLASH_COMMAND` :8009–8055 | 拆任务指南，无产物组织 | 同上 |
| 5 | `help` 文本 | 同上 `help_text` :8343 | 状态/命令说明，无产物组织 | 用户看 help 也学不到约定 |
| 6 | 阶段要求 `phase_requirement` | 同上 :117–152（plan :120 / implement :129 / review :130） | `plan` 只要求「要改哪些文件/函数」；`implement` 只要求「把改动真正写完整」 | 漏掉「交付文档放哪」 |
| 7 | 交付报告模板 `render_report` | 同上 :1858 | 目标/任务/证据/validate | 无「本任务文档产物位置」段 |
| 8 | 复盘模板 `render_retro` | 同上 :5943 | 做了什么/卡在哪/改进点 | 同上 |
| 9 | 审查模板 `render_review` | 同上（`goal review` 产物） | diff 摘要 + 清单 + 证据 | 同上 |
| 10 | 仓库示范：`vibe-anchor/docs` | 原 `docs/session-isolation.md` | 本轮自己产出，曾平铺根目录（已迁 `docs/audits/2026-12-29-session-isolation.md`） | 反面示范，已修复 |
| 11 | 仓库示范：附带的扁平 docs | 同机 `vibe-focus/docs` 24 项平铺 | 按日期/按主题混排 | 反面示范（非本仓，仅说明普遍性） |
| 12 | vibe-anchor README / vibe-goal README | 两仓 README | 讲能力与用法 | 无「文档组织」说明 |

（源码实际没有出现 `docs/` 字面引导——这也是问题的一部分：**约定不是被写错了，是根本没写**。）

## 统一约定（写入提示与仓库）

### 原则

- **过程性产物留在会话目录，不进仓库**：`report.md` / `retro.md` / `review-<task>.md` / `audit.json` / `handoff.md` 属于会话运行痕迹，留在 `.vibe-anchor/goal/sessions/<session_id>/`，不复制进 `docs/`。
- **长期保留的交付文档才进 `docs/<类别>/`**：判断标准是「半年后别人会不会来找它」。
- **`docs/` 根只放 `README.md` 索引**，任何 `*.md` 不得直接落在 `docs/` 根。
- **文件名带日期前缀**：`YYYY-MM-DD-<slug>.md`（例外：长期稳定的规范/架构文档，如 `architecture-baseline.md`）。
- **每篇文档在 `docs/README.md` 有一行索引**：标题、一句话、日期。
- **跨类别只通过索引互链**，文档之间用相对路径引用。

### 类别

| 目录 | 放什么 | 示例（均为**示例名**，不是仓库现状） |
|------|--------|------|
| `docs/plans/` | 计划、路线图、改进方案、任务拆解 | `2026-12-29-document-organization.md`（真实存在） |
| `docs/audits/` | 审计、质量报告、审查结论、兼容性分析 | `2026-12-29-structure-findings.md`、`2026-12-29-session-isolation.md`（真实存在） |
| `docs/design/` | 设计提案、架构、协议说明 | `YYYY-MM-DD-agent-access.md` |
| `docs/ops/` | 运维手册、runbook、部署/排障 | `YYYY-MM-DD-troubleshooting-runbook.md` |
| `docs/guides/` | 使用指南、教程、playbook | `YYYY-MM-DD-code-quality-playbook.md` |
| `docs/notes/` | 调研笔记、可行性分析、竞品对比 | `YYYY-MM-DD-competitor-analysis.md` |
| `docs/archive/` | 过期但需留档的文档 | `YYYY-MM-DD-<已废弃文档>.md` |

### 命名与生命周期

- 新文档：`docs/<类别>/YYYY-MM-DD-<slug>.md`。
- 结论被取代的旧文档：移到 `docs/archive/`，并在索引里标注「已被 XXX 取代」；**不要原地删改历史结论**。
- 报告类（一次性的审计/评审）保留在原类别，不移动；只在索引里标日期。

## 修复映射（本 goal 后续任务）

| 任务 | 改什么 |
|------|--------|
| T2 | 在 `continuation_prompt`（完整版与紧凑版）、`kickoff`、`SLASH_COMMAND`、`help_text` 加入 3~5 行「产物落盘约定」；保持紧凑版不显著膨胀 |
| T3 | `render_report` / `render_retro` / `render_review` 增加「文档产物位置」段，`finish` 输出提示建议归档路径 |
| T4 | vibe-anchor：新增 `docs/README.md`，原 `docs/session-isolation.md` 迁入 `docs/audits/2026-12-29-session-isolation.md`，更新双向链接 |
| T5 | 全仓扫描结构性同类问题（本目录、`.vibe-anchor`、website、测试 fixture），出 findings 清单 |

## 自审

- 清单 12 项引导面，其中源码 9 项经 `grep -n "docs\|文档" vibe-goal/src` 与行号复核；仓库示范 3 项按 `ls` 实测。
- 「源码无 docs 引导」不是漏项而是根因：约定缺失。
- 约定对「过程性 vs 长期」的划分与现有会话目录实践一致，不干涉 `.vibe-anchor` 现有结构。

## 落地情况（2026-12-29）

- **T2**：`vibe-goal/src/goal.rs` 新增 `DOCS_CONVENTION` / `DOCS_CONVENTION_SHORT`；接入完整续跑提示、紧凑续跑提示、开工提示、slash 命令第 6 条、`help`、`phase_requirement` 的 plan/implement 与自审清单。
- **T3**：`render_report` / `render_retro` / `render_review` 统一追加「文档产物位置」段；`docs_suggested_path` 按任务 kind 给出 `docs/<类别>/YYYY-MM-DD-<slug>.md`；`achieve` / `finish` 输出同一建议。
- **T4**（本仓）：新增本目录索引 `docs/README.md`；`docs/session-isolation.md` 迁入 `docs/audits/`；README / README.zh-CN / CHANGELOG 引用同步为新路径。
