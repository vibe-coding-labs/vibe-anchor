# 文档索引

本目录只放**长期文档**（要进仓库、要给别人看的结论/方案/审计/指南）。
过程性产物（`report.md` / `retro.md` / `review-<task>.md` / `handoff.md` / 审计草稿）留在
`.vibe-anchor/goal/sessions/<session_id>/`，**不进仓库**。

## 约定

- 路径：`docs/<类别>/YYYY-MM-DD-<slug>.md`，文件名带日期前缀与英文 slug。
- `docs/` 根**只允许**本文件与下面这些类别目录，不再平铺任何 `.md`。
- 每新增一篇，在下方对应类别里补一行（标题 + 一句话 + 链接）。
- 被取代的旧文档移到 `docs/archive/`，不原地改写结论；需要时在索引里注明「已被 X 取代」。

## 类别

| 目录 | 放什么 |
|------|--------|
| `plans/` | 实施计划、拆分方案、迁移计划 |
| `audits/` | 审计、质量报告、兼容性分析、审查结论 |
| `design/` | 设计说明、架构决策、接口/协议约定 |
| `ops/` | 运行手册、部署、故障处理、回滚流程 |
| `guides/` | 使用指南、接入说明、教学 |
| `notes/` | 零散记录、调研笔记 |
| `archive/` | 已被取代的历史文档（只读，不再修改） |

## 索引

### plans

- [2026-12-29 文档组织与产物落盘约定](plans/2026-12-29-document-organization.md) — 审查「agent 产出文档平铺在 docs/ 根」的根因，给出类别目录 + 索引 + 归档的统一约定。

### audits

- [2027-01-01 `vc` 进入会话后立刻退出根因](audits/2027-01-01-vc-exit-rootcause.md) — 内层 tmux server 换代 + `_view` 重试预算 <1 秒 + attach 丢掉 stderr 三者叠加；附修复、红/绿回归与 detached 单位缓解。
- [2027-01-01 14:19 全部 `va-*` 会话同时退出事故复盘](audits/2027-01-01-vc-all-sessions-exit-incident.md) — 本 agent 误 `systemctl --user stop tmux-spawn-…scope` 连带杀掉内层 server 与全部会话；含时间线、影响范围、恢复现状与防再犯约定。
- [2027-01-01 tmux server 反复被连带杀掉：彻底修复](audits/2027-01-01-vc-tmux-server-cgroup-fix.md) — 新增专用持有单元 `vibe-anchor-tmux.service`（`KillMode=process`）并在 `va new`/`va ensure` 把 server 迁入其 cgroup；doctor 判据与隔离 e2e 回归。
- [2026-12-29 会话隔离与多 AI CLI 支持](audits/2026-12-29-session-isolation.md) — 逐环审计 goal 的会话隔离链路，并对比 Claude Code / Codex CLI / Gemini CLI / Qwen Code / OpenCode / Cursor CLI / Aider 的会话机制，给出按协议族接入的方案。
- [2026-12-29 仓库结构约定审查](audits/2026-12-29-structure-findings.md) — 一次性扫描两仓的同类「组织/结构约定」问题（docs 布局、索引、TESTFIXTURE、示例配置、PR/Issue 入口），15 项发现中标出已修/遗留及验证命令。
- [2027-01-01 local-server-001 反复重启根因报告](audits/2027-01-01-repeated-reboot-mce-rootcause.md) — 12-31 一天 9 次硬复位：AMD MC5 Bank 5 不可纠正错误（物理核 core 5，cpu5/cpu21）+ data fabric sync flood，附完整时间线与排除项。

### design

- [2027-01-02 可观测性与事件日志设计](design/2027-01-02-observability.md) — `events.log` 字段与关键事件（`cmd`/`panic`/`update.*`/`auto-update-*`）、`[logging]` 轮转与 flock 并发写、`events --summary` 与 `bug-report`（别名 `diag`）的字段/脱敏约定。

### ops

- [2027-01-01 反复重启缓解与恢复手册](ops/2027-01-01-mce-core5-mitigation-runbook.md) — core 5 隔离服务、rasdaemon、mce-health-check.sh、内核 7.0.0-56 升级、BIOS/CPU 硬件后续与回滚步骤。
- [2027-01-01 MCE 复发监控告警方案与彻底修复结论](ops/2027-01-01-mce-monitoring-alerting.md) — 会否复发/彻底修复条件、001 本机 timer + 关机标记 + 002 外部看门狗 + 飞书告警组件清单、告警后处理步骤与自测命令。

### guides

- [2027-01-02 排障指南：events 与 bug-report](guides/2027-01-02-bug-report-and-events.md) — 出问题时按 `va events --summary` → `va bug-report` 的顺序取日志与诊断包，附常见症状速查表与回归测试入口。
- [2026-12-30 自动更新机制](guides/2026-12-30-auto-update.md) — `vibe-anchor update` 如何检查 GitHub Releases、校验 SHA256SUMS、原子替换并回滚；以及默认开启的后台自动更新（`[update]` 开关、`_tick` 节流、systemd update.timer、环境变量与 e2e/CI 验证方式）。

### notes

（暂无）

### archive

（暂无）
