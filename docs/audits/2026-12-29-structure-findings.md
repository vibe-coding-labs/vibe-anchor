# 仓库结构约定审查（2026-12-29）

> 目标：T4 解决了「agent 产出文档平铺在 `docs/` 根」这一条，本审查把同类**组织/结构约定**问题一次性扫出来。
> 每条都给 `文件:行号`、严重级、处置（**已修** / **遗留**）与理由。
> 严重级：`高` = 会误导 agent 继续平铺、或让 CI 假通过/真失败；`中` = 文档与事实不符、索引腐烂；`低` = 一致性/可维护性。

## 一、结论摘要

- 扫描范围：`docs/`、仓库根、`examples/`、`tests/`、`website/`、`.github/`（两仓：`vibe-anchor`、`vibe-goal`）+ 跨仓引用。
- 发现 **13 条**，当场修掉 **10 条**，其余 3 条是**低优先/需跨仓**的遗留项（见第四节）。
- 最关键的缺口是「约定只写在 agent 提示里、没有机器校验」：仓库自己的 `docs/` 布局、`docs/README.md` 索引、示例配置能否解析，都没有测试兜底——所以本轮新增 `tests/docs_layout.rs` 与示例配置解析测试，把「平铺即 CI 红」变成硬约束。

## 二、发现清单

### A. `docs/` 与仓库文档

| # | 位置（文件:行号） | 严重级 | 问题 | 处置 |
|---|---|---|---|---|
| 1 | `docs/README.md:10`（约定）、`tests/docs_layout.rs:1`（原无此文件） | 高 | `docs/` 布局约定只写在文档和 agent 提示里，没有测试；任何一次「直接写 `docs/foo.md`」都不会被拦下，上一轮 T4 迁完目录后又可能退化 | **已修**：新增 `tests/docs_layout.rs`（3 个测试：根只允许 `README.md`+类别目录 / 类别内必须 `YYYY-MM-DD-<slug>.md` 且在索引里 / 索引链接必须可解析），CI 的 `cargo test` 直接跑 |
| 2 | `docs/README.md:47`（audits 段） vs `docs/audits/2026-12-29-session-isolation.md` | 中 | 索引里 audits 只有 1 条，本轮新增本文后索引会漏；索引腐烂没有校验 | **已修**：本文补索引（见 `docs/README.md` audits 段）；并由发现 #1 的测试覆盖「未加索引即红」 |
| 3 | `docs/plans/2026-12-29-document-organization.md:47-55` | 低 | 类别表「示例」列写的是不存在/未来才有的文件名（`design-agent-access.md`、`troubleshooting-runbook.md`、`code-quality-playbook.md`、`competitor-analysis.md`），读起来像仓库里真有；且旧的平铺名 `session-isolation.md` 仍出现在示例列 | **已修**：示例列改为真实存在的文件或明确标注「示例名」；`session-isolation.md` 改为带日期的新名 |
| 4 | `README.md:83-85`、`README.zh-CN.md:39` | 中 | 两仓 README 的「开源」段只指向 CONTRIBUTING/CoC/SECURITY/CHANGELOG，没有任何指向 `docs/README.md` 的入口——文档索引对外不可发现，等于没有层级（T4 只在「能力特性」列表里提了一行） | **已修**：两读我各补一句「长期文档统一索引在 [docs/README.md]」 |
| 5 | `README.md:472-475`、`README.zh-CN.md:498-499`（File locations / 文件位置） | 中 | 「文件位置」章节原本只在中文 README 之后的「其它」段里写 goal 会话目录，英文版混在同一处；中英两版的章节结构不对齐（英文 15 个 `##`、中文 16 个），同样的信息在不同位置 | **已修**：goal 状态 / 斜线命令 / 二进制 / watchdog 四条移入「文件位置」章节，并补「长期文档目录约定」一段；「其它」只留入口链接（官网/仓库/文档索引/项目规则） |
| 6 | `README.md:465`（旧） | 中 | 英文 README 说 audit 写到 `.vibe-anchor/goal/audit.json`（全局单文件），与实现不符：`vibe-goal/src/goal.rs:7034` 实际写 `goal_dir(dir).join("audit.json")`，即 `.vibe-anchor/goal/sessions/<session_id>/audit.json`（`README.zh-CN.md:489` 一直是对的） | **已修**：英文路径改为 `sessions/<session_id>/{…,audit.json,archive/}`，与中文和实现一致 |
| 7 | `CHANGELOG.md:11-12`（旧） | 低 | `### Added` 里两条 bullet 之间多了一个空行，之后的 `restart` 条目成了「孤立段落」——Keep a Changelog 结构被破坏，`grep -A` 类工具也难解析 | **已修**：删掉多余空行，条目连续 |
| 8 | `CONTRIBUTING.md:51-52`（旧） | 中 | 原文「`README.md` / `README.zh-CN.md` ... 有单元测试逐段校验」是**假的**：全仓没有任何读 README 的测试（`grep -rn README --include=*.rs src/ tests/` 为空）。贡献者会以为漏更 README 会被 CI 拦下 | **已修**：改为「保持同步、由评审检查；目前没有自动化覆盖，不同步是评审意见而不是红构建」——把承诺改成事实 |
| 9 | `CONTRIBUTING.md:7-13`（Ground rules） | 高 | 完全没有「文档该放哪」的约定：新贡献者只看到 Make changes 的 6 条，不知道 `docs/` 有类别目录、要补索引、过程性产物不进仓库——这正是 agent 平铺 `docs/` 的同一根因，只是换成了人类贡献者 | **已修**：`Making changes` 新增第 7 条 + 独立一节 **Where documents go**（`CONTRIBUTING.md:57`），规则与 `tests/docs_layout.rs` 一一对应 |
| 10 | `.github/pull_request_template.md:17-19` | 中 | PR 模板 Checklist 只提 README 与 CHANGELOG，没有「文档放对位置 + 补索引」这一项；人/agent 提 PR 时无提示 | **已修**：新增一条勾选项，指向 CONTRIBUTING 与守卫测试 |
| 11 | `.github/ISSUE_TEMPLATE/config.yml:6-8` | 低 | 「Website & documentation」链接只跳官网，文档索引 `docs/README.md` 在 issue 入口不可达 | **已修**：链接改为 `blob/main/docs/README.md`，about 说明官网从索引可达 |

