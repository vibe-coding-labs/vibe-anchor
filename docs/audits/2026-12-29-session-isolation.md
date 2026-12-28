# 会话隔离与多 AI CLI 支持

> 审计日期：2026-12-29。范围：`vibe-goal`（goal 引擎）与 `vibe-anchor`（启动/会话管理）。
> 方法：逐环读源码核对 + 现有单测覆盖复核 + Codex CLI 0.153.4 实机探针（可在 `$CODEX_HOME` 隔离环境复现）+ 解包 Gemini CLI 0.74.1 / Qwen Code 0.33.1 官方 hooks 文档 + OpenCode 1.18 插件类型。
>
> 本文是结论性摘要；逐环行号、证据与后续任务清单见审计原文 `.vibe-anchor/goal/sessions/<session_id>/isolation-audit.md`（`.vibe-anchor` 默认被 git 忽略，只在本机各会话目录内）。

## 结论

- **Claude Code 侧按会话隔离成立**：身份 → 目录 → 锁 → 定位 → 认领五层都按 `session_id` 走，测试可复核。同项目多会话不会串读/串写 goal。
- **其他 CLI 需要按会话隔离**：Codex 同一目录多开会互相覆盖 goal，和 Claude 的问题完全同构；并且 Codex 的 hook 协议与 Claude 同构，会话 ID 直带在 payload 里。
- **不需要 one-by-one 全量重写，按协议族适配**：A 类协议同构（Codex、Qwen Code）直接复用 Stop/SessionStart 逻辑；B 类语义翻译（Gemini CLI）；C 类插件接入（OpenCode）；D 类无 hook（Cursor CLI / Aider）只做 tmux 级隔离。

## Claude Code 隔离链路

```
Claude Code 会话（session_id = transcript UUID）
  │ Stop / SessionStart hook（stdin JSON，带 session_id + transcript_path）
  ▼
vibe-goal hook 入口 (goal.rs cmd_hook)
  │ ① 身份：input.session_id 优先，缺省读 env CLAUDE_CODE_SESSION_ID
  │ ② 目录：VIBE_ANCHOR_DIR（启动脚本 export）> 同 .git 边界最近的 state
  │ ③ 线程级覆盖：此后所有 goal_dir/state/lock 都落到本会话
  ▼
.vibe-anchor/goal/sessions/<normalize(sid)>/
  │ ④ 读不到本会话 state：只认领「rotate 清空 session_id 的同 tmux 会话」，绝不抢别的会话
  │ ⑤ 锁内校验生命周期 / 绑定 tmux / 显式 miss 不回退
  │ ⑥ validate 放锁外跑，锁内重读最新 state 再合并
  ▼
decision=block + continuation prompt（Claude 续跑）
```

三道保险：**显式 `--session-id` 未命中绝不回退**；**项目仅剩唯一会话但属于别的 tmux 也拒绝**；**认领清空会话要求 sid 为空且 tmux 绑定相同**。

关键代码锚点（`vibe-goal/src/goal.rs`）：

| 环节 | 锚点 |
|------|------|
| hook 身份来源 | `hook_session_override` :1046 / `current_session_id` :1180 |
| 目录名规范化 | `normalize_session_id` :1148 |
| 每会话状态目录 | `session_goal_dir` :1124 / `state_path_for` :1396 |
| legacy 迁移与无 sid 回退 | `resolve_session_goal_dir` :1352 / `try_claim_legacy` :1272 |
| rotate 认领 | `claim_cleared_session_for_hook` :1059 |
| 锁内 tmux 绑定校验 | `hook_session_matches` :1017 / `cmd_hook_locked` :7649 |
| 会话级锁 | `flock_goal_for` :1480 / `with_project_lock_for` :1621 |
| CLI 侧定位 | `locate_goal_session` :4778 |
| kickoff / human-attach 按会话 | `vibe-anchor/src/commands.rs` :1824/:1834，detach hook :1764 |
| Hook 安装幂等 | `add_event_hook` :8058 / `add_stop_hook` :8147 / `add_session_start_hook` :8159 |

测试覆盖（`vibe-goal/src/goal.rs`）：`session_storage_isolated_by_session_id` :12063、`hook_session_binding_blocks_other_tmux_session` :9991、`locate_goal_session_matches_by_tmux_and_refuses_ambiguity` :12482、`locate_goal_session_single_refuses_other_tmux` :12540、`kickoff_and_human_attach_detach_are_per_session` :12562、`goal_hook_matcher_handles_old_and_new_commands` :12021；vibe-anchor 侧 `tests/goal_delegate.rs`、`tests/restart_e2e.sh`。

## 多 AI CLI 对比