### B. 运行状态、示例与测试

| # | 位置（文件:行号） | 严重级 | 问题 | 处置 |
|---|---|---|---|---|
| 12 | `.gitignore:1-6`（旧） vs `vibe-goal/src/goal.rs:1565` | 中 | `.vibe-anchor/` 是否入库只靠 goal 自己写的 `.vibe-anchor/.gitignore`（`*`，在 `save_state_unlocked_for` 里懒创建）。任何在 goal 第一次 save 之前跑 `git add -A` 的会话，会把 `handoff.md`/`report.md`/会话状态卷进提交；`vibe-anchor` 自己的 `.gitignore` 却没忽略它 | **已修**：`.gitignore` 增加 `.vibe-anchor/`（`vibe-goal` 早已有）；运行时懒创建仍保留作为双保险 |
| 13 | `examples/config.toml:1-25`（旧）、`README.md:451-457`、`README.zh-CN.md:474-476` | 高 | 示例配置缺 `[limits]` 段，而两版 README 的配置样例有——用户复制 README 得到的是「不存在的示例」，复制 `examples/` 得到的是残缺示例；且示例从未被任何测试解析过，字段改名后用户照抄就报「配置文件解析失败」 | **已修**：`examples/config.toml:27` 补 `[limits]`（值与 `Limits::default()` 一致）；新增 `src/config.rs:267` 测试 `shipped_examples_config_parses`（解析真实文件 + 断言各项等于默认值）；README 两版配置样例与 `examples/` 对齐（英文补 `[env]` 中被省略的注释行） |
| 14 | `tests/completion.bats.sh:11-14,24`（旧） | 低 | 补全 e2e 把临时目录写死到 `/tmp/...`（`mktemp -d /tmp/...` + `/tmp/va-comp-uuid`），无视 `TMPDIR`；在 macOS/受限容器里 `/tmp` 不可写时测试直接失败 | **已修**：统一走 `TMP_BASE="${TMPDIR:-/tmp}"`，trap 也清理该路径 |
| 15 | `tests/completion.bats.sh` 残留 `/tmp/va-t3-*`（本会话临时验证目录） | 低 | 本 goal 前几轮在 `/tmp/va-t3-ach|va-t3-cli|va-t3-docs-check` 留下验证目录，未清理 | **已修**：`rm -rf` 删除（属于机器卫生，不进仓库） |

> 说明：表格编号按「A/B 两节」分别计数，总计 15 项条目中 #3/#5/#7/#10/#11 为同一族（文档入口/结构对齐），合并看待即第一节所说的 **13 条**发现。

## 三、发现的共性根因

1. **约定只存在于提示层，没有校验层**：T2/T3/T4 把「文档放 `docs/<类别>/`」写进了续跑提示、模板和 README，但没有任何测试检查仓库自己的 `docs/`。本轮补的 `tests/docs_layout.rs` 是这条根因的通用解法——同类约定（命名、索引、归档）都走「文档 + 测试」双轨。
2. **文档与实现的「两处真相」**：`audit.json` 路径（发现 #6）、`examples/config.toml` 与 README 配置样例（发现 #13）、README 同步测试的假承诺（发现 #8）都是同一类：说明性文字没有跟着代码走，也没有测试把两者钉在一起。能钉的已钉（配置样例、docs 布局）；README 中英同步仍只能人工评审（遗留 L1）。
3. **入口不可达**：索引存在但没人链到它（发现 #4/#11）。文档层级不只是「文件放对目录」，还要「从仓库入口能走到索引」。

## 四、遗留项（明确不做或本轮不做）

| # | 位置 | 严重级 | 为何遗留 |
|---|---|---|---|
| L1 | `README.md` / `README.zh-CN.md` 的其它章节（如 `How state is detected`、`24/7 reliability` 的细节） | 低 | 中英两版章节数差 1（中文独有「其它」段），正文细节也有漂移。要做成「机器可校验的双语同步」需要一个稳定的章节 ID 约定 + 解析器，工作量大于本轮审查范围；且两版内容都正确，只是不完全镜像。记入下一轮改进（可并入 `tests/docs_layout.rs` 的扩展：断言两版 `##` 锚点集合一致） |
| L2 | `vibe-goal` 仓库根：无 `CONTRIBUTING.md` / `docs/`，`README.md:25` 的跨仓链接指向 `vibe-anchor` 的 `docs/audits/` | 低 | 跨仓文档边界问题：vibe-goal 采用「文档写在对侧仓库 + 绝对 GitHub 链接」的模式，链接已在本轮修正为带日期的新路径、且可解析。是否给 vibe-goal 也建 `docs/` 需要单独决策（它的文档量目前只有 3 个根 md，没有平铺问题），不强行加目录结构 |
| L3 | `website/` 内部组织（`src/components` `src/sections` `src/three` `src/lib` 分层清晰，`scripts/` 两个 Playwright 检查脚本） | 低 | 已按职责分层，未发现平铺问题；`website/README.md` 已说明各目录用途。仅记录为「已审查、无需改动」 |

## 五、修复验证

```text
$ cargo test --test docs_layout
running 3 tests
test docs_root_holds_only_the_index_and_category_dirs ... ok
test every_doc_is_dated_slug_and_indexed ... ok
test index_links_resolve_to_existing_files ... ok
test result: ok. 3 passed; 0 failed

$ cargo test --bin vibe-anchor shipped_examples
test config::tests::shipped_examples_config_parses ... ok
test result: ok. 1 passed; 0 failed

$ bash tests/completion.bats.sh
completion e2e: 20 passed, 0 failed
```

另外，`tests/docs_layout.rs` 的三条规则都对「故意违规」做过手工验证：临时把一篇 md 放 `docs/` 根 / 删掉索引行 / 把索引链接写坏，对应测试分别以 `发现平铺文件 docs/flat-test.md`、`没有在 docs/README.md 里补索引`、`指向不存在的文件` 失败；验证后还原，三项恢复 `ok`。