| CLI | 稳定会话 ID | Hook 机制 | 续跑 | 能否复用现有 hook 逻辑 | vibe-anchor 拿 sid 的通道 |
|-----|------------|-----------|------|----------------------|--------------------------|
| **Claude Code** | ✅ UUID（payload + transcript 文件名） | `~/.claude/settings.json`，Stop/SessionStart | `--continue` / `--resume <sid>` | 基线 | payload / `/proc` fd / env |
| **Codex CLI 0.153.4**（实测） | ✅ UUIDv7（payload + rollout 文件名 + `/status`） | `$CODEX_HOME/hooks.json`，Stop/SessionStart **与 Claude 同构** | `resume --last` / `resume <uuid>`，保持同一 sid | ✅ 直接复用；install 需写 codex hooks + 信任流程 | hook payload 直带；env 无；fd 不稳定 |
| **Gemini CLI 0.74.1** | ✅ `session_id`（`~/.gemini/tmp/<hash>/chats/`） | `settings.json` hooks：SessionStart/BeforeAgent/AfterAgent/…，**无 Stop** | `--resume [id\|latest]` | ❌ 需翻译：AfterAgent `decision:"deny"` + `reason` 强制重试 | hook payload |
| **Qwen Code 0.33.1** | ✅ `session_id` | `.qwen/settings.json`（项目 hook 需审批），含 Stop，`ok:false` 表示保持工作 | 兼容 Claude 风格参数 | ⚠️ 近兼容，输出字段名需翻译 | hook payload |
| **OpenCode 1.18** | ✅ `ses_*`（非 UUID） | ❌ 无 hooks.json；JS 插件 `session.idle` / `chat.message` 等事件 | `--continue` / `-s <id>` | ❌ 需插件 shim | 插件可拿到；env 无；SQLite `opencode.db` |
| **Cursor CLI / Aider** | Cursor 有 chat，Aider 无 | ❌ 无 | 各自参数 / 无 | ❌ | 只能 tmux 会话 + pane pid（弱隔离） |

### Codex 实测要点（可直接复现）

- Stop hook 输出 `{"decision":"block","reason":"...","systemMessage":"..."}` → TUI 显示 `Blocked by hook`，模型自动再跑一轮；`codex exec` 打印 `hook: Stop Blocked`。
- SessionStart 输出 `{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"..."}}` → 以 developer 消息进入 rollout（实测 MARKER 在 rollout 出现 1 次）。
- `codex resume --last` / `codex resume <uuid>` 恢复**同一 session_id**，SessionStart 以 `source:"resume"` 再次触发。
- Hook 有双门控：项目 `trust_level="trusted"` + 逐条 `[hooks.state."<hooks.json>:<event>:<group>:<idx>"] trusted_hash`。TUI 首次弹「Hooks need review」；`codex exec` 非交互**静默跳过未信任 hook**。自动化可用 `--dangerously-bypass-hook-trust` 跳过逐条信任（实测有效）。

## 是否需要 one-by-one 接入

**不需要，按协议族适配。** 所有启动器启动时都导出 `VIBE_ANCHOR_SESSION` / `VIBE_ANCHOR_DIR`，所以 tmux / 目录级隔离对所有 CLI 免费生效。会话 ID 级（hook 驱动、自动续跑）按下面四层接入：

| 层 | 工具 | 现状 | 需要做的工作 | 优先级 |
|----|------|------|-------------|--------|
| A 协议同构 | Codex、Qwen Code | 推理逻辑可复用；缺 install 写入 | `install` 探测 claude/codex/qwen 配置位置；Codex 信任流程（文档 + 可选 bypass） | P0 |
| B 语义翻译 | Gemini CLI | 可做到会话级 | AfterAgent → continuation prompt 放 `reason`；预算耗尽输出 `continue:false` | P1 |
| C 插件接入 | OpenCode | 可做到会话级 | 随 install 写 `.opencode/plugin/vibe-goal.js`，捕获 `sessionID` 后调 hook | P1 |
| D 无 hook | Cursor CLI、Aider | 仅 tmux 级 | 不做 hook；文档明示限制 | P2 |

### 已发现的真实缺口

| # | 缺口 | 锚点 | 建议 |
|---|------|------|------|
| G1 | 无 hook 时的身份回退只读 `CLAUDE_CODE_SESSION_ID` | `goal.rs` :1053 / :1187 | 加通用 `VIBE_GOAL_SESSION_ID` |
| G2 | `has_continue_target` 只看 `~/.claude/projects/<slug>/*.jsonl` | `vibe-anchor/src/launch.rs` :47 | 按启动器分派（codex 查 `$CODEX_HOME/sessions`、gemini 查 `~/.gemini/tmp`、opencode 查 db） |
| G3 | `install` 只写 `~/.claude/settings.json` | `goal.rs` :8229 / :8238 / :8147 | 多目标写入 |
| G4 | token 统计只认 Claude transcript 的 `usage` 字段 | `goal.rs` :7229（`usage_tokens`） | 支持 Codex rollout 的 `event_msg token_count` |
| G5 | `proc_session_id` 只按 fd 中 UUID 反查 | `vibe-anchor/src/util.rs` :130 | 以 state 记录的 sid 兜底 |
| G6 | `events::role()` / templates 只认 `CLAUDECODE` / `VIBE_ANCHOR_SESSION` | `vibe-anchor/src/events.rs` :21-25、`templates.rs` 注释 :60 | 多 CLI 标识 |

## 后续任务建议

- **T2 (P0)**：`vibe-goal install` 多目标（claude / codex / qwen）+ Codex 信任流程文档（G1/G3）。
- **T3 (P1)**：`has_continue_target` 按启动器分派 + token tally 支持 Codex（G2/G4）。
- **T4 (P1)**：Gemini AfterAgent 适配器 + OpenCode 插件 shim（G5）。
- **T5 (P2)**：vibe-anchor 多 CLI 标识（role/templates/status）+ 对外文档（G6）。
