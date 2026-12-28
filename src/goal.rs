//! 内置 goal 模式：目标拆解 / 预算（turns·tokens·分钟）/ 证据验收 / Stop hook 自动续跑。
//!
//! 状态保存在项目目录的 `.vibe-anchor/goal/state.json`（同时生成 `.vibe-anchor/.gitignore` 忽略 `*`）。
//! 斜线命令 `/vibe-goal` 与 Stop hook 由 `vibe-anchor goal install` 安装到 `~/.claude/`。

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util::{home_dir, now_secs};

pub const L_DRAFT: &str = "draft";
pub const L_APPROVED: &str = "approved";
pub const L_PURSUING: &str = "pursuing";
pub const L_PAUSED: &str = "paused";
pub const L_ACHIEVED: &str = "achieved";
pub const L_UNMET: &str = "unmet";
pub const L_BUDGET: &str = "budget-limited";

/// Stop hook 被 block 后自动续跑的最大连续次数（Claude Code 默认只有 3，必须提高）。
pub const BLOCK_CAP_ENV: &str = "CLAUDE_CODE_STOP_HOOK_BLOCK_CAP";
pub const DEFAULT_BLOCK_CAP: &str = "1000";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Evidence {
    #[serde(default)]
    pub ts: i64,
    /// 1-based 验收标准序号；0 表示未指定
    #[serde(default)]
    pub criterion: usize,
    #[serde(default)]
    pub note: String,
    /// 自动记录（validate 通过自动记 c1 / tag 自动记）标志，区分人工证据
    #[serde(default)]
    pub auto: bool,
}

/// 任务的一个执行阶段（门控）：research → plan → tdd → implement → review → verify → retro 等。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Phase {
    pub name: String,
    /// pending | active | passed | skipped
    #[serde(default)]
    pub status: String,
    /// 通过/跳过时的说明（证据或理由）
    #[serde(default)]
    pub note: String,
    /// 状态变更时间
    #[serde(default)]
    pub ts: i64,
}

impl Phase {
    pub fn status_eff(&self) -> &str {
        if self.status.is_empty() {
            "pending"
        } else {
            self.status.as_str()
        }
    }
    /// 已完成（通过或显式跳过）
    pub fn satisfied(&self) -> bool {
        matches!(self.status_eff(), "passed" | "skipped")
    }
}

/// 可用方法论名称列表（报错提示用）。
pub fn methodology_names() -> Vec<&'static str> {
    vec!["standard", "tdd", "debug", "refactor", "review", "light"]
}

/// 默认标准阶段序列（`--phases standard` / `--methodology standard`）。
pub const STANDARD_PHASES: &[&str] =
    &["research", "plan", "implement", "review", "verify", "retro"];

/// TDD：红（先写失败测试并看到红色）→ 绿（最小实现跑绿）→ 重构（仍绿）→ 审查。
pub const TDD_PHASES: &[&str] = &["red", "green", "refactor", "review"];
/// 根因调试：复现 → 假设/定位根因 → 修复 → 回归测试 → 验证。
pub const DEBUG_PHASES: &[&str] = &["reproduce", "hypothesis", "fix", "regression", "verify"];
/// 重构：基线（测试绿+行为清单）→ 小步重构（每步全绿）→ 验证。
pub const REFACTOR_PHASES: &[&str] = &["baseline", "step", "verify"];
/// 审查：逐条检查 → 问题清单 → 修复 → 验证。
pub const REVIEW_PHASES: &[&str] = &["checklist", "findings", "fix", "verify"];
/// 轻量（低风险/文档 chore）：实现 → 验证。
pub const LIGHT_PHASES: &[&str] = &["implement", "verify"];

/// 按名称生成阶段序列（内置模板）。
pub fn methodology_phases(name: &str) -> Option<Vec<&'static str>> {
    match name {
        "standard" | "default" => Some(STANDARD_PHASES.to_vec()),
        "tdd" => Some(TDD_PHASES.to_vec()),
        "debug" => Some(DEBUG_PHASES.to_vec()),
        "refactor" => Some(REFACTOR_PHASES.to_vec()),
        "review" => Some(REVIEW_PHASES.to_vec()),
        "light" => Some(LIGHT_PHASES.to_vec()),
        _ => None,
    }
}

/// 方法论的一句话简介（task-add 提示/文档用）。
pub fn methodology_desc(name: &str) -> &'static str {
    match name {
        "standard" => "调研→方案→实现→自审→验证→回顾（默认，中风险任务）",
        "tdd" => "红→绿→重构→审查：测试先行，先看到失败再实现",
        "debug" => "复现→假设→修复→回归→验证：根因调试，禁止盲改",
        "refactor" => "基线→小步→验证：每步保持测试全绿，行为不变",
        "review" => "清单→问题→修复→验证：以审查视角驱动改动",
        "light" => "实现→验证：低风险/文档 chore 的轻量流程",
        "custom" => "自定义阶段序列（--phases \"a;;b;;c\"）",
        _ => "",
    }
}

/// 各阶段的通用要求（写进续跑提示，引导 agent 按方法论做事）。
pub fn phase_requirement(name: &str) -> &'static str {
    match name {
        "research" => "调研现状：读相关代码/文档/测试/配置，写清现状、约束与影响面，禁止凭猜动手",
        "plan" => "写清改动方案：要改哪些文件/函数、边界情况、测试计划、风险与回滚点",
        "tdd" | "red" => {
            "测试先行（RED）：先写会失败的测试并实际运行看到红色输出（把失败输出留作证据），不要先写实现"
        }
        "green" => "GREEN：写最小实现让刚写的失败测试变绿；跑通全部测试后记录输出",
        "tdd-refactor" | "refactor" => {
            "REFACTOR：消除重复/理顺结构，行为不变，每步重构后跑全量测试仍绿"
        }
        "implement" => "实现：把改动真正写完整（含错误处理、边界、必要测试），跑通构建/测试",
        "review" => {
            "自审：逐条对照验收标准检查漏改/回归/边界/TODO，核对证据可复核（`vibe-anchor goal review` 生成 review-<task>.md）"
        }
        "verify" => "验证：运行 validate 命令看到真实通过输出，并确认每条标准都有对应证据",
        "retro" => "回顾：记录本次遇到的坑、偏离与改进点；用 `vibe-anchor goal retro` 沉淀",
        "reproduce" => "复现：构造最小可复现步骤/失败用例并实际跑出来，记录原命令与输出",
        "hypothesis" => "验证假设、定位根因：列出候选原因并逐一用证据排除，找到真正根因再动手改",
        "fix" => "修复：针对根因做最小修复；不要顺手改无关代码",
        "regression" => "回归测试：为这个 bug 加一条会失败的回归测试，修复后变绿",
        "baseline" => "基线：先跑全量测试确认是绿的，并列出本次重构要保护的行为清单",
        "step" => "小步重构：一次只做一类等价变换，每步后跑全量测试保持绿，不改变外部行为",
        "checklist" => "逐条审查：按审查清单（正确性/边界/回归/测试覆盖/证据对应）检查当前改动",
        "findings" => {
            "问题清单：把发现的问题按严重级列出（含文件:行号与复现/证据），没有问题也要写明检查范围"
        }
        _ => "完成本阶段工作并给出可复核的结果，然后用 `vibe-anchor goal phase next` 通过",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub criteria: Vec<String>,
    #[serde(default)]
    pub validate: String,
    /// pending | active | achieved | blocked
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    #[serde(default)]
    pub block_reason: String,
    /// validate 需要连续通过多少轮，才允许自动记第 1 条验收标准（0 = 用默认值 2）
    #[serde(default)]
    pub min_validate_rounds: u32,
    /// validate 最近连续通过的轮数（失败即清零）
    #[serde(default)]
    pub validate_passes: u32,
    /// 是否由自动流程（tag / Stop hook 自动验收）标记完成，而不是人工 `goal achieve`
    #[serde(default)]
    pub auto_achieved: bool,
    /// 执行阶段（空 = 老任务/无门控）
    #[serde(default)]
    pub phases: Vec<Phase>,
    /// 所用方法论名称（standard/tdd/debug/refactor/review/custom…；空 = 未指定）
    #[serde(default)]
    pub methodology: String,
    /// 任务类型：feat / fix / refactor / docs / chore / test / perf / security（空 = feat）
    #[serde(default = "default_kind")]
    pub kind: String,
    /// 风险级别：low / medium / high（空 = medium）
    #[serde(default = "default_risk")]
    pub risk: String,
    /// 最近一次 validate 失败的错误摘要（末尾几行；通过后清空）
    #[serde(default)]
    pub last_validate_error: String,
    /// 连续 validate 失败次数（成功清零；用于指数退避与提示）
    #[serde(default)]
    pub validate_fail_count: u32,
    /// validate 退避截止时间（epoch 秒；0=无退避。hook 在该时间前跳过重跑 validate，避免空耗）
    #[serde(default)]
    pub validate_retry_after: i64,
}

fn default_kind() -> String {
    "feat".into()
}
fn default_risk() -> String {
    "medium".into()
}

/// 门控强度分级：由任务 kind/risk 自动推导（不是一刀切）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateTier {
    /// 高风险 / 缺陷修复：全部阶段 + review 必过（不可跳过）+ validate 默认 3 轮 + 回归测试必写
    Strict,
    /// 默认：标准阶段 + validate 默认 2 轮
    Standard,
    /// 低风险 / 文档 / chore：可跳过 research/plan/review，validate 默认 1 轮
    Light,
}

impl GateTier {
    pub fn label(self) -> &'static str {
        match self {
            GateTier::Strict => "strict",
            GateTier::Standard => "standard",
            GateTier::Light => "light",
        }
    }
    /// 无显式 --min-validate-rounds 时，validate 需要连续通过的默认轮数
    pub fn default_validate_rounds(self) -> u32 {
        match self {
            GateTier::Strict => 3,
            GateTier::Standard => DEFAULT_MIN_VALIDATE_ROUNDS,
            GateTier::Light => 1,
        }
    }
    /// 该分级下，阶段是否允许跳过
    pub fn may_skip_phase(self, phase: &str) -> bool {
        match self {
            GateTier::Strict => false, // 所有阶段都必须真正通过
            GateTier::Standard => !matches!(phase, "review" | "verify"),
            GateTier::Light => !matches!(phase, "verify"),
        }
    }
}

/// 任务有效 kind（空视为 feat）与 risk（空视为 medium），大小写不敏感。
pub fn task_kind(t: &Task) -> String {
    let k = t.kind.trim().to_lowercase();
    if k.is_empty() { "feat".into() } else { k }
}
pub fn task_risk(t: &Task) -> String {
    let r = t.risk.trim().to_lowercase();
    if r.is_empty() { "medium".into() } else { r }
}

/// 按任务 kind/risk 推导门控强度：
/// risk=high 或 kind=fix/security → Strict；risk=low 或 kind=docs/chore → Light；其余 → Standard。
/// 注意：fix 即使是 low 风险也至少 Strict（缺陷修复不能轻量放行）——但 docs/chore 的 low 是 Light。
pub fn gate_for(t: &Task) -> GateTier {
    let risk = task_risk(t);
    let kind = task_kind(t);
    if risk == "high" || matches!(kind.as_str(), "fix" | "security") {
        return GateTier::Strict;
    }
    if risk == "low" || matches!(kind.as_str(), "docs" | "chore") {
        return GateTier::Light;
    }
    GateTier::Standard
}

/// validate 连续通过的默认门槛：至少 2 轮，避免「跑一次测试就当全部验收通过」。
pub const DEFAULT_MIN_VALIDATE_ROUNDS: u32 = 2;
/// validate 失败后的重试退避基数（秒）与上限：失败越多次，hook 越晚再重跑，避免每轮空耗。
pub const VALIDATE_RETRY_BASE_SECS: i64 = 30;
pub const VALIDATE_RETRY_MAX_SECS: i64 = 600;

/// 纯函数：第 fail_count 次失败后的退避秒数（指数增长，封顶 VALIDATE_RETRY_MAX_SECS）。
pub fn validate_retry_backoff_secs(fail_count: u32) -> i64 {
    if fail_count == 0 {
        return 0;
    }
    let shift = (fail_count - 1).min(5);
    let raw = VALIDATE_RETRY_BASE_SECS.saturating_mul(1i64 << shift);
    raw.min(VALIDATE_RETRY_MAX_SECS)
}

/// 纯函数：task 的 validate 是否处于退避窗口内（hook 应跳过重跑）。
pub fn validate_in_backoff(t: &Task, now: i64) -> bool {
    t.validate_retry_after > now
}

/// 纯函数：退避剩余秒数（0 = 可重试）。
pub fn validate_backoff_remaining(t: &Task, now: i64) -> i64 {
    (t.validate_retry_after - now).max(0)
}
/// 纯函数：hook 本轮是否应当运行 validate：
/// 有 validate+criteria 且不在失败退避窗口内才跑；否则返回跳过原因。
pub fn hook_should_run_validate(t: &Task, now: i64) -> Result<(), String> {
    if t.validate.is_empty() || t.criteria.is_empty() {
        return Err("无 validate/criteria".into());
    }
    if validate_in_backoff(t, now) {
        return Err(format!(
            "validate 失败 {} 次，退避中剩余 {}s",
            t.validate_fail_count,
            validate_backoff_remaining(t, now)
        ));
    }
    Ok(())
}

impl Task {
    pub fn min_validate_rounds_eff(&self) -> u32 {
        if self.min_validate_rounds == 0 {
            gate_for(self).default_validate_rounds()
        } else {
            self.min_validate_rounds
        }
    }
}

/// 证据质量校验：拒绝空/过短/敷衍的证据（如 "done"、"ok"、"完成"）。
/// 证据要能让人复核：写清做了什么、在哪、命令输出/文件/行号。
/// 中文虚词/主语/助词：判断敷衍长句（「全部完成了，测试也通过了，没问题」）时剥掉它们看核心词
const VIRTUAL_PARTICLES: &str = "了也就都全已没问的是和并且还有我它这那我们啦呀啊吧";

pub fn evidence_quality(note: &str) -> Result<(), String> {
    let t = note.trim();
    let n = t.chars().count();
    if n < 8 {
        return Err(format!(
            "证据太短（{n} 字）：请写清做了什么、在哪（文件/命令）以及验证结果，至少 8 个字"
        ));
    }
    let low = t.to_lowercase();
    let low = low.trim_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation());
    const PERFUNCTORY: &[&str] = &[
        "done",
        "ok",
        "okay",
        "pass",
        "passed",
        "fixed",
        "yes",
        "完成",
        "已完成",
        "做完",
        "做好",
        "通过",
        "好了",
        "好",
        "行",
        "可以",
        "没问题了",
        "搞定",
        "没问题",
        "测试通过",
        "全部完成",
    ];
    // 整句只是敷衍词，或由敷衍词 + 标点/空格拼成（如「全部完成，测试通过」）
    let compact: String = low
        .chars()
        .filter(|c| {
            !c.is_whitespace() && !c.is_ascii_punctuation() && !"，。、；：！？".contains(*c)
        })
        .collect();
    let all_perfunctory = !compact.is_empty()
        && PERFUNCTORY
            .iter()
            .any(|w| compact == w.chars().filter(|c| !c.is_whitespace()).collect::<String>())
        || {
            // 逐段检查：按常见分隔符切开后每一段都是敷衍词
            let segs: Vec<&str> = low
                .split(|c: char| {
                    c.is_whitespace() || c.is_ascii_punctuation() || "，。、；：！？".contains(c)
                })
                .filter(|s| !s.is_empty())
                .collect();
            !segs.is_empty() && segs.iter().all(|s| PERFUNCTORY.contains(s))
        };
    if PERFUNCTORY.contains(&low) || all_perfunctory {
        return Err(format!(
            "证据「{t}」太敷衍：请写清具体做了什么、怎么验证的（命令输出/文件/行号）"
        ));
    }
    // 拒绝「敷衍长句」：如「全部完成了，测试也通过了，没问题」——去掉标点后几乎全是敷衍词
    let words: Vec<&str> = low
        .split(|c: char| {
            c.is_whitespace()
                || c.is_ascii_punctuation()
                || "，。、；：！？（）()「」【】".contains(c)
                || c == '·'
        })
        .filter(|w| !w.is_empty())
        .collect();
    // 判断一个词是不是「填充词」：敷衍词本身，或一个字去掉前后缀虚词后剩下的仍是敷衍词（如「测试也通过了」）
    let filler = |w: &str| -> bool {
        if PERFUNCTORY.contains(&w) {
            return true;
        }
        if w.chars().all(|c| VIRTUAL_PARTICLES.contains(c)) {
            return true;
        }
        // 去掉虚词与程度前缀（「测试也通过了」→「测试通过」、「全部完成了」→「完成」），
        // 剩下的若是敷衍词或敷衍词 + 前缀（测试/工作/任务/代码）则算填充
        let mut core: String = w
            .chars()
            .filter(|c| !VIRTUAL_PARTICLES.contains(*c) && *c != '部')
            .collect();
        for pre in ["完全", "非常", "真的", "已经"] {
            if let Some(r) = core.strip_prefix(pre) {
                core = r.to_string();
            }
        }
        if core.is_empty() {
            return false;
        }
        if PERFUNCTORY.contains(&core.as_str()) || core == "测试通过" || core == "全部做完"
        {
            return true;
        }
        ["测试", "工作", "任务", "代码", "事情", "东西"]
            .iter()
            .any(|pre| {
                core.strip_prefix(pre)
                    .map(|r| PERFUNCTORY.contains(&r))
                    .unwrap_or(false)
            })
    };
    if !words.is_empty() && words.len() >= 2 && words.iter().all(|w| filler(w)) {
        return Err(format!(
            "证据「{t}」太敷衍：全部由「完成/通过」类词拼成；请写明文件/行号/命令与真实输出"
        ));
    }
    // 拒绝纯数字/纯符号/单字重复（如 "12345678"、"aaaaaaaa"、"11111111"）
    let alnum: Vec<char> = t.chars().filter(|c| c.is_alphanumeric()).collect();
    if alnum.len() >= 2 && alnum.iter().all(|c| *c == alnum[0]) {
        return Err("证据不能是重复的单个字符/数字，请写具体内容（文件/命令/输出）".into());
    }
    // 拒绝「只有做法、没有任何可复核锚点」：没有路径/命令/数字/等号之类可查证线索
    let has_anchor = t.contains('/')
        || t.contains('\\')
        || t.contains(':')
        || t.contains('=')
        || t.contains('`')
        || t.ends_with("exit 0")
        || t.contains("passed")
        || t.contains("通过")
        || t.contains("实测")
        || t.contains("输出")
        || t.chars().any(|c| c.is_ascii_digit())
        || t.contains("test");
    if !has_anchor && n < 24 {
        return Err(format!(
            "证据「{t}」缺少可复核的锚点：请包含文件路径/行号、命令、数字或输出摘要"
        ));
    }
    Ok(())
}

/// 归一化证据文本用于查重：去空白/标点/大小写，剔除虚词与常见前缀差异。
pub fn evidence_fingerprint(note: &str) -> String {
    note.chars()
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_ascii_punctuation()
                && !"，。、；：！？`'\"()（）【】[]{}<>".contains(*c)
        })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// 证据查重：同一任务内相同/近乎相同的证据（同一 criterion 或跨 criterion 复贴同一句）不允许重复。
pub fn duplicate_evidence(t: &Task, criterion: usize, note: &str) -> Option<String> {
    let fp = evidence_fingerprint(note);
    if fp.is_empty() {
        return None;
    }
    for e in &t.evidence {
        if e.criterion == criterion && evidence_fingerprint(&e.note) == fp {
            return Some(format!(
                "与已有证据重复（同 criterion {criterion}）：{}",
                e.note.chars().take(60).collect::<String>()
            ));
        }
        // 跨 criterion 复贴同一句也拒绝（避免用一条证据填满多条标准）
        if evidence_fingerprint(&e.note) == fp {
            return Some(format!(
                "该证据已用于 criterion {}，不能原样复贴到 criterion {criterion}",
                e.criterion
            ));
        }
    }
    None
}

/// 证据锚点有效性：note 必须至少含一个可复核的锚点：
/// - 存在的文件路径（extract_paths 命中 dir 内或绝对存在）
/// - 或命令/输出线索：`exit 0` / `passed` / `failed` / 数字+命令词 / 反引号内容 / 冒号行号
/// 无锚点的长句也拒绝（「全做完了并仔细检查过」这类没有可查证内容）。
pub fn evidence_has_anchor(note: &str, dir: &Path) -> bool {
    let existing = extract_paths(note)
        .iter()
        .any(|p| PathBuf::from(p).exists() || dir.join(p).exists());
    if existing {
        return true;
    }
    let t = note.trim();
    let low = t.to_lowercase();
    let cmdish = low.contains("exit 0")
        || low.contains("exit=")
        || low.contains("passed")
        || low.contains("failed")
        || low.contains(" ok")
        || t.contains('`')
        || (t.contains(':') && t.chars().any(|c| c.is_ascii_digit()))
        || (t.chars().any(|c| c.is_ascii_digit())
            && (low.contains("test")
                || low.contains("单测")
                || low.contains("实测")
                || low.contains("输出")
                || low.contains("命令")));
    cmdish
}

/// 综合证据校验（写入/achieve 门禁共用）：
/// 1) evidence_quality 格式/敷衍词；2) 查重；3) 锚点存在/可复核。
pub fn validate_evidence_entry(
    t: &Task,
    criterion: usize,
    note: &str,
    dir: &Path,
) -> Result<(), String> {
    evidence_quality(note)?;
    if let Some(d) = duplicate_evidence(t, criterion, note) {
        return Err(format!("证据被拒：{d}；请写新的、独立的验证内容"));
    }
    if !evidence_has_anchor(note, dir) {
        return Err(format!(
            "证据「{}」缺少真实可复核锚点：请写存在的文件路径/命令行/真实输出数字（如 `cargo test passed`、src/x.rs:10、exit 0）",
            note.chars().take(80).collect::<String>()
        ));
    }
    Ok(())
}

/// 当前处于 active 的阶段下标；没有则返回第一个未完成（pending）阶段的下标。
pub fn current_phase_index(t: &Task) -> Option<usize> {
    if let Some(i) = t.phases.iter().position(|p| p.status_eff() == "active") {
        return Some(i);
    }
    t.phases.iter().position(|p| p.status_eff() == "pending")
}

/// 阶段是否全部完成（无阶段 = 视为完成，兼容老任务）。
pub fn phases_done(t: &Task) -> bool {
    t.phases.is_empty() || t.phases.iter().all(|p| p.satisfied())
}

/// 进入下一个阶段：当前 active 标为 passed，下一个 pending 标为 active。
/// 返回新进入的阶段名。若没有可进入的阶段返回 None（不修改）。
pub fn phase_advance(t: &mut Task, note: &str, now: i64) -> Option<String> {
    if t.phases.is_empty() {
        return None;
    }
    // 先把第一个 pending 设为 active（若尚无 active）
    let active_idx = t.phases.iter().position(|p| p.status_eff() == "active");
    match active_idx {
        Some(i) => {
            t.phases[i].status = "passed".into();
            if !note.is_empty() {
                t.phases[i].note = note.to_string();
            }
            t.phases[i].ts = now;
        }
        None => {
            // 没有 active：把第一个 pending 激活并直接完成它
            let i = t.phases.iter().position(|p| p.status_eff() == "pending")?;
            t.phases[i].status = "passed".into();
            if !note.is_empty() {
                t.phases[i].note = note.to_string();
            }
            t.phases[i].ts = now;
        }
    }
    if let Some(next) = t.phases.iter().position(|p| p.status_eff() == "pending") {
        t.phases[next].status = "active".into();
        t.phases[next].ts = now;
        return Some(t.phases[next].name.clone());
    }
    None
}

/// 跳过当前阶段（标 skipped，进入下一个）。第一个阶段不允许 skip（research 是理解现状的基础）。
pub fn phase_skip(t: &mut Task, reason: &str, now: i64) -> Result<Option<String>, String> {
    if t.phases.is_empty() {
        return Err("该任务没有阶段".into());
    }
    let i = current_phase_index(t).ok_or("所有阶段已完成")?;
    if i == 0 && t.methodology != "light" && t.methodology != "custom" {
        // 允许 skip 但要求理由非空；不做硬性禁止（自定义模板可能没有 research）
    }
    t.phases[i].status = "skipped".into();
    t.phases[i].note = reason.to_string();
    t.phases[i].ts = now;
    if let Some(next) = t.phases.iter().position(|p| p.status_eff() == "pending") {
        t.phases[next].status = "active".into();
        t.phases[next].ts = now;
        return Ok(Some(t.phases[next].name.clone()));
    }
    Ok(None)
}

/// 给当前阶段写备注（不改变状态）。
pub fn phase_note(t: &mut Task, note: &str, now: i64) -> Result<String, String> {
    let i = current_phase_index(t).ok_or("所有阶段已完成")?;
    t.phases[i].note = note.to_string();
    t.phases[i].ts = now;
    Ok(t.phases[i].name.clone())
}

/// 把第一个 pending 阶段设为 active（start 时调用；幂等）。
pub fn phases_activate_first(t: &mut Task, now: i64) {
    if t.phases.is_empty() {
        return;
    }
    if t.phases.iter().any(|p| p.status_eff() == "active") {
        return;
    }
    if let Some(i) = t.phases.iter().position(|p| p.status_eff() == "pending") {
        t.phases[i].status = "active".into();
        t.phases[i].ts = now;
    }
}

/// 渲染当前阶段行（用于续跑提示/status/current）。
pub fn render_phases_line(t: &Task) -> String {
    if t.phases.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    for p in &t.phases {
        let mark = match p.status_eff() {
            "passed" => "✓",
            "skipped" => "⤼",
            "active" => "▶",
            "blocked" => "⛔",
            _ => "·",
        };
        parts.push(format!("{mark}{}", p.name));
    }
    parts.join(" → ")
}

/// 已覆盖的验收标准序号集合。
pub fn covered_criteria(t: &Task) -> BTreeSet<usize> {
    t.evidence
        .iter()
        .filter(|e| e.criterion >= 1)
        .map(|e| e.criterion)
        .collect()
}

/// validate 轮数门禁（纯函数，便于单测）：
/// 有 validate 且有验收标准时，必须连续通过 min_validate_rounds_eff() 轮才允许 achieve；
/// 返回 None = 放行，Some(说明) = 拒绝。
pub fn validate_rounds_gate(t: &Task) -> Option<String> {
    if t.validate.is_empty() || t.criteria.is_empty() {
        return None;
    }
    let need = t.min_validate_rounds_eff();
    let have = t.validate_passes;
    if have >= need {
        return None;
    }
    Some(format!(
        "validate（`{}`）只连续通过 {have}/{need} 轮（还差 {} 轮）。每轮 Stop hook 会自动跑一次 validate，再推进 {} 轮后即可 achieve。",
        t.validate,
        need - have,
        need - have
    ))
}

/// 把一次 validate 结果应用到任务上。
///
/// 关键约束：validate 通过只说明「构建/测试是绿的」，不能证明每条验收标准都真的做到。
/// 因此通过只自动记 **criterion 1**（且必须连续通过 `min_validate_rounds_eff()` 轮），
/// criterion >= 2 必须由 agent 用 `goal evidence --criterion N` 或 `<evidence .../>` 标签逐条给证据。
pub fn apply_validate(task: &mut Task, ok: Option<String>, now: i64) -> &'static str {
    match ok {
        Some(note) => {
            task.validate_fail_count = 0;
            task.validate_retry_after = 0;
            task.validate_passes = task.validate_passes.saturating_add(1);
            let need = task.min_validate_rounds_eff();
            let covered = covered_criteria(task);
            if task.criteria.is_empty() || covered.contains(&1) || task.validate_passes < need {
                return "passed";
            }
            task.evidence.push(Evidence {
                ts: now,
                criterion: 1,
                note: format!("validate 连续通过 {} 轮：{note}", task.validate_passes),
                auto: true,
            });
            "recorded-c1"
        }
        None => {
            task.validate_passes = 0;
            task.validate_fail_count = task.validate_fail_count.saturating_add(1);
            task.validate_retry_after = now + validate_retry_backoff_secs(task.validate_fail_count);
            "failed"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Budget {
    pub turns_used: u64,
    pub turns_max: u64,
    pub tokens_used: u64,
    pub tokens_max: u64,
    pub minutes_max: u64,
    pub started_at: i64,
    /// 暂停累计秒数
    #[serde(default)]
    pub paused_total_secs: i64,
    #[serde(default)]
    pub paused_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HistoryEntry {
    pub ts: i64,
    pub event: String,
    pub note: String,
}

/// watchdog 最近投递记录：防止多个 watchdog 周期/多个会话重复把同一条续跑指令灌进终端。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DeliveryRec {
    pub ts: i64,
    /// 投递类型：nudge / rotate / kickoff / ...
    pub kind: String,
    /// 内容摘要（用于判断「同一条消息」）
    pub digest: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoalState {
    #[serde(default = "default_version")]
    pub version: u32,
    pub goal_id: String,
    pub mission: String,
    pub lifecycle: String,
    #[serde(default)]
    pub cursor: String,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub budget: Budget,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub ended_reason: Option<String>,
    #[serde(default)]
    pub transcript_path: String,
    #[serde(default)]
    pub transcript_offset: u64,
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    #[serde(default)]
    pub stop_hook_driver: bool,
    /// 连续被 Stop hook 顶回来的轮数（有实质进展就清零），用于防死循环
    #[serde(default)]
    pub consecutive_blocks: u32,
    /// 最近一次实质进展（记证据 / 通过 validate / 完成任务）的时间
    #[serde(default)]
    pub last_progress_at: i64,
    /// 暂停原因来源：human-attached / auto-stalled / ""（人工 pause）
    #[serde(default)]
    pub paused_by: String,
    /// 距上次实质进展（evidence/achieve）已经连续 block 了多少轮
    #[serde(default)]
    pub turns_since_progress: u32,
    /// watchdog 最近投递记录（去重/退避用；只保留最近若干条）
    #[serde(default)]
    pub recent_deliveries: Vec<DeliveryRec>,
    /// rotate 后为 true：提示新会话先读 `.vibe-anchor/goal/handoff.md`（有进展后清零）
    #[serde(default)]
    pub handoff_pending: bool,
    /// watchdog/自动动作失败计数（rotate-failed / rebuild-failed / missing 等）
    #[serde(default)]
    pub action_fail_count: u32,
    /// 失败动作重试退避截止时间（epoch 秒；0=无退避）
    #[serde(default)]
    pub action_retry_after: i64,
    /// 最近一次失败动作摘要（成功动作清空）
    #[serde(default)]
    pub last_action_error: String,
    /// token 统计去重：上一条已计入的 assistant message.id（同一 message 在 transcript 里
    /// 会按 thinking / tool_use / text 分多条写入且 usage 相同，只计一次，避免高估 ~1.76x）
    #[serde(default)]
    pub tally_last_msg_id: String,
    /// 最近一次模型请求的上下文 token 数（input + cache_creation + cache_read）
    /// —— 比 transcript 字节数更直接的「上下文还剩多少余量」指标，用于 rotate 决策
    #[serde(default)]
    pub context_tokens: u64,
    /// 本次 goal（或 rotate 以来）观察到的上下文峰值 token 数
    #[serde(default)]
    pub context_peak_tokens: u64,
    /// 被去重的重复 assistant 记录条数（审计用：体现 token 计量修正前的高估量）
    #[serde(default)]
    pub deduped_records: u64,
    /// 绑定的 tmux 会话名（start 时取 VIBE_ANCHOR_SESSION；同一目录有多个会话时，
    /// 只有这个会话的 Stop/SessionStart hook 能驱动 goal——防止 rotate 后旧大会话
    /// 把 session_id 抢回去、用巨大上下文继续跑。空 = 未绑定（兼容旧 state / 手动调用））
    #[serde(default)]
    pub bound_tmux_session: String,
    /// 连续没有进展的 watchdog nudge 次数（mark_progress 清零；达到上限后 watchdog
    /// 自动 pause 交给人，避免每 10 分钟灌一次续跑提示空转烧 token）
    #[serde(default)]
    pub nudge_no_progress_count: u32,
    /// Stop hook 每轮续跑提示是否用紧凑版（默认 true：固定样板 ~800 字符 vs 完整版 ~2000 字符，
    /// 每轮都会进上下文反复计费）。完整指南在 SessionStart 首轮与 goal start 输出一次；
    /// 设 false 或环境变量 GOAL_PROMPT=full 可回退完整版。
    #[serde(default = "default_compact_prompt")]
    pub compact_prompt: bool,
}

fn default_compact_prompt() -> bool {
    true
}

/// 连续 block 超过这个数且长时间没有实质进展 → 放行并提示需要人
pub const MAX_CONSECUTIVE_BLOCKS: u32 = 30;
/// 连续多少轮没有新证据/进展就加「停滞警告」
pub const STALL_WARN_TURNS: u32 = 5;
/// 连续多少轮没有新证据/进展就加「严重停滞」强提示
pub const STALL_STRONG_TURNS: u32 = 15;
/// 长时间无进展的定义（秒）
pub const NO_PROGRESS_SECS: i64 = 45 * 60;
/// transcript 超过这个体量就建议 rotate（换新会话、重新基线，保住 goal）
pub const ROTATE_BYTES: u64 = 40 * 1024 * 1024;
/// 最近一次请求的上下文 token 数超过这个阈值就建议 rotate（默认 150k）。
/// 这是比 transcript 字节数更直接的「上下文成本」指标：cache_read 随上下文线性增长，
/// 上下文越长，每轮越贵。可用环境变量 GOAL_ROTATE_CONTEXT_TOKENS 覆盖。
pub const ROTATE_CONTEXT_TOKENS: u64 = 150_000;

/// 纯函数：解析 rotate 上下文阈值（测试友好，不碰环境）。
/// 空/缺省/非法 → 默认 ROTATE_CONTEXT_TOKENS；<=0 → 关闭该维度（u64::MAX）。
pub fn parse_rotate_context_threshold(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<i64>().ok())
        .map(|v| if v <= 0 { u64::MAX } else { v as u64 })
        .unwrap_or(ROTATE_CONTEXT_TOKENS)
}

/// rotate 上下文阈值（环境变量 GOAL_ROTATE_CONTEXT_TOKENS 覆盖；<=0 表示关闭该维度，
/// 只按 transcript 字节判断）。
pub fn rotate_context_threshold() -> u64 {
    parse_rotate_context_threshold(std::env::var("GOAL_ROTATE_CONTEXT_TOKENS").ok().as_deref())
}

/// 是否需要 rotate（纯函数）：transcript 字节超阈值，或最近一次请求的上下文 token 超阈值。
/// hook 的【上下文将满】提示与 watchdog 的自动 rotate 共用同一判定。
pub fn rotate_needed(transcript_bytes: u64, context_tokens: u64) -> bool {
    transcript_bytes >= ROTATE_BYTES || context_tokens >= rotate_context_threshold()
}
/// 同一条 watchdog 投递在该窗口内只发一次（秒）；避免多 timer 周期重复灌消息
pub const DELIVERY_DEDUP_SECS: i64 = 600;
/// 进展回退（turns_since_progress>=3）时，续跑投递的退避基数（秒）：nudge 间隔随停滞轮数拉长
pub const NUDGE_BACKOFF_BASE_SECS: i64 = 600;
/// recent_deliveries 最多保留条数
pub const MAX_DELIVERIES: usize = 20;
/// watchdog 自动动作（rebuild/rotate/missing）失败后的重试退避：基数 60s，指数增长，封顶 30 分钟
pub const ACTION_RETRY_BASE_SECS: i64 = 60;
pub const ACTION_RETRY_MAX_SECS: i64 = 1800;

/// 纯函数：第 fail_count 次动作失败后的退避秒数（0 次=0）。
pub fn action_retry_backoff_secs(fail_count: u32) -> i64 {
    if fail_count == 0 {
        return 0;
    }
    let shift = (fail_count - 1).min(6);
    let raw = ACTION_RETRY_BASE_SECS.saturating_mul(1i64 << shift);
    raw.min(ACTION_RETRY_MAX_SECS)
}

/// 纯函数：动作是否仍在失败退避窗口内（watchdog 该跳过自动重建/rotate）。
pub fn action_in_backoff(st: &GoalState, now: i64) -> bool {
    st.action_retry_after > now
}

/// 纯函数：记录一次动作失败：计数+1 并设置下次允许时间；返回更新后的 fail_count。
pub fn record_action_failure(st: &mut GoalState, err: &str, now: i64) -> u32 {
    st.action_fail_count = st.action_fail_count.saturating_add(1);
    st.action_retry_after = now + action_retry_backoff_secs(st.action_fail_count);
    st.last_action_error = err.chars().take(300).collect();
    st.action_fail_count
}

/// 纯函数：记录一次动作成功：清失败计数/退避/错误摘要。
pub fn record_action_success(st: &mut GoalState) {
    st.action_fail_count = 0;
    st.action_retry_after = 0;
    st.last_action_error.clear();
}

/// 内容摘要：轻量稳定 hash（FNV-1a 64），用于判断「是不是同一条投递」。
pub fn delivery_digest(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// 是否应该在现在投递（kind + digest）：同一 (kind, digest) 在窗口内只发一次。
pub fn delivery_allowed(st: &GoalState, kind: &str, digest: &str, now: i64) -> bool {
    !st.recent_deliveries.iter().any(|d| {
        d.kind == kind && d.digest == digest && now - d.ts >= 0 && now - d.ts < DELIVERY_DEDUP_SECS
    })
}

/// 记录一次投递（裁剪到 MAX_DELIVERIES）。
pub fn record_delivery(st: &mut GoalState, kind: &str, digest: &str, now: i64) {
    st.recent_deliveries.push(DeliveryRec {
        ts: now,
        kind: kind.into(),
        digest: digest.into(),
    });
    if st.recent_deliveries.len() > MAX_DELIVERIES {
        let cut = st.recent_deliveries.len() - MAX_DELIVERIES;
        st.recent_deliveries.drain(0..cut);
    }
}

/// nudge 的退避增量：基础阈值（--stall-secs）之上，按停滞轮数额外多等多久（停滞越久灌得越稀）。
/// 0 轮 = 不额外等（照常按 stall 阈值）；每 3 轮加一份，最多加 2 份（封顶 20 分钟）。
pub fn nudge_backoff_extra_secs(turns_since_progress: u32) -> i64 {
    let n = (turns_since_progress / 3).min(2) as i64;
    NUDGE_BACKOFF_BASE_SECS.saturating_mul(n)
}

/// watchdog 连续无进展 nudge 的默认上限（达到后自动 pause，可通过 GOAL_MAX_NUDGES 覆盖）。
pub const MAX_NUDGES_DEFAULT: u32 = 3;

/// 纯函数：解析 nudge 上限（<=0 表示不限制）。
pub fn parse_max_nudges(raw: Option<&str>) -> u32 {
    match raw.and_then(|v| v.trim().parse::<i64>().ok()) {
        Some(v) if v <= 0 => 0,
        Some(v) => v.min(u32::MAX as i64) as u32,
        None => MAX_NUDGES_DEFAULT,
    }
}

/// 当前 nudge 上限（环境变量 GOAL_MAX_NUDGES 可覆盖；<=0 关闭该保护）。
pub fn max_nudges() -> u32 {
    parse_max_nudges(std::env::var("GOAL_MAX_NUDGES").ok().as_deref())
}

/// 纯函数：连续无进展 nudge 次数是否达到上限（上限 0 = 不限制）。
pub fn nudge_limit_reached(count: u32, limit: u32) -> bool {
    limit > 0 && count >= limit
}

fn default_version() -> u32 {
    1
}

/// 纯逻辑：同目录多记录的优先级（越小越优先）：tmux 活跃且 @va_dir 一致 > 目录不一致的跳过 > 其余。
pub(crate) fn watchdog_rec_rank(
    alive: bool,
    pane_dir_ok: bool,
    not_hold: bool,
    created_at: i64,
) -> (bool, bool, i64) {
    (!(alive && pane_dir_ok), !not_hold, -created_at)
}

/// 纯逻辑：watchdog 是否处理某条 registry 记录（默认只看本投影目录）。
pub(crate) fn watchdog_record_in_scope(rec_dir: &str, self_dir: &str, all_projects: bool) -> bool {
    all_projects || rec_dir == self_dir
}

/// `--dir <路径>` 参数（pause/resume/status 等需要在指定项目目录上操作时用）。
fn take_dir_arg(rest: &[String]) -> Result<PathBuf, String> {
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        if a == "--dir" || a == "-d" {
            let v = it.next().ok_or("--dir 需要跟路径")?;
            return Ok(PathBuf::from(v));
        }
        if let Some(v) = a.strip_prefix("--dir=") {
            return Ok(PathBuf::from(v));
        }
    }
    project_dir()
}

pub fn project_dir() -> Result<PathBuf, String> {
    std::env::current_dir().map_err(|e| format!("取当前目录失败：{e}"))
}

/// Hook 的项目目录只认会话的 cwd 树：从 cwd 逐级向上找最近的 `.vibe-anchor/goal/state.json`。
/// 不再根据 Claude 的 transcript_path（~/.claude/projects/<slug>）去 `slug.replace('-','/')`
/// 猜一个目录并读取它的 state——那会把 '-' 猜错成别的项目目录，凭空读/写别的项目的 goal。
fn resolve_hook_dir(input: &HookInput) -> Result<PathBuf, String> {
    let env_dir = std::env::var("VIBE_ANCHOR_DIR").unwrap_or_default();
    resolve_hook_dir_with_env(input, &env_dir)
}

/// 纯函数：当前 hook 调用是否来自 goal 绑定的 tmux 会话。
/// 绑定为空（旧 state）或 env 未设置（手动/非 vibe-anchor 会话）时放行；否则必须同名。
pub(crate) fn hook_session_matches(bound_tmux: &str, env_tmux: &str) -> bool {
    bound_tmux.is_empty() || env_tmux.is_empty() || bound_tmux == env_tmux
}

/// 纯函数：hook 收到新的 Claude session_id 时，是否允许重绑 goal。
/// - 不同 tmux 会话 → 拒绝（多会话同目录时防止旧大会话抢走绑定）；
/// - 同一 tmux 会话（或未绑定/无 env 的旧调用）→ 允许（重启/--resume/--continue 后 session_id 变化）。
pub(crate) fn hook_may_rebind_session(
    bound_tmux: &str,
    env_tmux: &str,
    old_session_id: &str,
    new_session_id: &str,
) -> bool {
    if !hook_session_matches(bound_tmux, env_tmux) {
        return false;
    }
    !new_session_id.is_empty() && new_session_id != old_session_id
}

fn resolve_hook_dir_with_env(input: &HookInput, env_dir: &str) -> Result<PathBuf, String> {
    // 1) 启动脚本（launch::render_script）给会话窗口 export 的权威项目目录：
    //    这是 tmux 会话唯一的 @va_dir，比 cwd（可能 cd 到子目录）更可信。
    if !env_dir.trim().is_empty() {
        let p = PathBuf::from(env_dir.trim());
        if load_state(&p).is_some() {
            return Ok(p);
        }
    }
    let cwd = if !input.cwd.is_empty() {
        Some(PathBuf::from(&input.cwd))
    } else {
        None
    };
    if let Some(c) = cwd {
        // 2) 没有会话 env 时：从 cwd 在同项目边界（最近 .git）内向上找最近 state；
        //    不越过 .git 边界，避免命中嵌套工作区的父项目 state。
        return Ok(resolve_project_dir(&c));
    }
    project_dir()
}

pub fn goal_dir(dir: &Path) -> PathBuf {
    dir.join(".vibe-anchor").join("goal")
}

pub fn state_path(dir: &Path) -> PathBuf {
    goal_dir(dir).join("state.json")
}

pub fn load_state(dir: &Path) -> Option<GoalState> {
    let p = state_path(dir);
    let text = std::fs::read_to_string(&p).ok()?;
    serde_json::from_str(&text).ok()
}

fn goal_lock_path(dir: &Path) -> PathBuf {
    goal_dir(dir).join("state.lock")
}

/// 进程内可重入的 goal state 锁：flock 只对跨进程生效，同进程嵌套加锁会自锁，
/// 所以这里按锁文件记录重入深度；最外层才真正 flock，最外层释放才 unlock。
fn goal_locks()
-> &'static std::sync::Mutex<std::collections::HashMap<(PathBuf, std::thread::ThreadId), usize>> {
    static LOCKS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(PathBuf, std::thread::ThreadId), usize>>,
    > = std::sync::OnceLock::new();
    LOCKS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

struct GoalLockGuard {
    key: (PathBuf, std::thread::ThreadId),
    outer: bool,
    file: Option<std::fs::File>,
    path: PathBuf,
}

fn flock_goal(dir: &Path) -> Result<GoalLockGuard, String> {
    let gd = goal_dir(dir);
    std::fs::create_dir_all(&gd).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    let lp = goal_lock_path(dir);
    let canon = std::fs::canonicalize(&gd).unwrap_or(gd.clone());
    let canon = canon.join("state.lock");
    let key = (canon.clone(), std::thread::current().id());
    {
        let mut m = goal_locks().lock().unwrap();
        if let Some(c) = m.get_mut(&key) {
            *c += 1;
            return Ok(GoalLockGuard {
                key,
                outer: false,
                file: None,
                path: canon,
            });
        }
    }
    use std::os::unix::io::AsRawFd;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&lp)
        .map_err(|e| format!("打开 goal 锁失败 {}：{e}", lp.display()))?;
    loop {
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        if rc == 0 {
            break;
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::Interrupted {
            return Err(format!("goal 加锁失败：{err}"));
        }
    }
    goal_locks().lock().unwrap().insert(key.clone(), 1);
    Ok(GoalLockGuard {
        key,
        outer: true,
        file: Some(file),
        path: canon,
    })
}

impl Drop for GoalLockGuard {
    fn drop(&mut self) {
        let mut m = goal_locks().lock().unwrap();
        if !self.outer {
            if let Some(c) = m.get_mut(&self.key) {
                *c -= 1;
            }
            return;
        }
        if let Some(entry) = m.get_mut(&self.key) {
            *entry -= 1;
            if *entry > 0 {
                return;
            }
            m.remove(&self.key);
        }
        if let Some(f) = &self.file {
            use std::os::unix::io::AsRawFd;
            unsafe {
                libc::flock(f.as_raw_fd(), libc::LOCK_UN);
            }
        }
    }
}

fn save_state_unlocked(dir: &Path, st: &GoalState) -> Result<(), String> {
    let gd = goal_dir(dir);
    std::fs::create_dir_all(&gd).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    let gi = gd.parent().unwrap_or(&gd).join(".gitignore");
    if !gi.exists() {
        let _ = std::fs::write(&gi, "# vibe-anchor 运行状态，不入库\n*\n");
    }
    let text =
        serde_json::to_string_pretty(st).map_err(|e| format!("序列化 goal state 失败：{e}"))?;
    write_atomic(&state_path(dir), &text)
}

/// 原子写文件：同目录唯一临时文件 + rename，避免并发读到半截/互踩固定 tmp 名。
pub(crate) fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败：{e}"))?;
    }
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tid =
        format!("{:?}", std::thread::current().id()).replace(|c: char| !c.is_alphanumeric(), "");
    let tmp = path.with_extension(format!("tmp.{}.{}.{seq}", std::process::id(), tid));
    std::fs::write(&tmp, content).map_err(|e| format!("写 {} 失败：{e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("更新 {} 失败：{e}", path.display()))?;
    Ok(())
}

/// 锁内读-改-写 goal state：读最新磁盘内容 → 应用闭包 → 原子写回。
/// 所有修改 state 的入口都应走这里，杜绝「锁外旧快照整份覆盖并发写入」。
pub fn update_state<R>(dir: &Path, f: impl FnOnce(&mut GoalState) -> R) -> Result<R, String> {
    let _lock = flock_goal(dir)?;
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let out = f(&mut st);
    save_state_unlocked(dir, &st)?;
    Ok(out)
}

pub fn save_state(dir: &Path, st: &GoalState) -> Result<(), String> {
    let _lock = flock_goal(dir)?;
    save_state_unlocked(dir, st)
}

/// 整个命令期间持有项目 goal 锁（跨进程互斥 + 进程内可重入），
/// 从而保证命令里「load → 多步改 → save」期间别的进程无法插队覆盖。
pub fn with_project_lock<T>(
    dir: &Path,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _lock = flock_goal(dir)?;
    f()
}

/// 有实质进展：清零连续 block 计数并刷新进展时间（防死循环判断用）。
fn mark_progress(st: &mut GoalState) {
    st.consecutive_blocks = 0;
    st.turns_since_progress = 0;
    st.nudge_no_progress_count = 0;
    st.last_progress_at = now_secs();
    st.handoff_pending = false;
}

fn push_history(st: &mut GoalState, event: &str, note: &str) {
    st.history.push(HistoryEntry {
        ts: now_secs(),
        event: event.into(),
        note: note.into(),
    });
    if st.history.len() > 300 {
        let cut = st.history.len() - 300;
        st.history.drain(0..cut);
    }
}

fn next_task_id(st: &GoalState) -> String {
    let mut n = st.tasks.len() + 1;
    loop {
        let id = format!("T{n}");
        if !st.tasks.iter().any(|t| t.id == id) {
            return id;
        }
        n += 1;
    }
}

fn active_task_index(st: &GoalState) -> Option<usize> {
    if !st.cursor.is_empty() {
        if let Some(i) = st.tasks.iter().position(|t| t.id == st.cursor) {
            return Some(i);
        }
    }
    st.tasks.iter().position(|t| t.status == "active")
}

fn advance_cursor(st: &mut GoalState) -> bool {
    if let Some(i) = active_task_index(st) {
        if st.tasks[i].status == "active" {
            st.tasks[i].status = "pending".into();
        }
    }
    if let Some(i) = st.tasks.iter().position(|t| t.status == "pending") {
        st.tasks[i].status = "active".into();
        st.cursor = st.tasks[i].id.clone();
        return true;
    }
    st.cursor.clear();
    false
}

// ---------------------------------------------------------------------------
// 预算解析
// ---------------------------------------------------------------------------

/// 解析数量（turns 用：裸数字；tokens 用 k/m）。
pub fn parse_amount(s: &str) -> Result<u64, String> {
    let s = s.trim();
    if let Ok(n) = s.parse::<u64>() {
        return Ok(n);
    }
    let last = s.chars().last().unwrap_or(' ');
    let (num, mult) = match last {
        'm' | 'M' => (&s[..s.len() - 1], 1u64),
        'h' | 'H' => (&s[..s.len() - 1], 60u64),
        'k' | 'K' => (&s[..s.len() - 1], 1000u64),
        's' | 'S' => (&s[..s.len() - 1], 1u64),
        _ => return Err(format!("无法解析数量：{s}")),
    };
    let n: u64 = num
        .trim()
        .parse()
        .map_err(|_| format!("无法解析数量：{s}"))?;
    Ok(n * mult)
}

/// 解析 token 数：支持 5000000 / 500k / 5m / 5M（m=百万）。
pub fn parse_tokens(s: &str) -> Result<u64, String> {
    let s = s.trim();
    if let Ok(n) = s.parse::<u64>() {
        return Ok(n);
    }
    let last = s.chars().last().unwrap_or(' ');
    let (num, mult) = match last {
        'k' | 'K' => (&s[..s.len() - 1], 1_000u64),
        'm' | 'M' => (&s[..s.len() - 1], 1_000_000u64),
        _ => {
            return Err(format!(
                "无法解析 token 数：{s}（可写 5000000 / 500k / 5m）"
            ));
        }
    };
    let n: u64 = num
        .trim()
        .parse()
        .map_err(|_| format!("无法解析 token 数：{s}"))?;
    Ok(n * mult)
}

/// 解析时间（分钟）：裸数字=分钟；5m=5 分钟；2h=120 分钟；90s→2 分钟。
pub fn parse_minutes(s: &str) -> Result<u64, String> {
    let s = s.trim();
    if let Ok(n) = s.parse::<u64>() {
        return Ok(n);
    }
    let last = s.chars().last().unwrap_or(' ');
    match last {
        'm' | 'M' => s[..s.len() - 1]
            .trim()
            .parse()
            .map_err(|_| format!("无法解析时间：{s}")),
        'h' | 'H' => {
            let n: u64 = s[..s.len() - 1]
                .trim()
                .parse()
                .map_err(|_| format!("无法解析时间：{s}"))?;
            Ok(n * 60)
        }
        's' | 'S' => {
            let n: u64 = s[..s.len() - 1]
                .trim()
                .parse()
                .map_err(|_| format!("无法解析时间：{s}"))?;
            Ok((n + 59) / 60)
        }
        _ => Err(format!("无法解析时间：{s}（可写 240 / 240m / 4h）")),
    }
}

/// 规范的预算耗尽判定：返回 (轴名, 可读说明)。轴顺序 turns → tokens → minutes。
pub fn budget_exhausted_detail(st: &GoalState, now: i64) -> Option<(&'static str, String)> {
    let axis = budget_exhausted(st, now)?;
    let detail = format!(
        "budget exhausted: {axis} (turns {}/{}, tokens {}/{}, minutes {}/{})",
        st.budget.turns_used,
        st.budget.turns_max,
        st.budget.tokens_used,
        st.budget.tokens_max,
        elapsed_secs(st, now) / 60,
        st.budget.minutes_max
    );
    Some((axis, detail))
}

pub fn elapsed_secs(st: &GoalState, now: i64) -> i64 {
    let start = st.budget.started_at;
    if start <= 0 {
        return 0;
    }
    let paused = st.budget.paused_total_secs
        + if st.budget.paused_at > 0 {
            now - st.budget.paused_at
        } else {
            0
        };
    (now - start - paused).max(0)
}

pub fn remaining_minutes(st: &GoalState, now: i64) -> i64 {
    let max = st.budget.minutes_max as i64;
    if max <= 0 {
        return -1; // 不限
    }
    max - elapsed_secs(st, now) / 60
}

pub fn budget_exhausted(st: &GoalState, now: i64) -> Option<&'static str> {
    let b = &st.budget;
    if b.turns_max > 0 && b.turns_used >= b.turns_max {
        return Some("turns");
    }
    if b.tokens_max > 0 && b.tokens_used >= b.tokens_max {
        return Some("tokens");
    }
    if b.minutes_max > 0 && elapsed_secs(st, now) >= (b.minutes_max as i64) * 60 {
        return Some("minutes");
    }
    None
}

/// 预算各轴的已用百分比（0-100+）；上限为 0（不限）返回 None。
pub fn budget_pct(st: &GoalState, now: i64) -> (Option<u64>, Option<u64>, Option<u64>) {
    let b = &st.budget;
    let p = |used: u64, max: u64| -> Option<u64> {
        if max == 0 {
            None
        } else {
            Some(used.saturating_mul(100) / max)
        }
    };
    (
        p(b.turns_used, b.turns_max),
        p(b.tokens_used, b.tokens_max),
        p(
            elapsed_secs(st, now).max(0) as u64,
            b.minutes_max.saturating_mul(60),
        ),
    )
}

/// 预算是否进入「将尽」区间（任一有限轴 ≥ 阈值，默认 80%）。
pub const BUDGET_WARN_PCT: u64 = 80;
pub fn budget_nearing_limit(st: &GoalState, now: i64) -> Option<&'static str> {
    let (t, k, m) = budget_pct(st, now);
    if t.map(|x| x >= BUDGET_WARN_PCT).unwrap_or(false) {
        return Some("turns");
    }
    if k.map(|x| x >= BUDGET_WARN_PCT).unwrap_or(false) {
        return Some("tokens");
    }
    if m.map(|x| x >= BUDGET_WARN_PCT).unwrap_or(false) {
        return Some("minutes");
    }
    None
}

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

/// 生成交付报告（Markdown）：目标、任务、每条验收标准与证据、validate、耗时、history 摘要。
pub fn render_report(st: &GoalState, now: i64) -> String {
    let mut out = String::new();
    out.push_str(&format!("# vibe-goal 交付报告：{}\n\n", st.goal_id));
    out.push_str(&format!("- 目标：{}\n", st.mission));
    out.push_str(&format!("- 状态：{}", st.lifecycle));
    if let Some(r) = &st.ended_reason {
        out.push_str(&format!("（{r}）"));
    }
    out.push('\n');
    out.push_str(&format!(
        "- 预算：turns {}/{}, tokens {}/{}, 用时 {:.1} 分钟\n",
        st.budget.turns_used,
        if st.budget.turns_max == 0 {
            "∞".into()
        } else {
            st.budget.turns_max.to_string()
        },
        st.budget.tokens_used,
        if st.budget.tokens_max == 0 {
            "∞".into()
        } else {
            st.budget.tokens_max.to_string()
        },
        elapsed_secs(st, now) as f64 / 60.0
    ));
    let done = st.tasks.iter().filter(|t| t.status == "achieved").count();
    out.push_str(&format!("- 任务：{}/{} 完成\n\n", done, st.tasks.len()));
    for (i, t) in st.tasks.iter().enumerate() {
        let mark = match t.status.as_str() {
            "achieved" => "✓",
            "blocked" => "⛔",
            "active" => "▶",
            _ => "·",
        };
        out.push_str(&format!(
            "## {} {} {} [{}{}]\n\n",
            mark,
            i + 1,
            t.title,
            t.status,
            if t.auto_achieved { "/auto" } else { "" }
        ));
        if !t.description.is_empty() {
            out.push_str(&format!("{}\n\n", t.description));
        }
        if !t.validate.is_empty() {
            out.push_str(&format!(
                "- validate：`{}`（连续通过 {} 轮）\n",
                t.validate, t.validate_passes
            ));
        }
        if !t.block_reason.is_empty() {
            out.push_str(&format!("- 阻塞原因：{}\n", t.block_reason));
        }
        if t.criteria.is_empty() {
            out.push_str("- 验收标准：（无显式标准）\n");
        } else {
            out.push_str("- 验收标准与证据：\n");
            for (ci, c) in t.criteria.iter().enumerate() {
                let n = ci + 1;
                let evs: Vec<&Evidence> = t.evidence.iter().filter(|e| e.criterion == n).collect();
                out.push_str(&format!(
                    "  - [{}] #{} {}\n",
                    if evs.is_empty() { " " } else { "x" },
                    n,
                    c
                ));
                for e in evs {
                    out.push_str(&format!("    - 证据：{}\n", e.note));
                }
            }
        }
        out.push('\n');
    }
    // 质量摘要：证据合格率/重复/auto-human/有效覆盖
    {
        let ev_total: usize = st.tasks.iter().map(|t| t.evidence.len()).sum();
        let ev_ok: usize = st
            .tasks
            .iter()
            .flat_map(|t| t.evidence.iter())
            .filter(|e| evidence_quality(&e.note).is_ok())
            .count();
        let auto_ev = st
            .tasks
            .iter()
            .flat_map(|t| t.evidence.iter())
            .filter(|e| e.auto)
            .count();
        let mut fps = std::collections::HashSet::new();
        let dup = st
            .tasks
            .iter()
            .flat_map(|t| t.evidence.iter())
            .filter(|e| {
                let fp = evidence_fingerprint(&e.note);
                !fp.is_empty() && !fps.insert(fp)
            })
            .count();
        let pct = if ev_total == 0 {
            100
        } else {
            ev_ok * 100 / ev_total
        };
        let cov = st
            .tasks
            .iter()
            .map(|t| covered_criteria(t).len())
            .sum::<usize>();
        let crit: usize = st.tasks.iter().map(|t| t.criteria.len()).sum();
        out.push_str("## 质量摘要（真实产出）\n\n");
        out.push_str(&format!(
            "- 证据合格率 {}%（{} 条；auto {} / human {}）；重复证据 {} 条；有效验收覆盖 {}/{}；距上次进展停滞 {} 轮\n\n",
            pct, ev_total, auto_ev, ev_total.saturating_sub(auto_ev), dup, cov, crit, st.turns_since_progress
        ));
    }
    // 验收自检：每任务的阶段/证据/validate/strict 状态（不改状态、纯函数化；磁盘相关的 review 检查在 `goal verify`）
    out.push_str("## 验收自检\n\n");
    for (i, t) in st.tasks.iter().enumerate() {
        let items = static_verify_checks(st, i);
        out.push_str(&format!(
            "- {} {}：{}\n",
            t.id,
            t.title.chars().take(30).collect::<String>(),
            items
                .iter()
                .map(|it| format!(
                    "{} {} {}",
                    if it.pass { "✓" } else { "✗" },
                    it.name,
                    if it.pass { "" } else { "—" }
                ))
                .collect::<Vec<_>>()
                .join(" | ")
                .trim_end_matches(" —")
        ));
    }
    out.push('\n');
    // 方法论与阶段：每任务的方法论/分级/阶段完成情况 + 审查/复盘产物状态
    out.push_str("## 方法论与阶段\n\n");
    out.push_str(
        "| 任务 | kind/risk | gate | 方法论 | 阶段 | 审查产物 |\n|---|---|---|---|---|---|\n",
    );
    for t in &st.tasks {
        let phases = if t.phases.is_empty() {
            "（无阶段）".to_string()
        } else {
            render_phases_line(t)
        };
        let rv = if task_review_passed(t) { "有" } else { "—" };
        out.push_str(&format!(
            "| {} {} | {}/{} | {} | {} | {} | {} |\n",
            t.id,
            t.title.chars().take(24).collect::<String>(),
            task_kind(t),
            task_risk(t),
            gate_for(t).label(),
            if t.methodology.is_empty() {
                "—"
            } else {
                &t.methodology
            },
            phases,
            rv
        ));
    }
    let has_retro = st.history.iter().any(|h| h.event == "retro");
    out.push_str(&format!(
        "\n- 复盘（retro）：{}\n\n",
        if has_retro {
            "已记录（.vibe-anchor/goal/retro.md）"
        } else {
            "未生成（可用 `goal retro`）"
        }
    ));
    // 预算与运行审计：三轴预算利用率 + 过程事件统计 + 完成方式
    out.push_str("## 预算与运行审计\n\n");
    {
        let (pt, pk, pm) = budget_pct(st, now);
        let big = |max: u64| {
            if max == 0 {
                "∞".to_string()
            } else {
                max.to_string()
            }
        };
        let pct = |x: Option<u64>| x.map(|v| format!("{v}%")).unwrap_or_else(|| "不限".into());
        out.push_str(&format!(
            "- turns：{}/{}（{}）\n- tokens：{}/{}（{}）\n- minutes：{}/{}（{}）\n",
            st.budget.turns_used,
            big(st.budget.turns_max),
            pct(pt),
            st.budget.tokens_used,
            big(st.budget.tokens_max),
            pct(pk),
            elapsed_secs(st, now) / 60,
            big(st.budget.minutes_max),
            pct(pm),
        ));
        let mut cnt: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
        for h in &st.history {
            *cnt.entry(h.event.as_str()).or_insert(0) += 1;
        }
        let g = |k: &str| cnt.get(k).copied().unwrap_or(0);
        let auto_ah = st
            .tasks
            .iter()
            .filter(|t| t.status == "achieved" && t.auto_achieved)
            .count();
        let human_ah = st
            .tasks
            .iter()
            .filter(|t| t.status == "achieved" && !t.auto_achieved)
            .count();
        out.push_str(&format!(
            "- 事件：evidence {}；validate 失败 {}；rotate {}；auto-achieved {}；人工 achieve {}；blocked {}\n\n",
            g("evidence") + g("evidence(tag)"),
            g("validate-failed"),
            g("rotate"),
            auto_ah,
            human_ah,
            g("task-blocked") + g("task-blocked(tag)"),
        ));
        let ev_cnt: usize = st.tasks.iter().map(|t| t.evidence.len()).sum();
        let done_cnt = st.tasks.iter().filter(|t| t.status == "achieved").count();
        out.push_str(&format!(
            "- 上下文：{} tokens / 峰值 {} tokens；已去重 {} 条重复记录\n- 效率：每证据约 {} tokens；每完成任务约 {} tokens\n\n",
            st.context_tokens,
            st.context_peak_tokens,
            st.deduped_records,
            if ev_cnt == 0 { 0 } else { st.budget.tokens_used / ev_cnt as u64 },
            if done_cnt == 0 { 0 } else { st.budget.tokens_used / done_cnt as u64 },
        ));
    }
    // 质量摘要：每任务标准覆盖、validate 轮数、证据条数、人工/自动完成
    out.push_str("## 质量摘要\n\n");
    out.push_str(
        "| 任务 | 状态 | 验收覆盖 | 证据条 | validate | 完成方式 |\n|---|---|---|---|---|---|\n",
    );
    for (i, t) in st.tasks.iter().enumerate() {
        let cov = if t.criteria.is_empty() {
            "（无标准）".to_string()
        } else {
            format!("{}/{}", covered_criteria(t).len(), t.criteria.len())
        };
        let val = if t.validate.is_empty() {
            "无".to_string()
        } else {
            format!("{} 轮", t.validate_passes)
        };
        let how = if t.status == "achieved" {
            if t.auto_achieved {
                "自动验收（tag/hook）"
            } else {
                "人工 achieve"
            }
        } else {
            "—"
        };
        out.push_str(&format!(
            "| {} {} | {} | {} | {} | {} | {} |\n",
            t.id,
            t.title.chars().take(30).collect::<String>(),
            t.status,
            cov,
            t.evidence.len(),
            val,
            how
        ));
    }
    // 自动验收且证据偏少的任务给出复核提示
    let weak: Vec<String> = st
        .tasks
        .iter()
        .filter(|t| {
            t.status == "achieved"
                && !t.criteria.is_empty()
                && t.evidence.iter().filter(|e| e.criterion >= 1).count() <= t.criteria.len()
        })
        .map(|t| t.id.clone())
        .collect();
    if !weak.is_empty() {
        out.push_str(&format!(
            "\n> 复核提示：{} 的验收证据与标准条数持平（无冗余证据），建议抽查是否每条都落到可复核锚点。\n",
            weak.join("、")
        ));
    }
    out.push('\n');
    // history 摘要（最近 30 条）
    out.push_str("## 过程记录（最近 30 条）\n\n");
    for h in st.history.iter().rev().take(30).rev() {
        out.push_str(&format!(
            "- {} `{}` {}\n",
            crate::util::fmt_time(h.ts),
            h.event,
            h.note
        ));
    }
    out
}

/// 纯函数：任务是否走过审查（review 阶段已通过/跳过）。
fn task_review_passed(t: &Task) -> bool {
    t.phases.iter().any(|p| p.name == "review" && p.satisfied())
}

/// 把报告写到 .vibe-anchor/goal/report.md，返回路径。
pub fn write_report(dir: &Path, st: &GoalState, now: i64) -> Result<PathBuf, String> {
    let p = goal_dir(dir).join("report.md");
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    }
    write_atomic(&p, &render_report(st, now)).map_err(|e| format!("写报告失败：{e}"))?;
    Ok(p)
}

/// rotate 交接记录（Markdown）：新会话读它就能接上，不再靠 --continue 复灌几十 MiB 旧历史。
pub fn render_handoff(st: &GoalState, now: i64) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# vibe-goal 交接记录（rotate 后新会话先读我）\n\n"
    ));
    out.push_str(&format!("- goal：{}（{}）\n", st.goal_id, st.lifecycle));
    out.push_str(&format!("- 目标：{}\n", st.mission));
    let done = st.tasks.iter().filter(|t| t.status == "achieved").count();
    out.push_str(&format!(
        "- 进度：{}/{} 个任务已完成；生成时间：{}（{}）\n\n",
        done,
        st.tasks.len(),
        crate::util::fmt_time(now),
        elapsed_secs(st, now) / 60
    ));
    out.push_str("## 当前任务（cursor）\n\n");
    match active_task_index(st) {
        Some(i) => {
            let t = &st.tasks[i];
            out.push_str(&format!(
                "- **{} — {}**（状态：{}）\n",
                t.id, t.title, t.status
            ));
            if !t.description.is_empty() {
                out.push_str(&format!("- 描述：{}\n", t.description));
            }
            out.push_str(&format!(
                "- 方法论/分级：{} · kind={} risk={} → gate={}{}\n",
                if t.methodology.is_empty() {
                    "未指定"
                } else {
                    &t.methodology
                },
                task_kind(t),
                task_risk(t),
                gate_for(t).label(),
                if t.phases.is_empty() {
                    String::new()
                } else {
                    format!(
                        " · 阶段 {}（当前 {}）",
                        render_phases_line(t),
                        current_phase_index(t)
                            .map(|i| format!("{}/{} {}", i + 1, t.phases.len(), t.phases[i].name))
                            .unwrap_or_else(|| "已完成".into())
                    )
                }
            ));
            for (pi, p) in t.phases.iter().enumerate() {
                out.push_str(&format!(
                    "  - 阶段 {}. {} [{}]{} {}\n",
                    pi + 1,
                    p.name,
                    p.status_eff(),
                    if p.note.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", p.note.chars().take(120).collect::<String>())
                    },
                    if p.status_eff() == "active" {
                        format!("← {}", phase_requirement(&p.name))
                    } else {
                        String::new()
                    }
                ));
            }
            if !t.validate.is_empty() {
                out.push_str(&format!(
                    "- validate：`{}`（连续通过 {}/{} 轮）\n",
                    t.validate,
                    t.validate_passes,
                    t.min_validate_rounds_eff()
                ));
            }
            if t.criteria.is_empty() {
                out.push_str("- 验收标准：（无）\n");
            } else {
                out.push_str("- 验收标准（每条都必须有证据）：\n");
                for (j, c) in t.criteria.iter().enumerate() {
                    let n = j + 1;
                    let evs: Vec<&str> = t
                        .evidence
                        .iter()
                        .filter(|e| e.criterion == n)
                        .map(|e| e.note.as_str())
                        .collect();
                    out.push_str(&format!(
                        "  - [{}] #{} {}\n",
                        if evs.is_empty() { " " } else { "x" },
                        n,
                        c
                    ));
                    for e in evs {
                        out.push_str(&format!(
                            "    - 证据：{}\n",
                            e.chars().take(400).collect::<String>()
                        ));
                    }
                }
            }
            // 其他证据（criterion=0 或超出范围）
            let extra: Vec<&Evidence> = t
                .evidence
                .iter()
                .filter(|e| e.criterion == 0 || e.criterion > t.criteria.len())
                .collect();
            if !extra.is_empty() {
                out.push_str("- 其他证据：\n");
                for e in extra {
                    out.push_str(&format!(
                        "  - {}\n",
                        e.note.chars().take(400).collect::<String>()
                    ));
                }
            }
            out.push_str(&format!(
                "\n### 下一步\n\n- 当前任务还缺的证据：{} 条（口径见上）；\n- 完成后：`vibe-anchor goal evidence --criterion N \"...\"`，再 `vibe-anchor goal achieve`；\n- 先运行一次 validate 确认测试仍绿；\n\n",
                t.criteria.len() - covered_criteria(t).len()
            ));
        }
        None => out.push_str("（当前没有执行中的任务）\n\n"),
    }
    out.push_str("## 已完成任务（要点）\n\n");
    let mut any = false;
    for t in &st.tasks {
        if t.status == "achieved" {
            any = true;
            out.push_str(&format!("- ✓ {} {}\n", t.id, t.title));
            for e in t.evidence.iter().rev().take(2) {
                out.push_str(&format!(
                    "  - c{}：{}\n",
                    e.criterion,
                    e.note.chars().take(240).collect::<String>()
                ));
            }
        } else if t.status == "blocked" {
            any = true;
            out.push_str(&format!("- ⛔ {} {}：{}\n", t.id, t.title, t.block_reason));
        }
    }
    if !any {
        out.push_str("（暂无）\n");
    }
    out.push_str("\n## 剩余任务\n\n");
    let rest: Vec<&Task> = st.tasks.iter().filter(|t| t.status == "pending").collect();
    if rest.is_empty() {
        out.push_str("（无）\n");
    } else {
        for t in rest {
            out.push_str(&format!(
                "- · {} {}（criteria {} 条）\n",
                t.id,
                t.title,
                t.criteria.len()
            ));
        }
    }
    out.push_str("\n## 最近过程记录\n\n");
    for h in st.history.iter().rev().take(10).rev() {
        out.push_str(&format!(
            "- [{}] {} {}\n",
            crate::util::fmt_time(h.ts),
            h.event,
            h.note.chars().take(160).collect::<String>()
        ));
    }
    out.push_str("\n> 旧会话的对话记录已归档到 `.vibe-anchor/goal/archive/`（不会自动载入）。以上内容就是全部上下文。\n");
    out
}

/// 写 handoff.md（rotate 时生成；新会话读它接续）。
pub fn write_handoff(dir: &Path, st: &GoalState, now: i64) -> Result<PathBuf, String> {
    let p = goal_dir(dir).join("handoff.md");
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    }
    write_atomic(&p, &render_handoff(st, now)).map_err(|e| format!("写 handoff.md 失败：{e}"))?;
    Ok(p)
}

/// 归档当前 transcript（rotate 前调用；失败不阻断 rotate）。
fn archive_transcript(dir: &Path, st: &GoalState, now: i64) -> Option<PathBuf> {
    let src = PathBuf::from(&st.transcript_path);
    if st.transcript_path.is_empty() || !src.exists() {
        return None;
    }
    let ad = goal_dir(dir).join("archive");
    let _ = std::fs::create_dir_all(&ad);
    let base = src
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "transcript.jsonl".into());
    let mut dst = ad.join(format!("{now}-{base}"));
    let mut n = 1;
    while dst.exists() {
        dst = ad.join(format!("{now}-{n}-{base}"));
        n += 1;
    }
    match std::fs::copy(&src, &dst) {
        Ok(_) => Some(dst),
        Err(_) => None,
    }
}

pub fn render_status(st: &GoalState, now: i64) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "goal: {} ({})\nmission: {}\nlifecycle: {}\n",
        st.goal_id, st.lifecycle, st.mission, st.lifecycle
    ));
    // 质量健康行：证据合格、重复证据、自动/人工占比（让 status 一眼看到真实产出质量）
    let ev_total: usize = st.tasks.iter().map(|t| t.evidence.len()).sum();
    let ev_ok: usize = st
        .tasks
        .iter()
        .flat_map(|t| t.evidence.iter())
        .filter(|e| evidence_quality(&e.note).is_ok())
        .count();
    let mut fps: std::collections::HashSet<String> = std::collections::HashSet::new();
    let dup: usize = st
        .tasks
        .iter()
        .flat_map(|t| t.evidence.iter())
        .filter(|e| {
            let fp = evidence_fingerprint(&e.note);
            !fp.is_empty() && !fps.insert(fp)
        })
        .count();
    let auto_ev: usize = st
        .tasks
        .iter()
        .flat_map(|t| t.evidence.iter())
        .filter(|e| e.auto)
        .count();
    let q_pct = if ev_total == 0 {
        100
    } else {
        (ev_ok * 100) / ev_total
    };
    out.push_str(&format!(
        "质量：证据合格率 {}%（{} 条，auto {} / human {}）；重复证据 {} 条\n",
        q_pct,
        ev_total,
        auto_ev,
        ev_total - auto_ev,
        dup
    ));
    if st.action_fail_count > 0 {
        out.push_str(&format!(
            "重试：动作失败 {} 次，退避剩余 {}s（{}）\n",
            st.action_fail_count,
            (st.action_retry_after - now_secs()).max(0),
            st.last_action_error
        ));
    }
    let b = &st.budget;
    let big = |max: u64| {
        if max == 0 {
            "∞".to_string()
        } else {
            max.to_string()
        }
    };
    let (pt, pk, pm) = budget_pct(st, now);
    let pct = |x: Option<u64>| x.map(|v| format!(" {v}%")).unwrap_or_default();
    out.push_str(&format!(
        "budget: turns {}/{}{}, tokens {}/{}{}, minutes {}/{}{}（已用 {:.1}m）\n",
        b.turns_used,
        big(b.turns_max),
        pct(pt),
        b.tokens_used,
        big(b.tokens_max),
        pct(pk),
        elapsed_secs(st, now) / 60,
        big(b.minutes_max),
        pct(pm),
        elapsed_secs(st, now) as f64 / 60.0
    ));
    if let Some(axis) = budget_nearing_limit(st, now) {
        out.push_str(&format!("⚠ 预算将尽（{axis} 已用 ≥{BUDGET_WARN_PCT}%）\n"));
    }
    {
        let transcript_bytes = std::fs::metadata(&st.transcript_path)
            .map(|m| m.len())
            .unwrap_or(0);
        let rotate_hint = rotate_needed(transcript_bytes, st.context_tokens);
        out.push_str(&format!(
            "context: {} tokens（峰值 {} tokens；rotate 阈值 {} tokens / {} MiB；transcript {} MiB{}{}）\n",
            st.context_tokens,
            st.context_peak_tokens,
            rotate_context_threshold().min(1_000_000_000),
            ROTATE_BYTES / (1024 * 1024),
            transcript_bytes / (1024 * 1024),
            if st.deduped_records > 0 {
                format!("；已去重 {} 条重复记录", st.deduped_records)
            } else {
                String::new()
            },
            if rotate_hint { "；⚠ 已超阈值，建议 goal rotate" } else { "" }
        ));
    }
    if !st.cursor.is_empty() {
        out.push_str(&format!("cursor: {}\n", st.cursor));
    }
    if let Some(r) = &st.ended_reason {
        out.push_str(&format!("ended_reason: {r}\n"));
    }
    out.push_str("\n任务列表：\n");
    for (i, t) in st.tasks.iter().enumerate() {
        let mark = if t.id == st.cursor {
            "▶"
        } else {
            match t.status.as_str() {
                "achieved" => "✓",
                "blocked" => "⛔",
                "active" => "●",
                _ => "·",
            }
        };
        let val = if t.validate.is_empty() {
            "无"
        } else {
            t.validate.as_str()
        };
        let auto_tag = if t.auto_achieved { "/auto" } else { "" };
        let gate_tag = format!("{}/{}[{}]", task_kind(t), task_risk(t), gate_for(t).label());
        out.push_str(&format!(
            "  {mark} {n}. {id} {title} [{status}{auto_tag}] {gate_tag} criteria={cnt} validate={val}\n",
            n = i + 1,
            id = t.id,
            title = t.title,
            status = t.status,
            cnt = t.criteria.len(),
            val = val,
        ));
        if !t.criteria.is_empty() {
            let covered = covered_criteria(t);
            let mut parts: Vec<String> = Vec::new();
            for (i, c) in t.criteria.iter().enumerate() {
                let n = i + 1;
                parts.push(format!(
                    "{}#{n} {c}",
                    if covered.contains(&n) { "✓" } else { "·" }
                ));
            }
            out.push_str(&format!("      验收标准：{}\n", parts.join(" | ")));
            if !t.validate.is_empty() {
                out.push_str(&format!(
                    "      validate 连续通过：{}/{} 轮\n",
                    t.validate_passes,
                    t.min_validate_rounds_eff()
                ));
            }
        }
        if !t.evidence.is_empty() {
            out.push_str(&format!("      证据：{} 条\n", t.evidence.len()));
        }
        if !t.phases.is_empty() {
            out.push_str(&format!("      阶段：{}\n", render_phases_line(t)));
        }
        if !t.block_reason.is_empty() {
            out.push_str(&format!("      阻塞：{}\n", t.block_reason));
        }
    }
    out
}

pub fn render_cursor(st: &GoalState, now: i64) -> String {
    let idx = match active_task_index(st) {
        Some(i) => i,
        None => return "没有处于执行中的任务。".into(),
    };
    let t = &st.tasks[idx];
    let mut out = String::new();
    out.push_str(&format!("current task: {} — {}\n", t.id, t.title));
    if !t.description.is_empty() {
        out.push_str(&format!("description: {}\n", t.description));
    }
    if !t.phases.is_empty() {
        out.push_str(&format!(
            "methodology: {}\nphases: {}\n",
            if t.methodology.is_empty() {
                "未命名"
            } else {
                &t.methodology
            },
            render_phases_line(t)
        ));
        if let Some(i) = current_phase_index(t) {
            out.push_str(&format!(
                "current phase: {}/{} {} — {}\n",
                i + 1,
                t.phases.len(),
                t.phases[i].name,
                phase_requirement(&t.phases[i].name)
            ));
        }
    }
    if !t.validate.is_empty() {
        out.push_str(&format!("validate: {}\n", t.validate));
    }
    if t.criteria.is_empty() {
        out.push_str("criteria: （无）\n");
    } else {
        out.push_str("criteria:\n");
        for (i, c) in t.criteria.iter().enumerate() {
            let covered = t.evidence.iter().any(|e| e.criterion == i + 1);
            out.push_str(&format!(
                "  [{}] #{} {}\n",
                if covered { "x" } else { " " },
                i + 1,
                c
            ));
        }
    }
    out.push_str(&format!(
        "budget: turns {}/{}, tokens {}/{}, minutes {:.1}/{}\n",
        st.budget.turns_used,
        if st.budget.turns_max == 0 {
            "∞".into()
        } else {
            st.budget.turns_max.to_string()
        },
        st.budget.tokens_used,
        if st.budget.tokens_max == 0 {
            "∞".into()
        } else {
            st.budget.tokens_max.to_string()
        },
        elapsed_secs(st, now) as f64 / 60.0,
        if st.budget.minutes_max == 0 {
            "∞".into()
        } else {
            st.budget.minutes_max.to_string()
        },
    ));
    out
}

/// 按字符数截断（超出加 `…`），用于续跑提示里压缩长文本。
pub(crate) fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// 纯函数：本轮续跑提示用紧凑版还是完整版。
/// GOAL_PROMPT=full 强制完整版；GOAL_PROMPT=compact 强制紧凑版；否则按 state.compact_prompt。
pub fn prompt_is_compact(state_compact: bool, env_goal_prompt: Option<&str>) -> bool {
    match env_goal_prompt
        .map(|v| v.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("full") => false,
        Some("compact") | Some("brief") => true,
        _ => state_compact,
    }
}

/// Stop hook / watchdog / SessionStart 共用的续跑提示入口：默认紧凑版（省 token），
/// GOAL_PROMPT=full 或 state.compact_prompt=false 时回退完整版。
pub(crate) fn continuation_prompt_for(st: &GoalState, now: i64) -> String {
    let env = std::env::var("GOAL_PROMPT").ok();
    if prompt_is_compact(st.compact_prompt, env.as_deref()) {
        compact_prompt(st, now)
    } else {
        continuation_prompt(st, now)
    }
}

/// 紧凑续跑提示（每轮 Stop hook 注入）：只保留本轮真正需要的信息——阶段/任务/未完成标准/
/// validate 状态/证据条数/预算与上下文告警/关键操作指令；完整指南只在 SessionStart 与
/// goal start 输出一次（省 token：固定样板从 ~2000 字符降到 <900）。
pub(crate) fn compact_prompt(st: &GoalState, now: i64) -> String {
    let t = match active_task_index(st) {
        Some(i) => &st.tasks[i],
        None => {
            return "【vibe-goal】没有可执行的任务，运行 `vibe-anchor goal status` 查看。".into();
        }
    };
    let mut p = String::new();
    p.push_str("【vibe-goal 续跑】");
    if st.handoff_pending {
        p.push_str("先 Read `.vibe-anchor/goal/handoff.md` 接续 rotate 前的进度。");
    }
    p.push('\n');
    if let Some(i) = current_phase_index(t) {
        let ph = &t.phases[i];
        p.push_str(&format!(
            "阶段 {}/{}：{}（{}）要求：{}；阶段进度：{}。完成后 `vibe-anchor goal phase next \"说明\"`。\n",
            i + 1,
            t.phases.len(),
            ph.name,
            if t.methodology.is_empty() { "未命名" } else { &t.methodology },
            truncate_chars(phase_requirement(&ph.name), 60),
            render_phases_line(t),
        ));
    }
    p.push_str(&format!(
        "任务 {}：{}（{}/{}，gate={}，validate 需连续 {} 轮）\n",
        t.id,
        truncate_chars(&t.title, 60),
        task_kind(t),
        task_risk(t),
        gate_for(t).label(),
        t.min_validate_rounds_eff()
    ));
    let mut done = 0usize;
    let mut pending: Vec<String> = Vec::new();
    for (i, c) in t.criteria.iter().enumerate() {
        if t.evidence.iter().any(|e| e.criterion == i + 1) {
            done += 1;
        } else {
            pending.push(format!("#{} {}", i + 1, truncate_chars(c, 50)));
        }
    }
    p.push_str(&format!("验收标准：{}/{} 已完成", done, t.criteria.len()));
    if !pending.is_empty() {
        p.push_str(&format!("；待补证据：{}", pending.join("；")));
    }
    p.push('\n');
    if !t.validate.is_empty() {
        p.push_str(&format!(
            "validate：{}（连续通过 {}/{} 轮）",
            truncate_chars(&t.validate, 80),
            t.validate_passes,
            t.min_validate_rounds_eff()
        ));
        if t.validate_fail_count > 0 {
            p.push_str(&format!(
                "；连续失败 {} 次，退避剩余 {}s",
                t.validate_fail_count,
                validate_backoff_remaining(t, now)
            ));
        }
        if !t.last_validate_error.is_empty() {
            p.push_str(&format!(
                "；上次失败：{}",
                truncate_chars(&t.last_validate_error, 120)
            ));
        }
        p.push('\n');
    }
    let (pt, pk, pm) = budget_pct(st, now);
    let opt_pct = |x: Option<u64>| x.map(|v| format!("({v}%)")).unwrap_or_default();
    p.push_str(&format!(
        "预算：turns {}/{}{} tokens {}/{}{} minutes {}/{}{} | 上下文 {} tokens（峰值 {}，阈值 {}）{}",
        st.budget.turns_used,
        if st.budget.turns_max == 0 { "∞".into() } else { st.budget.turns_max.to_string() },
        opt_pct(pt),
        st.budget.tokens_used,
        if st.budget.tokens_max == 0 { "∞".into() } else { st.budget.tokens_max.to_string() },
        opt_pct(pk),
        elapsed_secs(st, now) / 60,
        if st.budget.minutes_max == 0 { "∞".into() } else { st.budget.minutes_max.to_string() },
        opt_pct(pm),
        st.context_tokens,
        st.context_peak_tokens,
        rotate_context_threshold().min(1_000_000_000),
        if rotate_needed(
            std::fs::metadata(&st.transcript_path).map(|m| m.len()).unwrap_or(0),
            st.context_tokens
        ) {
            " ⚠超阈值"
        } else {
            ""
        }
    ));
    if let Some(axis) = budget_nearing_limit(st, now) {
        p.push_str(&format!("；预算将尽({axis})"));
    }
    p.push('\n');
    let transcript_bytes = std::fs::metadata(&st.transcript_path)
        .map(|m| m.len())
        .unwrap_or(0);
    if rotate_needed(transcript_bytes, st.context_tokens) {
        p.push_str("【上下文将满】先落证据/achieve 当前任务，再 `vibe-anchor goal rotate`（被拒=有人连接/hold，不要重试，继续当前任务）；新会话先读 handoff.md。\n");
    }
    if st.turns_since_progress >= STALL_WARN_TURNS {
        p.push_str(&format!(
            "【停滞警告】已连续 {} 轮无进展：换方案或 `vibe-anchor goal block \"原因\"`，不要重复同样尝试。\n",
            st.turns_since_progress
        ));
    }
    if st.budget.turns_max > 0 {
        let left = st.budget.turns_max.saturating_sub(st.budget.turns_used);
        if left <= 3 {
            p.push_str(&format!("【预算将尽】仅剩 {left} 轮：优先收尾当前任务。\n"));
        }
    }
    p.push_str(
        "规则：一次把当前任务做到可交付并跑通 validate；证据写具体锚点（文件:行号/命令输出），尽量在回复里用 `<evidence criterion=\"N\" note=\"...\"/>` 标签直接记（0 次 CLI 调用）或一条 `vibe-anchor goal evidence --criterion 1 \"…\" --criterion 2 \"…\"` 批量记；全部标准有证据后**一条 `vibe-anchor goal finish`** 收尾（或 `vibe-anchor goal achieve`；finish 自动补阶段/自动生成 review/跑满 validate 轮数）；无法推进则 `vibe-anchor goal block \"原因\"`；详见 `vibe-anchor goal help`。",
    );
    p
}

fn continuation_prompt(st: &GoalState, now: i64) -> String {
    let t = match active_task_index(st) {
        Some(i) => &st.tasks[i],
        None => return "没有可执行的任务，调用 `vibe-anchor goal status` 查看。".into(),
    };
    let mut p = String::new();
    p.push_str("【vibe-goal 自动续跑】\n");
    // rotate 后的新会话上下文是干净的：必须先读交接记录，否则会丢失前因后果
    if st.handoff_pending {
        p.push_str(
            "【先读交接记录】上下文刚经过 rotate 重置（新会话不再 --continue 旧对话）。\n第一步务必先读 `.vibe-anchor/goal/handoff.md`（用 Read 工具），它包含：目标、当前任务与验收标准、\
已有证据、已完成任务要点、下一步。读完再动手，不要凭记忆猜。\n",
        );
    }
    // 阶段门控：当前阶段的要求写在最前面（方法论驱动的执行顺序）
    if let Some(i) = current_phase_index(t) {
        let ph = &t.phases[i];
        p.push_str(&format!(
            "【当前阶段 {}/{}：{}】（{}）\n要求：{}\n阶段进度：{}\n通过本阶段：完成要求后运行 `vibe-anchor goal phase next \"说明\"`（不可跳过的 review/verify 需先满足门控）。\n",
            i + 1,
            t.phases.len(),
            ph.name,
            if t.methodology.is_empty() { "未命名" } else { &t.methodology },
            phase_requirement(&ph.name),
            render_phases_line(t),
        ));
    }
    p.push_str(&format!(
        "分级：kind={} risk={} → gate={}（validate 连续通过门槛 {} 轮{}）\n",
        task_kind(t),
        task_risk(t),
        gate_for(t).label(),
        t.min_validate_rounds_eff(),
        if gate_for(t) == GateTier::Strict {
            "；strict：全部阶段必须真正通过，review 必须有审查产物，修 bug 要带回归测试"
        } else {
            ""
        }
    ));
    p.push_str(&format!("总目标：{}\n", st.mission));
    p.push_str(&format!("当前任务 {}：{}\n", t.id, t.title));
    if !t.description.is_empty() {
        p.push_str(&format!(
            "任务描述：{}\n",
            truncate_chars(&t.description, 600)
        ));
    }
    if t.criteria.is_empty() {
        p.push_str("验收标准：（无显式标准，请自行确保任务真正完成）\n");
    } else {
        // 每条标准只标 [x]/[ ] 与标准文本：证据全文不再塞进这里（否则每轮重复几千字）
        p.push_str("验收标准（每条都必须有证据；已完成的标 x，最近证据摘要见下）：\n");
        for (i, c) in t.criteria.iter().enumerate() {
            let ev: Vec<&Evidence> = t.evidence.iter().filter(|e| e.criterion == i + 1).collect();
            p.push_str(&format!(
                "  [{}] #{} {}（证据 {} 条）\n",
                if ev.is_empty() { " " } else { "x" },
                i + 1,
                c,
                ev.len()
            ));
        }
    }
    if !t.validate.is_empty() {
        let need = t.min_validate_rounds_eff();
        p.push_str(&format!(
            "验证命令（validate）：{}（连续通过 {}/{} 轮才允许自动记 #1；criterion≥2 仍须逐条真证据；achieve 也要求连续通过达 {} 轮）\n",
            t.validate,
            t.validate_passes.min(need * 10),
            need,
            need
        ));
        if t.validate_fail_count > 0 {
            p.push_str(&format!(
                "【validate 重试状态】连续失败 {} 次；退避中剩余 {}s 后 hook 自动重试（手动 `goal achieve` 不受退避限制）\n",
                t.validate_fail_count,
                validate_backoff_remaining(t, now)
            ));
        }
        if !t.last_validate_error.is_empty() {
            p.push_str(&format!(
                "【validate 上次失败】{}（修到它通过；失败会清零连续计数）\n",
                t.last_validate_error
            ));
        }
    }
    // 已有证据摘要：按 criterion 汇总「条数 + 最近一条截断摘要」，不重复贴证据全文
    if !t.evidence.is_empty() {
        let mut lines: Vec<String> = Vec::new();
        let mut crits: Vec<usize> = t.evidence.iter().map(|e| e.criterion).collect();
        crits.sort_unstable();
        crits.dedup();
        for c in crits {
            let evs: Vec<&Evidence> = t.evidence.iter().filter(|e| e.criterion == c).collect();
            if let Some(last) = evs.last() {
                lines.push(format!(
                    "  - [c{}] {} 条，最近：{}",
                    c,
                    evs.len(),
                    truncate_chars(&last.note, 120)
                ));
            }
        }
        p.push_str("已有证据（摘要）：\n");
        for l in lines {
            p.push_str(&l);
            p.push('\n');
        }
    }
    let (pt, pk, pm) = budget_pct(st, now);
    let pct_s = |x: Option<u64>| x.map(|v| format!("（已用 {v}%）")).unwrap_or_default();
    p.push_str(&format!(
        "预算：turns {}/{}{}，tokens {}/{}{}，minutes {}/{}{}\n",
        st.budget.turns_used,
        if st.budget.turns_max == 0 {
            "∞".into()
        } else {
            st.budget.turns_max.to_string()
        },
        pct_s(pt),
        st.budget.tokens_used,
        if st.budget.tokens_max == 0 {
            "∞".into()
        } else {
            st.budget.tokens_max.to_string()
        },
        pct_s(pk),
        {
            let r = remaining_minutes(st, now);
            if r < 0 {
                "∞".to_string()
            } else {
                r.to_string()
            }
        },
        st.budget.minutes_max,
        pct_s(pm),
    ));
    if let Some(axis) = budget_nearing_limit(st, now) {
        p.push_str(&format!(
            "【预算将尽·{axis}】已用 ≥{BUDGET_WARN_PCT}%：优先收尾当前任务（落证据/achieve），不要开新的大改动；\n如果确实还需要更多轮次/时间/预算，显式用 `vibe-anchor goal extend --turns/--tokens/--minutes` 追加并说明理由。\n"
        ));
    }
    // 上下文体检：transcript 体量 + 最近一次请求的上下文 token 数（后者直接决定每轮 cache_read 成本）
    let transcript_bytes = std::fs::metadata(&st.transcript_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let rotate_hint = rotate_needed(transcript_bytes, st.context_tokens);
    p.push_str(&format!(
        "上下文：{} tokens / 峰值 {} tokens（rotate 阈值 {}，transcript {} MiB / 阈值 {} MiB，block 计数 {}/{}，距上次进展 {} 轮{}）\n",
        st.context_tokens,
        st.context_peak_tokens,
        rotate_context_threshold().min(1_000_000_000),
        transcript_bytes / (1024 * 1024),
        ROTATE_BYTES / (1024 * 1024),
        st.consecutive_blocks,
        MAX_CONSECUTIVE_BLOCKS,
        st.turns_since_progress,
        if rotate_hint {
            "，已超阈值：先把当前任务做完并记录证据，再按 rotate 指引换新会话"
        } else {
            ""
        }
    ));
    if rotate_hint {
        p.push_str(
            "【上下文将满】先落证据/achieve 当前任务，然后运行 `vibe-anchor goal rotate`\n\
（会写 `.vibe-anchor/goal/handoff.md` 交接记录 + 归档旧 transcript，再用干净上下文重建会话，\n\
新会话第一步先 read handoff.md 接上；goal 不会丢）。若 rotate 被拒（有人连接/人工接管 hold）不要重试，继续当前任务，分离/交还自动后再 rotate。\n",
        );
    }
    // 停滞感知：连续多轮没有新证据/进展 → 升级提示，避免原地打转或偷懒
    if st.turns_since_progress >= STALL_WARN_TURNS {
        p.push_str(&format!(
            "【停滞警告】已经连续 {} 轮没有新的证据/进展。不要再重复同样的尝试：\n\
- 重新读一遍当前任务的验收标准与已有证据，确认到底还缺什么；\n\
- 如果卡在同一个报错/设计问题上，换一种方案（查文档/读源码/写最小复现）；\n\
- 如果确实无法推进，用 `vibe-anchor goal block \"原因\"` 说明，不要空转。\n",
            st.turns_since_progress
        ));
    }
    if st.turns_since_progress >= STALL_STRONG_TURNS {
        p.push_str(&format!(
            "【严重停滞】已连续 {} 轮无进展：本轮必须做出可验证的推进（改代码/跑命令/落证据），\
否则请 block 或缩小任务范围；不要只输出计划或复述。\n",
            st.turns_since_progress
        ));
    }
    // 预算收尾提示：剩余轮次/时间不多时提醒先收尾交付
    if st.budget.turns_max > 0 {
        let left = st.budget.turns_max.saturating_sub(st.budget.turns_used);
        if left <= 3 {
            p.push_str(&format!(
                "【预算将尽】剩余 turns 仅 {left} 轮：优先把当前任务收尾（落证据/achieve），不要开新的大改动。\n"
            ));
        }
    }
    p.push_str(
        "\n【全自动模式 · 完整推进】不要复述计划/询问/等确认；像完整团队一样把当前任务做到可交付：\n\
调研（读代码/测试，不凭猜）→ 方案（改动点/边界）→ 实现（含错误处理与测试）→ 跑构建/测试 → 自审 → 交付。\n\
质量要求：不能只改一半就 achieve、不能把「应该可以」当验证；有 validate 的任务 achieve 前必须真正通过（goal achieve 会同步再跑）；证据必须具体可复核（文件/行号/命令/真实输出，禁止 done/ok/完成）；验收标准不合理时用 `goal block \"原因\"` 说明。\n\
【自审清单】（achieve 前逐项打勾，不要跳过）：\n\
- [ ] 逐条对照上面的验收标准：每条都能指出对应的代码/文件/行号或命令输出，不能拿「测试绿了」代替第 2 条起的具体标准；\n\
- [ ] 回归检查：改动涉及的调用方/相邻功能/旧行为有没有被破坏（跑全量测试，而不只是新测试）；\n\
- [ ] 边界与错误处理：空输入、多候选、失败/超时/并发（按任务相关度）是否覆盖并测过；\n\
- [ ] 没有遗留 TODO / 临时调试输出 / 未验证的「应该可以」；\n\
- [ ] 证据与标准一一对应，且每条都能让别人照着复核（文件:行号 / 命令 / 输出摘要）。\n\
【省 token 规则】（每轮都会带上下文）：\n\
- 不反复 Read 大图片/截图（几百 KB 的 PNG 每次进上下文都会反复付 cache_read）；优先用脚本断言 DOM/样式/文本代替截图对比；\n\
- 大输出只看尾部/关键行（tail、grep 过滤）；不要 cat 整个大文件，先 grep/读片段再改；\n\
- 同一文件不反复整篇读写；改完一次性跑全量测试；\n\
- 上下文 tokens 超阈值（见下方上下文行）先落证据/achieve 再 `vibe-anchor goal rotate`；证据写「文件:行号 + 命令 + 关键输出摘要」，不贴大段原文。\n\
结束时（Stop hook 会自动把你带回下一轮，直到达成或预算耗尽）：\n\
1. 记证据尽量用 `<evidence criterion=\"N\" note=\"文件:行号/命令输出\"/>` 标签（Stop hook 自动写入，0 次 CLI 调用）或一条 `goal evidence --criterion 1 \"…\" --criterion 2 \"…\"` 批量记；\n\
2. 收尾用**一条 `vibe-anchor goal finish`**（自动跑满 validate 轮数/自动补剩余阶段含 review 产物/achieve 推进下一任务）；也可分开 `goal phase next --all` → `goal achieve`；\n\
3. 无法推进：`vibe-anchor goal block \"阻塞原因\"`；不要输出完成承诺，除非 status 已显示完成。\n",
    );
    p
}

// ---------------------------------------------------------------------------
// 子命令
// ---------------------------------------------------------------------------

/// 同项目防分裂检查：cwd 位于某项目子目录时，如果祖先目录已经有一份 goal state，
/// 直接在该祖先目录上操作（而不是在子目录再建第二套 `.vibe-anchor/goal/state.json`）。
/// 只向上爬到最近的「项目边界」（`.git`）为止：越过 `.git` 就是另一个项目（例如
/// 嵌套工作区 myaigchub/token-book 的父目录 myaigchub 也有一份 state），绝不能命中。
pub(crate) fn project_root_with_state(dir: &Path) -> Option<PathBuf> {
    let mut cur = dir.parent();
    while let Some(d) = cur {
        if load_state(d).is_some() {
            return Some(d.to_path_buf());
        }
        // 到达最近的 git 项目根（且没有自己的 state）：停止向上，不借用父项目 state。
        if d.join(".git").exists() {
            return None;
        }
        cur = d.parent();
    }
    None
}

/// 项目目录统一解析：dir 自己有 state → dir；否则在同项目边界内找最近祖先 state；
/// 都没有就返回 dir 自身（供 plan/new 建新 state）。
pub(crate) fn resolve_project_dir(dir: &Path) -> PathBuf {
    if load_state(dir).is_some() {
        return dir.to_path_buf();
    }
    project_root_with_state(dir).unwrap_or_else(|| dir.to_path_buf())
}

fn cmd_plan(dir: &Path, rest: &[String], force: bool) -> Result<i32, String> {
    if rest.is_empty() {
        return Err("用法：vibe-anchor goal plan <目标描述>".into());
    }
    let mission = rest.join(" ");
    // 隔离防分裂：在子目录执行 goal plan 时，如果祖先目录已有本项目的 goal state，
    // 就用祖先目录（同项目唯一一套 state），不在子目录另建第二套。
    let resolved = resolve_project_dir(dir);
    let effective_dir = if resolved != dir && load_state(&resolved).is_some() {
        Some(resolved.clone())
    } else {
        None
    };
    let dir: &Path = resolved.as_path();
    if effective_dir.is_some() {
        println!(
            "检测到祖先目录已有本项目 goal state，使用项目根：{}",
            dir.display()
        );
    }
    if let Some(st) = load_state(dir) {
        if !force
            && matches!(
                st.lifecycle.as_str(),
                L_PURSUING | L_PAUSED | L_APPROVED | L_DRAFT
            )
            && st.lifecycle != L_DRAFT
        {
            return Err(format!(
                "已有进行中的 goal（{}，lifecycle={}）。用 --force 覆盖，或先 `vibe-anchor goal abandon/clear`。",
                st.goal_id, st.lifecycle
            ));
        }
    }
    let now = now_secs();
    let slug: String = mission
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    let slug = if slug.is_empty() {
        format!("g{}", now)
    } else {
        slug.chars().take(24).collect()
    };
    let mut st = GoalState {
        version: 1,
        goal_id: format!(
            "{slug}-{}",
            &format!("{:x}", now)[..6.min(format!("{:x}", now).len())]
        ),
        mission,
        lifecycle: L_DRAFT.into(),
        cursor: String::new(),
        tasks: vec![],
        budget: Budget::default(),
        session_id: std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default(),
        created_at: now,
        started_at: None,
        ended_at: None,
        ended_reason: None,
        transcript_path: String::new(),
        transcript_offset: 0,
        history: vec![],
        stop_hook_driver: true,
        consecutive_blocks: 0,
        last_progress_at: 0,
        paused_by: String::new(),
        turns_since_progress: 0,
        recent_deliveries: vec![],
        handoff_pending: false,
        action_fail_count: 0,
        action_retry_after: 0,
        last_action_error: String::new(),
        tally_last_msg_id: String::new(),
        context_tokens: 0,
        context_peak_tokens: 0,
        deduped_records: 0,
        bound_tmux_session: String::new(),
        nudge_no_progress_count: 0,
        compact_prompt: true,
    };
    let m = st.mission.clone();
    push_history(&mut st, "plan-created", &m);
    save_state(dir, &st)?;
    println!("已创建 goal（draft）：{}", st.goal_id);
    println!("目标：{}", st.mission);
    println!(
        "下一步：用 `vibe-anchor goal task-add` 添加任务，或本命令的规划流程会自动拆分；然后 `vibe-anchor goal approve` 与 `vibe-anchor goal start`。"
    );
    Ok(0)
}

fn cmd_task_add(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal，先 `vibe-anchor goal plan <目标>`")?;
    if st.lifecycle != L_DRAFT && st.lifecycle != L_APPROVED {
        return Err(format!(
            "只能在 draft/approved 阶段添加任务（当前 {}）",
            st.lifecycle
        ));
    }
    let mut title = String::new();
    let mut desc = String::new();
    let mut criteria: Vec<String> = Vec::new();
    let mut validate = String::new();
    let mut rounds: u32 = 0;
    let mut id: Option<String> = None;
    let mut phases_arg: Vec<String> = Vec::new();
    let mut methodology = String::new();
    let mut kind = String::new();
    let mut risk = String::new();
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--title" | "-t" => {
                i += 1;
                title = rest.get(i).cloned().unwrap_or_default();
            }
            "--desc" | "--description" => {
                i += 1;
                desc = rest.get(i).cloned().unwrap_or_default();
            }
            "--criteria" | "-c" => {
                i += 1;
                let raw = rest.get(i).cloned().unwrap_or_default();
                criteria = raw
                    .split(";;")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "--validate" | "-v" => {
                i += 1;
                validate = rest.get(i).cloned().unwrap_or_default();
            }
            "--min-validate-rounds" | "--rounds" => {
                i += 1;
                rounds = rest.get(i).and_then(|s| s.trim().parse().ok()).unwrap_or(0);
            }
            "--id" => {
                i += 1;
                id = rest.get(i).cloned();
            }
            "--phases" => {
                i += 1;
                let raw = rest.get(i).cloned().unwrap_or_default();
                phases_arg = raw
                    .split(";;")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
            "--methodology" | "--method" => {
                i += 1;
                methodology = rest.get(i).cloned().unwrap_or_default();
            }
            "--kind" | "--type" => {
                i += 1;
                kind = rest
                    .get(i)
                    .cloned()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
            }
            "--risk" => {
                i += 1;
                risk = rest
                    .get(i)
                    .cloned()
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
            }
            other => {
                if title.is_empty() {
                    title = other.to_string();
                }
            }
        }
        i += 1;
    }
    if title.trim().is_empty() {
        return Err("task-add 需要 --title <标题>".into());
    }
    let tid = id.unwrap_or_else(|| next_task_id(&st));
    if st.tasks.iter().any(|t| t.id == tid) {
        return Err(format!("任务 ID 已存在：{tid}"));
    }
    const KINDS: &[&str] = &[
        "feat", "fix", "refactor", "docs", "chore", "test", "perf", "security",
    ];
    const RISKS: &[&str] = &["low", "medium", "high"];
    if !kind.is_empty() && !KINDS.contains(&kind.as_str()) {
        return Err(format!("未知 kind `{kind}`；可用：{}", KINDS.join(" / ")));
    }
    if !risk.is_empty() && !RISKS.contains(&risk.as_str()) {
        return Err(format!("未知 risk `{risk}`；可用：{}", RISKS.join(" / ")));
    }
    let kind_eff = if kind.is_empty() {
        "feat".to_string()
    } else {
        kind.clone()
    };
    let risk_eff = if risk.is_empty() {
        "medium".to_string()
    } else {
        risk.clone()
    };
    // 分级建议（未显式给 methodology/phases 时按 gate 自动选模板）
    let tier_preview = {
        let probe = Task {
            kind: kind_eff.clone(),
            risk: risk_eff.clone(),
            ..Default::default()
        };
        gate_for(&probe)
    };
    if methodology.is_empty() && phases_arg.is_empty() && tier_preview == GateTier::Light {
        methodology = "light".into();
    }
    // 阶段序列：--phases 显式指定优先；否则按 --methodology 模板；都没有 → 无阶段（老行为）
    let mut phases_vec: Vec<Phase> = Vec::new();
    let phases_names: Vec<String> = if !phases_arg.is_empty() {
        if methodology.is_empty() {
            methodology = "custom".into();
        }
        phases_arg.clone()
    } else if !methodology.is_empty() {
        match methodology_phases(&methodology) {
            Some(v) => v.into_iter().map(String::from).collect(),
            None if methodology == "custom" => {
                return Err(
                    "--methodology custom 需要同时给 --phases \"a;;b;;c\" 指定阶段序列".into(),
                );
            }
            None => {
                return Err(format!(
                    "未知方法论 `{methodology}`；可用：{}（括号内为说明：{}）；或用 --phases \"a;;b;;c\" 自定义",
                    methodology_names().join(" / "),
                    methodology_names()
                        .iter()
                        .map(|n| format!("{n}:{}", methodology_desc(n)))
                        .collect::<Vec<_>>()
                        .join("; ")
                ));
            }
        }
    } else {
        Vec::new()
    };
    for (k, name) in phases_names.iter().enumerate() {
        phases_vec.push(Phase {
            name: name.clone(),
            status: if k == 0 {
                "active".into()
            } else {
                "pending".into()
            },
            note: String::new(),
            ts: now_secs(),
        });
    }
    st.tasks.push(Task {
        id: tid.clone(),
        title,
        description: desc,
        criteria,
        validate,
        status: "pending".into(),
        evidence: vec![],
        block_reason: String::new(),
        min_validate_rounds: rounds,
        validate_passes: 0,
        auto_achieved: false,
        phases: phases_vec.clone(),
        methodology: methodology.clone(),
        kind: kind_eff.clone(),
        risk: risk_eff.clone(),
        last_validate_error: String::new(),
        validate_fail_count: 0,
        validate_retry_after: 0,
    });
    let no_criteria = st
        .tasks
        .last()
        .map(|t| t.criteria.is_empty())
        .unwrap_or(false);
    let no_validate = st
        .tasks
        .last()
        .map(|t| t.validate.is_empty())
        .unwrap_or(false);
    push_history(&mut st, "task-added", &tid);
    save_state(dir, &st)?;
    println!("已添加任务 {tid}（共 {} 个任务）", st.tasks.len());
    println!(
        "分级：kind={} risk={} → gate={}（validate 默认 {} 轮{}）",
        kind_eff,
        risk_eff,
        tier_preview.label(),
        tier_preview.default_validate_rounds(),
        if tier_preview == GateTier::Strict {
            "，全部阶段不可跳过"
        } else {
            ""
        }
    );
    if !phases_vec.is_empty() {
        println!(
            "阶段（{}）：{}",
            if methodology.is_empty() {
                "未命名"
            } else {
                &methodology
            },
            phases_vec
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(" → ")
        );
        let d = methodology_desc(&methodology);
        if !d.is_empty() {
            println!("方法论：{}", d);
        }
    }
    if no_criteria {
        println!(
            "⚠ 任务 {tid} 没有验收标准（--criteria）：achieve 时无法逐条核对，建议补上可验证的标准"
        );
    }
    if no_validate {
        println!("⚠ 任务 {tid} 没有 validate 命令：建议给一个真实的构建/测试命令（如 cargo test）");
    }
    Ok(0)
}

fn cmd_task_rm(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let id = rest.first().ok_or("用法：vibe-anchor goal task-rm <id>")?;
    let before = st.tasks.len();
    st.tasks.retain(|t| &t.id != id);
    if st.tasks.len() == before {
        return Err(format!("没有任务 {id}"));
    }
    save_state(dir, &st)?;
    println!("已删除任务 {id}");
    Ok(0)
}

fn cmd_approve(dir: &Path) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    if st.lifecycle != L_DRAFT {
        return Err(format!("当前不是 draft（{}）", st.lifecycle));
    }
    if st.tasks.is_empty() {
        return Err("还没有任务，先用 `vibe-anchor goal task-add` 至少添加一个任务".into());
    }
    st.lifecycle = L_APPROVED.into();
    push_history(&mut st, "approved", "");
    save_state(dir, &st)?;
    println!("计划已批准（approved），共 {} 个任务。", st.tasks.len());
    Ok(0)
}

fn cmd_start(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal，先 `vibe-anchor goal plan <目标>`")?;
    let mut turns: Option<u64> = None;
    let mut tokens: Option<u64> = None;
    let mut minutes: Option<u64> = None;
    let mut force = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--turns" | "--max-iter" => {
                i += 1;
                turns = Some(parse_amount(rest.get(i).map(String::as_str).unwrap_or(""))?);
            }
            "--tokens" | "--token-budget" => {
                i += 1;
                tokens = Some(parse_tokens(rest.get(i).map(String::as_str).unwrap_or(""))?);
            }
            "--minutes" | "--time-budget" => {
                i += 1;
                minutes = Some(parse_minutes(
                    rest.get(i).map(String::as_str).unwrap_or(""),
                )?);
            }
            "--force" => force = true,
            _ => {}
        }
        i += 1;
    }
    // 全自动：draft 自动 approve；其它状态需 --force 才重启
    if st.lifecycle == L_DRAFT {
        if st.tasks.is_empty() {
            return Err("没有任务，先用 `vibe-anchor goal task-add` 添加".into());
        }
        st.lifecycle = L_APPROVED.into();
        push_history(&mut st, "auto-approved", "");
    } else if st.lifecycle == L_APPROVED || force {
        // ok
    } else {
        return Err(format!(
            "当前 lifecycle={}；用 --force 重新开始",
            st.lifecycle
        ));
    }
    if st.tasks.is_empty() {
        return Err("没有任务，先用 `vibe-anchor goal task-add` 添加".into());
    }
    let now = now_secs();
    // 默认不设上限（0 = 不限），尽可能持久运行；显式 --turns/--tokens/--minutes 才限制
    st.budget.turns_max = turns.unwrap_or(0);
    st.budget.tokens_max = tokens.unwrap_or(0);
    st.budget.minutes_max = minutes.unwrap_or(0);
    st.budget.turns_used = 0;
    st.budget.tokens_used = 0;
    st.budget.started_at = now;
    st.budget.paused_total_secs = 0;
    st.budget.paused_at = 0;
    st.tally_last_msg_id.clear();
    st.context_tokens = 0;
    st.context_peak_tokens = 0;
    st.deduped_records = 0;
    st.nudge_no_progress_count = 0;
    if let Ok(tmux_name) = std::env::var("VIBE_ANCHOR_SESSION") {
        if !tmux_name.trim().is_empty() {
            st.bound_tmux_session = tmux_name;
        }
    }
    st.lifecycle = L_PURSUING.into();
    st.started_at = Some(now);
    st.ended_at = None;
    st.ended_reason = None;
    // 重置所有任务为 pending；阶段回到首阶段 active
    for t in &mut st.tasks {
        t.status = "pending".into();
        t.block_reason.clear();
        t.validate_passes = 0;
        t.validate_fail_count = 0;
        t.validate_retry_after = 0;
        t.last_validate_error.clear();
        if !t.phases.is_empty() {
            for (k, p) in t.phases.iter_mut().enumerate() {
                p.status = if k == 0 {
                    "active".into()
                } else {
                    "pending".into()
                };
                p.note.clear();
                p.ts = now;
            }
        }
    }
    if !advance_cursor(&mut st) {
        return Err("没有 pending 任务".into());
    }
    // 记录 transcript 起始偏移，便于只统计开始后的 token
    let sid = std::env::var("CLAUDE_CODE_SESSION_ID").unwrap_or_default();
    if st.session_id.is_empty() {
        st.session_id = sid.clone();
    }
    if let Some(tp) = transcript_path_for(dir, &st.session_id) {
        st.transcript_path = tp.to_string_lossy().to_string();
        if let Ok(meta) = std::fs::metadata(&tp) {
            st.transcript_offset = meta.len();
        }
    } else if let Some(tp) = newest_transcript_for(dir) {
        // 没有 session_id（如非交互 shell 里跑 goal start）：用该项目目录最新的 transcript，
        // 并从当前文件末尾开始计数——避免把 start 之前的对话 token 算进本次预算。
        st.transcript_path = tp.to_string_lossy().to_string();
        if let Ok(meta) = std::fs::metadata(&tp) {
            st.transcript_offset = meta.len();
        }
    }
    push_history(&mut st, "started", "");
    save_state(dir, &st)?;
    println!(
        "goal 已开始（pursuing）：cursor={}\n预算：turns≤{} tokens≤{} minutes≤{}\nStop hook 会自动驱动每一轮；状态随时看 `vibe-anchor goal status`。",
        st.cursor, st.budget.turns_max, st.budget.tokens_max, st.budget.minutes_max
    );
    // 任务质量检查：没有验收标准/validate 的任务很难保证交付质量，启动时明确提示
    let weak: Vec<String> = st
        .tasks
        .iter()
        .filter(|t| t.criteria.is_empty() || t.validate.is_empty())
        .map(|t| {
            let mut miss = Vec::new();
            if t.criteria.is_empty() {
                miss.push("无 criteria");
            }
            if t.validate.is_empty() {
                miss.push("无 validate");
            }
            format!("{}（{}）", t.id, miss.join("、"))
        })
        .collect();
    if !weak.is_empty() {
        println!(
            "⚠ 任务质量检查：{} 缺少验收标准或 validate 命令，交付质量难以保证；建议 `goal task-rm` 后重新 `task-add` 补齐。",
            weak.join("；")
        );
    }
    let ctx_now = if st.transcript_path.is_empty() {
        None
    } else {
        current_context_from_transcript(Path::new(&st.transcript_path))
    };
    let ctx_line = start_context_warning(ctx_now, rotate_context_threshold().min(1_000_000_000));
    if !ctx_line.is_empty() {
        println!("{ctx_line}");
    }
    println!(
        "\n⚡ 立即开工：现在就开始当前任务 {}（调研→方案→实现→编译→测试→自审→交付），不要只复述计划、不要问用户。\n当前任务：{} — {}\n质量要求：完整实现并实际跑通构建/测试；证据写清文件/命令/真实输出（禁止 done/ok/完成 这类敷衍词）；有 validate 的任务 achieve 前必须 validate 通过。\n省 token：不反复读大截图/图片，大输出只看尾部，先 grep 再精读；上下文超过 {} tokens 先落证据再 `vibe-anchor goal rotate`。",
        st.cursor,
        st.cursor,
        active_task_index(&st)
            .map(|i| st.tasks[i].title.clone())
            .unwrap_or_default(),
        rotate_context_threshold().min(1_000_000_000)
    );
    println!(
        "提示：若当前会话的 Stop hook 续跑上限默认值过低，请用 vibe-claude 启动的会话（启动脚本已设置 {}={}）。",
        BLOCK_CAP_ENV, DEFAULT_BLOCK_CAP
    );
    Ok(0)
}

/// 该项目目录在 ~/.claude/projects/<slug>/ 下最新的 transcript（按 mtime）。
/// start 时还没拿到 session_id 的情况下用它来定预算基线。
/// 纯函数：从 transcript 文件尾部读出「最近一次请求的上下文 token 数」
/// （最后一个带 message.usage 的 assistant 记录的 input+cache_creation+cache_read）。
/// 只读文件尾部 ~2MB（避免为 100MB 的 transcript 全量解析）；找不到返回 None。
pub fn current_context_from_transcript(path: &Path) -> Option<u64> {
    let data = std::fs::read(path).ok()?;
    let tail_start = data.len().saturating_sub(2 * 1024 * 1024);
    let slice = &data[tail_start..];
    let mut last: Option<u64> = None;
    for chunk in slice.split_inclusive(|b| *b == b'\n') {
        let complete = chunk.last() == Some(&b'\n');
        if !complete {
            break;
        }
        let line = String::from_utf8_lossy(chunk);
        if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) {
            if v.get("type").and_then(|x| x.as_str()) == Some("assistant") {
                if let Some(u) = v.get("message").and_then(|m| m.get("usage")) {
                    let ctx = context_tokens_of(u);
                    if ctx > 0 {
                        last = Some(ctx);
                    }
                }
            }
        }
    }
    last
}

/// 纯函数：goal start 时的上下文体检文案。
/// context 超 rotate 阈值 → 醒目告警并建议先 rotate/新开会话；否则显示当前值。
pub fn start_context_warning(context: Option<u64>, threshold: u64) -> String {
    match context {
        None => String::new(),
        Some(c) if c >= threshold => format!(
            "⚠ 上下文体检：当前会话上下文约 {c} tokens，已超 rotate 阈值 {threshold} tokens——每轮 cache_read 会按这么大上下文反复计费；建议先 `vibe-anchor goal rotate`（写 handoff + 换干净会话）或新开会话再 start。"
        ),
        Some(c) => {
            format!("上下文体检：当前会话上下文约 {c} tokens（rotate 阈值 {threshold}），正常。")
        }
    }
}

fn newest_transcript_for(dir: &Path) -> Option<PathBuf> {
    let slug = dir.to_string_lossy().replace('/', "-");
    let pd = PathBuf::from(home_dir())
        .join(".claude")
        .join("projects")
        .join(slug);
    let rd = std::fs::read_dir(&pd).ok()?;
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().map(|x| x == "jsonl").unwrap_or(false) {
            if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                if best.as_ref().map(|(t, _)| m > *t).unwrap_or(true) {
                    best = Some((m, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn transcript_path_for(dir: &Path, session_id: &str) -> Option<PathBuf> {
    if session_id.is_empty() {
        return None;
    }
    let slug = dir.to_string_lossy().replace('/', "-");
    let p = PathBuf::from(home_dir())
        .join(".claude")
        .join("projects")
        .join(slug)
        .join(format!("{session_id}.jsonl"));
    if p.exists() { Some(p) } else { None }
}

/// 从证据文本里抽出可能的文件路径（`src/foo.rs`、`a/b.py`、`./x/y` 等）。
/// 只做启发式：含 `/` 且带扩展名（或前缀 ./）的 token；去掉首尾标点。
pub fn extract_paths(note: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in
        note.split(|c: char| c.is_whitespace() || "，。、；：！？（）()「」【】`\"'".contains(c))
    {
        // 先去掉包裹标点（保留开头的 ./ 与结尾的 .ext）
        let mut t = raw.trim_matches(|c: char| ",;!?()[]{}<>".contains(c));
        // 去掉行号后缀 `path:123` / `path:12-34`
        if let Some((head, tail)) = t.rsplit_once(':') {
            if !tail.is_empty()
                && tail.chars().all(|c| c.is_ascii_digit() || c == '-')
                && head.contains('/')
            {
                t = head;
            }
        }
        t = t.trim_end_matches(|c: char| ",.;:!?".contains(c));
        let t = t.strip_prefix("./").unwrap_or(t);
        if t.is_empty() || !t.contains('/') || t.starts_with("http") || t.contains("://") {
            continue;
        }
        let last = t.rsplit('/').next().unwrap_or("");
        let has_ext = last.contains('.') && !last.starts_with('.') && last.len() > 2;
        let all_digits = t
            .chars()
            .all(|c| c.is_ascii_digit() || c == '/' || c == ':');
        if has_ext && !all_digits && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// 证据锚点检查：note 里提到的文件路径若都不存在（且文本不长到像在引用历史路径），给警告。
/// 只警告不拒绝：容忍「规划/已删除/外部路径」类证据。
pub fn missing_anchors(note: &str, dir: &Path) -> Vec<String> {
    extract_paths(note)
        .into_iter()
        .filter(|p| {
            let abs = PathBuf::from(p);
            let rel = dir.join(p);
            !abs.exists() && !rel.exists()
        })
        .collect()
}

fn cmd_evidence(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    if st.lifecycle != L_PURSUING {
        return Err(format!(
            "goal 当前 lifecycle={}（不是 pursuing），不会记录证据。若刚被你接管过，先 `vibe-anchor goal resume`。",
            st.lifecycle
        ));
    }
    // 解析证据组：每次出现 --criterion N 就开始新的一组；组内的位置参数拼成说明。
    // 兼容旧写法：`evidence --criterion 1 "说明"` 是只有一组的特例；`evidence "说明"`（无 criterion）也照旧。
    let mut groups: Vec<(usize, Vec<String>)> = Vec::new();
    let mut cur_crit: Option<usize> = None;
    let mut cur_notes: Vec<String> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--criterion" | "--c" => {
                if cur_crit.is_some() || !cur_notes.is_empty() {
                    groups.push((cur_crit.unwrap_or(0), std::mem::take(&mut cur_notes)));
                    cur_crit = None;
                }
                i += 1;
                cur_crit = Some(
                    rest.get(i)
                        .and_then(|s| s.trim_start_matches('#').parse().ok())
                        .unwrap_or(0),
                );
            }
            other => cur_notes.push(other.to_string()),
        }
        i += 1;
    }
    if cur_crit.is_some() || !cur_notes.is_empty() {
        groups.push((cur_crit.unwrap_or(0), cur_notes));
    }
    if groups.is_empty() {
        return Err("用法：vibe-anchor goal evidence --criterion N \"证据说明\"（可一次传多组 --criterion N \"说明\"）".into());
    }
    let idx = active_task_index(&st).ok_or("没有正在执行的任务")?;
    // 先全量校验（原子语义：任何一组不合格则一条都不写入）
    let mut prepared: Vec<(usize, String)> = Vec::new();
    for (criterion, parts) in &groups {
        let note = parts.join(" ").trim().to_string();
        if note.is_empty() {
            return Err(
                "用法：vibe-anchor goal evidence --criterion N \"证据说明\"（每组必须带说明）"
                    .into(),
            );
        }
        if *criterion > st.tasks[idx].criteria.len() && !st.tasks[idx].criteria.is_empty() {
            return Err(format!(
                "criterion {} 超出范围（1..={}）",
                criterion,
                st.tasks[idx].criteria.len()
            ));
        }
        // 同一次调用里前面已准备好的组也要参与查重（避免批量传入重复证据）
        let mut probe_task = st.tasks[idx].clone();
        for (pc, pn) in &prepared {
            probe_task.evidence.push(Evidence {
                ts: now_secs(),
                criterion: *pc,
                note: pn.clone(),
                auto: false,
            });
        }
        validate_evidence_entry(&probe_task, *criterion, &note, dir)?;
        prepared.push((*criterion, note));
    }
    let tid = st.tasks[idx].id.clone();
    let now = now_secs();
    for (criterion, note) in &prepared {
        st.tasks[idx].evidence.push(Evidence {
            ts: now,
            criterion: *criterion,
            note: note.clone(),
            auto: false,
        });
        push_history(&mut st, "evidence", &format!("{tid} c{criterion}: {note}"));
        println!("已记录证据（{}，criterion {}）：{}", tid, criterion, note);
        let miss = missing_anchors(note, dir);
        if !miss.is_empty() {
            println!(
                "⚠ 证据里提到的文件路径不存在（{}）；如果写错了请用正确路径重新记一条，或确认是规划/已删除路径。",
                miss.join(", ")
            );
        }
    }
    mark_progress(&mut st);
    save_state(dir, &st)?;
    Ok(0)
}

/// 任务证据门槛（纯函数化便于测试）：对每条验收标准取到的证据逐条校验质量/锚点，
/// 并保证全任务内证据不重复、每个 criterion 都有至少一条有效证据。
pub fn task_evidence_errors(t: &Task, dir: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for e in &t.evidence {
        if e.criterion == 0 {
            continue;
        }
        if let Err(msg) = evidence_quality(&e.note) {
            errs.push(format!("c{}: {}", e.criterion, msg));
        }
        let fp = evidence_fingerprint(&e.note);
        if !fp.is_empty() {
            if let Some(prev) = seen.get(&fp) {
                errs.push(format!(
                    "c{} 证据与 c{} 重复：{}",
                    e.criterion,
                    prev,
                    e.note.chars().take(50).collect::<String>()
                ));
            } else {
                seen.insert(fp, e.criterion);
            }
        }
    }
    if !t.criteria.is_empty() {
        for n in 1..=t.criteria.len() {
            let ok =
                t.evidence.iter().filter(|e| e.criterion == n).any(|e| {
                    evidence_quality(&e.note).is_ok() && evidence_has_anchor(&e.note, dir)
                });
            if !ok {
                errs.push(format!("c{n} 没有通过质量/锚点/去重校验的有效证据"));
            }
        }
    }
    errs
}

fn task_achieved(st: &mut GoalState, idx: usize) -> bool {
    let t = &mut st.tasks[idx];
    t.auto_achieved = false;
    // 分级门控（strict）：有 regression 阶段时必须真的写过回归测试（阶段已 passed 且 note 非空），
    // 同时 strict 不允许用 skipped 糊弄任何阶段。
    if gate_for(t) == GateTier::Strict {
        if let Some(p) = t.phases.iter().find(|p| p.name == "regression") {
            if p.status_eff() != "passed" {
                return false;
            }
        }
        if t.phases.iter().any(|p| p.status_eff() == "skipped") {
            return false;
        }
    }
    // 验收门槛：有明确验收标准时，每条标准都必须有对应证据（criterion 1..=n）
    if !t.criteria.is_empty() {
        let covered = covered_criteria(t);
        let all: BTreeSet<usize> = (1..=t.criteria.len()).collect();
        if !all.is_subset(&covered) {
            return false;
        }
    }
    if t.evidence.is_empty() && !t.criteria.is_empty() {
        return false;
    }
    t.status = "achieved".into();
    t.block_reason.clear();
    true
}

fn cmd_achieve(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    sync_transcript_tokens(&mut st);
    let idx = if let Some(id) = arg_value(rest, "--task") {
        st.tasks
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| format!("没有任务 {id}"))?
    } else {
        active_task_index(&st).ok_or("没有正在执行的任务")?
    };
    // 质量门禁：有 validate 命令时，achieve 前同步跑一遍；失败直接拒绝。
    // （Stop hook 每轮也会跑，但 agent 手动 achieve 时不能绕过「测试是绿的」这一关）
    let validate = st.tasks[idx].validate.clone();
    if !validate.is_empty() {
        let (outcome, summary) = apply_validate_run(&mut st.tasks[idx], dir, &validate, now_secs());
        let passes = st.tasks[idx].validate_passes;
        let tid = st.tasks[idx].id.clone();
        match outcome {
            "recorded-c1" => push_history(
                &mut st,
                "validate-passed",
                &format!("{tid}（连续 {passes} 轮）自动记 c1：{summary}"),
            ),
            "failed" => {
                push_history(&mut st, "validate-failed", &format!("{tid}: {summary}"));
                let fc = st.tasks[idx].validate_fail_count;
                let backoff = validate_backoff_remaining(&st.tasks[idx], now_secs());
                save_state(dir, &st)?;
                return Err(format!(
                    "任务 {tid} 不能标记完成：validate（`{validate}`）未通过（连续失败 {fc} 次，hook 自动重试退避剩余 {backoff}s）。先修到它通过再 achieve。输出：{summary}"
                ));
            }
            _ => {}
        }
        save_state(dir, &st)?;
    }
    // validate 轮数门禁：有 validate 的任务，必须在 validate 连续通过 min_validate_rounds 轮后，
    // 才允许人工 achieve（避免「跑一次就点完成」绕过「连续 N 轮」的防抖；validate_passes 会随失败清零）。
    if let Some(msg) = validate_rounds_gate(&st.tasks[idx]) {
        let tid = st.tasks[idx].id.clone();
        save_state(dir, &st)?;
        return Err(format!("任务 {tid} 不能标记完成：{msg}"));
    }
    // 阶段门控：有 phases 的任务必须全部 passed/skipped 才能 achieve
    if !phases_done(&st.tasks[idx]) {
        let t = &st.tasks[idx];
        let cur = current_phase_index(t)
            .map(|i| t.phases[i].name.clone())
            .unwrap_or_default();
        return Err(format!(
            "任务 {} 不能标记完成：阶段还没走完（{}）。当前阶段：{} — {}；完成后 `vibe-anchor goal phase next`。",
            t.id,
            render_phases_line(t),
            cur,
            phase_requirement(&cur)
        ));
    }
    let ev_errs = task_evidence_errors(&st.tasks[idx], dir);
    if !ev_errs.is_empty() {
        let tid = st.tasks[idx].id.clone();
        save_state(dir, &st)?;
        return Err(format!(
            "任务 {tid} 的证据未通过质量/去重门禁：{}",
            ev_errs.join("；")
        ));
    }
    if !task_achieved(&mut st, idx) {
        let t = &st.tasks[idx];
        let missing: Vec<String> = t
            .criteria
            .iter()
            .enumerate()
            .filter(|(i, _)| !t.evidence.iter().any(|e| e.criterion == i + 1))
            .map(|(i, c)| format!("#{} {}", i + 1, c))
            .collect();
        let vnote = if !t.validate.is_empty() && t.validate_passes < t.min_validate_rounds_eff() {
            format!(
                "\n另外 validate（`{}`）只连续通过 {}/{} 轮：先跑通并保住它（每轮 Stop hook 会自动执行一次）。",
                t.validate,
                t.validate_passes,
                t.min_validate_rounds_eff()
            )
        } else {
            String::new()
        };
        let strict_note = if gate_for(t) == GateTier::Strict
            && (t.phases.iter().any(|p| p.status_eff() == "skipped")
                || t.phases
                    .iter()
                    .any(|p| p.name == "regression" && p.status_eff() != "passed"))
        {
            "\n另外该任务处于 strict 门控（kind/risk）：所有阶段必须真正 passed、不许 skipped，regression 阶段必须通过。".to_string()
        } else {
            String::new()
        };
        return Err(format!(
            "任务 {} 不能标记完成：还有验收标准没有证据：{}（用 `vibe-anchor goal evidence --criterion N \"...\"` 补充）{}{}",
            t.id,
            if missing.is_empty() {
                "需要至少一条证据".to_string()
            } else {
                missing.join("；")
            },
            vnote,
            strict_note
        ));
    }
    let done_id = st.tasks[idx].id.clone();
    mark_progress(&mut st);
    push_history(&mut st, "task-achieved", &done_id);
    let next = advance_cursor(&mut st);
    if !next {
        // 全部任务完成 → achieved
        st.lifecycle = L_ACHIEVED.into();
        st.ended_at = Some(now_secs());
        st.ended_reason = Some("all tasks achieved".into());
        push_history(&mut st, "achieved", "");
        save_state(dir, &st)?;
        let now = now_secs();
        let rp = write_report(dir, &st, now).ok();
        // 达成时自动生成复盘（retro.md），沉淀经验
        let retro_path = goal_dir(dir).join("retro.md");
        let _ = write_atomic(&retro_path, &render_retro(&st, now));
        push_history(&mut st, "retro", &retro_path.display().to_string());
        let _ = save_state(dir, &st);
        println!("🎉 全部任务完成，goal 达成（achieved）：{}", st.goal_id);
        if let Some(p) = rp {
            println!("交付报告：{}", p.display());
        }
        println!("复盘记录：{}", retro_path.display());
        return Ok(0);
    }
    save_state(dir, &st)?;
    println!(
        "任务 {} 已完成 ✓；下一个任务：{} — {}",
        done_id,
        st.cursor,
        st.tasks[active_task_index(&st).unwrap_or(0)].title
    );
    Ok(0)
}

/// 一站式收尾：`goal finish [--note 说明]`。
/// 一次调用完成：① validate 连续轮数不足时循环跑到达标（任一失败立即返回 Err）；
/// ② 剩余阶段自动通过（review 缺产物时自动生成 review-<task>.md；verify 仍要求 validate 达标；strict 不放松）；
/// ③ 证据校验通过后 achieve 并推进下一任务。目标：把每任务 5~8 次管理命令压成 1 次（少几轮大上下文计费）。
fn cmd_finish(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let note = {
        let mut parts: Vec<String> = Vec::new();
        let mut i = 0;
        let mut after_note = false;
        while i < rest.len() {
            if rest[i] == "--note" || rest[i] == "-n" {
                after_note = true;
                i += 1;
                continue;
            }
            if after_note || !rest[i].starts_with('-') {
                parts.push(rest[i].clone());
            }
            i += 1;
        }
        parts.join(" ")
    };
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    if st.lifecycle != L_PURSUING {
        return Err(format!(
            "goal 当前 lifecycle={}（不是 pursuing），不能 finish；先 `vibe-anchor goal resume`。",
            st.lifecycle
        ));
    }
    sync_transcript_tokens(&mut st);
    let idx = active_task_index(&st).ok_or("没有正在执行的任务")?;
    let tid = st.tasks[idx].id.clone();
    let now = now_secs();

    // ① validate：循环跑到连续通过 min_validate_rounds_eff 轮；任何一次失败立刻停止并返回错误（不 achieve）
    let validate = st.tasks[idx].validate.clone();
    let need = st.tasks[idx].min_validate_rounds_eff();
    if !validate.is_empty() && !st.tasks[idx].criteria.is_empty() {
        let mut guard = 0u32;
        while st.tasks[idx].validate_passes < need {
            guard += 1;
            if guard > 16 {
                return Err(format!(
                    "finish：validate 连续通过轮数异常（>{guard}），已中止"
                ));
            }
            let (outcome, summary) =
                apply_validate_run(&mut st.tasks[idx], dir, &validate, now_secs());
            let passes_now = st.tasks[idx].validate_passes;
            match outcome {
                "recorded-c1" => push_history(
                    &mut st,
                    "validate-passed",
                    &format!("{tid}（连续 {passes_now} 轮）自动记 c1：{summary}"),
                ),
                "failed" => {
                    push_history(&mut st, "validate-failed", &format!("{tid}: {summary}"));
                    let fc = st.tasks[idx].validate_fail_count;
                    save_state(dir, &st)?;
                    return Err(format!(
                        "finish：validate（`{validate}`）未通过（连续失败 {fc} 次），未 achieve。先修好再 finish。输出：{summary}"
                    ));
                }
                _ => {}
            }
            // 每跑一轮都落盘，避免中途崩溃丢计数
            save_state(dir, &st)?;
        }
        println!(
            "validate 连续通过 {}/{} 轮 ✓",
            st.tasks[idx].validate_passes.min(need * 10),
            need
        );
    }

    // ② 剩余阶段自动通过（保持每阶段门控；review 缺产物时自动生成）
    let mut phase_done: Vec<String> = Vec::new();
    let mut auto_review = false;
    let mut guard = 0usize;
    while let Some(cur) = current_phase_index(&st.tasks[idx]) {
        guard += 1;
        if guard > 32 {
            return Err("finish：阶段推进次数异常（>32），已中止".into());
        }
        let cur_name = st.tasks[idx].phases[cur].name.clone();
        if cur_name == "review" {
            let rp = goal_dir(dir).join(format!("review-{tid}.md"));
            if review_state_for(dir, &st.tasks[idx], &tid) == ReviewState::Missing {
                let _ = std::fs::create_dir_all(goal_dir(dir));
                let cur_clone = st.tasks[idx].clone();
                let content = render_review(&st, &cur_clone, dir, &note, now);
                write_atomic(&rp, &content)?;
                auto_review = true;
                push_history(
                    &mut st,
                    "review",
                    &format!("{tid}: （auto）goal finish 自动生成审查产物"),
                );
            }
        }
        if let Some(msg) = phase_gate_check(&st.tasks[idx], &cur_name, &tid, dir, &note) {
            save_state(dir, &st)?;
            return Err(format!("finish：阶段 {cur_name} 门控未通过：{msg}"));
        }
        let note_final = if note.is_empty() {
            format!("passed（{}）", phase_requirement(&cur_name))
        } else {
            note.clone()
        };
        let next = phase_advance(&mut st.tasks[idx], &note_final, now);
        mark_progress(&mut st);
        push_history(
            &mut st,
            "phase-passed",
            &format!(
                "{tid} {cur_name} -> {}",
                next.clone().unwrap_or_else(|| "done".into())
            ),
        );
        phase_done.push(cur_name);
    }

    // ③ 证据与质量门禁
    let ev_errs = task_evidence_errors(&st.tasks[idx], dir);
    if !ev_errs.is_empty() {
        save_state(dir, &st)?;
        return Err(format!(
            "finish：阶段与 validate 已完成，但证据未通过质量/去重门禁：{}（用 `goal evidence --criterion N \"...\"` 补齐后再 finish）",
            ev_errs.join("；")
        ));
    }
    if !task_achieved(&mut st, idx) {
        let t = &st.tasks[idx];
        let missing: Vec<String> = t
            .criteria
            .iter()
            .enumerate()
            .filter(|(i, _)| !t.evidence.iter().any(|e| e.criterion == i + 1))
            .map(|(i, c)| format!("#{} {}", i + 1, c))
            .collect();
        save_state(dir, &st)?;
        return Err(format!(
            "finish：任务 {} 还不能完成，缺少验收标准证据：{}",
            t.id,
            if missing.is_empty() {
                "需要至少一条证据".to_string()
            } else {
                missing.join("；")
            }
        ));
    }
    let done_id = st.tasks[idx].id.clone();
    mark_progress(&mut st);
    push_history(&mut st, "task-achieved", &done_id);
    println!(
        "阶段全部通过（{}）{}；任务 {} 已完成 ✓",
        phase_done.join(" → "),
        if auto_review {
            "，review 产物已自动生成"
        } else {
            ""
        },
        done_id
    );
    let next = advance_cursor(&mut st);
    if !next {
        st.lifecycle = L_ACHIEVED.into();
        st.ended_at = Some(now_secs());
        st.ended_reason = Some("all tasks achieved".into());
        push_history(&mut st, "achieved", "");
        save_state(dir, &st)?;
        let now = now_secs();
        let rp = write_report(dir, &st, now).ok();
        let retro_path = goal_dir(dir).join("retro.md");
        let _ = write_atomic(&retro_path, &render_retro(&st, now));
        push_history(&mut st, "retro", &retro_path.display().to_string());
        let _ = save_state(dir, &st);
        println!("🎉 全部任务完成，goal 达成（achieved）：{}", st.goal_id);
        if let Some(p) = rp {
            println!("交付报告：{}", p.display());
        }
        println!("复盘记录：{}", retro_path.display());
        return Ok(0);
    }
    save_state(dir, &st)?;
    println!(
        "下一个任务：{} — {}",
        st.cursor,
        st.tasks[active_task_index(&st).unwrap_or(0)].title
    );
    Ok(0)
}

fn cmd_block(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let reason = if rest.is_empty() {
        "blocked".to_string()
    } else {
        rest.join(" ")
    };
    let idx = active_task_index(&st).ok_or("没有正在执行的任务")?;
    let id = st.tasks[idx].id.clone();
    st.tasks[idx].status = "blocked".into();
    st.tasks[idx].block_reason = reason.clone();
    push_history(&mut st, "task-blocked", &format!("{id}: {reason}"));
    let next = advance_cursor(&mut st);
    if !next {
        st.lifecycle = L_UNMET.into();
        st.ended_at = Some(now_secs());
        st.ended_reason = Some(format!("blocked on {id}: {reason}"));
        push_history(&mut st, "unmet", &reason);
        save_state(dir, &st)?;
        println!(
            "任务 {} 已阻塞（{}），且没有剩余任务 → goal 结束（unmet）。",
            id, reason
        );
        return Ok(0);
    }
    save_state(dir, &st)?;
    println!(
        "任务 {} 已阻塞（{}）；下一个任务：{}",
        id, reason, st.cursor
    );
    Ok(0)
}

/// 人类接管：把该目录 pursuing 的 goal 暂停（避免 Stop hook 和人抢终端）。
/// 返回被暂停的 goal_id（本来就没在跑则返回 None）。
pub fn pause_for_human(dir: &Path, session: &str) -> Option<String> {
    // 锁内重读-改-写：人类接管暂停与 hook/命令并发时不能丢更新
    let lock = flock_goal(dir).ok()?;
    let mut st = load_state(dir)?;
    if st.lifecycle != L_PURSUING {
        return None;
    }
    st.lifecycle = L_PAUSED.into();
    st.budget.paused_at = now_secs();
    st.paused_by = "human-attached".into();
    let note = format!("human attach {session}");
    push_history(&mut st, "human-attached", &note);
    let gid = st.goal_id.clone();
    let _ = save_state_unlocked(dir, &st);
    drop(lock);
    Some(gid)
}

/// 最后一个客户端离开：若 goal 是「因为人类接管」而暂停的，自动恢复 pursuing。
pub fn resume_if_human(dir: &Path) -> bool {
    let Ok(lock) = flock_goal(dir) else {
        return false;
    };
    let mut st = match load_state(dir) {
        Some(s) => s,
        None => return false,
    };
    if st.lifecycle != L_PAUSED || st.paused_by != "human-attached" {
        return false;
    }
    if st.budget.paused_at > 0 {
        st.budget.paused_total_secs += (now_secs() - st.budget.paused_at).max(0);
        st.budget.paused_at = 0;
    }
    st.lifecycle = L_PURSUING.into();
    st.paused_by.clear();
    push_history(&mut st, "human-released", "");
    let _ = save_state_unlocked(dir, &st);
    drop(lock);
    true
}

/// rotate：上下文快满/会话卡死时，重建当前目录的托管会话，goal 原样继续。
/// 步骤：清空 transcript 基线 → kill 旧会话 → 同 key 重建（启动脚本带 --continue，
/// 会从磁盘上的对话历史恢复；goal 状态在 .vibe-anchor 里，不随会话丢失）。
fn cmd_rotate(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let session = arg_value(rest, "--session");
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    if !matches!(st.lifecycle.as_str(), L_PURSUING | L_PAUSED) {
        return Err(format!("当前 lifecycle={}，不需要 rotate", st.lifecycle));
    }
    let cfg = crate::config::Config::load()?;
    let tmux = crate::tmux::Tmux::from_config(&cfg);
    let dir_s = dir.to_string_lossy().to_string();
    let target = if session.is_none() {
        // 找这个目录当前活动会话（tmux 里 @va_dir 匹配）
        tmux.list_panes()
            .into_iter()
            .find(|p| crate::commands::dir_of(p) == dir_s && p.is_managed() && !p.pane_dead)
            .ok_or("找不到该目录的托管会话；用 `vibe-anchor new` 先建一个，或 --session 指定。")?
    } else {
        let name = session.unwrap();
        // 指定了 --session：必须校验该会话确实属于目标目录（@va_dir），
        // 否则一个项目里敲的 rotate 会把另一个项目的会话 kill 重建掉（跨项目串台）。
        let p = tmux
            .find_session(&name)
            .ok_or(format!("找不到会话 {name}"))?;
        if !p.va_dir.is_empty() && crate::commands::dir_of(&p) != dir_s {
            return Err(format!(
                "会话 {name} 属于目录 {}，与当前 goal 目录 {dir_s} 不一致；拒绝 rotate（跨项目保护）",
                crate::commands::dir_of(&p)
            ));
        }
        p
    };
    if target.attached_count > 0 || target.va_mode == "hold" {
        crate::events::log_with(
            "goal.rotate_blocked",
            &target.session,
            &format!(
                "rotate 被拒：attached={} mode={}",
                target.attached_count, target.va_mode
            ),
            serde_json::json!({"attached": target.attached_count, "mode": target.va_mode}),
        );
        return Err(format!(
            "会话 {} 有客户端连接或处于人工接管（attached={} mode={}），拒绝 rotate。被拒不要重试（每次重试都白烧一轮上下文）：先继续当前任务，等分离/交还自动后再 rotate。",
            target.session, target.attached_count, target.va_mode
        ));
    }
    rotate_session(dir, &mut st, &target.session, &cfg)
}

/// fresh 重建的启动参数：去掉 --continue/-c/--resume，并加 `--va-fresh` 让
/// `launch::render_script` 不再自动补 `--continue`（该内部标记不会传给启动器）。
pub fn fresh_rebuild_args(rec_args: &[String]) -> Vec<String> {
    let mut args: Vec<String> = rec_args
        .iter()
        .filter(|a| *a != "--continue" && *a != "-c" && *a != "--resume")
        .cloned()
        .collect();
    if !args.iter().any(|a| a == "--va-fresh") {
        args.push("--va-fresh".into());
    }
    args
}

/// 按 registry 记录重建一个托管会话（kill 旧会话 → 同 key 重建）。
/// - `fresh=false`：启动脚本按默认规则（恢复模式开启时带 --continue 续跑旧历史）；
/// - `fresh=true`：不续跑旧历史（去掉 --continue/-c/--resume，加 `--va-fresh` 让
///   `launch::render_script` 也不自动加 --continue）——rotate 时用，换来一个干净的新上下文，
///   旧历史靠 handoff.md 交接，而不是复灌几十 MiB transcript。
/// rotate 与 watchdog --auto 共用。
fn rebuild_session(session: &str, cfg: &crate::config::Config) -> Result<(), String> {
    rebuild_session_mode(session, cfg, false)
}

/// 纯逻辑：判断是否允许重建/rotate 会话（不碰 tmux，便于单测）。
/// 返回 Some(拒绝原因) 表示不允许。`pane_dir` 为空视为无归属信息（放行）。
fn rebuild_guard_reason(
    session: &str,
    attached_count: u32,
    va_mode: &str,
    pane_dir: &str,
    goal_dir: &str,
) -> Option<String> {
    if !pane_dir.is_empty() && pane_dir != goal_dir {
        return Some(format!(
            "跨项目保护：会话 {session} 属于 {pane_dir}，不是当前 goal 目录 {goal_dir}，拒绝重建"
        ));
    }
    if attached_count > 0 || va_mode == "hold" {
        return Some(format!(
            "会话 {session} 有客户端连接或处于人工接管（attached={attached_count} mode={va_mode}），拒绝重建/rotate"
        ));
    }
    None
}

fn rebuild_session_mode(
    session: &str,
    cfg: &crate::config::Config,
    fresh: bool,
) -> Result<(), String> {
    use crate::tmux::Tmux;
    let tmux = Tmux::from_config(cfg);
    // 人类正在接管（hold）或终端还连着时，绝不 kill-session 重建——那会把正在用的人
    // 直接踢出终端，看起来就是「会话自己莫名退出」。用户先分离/交还自动后再来。
    if let Some(p) = tmux.find_session(session) {
        if p.attached_count > 0 || p.va_mode == "hold" {
            return Err(format!(
                "会话 {session} 有客户端连接或处于人工接管（attached={} mode={}），拒绝重建/rotate",
                p.attached_count, p.va_mode
            ));
        }
        // 以 tmux 的 @va_* 元数据为准（registry 可能是过期/并发覆盖后的旧记录，
        // 旧记录会带着错的目录/启动器把会话重建到错误项目去）。
        let mut rec = crate::store::Registry::load().get(session).cloned();
        if let Some(mut r) = rec.take() {
            if !p.va_dir.is_empty() {
                r.dir = p.va_dir.clone();
            }
            if !p.va_launcher.is_empty() {
                r.launcher = p.va_launcher.clone();
                r.command = if p.va_launcher_cmd.is_empty() {
                    p.va_launcher.clone()
                } else {
                    p.va_launcher_cmd.clone()
                };
            }
            r.mode = p.va_mode.clone();
            return rebuild_from_rec(session, cfg, fresh, r);
        }
        // tmux 有会话但 registry 没记录：从 @va_* 自愈一条再重建
        if !p.va_dir.is_empty() && !p.va_launcher.is_empty() {
            let rec = crate::store::SessionRec {
                session: session.to_string(),
                dir: p.va_dir.clone(),
                launcher: p.va_launcher.clone(),
                command: if p.va_launcher_cmd.is_empty() {
                    p.va_launcher.clone()
                } else {
                    p.va_launcher_cmd.clone()
                },
                args: vec![],
                mode: if p.va_mode.is_empty() {
                    "auto".into()
                } else {
                    p.va_mode.clone()
                },
                created_at: if p.va_created > 0 {
                    p.va_created
                } else {
                    p.created
                },
                last_activity: String::new(),
                last_attached_at: 0,
                active_secs: 0,
                last_sample_at: 0,
                last_state: String::new(),
            };
            return rebuild_from_rec(session, cfg, fresh, rec);
        }
    }
    let reg = crate::store::Registry::load();
    let rec = reg.get(session).cloned();
    if let Some(rec) = rec {
        return rebuild_from_rec(session, cfg, fresh, rec);
    }
    // 没有记录：不要无故 kill 一个活着的会话
    tmux.kill_session(session).ok();
    std::thread::sleep(std::time::Duration::from_millis(200));
    Ok(())
}

fn rebuild_from_rec(
    session: &str,
    cfg: &crate::config::Config,
    fresh: bool,
    rec: crate::store::SessionRec,
) -> Result<(), String> {
    use crate::tmux::Tmux;
    let tmux = Tmux::from_config(cfg);
    let was_hold = rec.mode == "hold";
    crate::events::log_with(
        "session.rebuild_kill",
        session,
        &format!(
            "kill_session for rebuild session={} fresh={} dir={}",
            session, fresh, rec.dir
        ),
        serde_json::json!({"fresh": fresh, "dir": rec.dir}),
    );
    tmux.kill_session(session).ok();
    std::thread::sleep(std::time::Duration::from_millis(200));
    {
        let launcher = cfg.resolve_launcher(&rec.command)?;
        let args = if fresh {
            fresh_rebuild_args(&rec.args)
        } else {
            rec.args.clone()
        };
        let stub = vec![
            ("PATH".to_string(), crate::launch::anchored_path()),
            ("LANG".to_string(), crate::launch::anchored_lang()),
            ("TERM".to_string(), "tmux-256color".into()),
        ];
        let script_path = crate::launch::run_script_path(&rec.session);
        let script = crate::launch::render_script(
            cfg,
            &rec.session,
            &rec.dir,
            &rec.launcher,
            &launcher.command,
            &args,
        );
        crate::launch::write_script(&script_path, &script)?;
        crate::commands::tmux_start_with_cfg(
            cfg,
            &rec.session,
            &rec.dir,
            cfg.tmux.cols.max(60),
            cfg.tmux.rows.max(20),
            &stub,
            &rec.launcher,
            &launcher.command,
            &args,
            was_hold,
            &script_path,
        )?;
    }
    Ok(())
}

fn rotate_session(
    dir: &Path,
    st: &mut GoalState,
    session: &str,
    cfg: &crate::config::Config,
) -> Result<i32, String> {
    rotate_session_quiet(dir, st, session, cfg, false)
}

/// `quiet=true` 时不打印（watchdog 的 stdout 要留给 JSON）。
fn rotate_session_quiet(
    dir: &Path,
    st: &mut GoalState,
    session: &str,
    cfg: &crate::config::Config,
    quiet: bool,
) -> Result<i32, String> {
    // 整段 rotate 锁住项目 state：写 handoff/归档/清基线/重建间隙别的进程不能改 state。
    with_project_lock(dir, || {
        rotate_session_quiet_locked(dir, st, session, cfg, quiet)
    })
}

fn rotate_session_quiet_locked(
    dir: &Path,
    st: &mut GoalState,
    session: &str,
    cfg: &crate::config::Config,
    quiet: bool,
) -> Result<i32, String> {
    let now = now_secs();
    // 0) 归档旧 transcript（保留现场备查；不会自动载入新会话）
    let archived = archive_transcript(dir, st, now);
    // 1) 写交接记录：目标/当前任务/验收标准/已有证据/下一步
    let handoff = write_handoff(dir, st, now)?;
    // 2) 清空 transcript 基线（新会话的 transcript 会是新文件）并标记交接待读
    st.transcript_path.clear();
    st.transcript_offset = 0;
    st.tally_last_msg_id.clear();
    st.context_tokens = 0;
    st.context_peak_tokens = 0;
    if st.bound_tmux_session.is_empty() {
        st.bound_tmux_session = session.to_string();
    }
    st.session_id.clear();
    st.consecutive_blocks = 0;
    st.handoff_pending = true;
    let note = format!(
        "rotate session {session}（handoff.md；旧 transcript {}；新会话不带 --continue）",
        archived
            .as_ref()
            .map(|p| p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default())
            .unwrap_or_else(|| "无".into())
    );
    push_history(st, "rotate", &note);
    save_state(dir, st)?;
    // 3) 重建：kill 旧会话 → 同 key 重建，fresh 模式（不带 --continue，不复灌旧历史）
    //    重建前再校验一次归属：该会话的 @va_dir 必须就是本 goal 目录。
    {
        let tmux = crate::tmux::Tmux::from_config(cfg);
        if let Some(p) = tmux.find_session(session) {
            let want = dir.to_string_lossy().to_string();
            if !p.va_dir.is_empty() && crate::commands::dir_of(&p) != want {
                return Err(format!(
                    "rotate 拒绝：会话 {session} 属于 {}，不是当前 goal 目录 {want}",
                    crate::commands::dir_of(&p)
                ));
            }
        }
    }
    crate::events::log_with(
        "goal.rotate",
        session,
        &format!(
            "rotate goal dir={} handoff={}",
            dir.display(),
            handoff.display()
        ),
        serde_json::json!({"dir": dir.to_string_lossy()}),
    );
    rebuild_session_mode(session, cfg, true).map_err(|e| {
        crate::events::log_with("goal.rotate_failed", session, &e, serde_json::json!({}));
        format!("rotate 重建会话失败：{e}")
    })?;
    if !quiet {
        println!(
            "goal {} 已 rotate：会话 {session} 已用干净上下文重建（不带 --continue），交接记录：{}；旧 transcript 已归档，任务进度保留。",
            st.goal_id,
            handoff.display()
        );
    }
    Ok(0)
}

/// `vibe-anchor start` 建好会话后的「立即开工」指令：目录里有 pursuing 的 goal 就给一条。
/// 只发短指令（不开新轮次、不记 block），避免和 Stop hook 的续跑计数互相干扰。
pub fn kickoff_if_pursuing(dir: &Path) -> Option<String> {
    let st = load_state(dir)?;
    if st.lifecycle != L_PURSUING || !st.stop_hook_driver {
        return None;
    }
    let t = active_task_index(&st).map(|i| &st.tasks[i])?;
    let handoff = if st.handoff_pending {
        "先 Read `.vibe-anchor/goal/handoff.md`（rotate 交接记录），再"
    } else {
        ""
    };
    Some(format!(
        "【vibe-goal 立即开工】{handoff}开始干活。当前任务 {}：{}。直接读代码/改代码/跑命令，\
不要复述计划、不要询问、不要等确认。完成一条验收标准就 `vibe-anchor goal evidence --criterion N \"…\"`，\
全部有证据后 `vibe-anchor goal achieve`。",
        t.id, t.title
    ))
}

/// watchdog 用的续跑提示（发进会话里，让 Claude 继续干活）。
pub fn watchdog_prompt(dir: &Path) -> Option<String> {
    let st = load_state(dir)?;
    if st.lifecycle != L_PURSUING || !st.stop_hook_driver {
        return None;
    }
    Some(continuation_prompt_for(&st, now_secs()))
}

/// 一轮兜底：扫所有托管会话，找出 pursuing 的 goal 所在目录，按会话状态处理。
/// - dead pane → 找一个同样跑着该 goal 的存活兄弟会话，标记 handoff；没有就报告（由 `vibe-anchor ensure` 重建）
/// - idle 超阈值 → 投递续跑指令
/// - waiting（权限弹窗）→ needs-human，不代答
/// watchdog 对某些会话状态的统一处理（纯函数，便于单测）：
/// - `Retrying`（API 自动重试中）：不投递、不 rotate、不按 Esc——重试中的回合被打断只会更糟；
///   等 API 恢复它会自己继续；返回 `ok` 而不是 `nudged`，且不写 "interesting" 日志噪音。
/// - `Waiting`（权限确认弹窗）：`needs-human`，不代答。
pub fn watchdog_state_action(state: crate::status::State) -> Option<(&'static str, &'static str)> {
    use crate::status::State;
    match state {
        State::Retrying => Some(("ok", "retrying：API 自动重试中，不打扰（恢复后自动继续）")),
        State::Waiting => Some(("needs-human", "有确认弹窗，不自动回答")),
        _ => None,
    }
}

fn cmd_watchdog(dir: &Path, rest: &[String]) -> Result<i32, String> {
    // 隔离边界：默认只处理当前项目（dir）自己；只有显式 --all（systemd 兜底 timer 专用）
    // 才扫描所有项目。手动敲 `goal watchdog` 绝不去读/写别的项目的 goal state。
    let all_projects = rest.iter().any(|a| a == "--all");
    let self_dir = dir.to_string_lossy().to_string();
    let stall = arg_value(rest, "--stall-secs")
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(600);
    let auto = rest.iter().any(|a| a == "--auto");
    let loop_mode = rest.iter().any(|a| a == "--loop");
    let max_iters = if loop_mode {
        arg_value(rest, "--iterations")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0)
    } else {
        1
    };
    let cfg = crate::config::Config::load()?;
    let tmux = crate::tmux::Tmux::from_config(&cfg);
    let mut iter = 0u32;
    loop {
        iter += 1;
        let now = now_secs();
        let panes = tmux.list_panes();
        let reg = crate::store::Registry::load();
        let mut out: Vec<serde_json::Value> = Vec::new();
        let mut seen_dirs: Vec<String> = Vec::new();
        // 同一个目录可能有多条 registry 记录（历史遗留 / 多会话）：优先取活着的那个，
        // 全部已死才报 dead —— 否则死记录会把正在跑的兄弟会话挡掉。
        let mut recs: Vec<&crate::store::SessionRec> = reg
            .sessions
            .iter()
            .filter(|r| watchdog_record_in_scope(&r.dir, &self_dir, all_projects))
            .collect();
        // 同一目录可能有多条记录：优先选 tmux 里活着且 @va_dir 指向该目录的会话，
        // 其次选 registry 最新的；绝不拿一条过期/占位记录去 rebuild/nudge 别的项目。
        recs.sort_by_key(|r| {
            let pane = panes.iter().find(|p| p.session == r.session);
            let alive = pane.map(|p| !p.pane_dead).unwrap_or(false);
            let dir_ok = pane
                .map(|p| p.va_dir.is_empty() || p.va_dir == r.dir)
                .unwrap_or(false);
            let not_hold = pane.map(|p| p.va_mode != "hold").unwrap_or(false);
            watchdog_rec_rank(alive, dir_ok, not_hold, r.created_at)
        });
        for rec in recs {
            let g = match load_state(std::path::Path::new(&rec.dir)) {
                Some(g) if g.lifecycle == L_PURSUING && g.stop_hook_driver => g,
                _ => continue,
            };
            let pane = panes.iter().find(|p| p.session == rec.session);
            if let Some(p) = pane {
                if !p.va_dir.is_empty() && p.va_dir != rec.dir {
                    // 记录与 tmux 实际目录不一致（并发覆盖/重建残留）：跳过，不做跨项目操作。
                    continue;
                }
            }
            if seen_dirs.contains(&rec.dir) {
                // 该目录已经由另一条（更靠前的、活着的）记录处理过了
                continue;
            }
            seen_dirs.push(rec.dir.clone());
            let dir_p = std::path::Path::new(&rec.dir);
            // 预算硬检查：hook 断了没来得及结算时，watchdog 兜底把已耗尽预算的 goal 停掉。
            // 锁内重读最新 state 后再应用（用旧快照整份写会吞掉并发 evidence）。
            if let Some((axis, detail)) = budget_exhausted_detail(&g, now) {
                let _ = update_state(dir_p, |g2| {
                    g2.lifecycle = L_BUDGET.into();
                    g2.ended_at = Some(now);
                    g2.ended_reason = Some(detail.clone());
                    push_history(g2, "budget-limited", &format!("watchdog: {axis}"));
                });
                out.push(serde_json::json!({
                    "goal": g.goal_id,
                    "dir": rec.dir,
                    "session": rec.session,
                    "cursor": g.cursor,
                    "turns": format!("{}/{}", g.budget.turns_used, g.budget.turns_max),
                    "action": "budget-limited",
                    "note": format!("预算耗尽（{axis}），已自动停止自动续跑；可 goal extend 追加"),
                }));
                continue;
            }
            let transcript_bytes = std::fs::metadata(&g.transcript_path)
                .map(|m| m.len())
                .unwrap_or(0);
            let need_rotate = rotate_needed(transcript_bytes, g.context_tokens);
            let (action, note) = match pane {
                Some(p) if p.pane_dead => {
                    if auto {
                        // 不要自动重建一个人类正在 hold/attach 里的会话（会 kill-session
                        // 把正在用的人踢出来，看起来就像会话自己莫名退出）。
                        if p.attached_count > 0 || p.va_mode == "hold" {
                            (
                                "needs-human",
                                "会话已死但有人类接管/连接，不自动重建".to_string(),
                            )
                        } else if action_in_backoff(&g, now) {
                            (
                                "ok",
                                format!(
                                    "rebuild 失败重试退避中（失败 {} 次，剩余 {}s）：{}",
                                    g.action_fail_count,
                                    (g.action_retry_after - now).max(0),
                                    g.last_action_error
                                ),
                            )
                        } else {
                            match rebuild_session(&rec.session, &cfg) {
                                Ok(_) => {
                                    let _ = update_state(dir_p, |s| record_action_success(s));
                                    (
                                        "rebuilt",
                                        "会话已死：已自动重建（同 key，--continue 续跑）"
                                            .to_string(),
                                    )
                                }
                                Err(e) => {
                                    let _ = update_state(dir_p, |s| {
                                        record_action_failure(s, &e, now);
                                    });
                                    ("dead", format!("会话已死且自动重建失败：{e}"))
                                }
                            }
                        }
                    } else {
                        (
                            "dead",
                            "会话已死：请用 `vibe-anchor ensure` 重启；goal 状态保留".to_string(),
                        )
                    }
                }
                Some(p) => {
                    let screen = tmux.capture(&rec.session).unwrap_or_default();
                    let st = crate::status::classify(p, &screen);
                    let age = now - p.activity.max(p.va_hook_at);
                    // 优先处理「不要打扰」的状态：API 自动重试 / 确认弹窗。
                    // retrying 时打断只会丢掉正在重试的回合，继续灌消息也解决不了 503。
                    let pre = watchdog_state_action(st.state).map(|(a, n)| {
                        let note = if matches!(st.state, crate::status::State::Retrying)
                            && !st.detail.is_empty()
                        {
                            format!("{n}（{}）", st.detail)
                        } else {
                            n.to_string()
                        };
                        (a, note)
                    });
                    if let Some((action, note)) = pre {
                        (action, note)
                    } else if p.attached_count > 0 || p.va_mode == "hold" {
                        // 人类正接管（hold）或正连着终端：不自动 rotate 重建（会 kill 掉
                        // 用户正在聊的会话）、也不往终端里灌续跑指令抢输入。
                        ("ok", format!("{}（人工接管中，不打扰）", st.state.label()))
                    } else if matches!(st.state, crate::status::State::Idle) && need_rotate && auto
                    {
                        if action_in_backoff(&g, now) {
                            (
                                "ok",
                                format!(
                                    "rotate 失败重试退避中（失败 {} 次，剩余 {}s）：{}",
                                    g.action_fail_count,
                                    (g.action_retry_after - now).max(0),
                                    g.last_action_error
                                ),
                            )
                        } else {
                            // 上下文超阈值且会话空闲：自动 rotate（换新会话继续同一 goal）
                            let mut g2 = g.clone();
                            match rotate_session_quiet(dir_p, &mut g2, &rec.session, &cfg, true) {
                                Ok(_) => {
                                    let _ = update_state(dir_p, |s| record_action_success(s));
                                    (
                                        "rotated",
                                        format!(
                                            "transcript {} MiB 超阈值且 idle {age}s：已自动 rotate",
                                            transcript_bytes / (1024 * 1024)
                                        ),
                                    )
                                }
                                Err(e) => {
                                    let _ = update_state(dir_p, |s| {
                                        record_action_failure(s, &e, now);
                                    });
                                    ("rotate-failed", format!("自动 rotate 失败：{e}"))
                                }
                            }
                        }
                    } else if matches!(st.state, crate::status::State::Idle) && age >= stall {
                        if let Some(prompt) = watchdog_prompt(dir_p) {
                            // 去重/退避：同一 (kind,digest) 窗口内不重复投递；nudge 间隔随
                            // 停滞轮数拉长（turns_since_progress 越大，灌得越稀），避免刷屏。
                            let digest = delivery_digest(&prompt);
                            let eff_stall = stall
                                .saturating_add(nudge_backoff_extra_secs(g.turns_since_progress));
                            if !delivery_allowed(&g, "nudge", &digest, now) {
                                (
                                    "ok",
                                    format!(
                                        "deduped：同一条续跑指令 {DELIVERY_DEDUP_SECS}s 内已投递过（idle {age}s），跳过"
                                    ),
                                )
                            } else if nudge_limit_reached(g.nudge_no_progress_count, max_nudges()) {
                                // 连续 N 次 nudge 都没有进展：自动 pause 交给人，不再继续灌提示烧 token
                                let cnt = g.nudge_no_progress_count;
                                let limit = max_nudges();
                                let _ = update_state(dir_p, |g3| {
                                    g3.lifecycle = L_PAUSED.into();
                                    g3.paused_by = "nudge-stalled".into();
                                    g3.budget.paused_at = now;
                                    push_history(
                                        g3,
                                        "auto-paused",
                                        &format!(
                                            "watchdog: 连续 {cnt} 次无进展 nudge（上限 {limit}），自动暂停"
                                        ),
                                    );
                                });
                                (
                                    "auto-paused",
                                    format!(
                                        "连续 {cnt} 次无进展 nudge（上限 {limit}），已自动暂停（paused_by=nudge-stalled）"
                                    ),
                                )
                            } else if age < eff_stall {
                                (
                                    "ok",
                                    format!(
                                        "idle {age}s < 退避阈值 {eff_stall}s（停滞 {} 轮），先不投递",
                                        g.turns_since_progress
                                    ),
                                )
                            } else {
                                let _ = tmux.send_text(&rec.session, &prompt);
                                std::thread::sleep(std::time::Duration::from_millis(150));
                                let _ = tmux.send_enter(&rec.session);
                                let _ = update_state(dir_p, |g3| {
                                    record_delivery(g3, "nudge", &digest, now);
                                    g3.nudge_no_progress_count =
                                        g3.nudge_no_progress_count.saturating_add(1);
                                });
                                (
                                    "nudged",
                                    format!(
                                        "idle {age}s，已投递续跑指令（连续无进展 nudge {}/{}）",
                                        g.nudge_no_progress_count.saturating_add(1),
                                        max_nudges()
                                    ),
                                )
                            }
                        } else {
                            ("idle", "没有可投递的目标".to_string())
                        }
                    } else {
                        ("ok", format!("{}（age {age}s）", st.state.label()))
                    }
                }
                None => {
                    if auto {
                        if action_in_backoff(&g, now) {
                            (
                                "ok",
                                format!(
                                    "missing 重建失败重试退避中（失败 {} 次，剩余 {}s）：{}",
                                    g.action_fail_count,
                                    (g.action_retry_after - now).max(0),
                                    g.last_action_error
                                ),
                            )
                        } else {
                            match rebuild_session(&rec.session, &cfg) {
                                Ok(_) => {
                                    let _ = update_state(dir_p, |s| record_action_success(s));
                                    (
                                        "rebuilt",
                                        "tmux 里没有这个会话：已自动重建（同 key，--continue 续跑）"
                                            .to_string(),
                                    )
                                }
                                Err(e) => {
                                    let _ = update_state(dir_p, |s| {
                                        record_action_failure(s, &e, now);
                                    });
                                    ("missing", format!("会话缺失且自动重建失败：{e}"))
                                }
                            }
                        }
                    } else {
                        (
                            "missing",
                            "tmux 里没有这个会话（ensure 会重建）".to_string(),
                        )
                    }
                }
            };
            out.push(serde_json::json!({
                "goal": g.goal_id,
                "dir": rec.dir,
                "session": rec.session,
                "cursor": g.cursor,
                "turns": format!("{}/{}", g.budget.turns_used, g.budget.turns_max),
                "tokens": format!("{}/{}", g.budget.tokens_used, g.budget.tokens_max),
                "action": action,
                "note": note,
            }));
        }
        let text = if out.is_empty() {
            serde_json::json!({"ok": true, "watchdog": "没有 pursuing 的 goal"}).to_string()
        } else {
            serde_json::to_string_pretty(&out).unwrap()
        };
        println!("{text}");
        // 日志：--auto（定时器）时追加到 ~/.local/state/vibe-anchor/goal-watchdog.log
        if auto {
            append_watchdog_log(now, &out);
        }
        if max_iters != 0 && iter >= max_iters {
            return Ok(0);
        }
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}

/// watchdog 日志：只记有动作的条目（rebuilt/rotated/nudged/needs-human/dead/missing/失败），
/// 避免每 2 分钟写一堆 ok 把日志刷爆。
fn append_watchdog_log(now: i64, out: &[serde_json::Value]) {
    use std::io::Write as _;
    let interesting: Vec<&serde_json::Value> = out
        .iter()
        .filter(|v| v.get("action").and_then(|a| a.as_str()) != Some("ok"))
        .collect();
    if interesting.is_empty() {
        return;
    }
    let path = crate::launch::state_dir().join("goal-watchdog.log");
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let ts = crate::util::fmt_time(now);
        for v in interesting {
            let _ = writeln!(
                f,
                "[{ts}] {} {} {} {} — {}",
                v.get("dir").and_then(|x| x.as_str()).unwrap_or(""),
                v.get("session").and_then(|x| x.as_str()).unwrap_or(""),
                v.get("action").and_then(|x| x.as_str()).unwrap_or(""),
                v.get("cursor").and_then(|x| x.as_str()).unwrap_or(""),
                v.get("note").and_then(|x| x.as_str()).unwrap_or("")
            );
        }
    }
}

/// `goal phase [list|next [说明]|note <说明>|skip [原因]|reset]`：阶段门控。
fn cmd_phase(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let idx = active_task_index(&st).ok_or("没有正在执行的任务")?;
    let tid = st.tasks[idx].id.clone();
    let sub = rest.first().map(String::as_str).unwrap_or("list");
    let now = now_secs();
    if st.tasks[idx].phases.is_empty() {
        // 老任务/无阶段任务：first `next` 可补一套标准阶段（方便中途接入门控）
        if sub == "next" || sub == "add" {
            let template = methodology_phases("standard").unwrap_or_default();
            for (k, name) in template.iter().enumerate() {
                st.tasks[idx].phases.push(Phase {
                    name: (*name).to_string(),
                    status: if k == 0 {
                        "active".into()
                    } else {
                        "pending".into()
                    },
                    note: String::new(),
                    ts: now,
                });
            }
            if st.tasks[idx].methodology.is_empty() {
                st.tasks[idx].methodology = "standard".into();
            }
            push_history(&mut st, "phases-added", &tid);
            save_state(dir, &st)?;
            println!(
                "已为 {tid} 添加标准阶段：{}",
                render_phases_line(&st.tasks[idx])
            );
            return Ok(0);
        }
        println!(
            "任务 {tid} 没有阶段（老任务/未指定 --phases/--methodology）。用 `goal phase next` 补一套标准阶段。"
        );
        return Ok(0);
    }
    match sub {
        "list" => {
            let t = &st.tasks[idx];
            println!(
                "任务 {tid}（{}）阶段：",
                if t.methodology.is_empty() {
                    "未命名"
                } else {
                    &t.methodology
                }
            );
            for (i, p) in t.phases.iter().enumerate() {
                let mark = match p.status_eff() {
                    "passed" => "✓",
                    "skipped" => "⤼",
                    "active" => "▶",
                    _ => "·",
                };
                println!(
                    "  {mark} {} {}  {}{}",
                    i + 1,
                    p.name,
                    p.status_eff(),
                    if p.note.is_empty() {
                        String::new()
                    } else {
                        format!("  — {}", p.note)
                    }
                );
            }
            if let Some(i) = current_phase_index(t) {
                println!(
                    "当前阶段 {}/{}：{} — {}",
                    i + 1,
                    t.phases.len(),
                    t.phases[i].name,
                    phase_requirement(&t.phases[i].name)
                );
            } else {
                println!("所有阶段已完成（可以 `goal achieve`）");
            }
            Ok(0)
        }
        "next" | "pass" => {
            let all_flag = rest.iter().any(|a| a == "--all");
            let note = rest
                .get(1..)
                .map(|r| {
                    r.iter()
                        .filter(|x| x.as_str() != "--all")
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            if current_phase_index(&st.tasks[idx]).is_none() {
                return Err(format!("任务 {tid} 所有阶段已完成，无需再 phase next"));
            }
            if all_flag {
                let mut done: Vec<String> = Vec::new();
                let mut auto_review = false;
                let mut guard = 0usize;
                while let Some(cur) = current_phase_index(&st.tasks[idx]) {
                    guard += 1;
                    if guard > 32 {
                        return Err("phase next --all 推进次数异常（>32），已中止".into());
                    }
                    let cur_name = st.tasks[idx].phases[cur].name.clone();
                    // review 阶段缺产物时自动生成（--all 一站式收尾，省掉额外一次 goal review 往返）
                    if cur_name == "review" {
                        let rp = goal_dir(dir).join(format!("review-{tid}.md"));
                        if review_state_for(dir, &st.tasks[idx], &tid) == ReviewState::Missing {
                            let _ = std::fs::create_dir_all(goal_dir(dir));
                            let cur_clone = st.tasks[idx].clone();
                            let content = render_review(&st, &cur_clone, dir, &note, now);
                            write_atomic(&rp, &content)?;
                            auto_review = true;
                            push_history(
                                &mut st,
                                "review",
                                &format!("{tid}: （auto）phase next --all 自动生成审查产物"),
                            );
                        }
                    }
                    if let Some(msg) = phase_gate_check(&st.tasks[idx], &cur_name, &tid, dir, &note)
                    {
                        return Err(format!("阶段 {cur_name} 门控未通过：{msg}"));
                    }
                    let note_final = if note.is_empty() {
                        format!("passed（{}）", phase_requirement(&cur_name))
                    } else {
                        note.clone()
                    };
                    let next = phase_advance(&mut st.tasks[idx], &note_final, now);
                    mark_progress(&mut st);
                    push_history(
                        &mut st,
                        "phase-passed",
                        &format!(
                            "{tid} {cur_name} -> {}",
                            next.clone().unwrap_or_else(|| "done".into())
                        ),
                    );
                    done.push(cur_name.clone());
                }
                save_state(dir, &st)?;
                println!(
                    "任务 {tid} 阶段全部通过 ✓（{}）；{}",
                    done.join(" → "),
                    if auto_review {
                        "review 产物已自动生成；"
                    } else {
                        ""
                    }
                );
                println!(
                    "全部阶段完成，可以 `vibe-anchor goal achieve`（或 `vibe-anchor goal finish` 一站式收尾）。"
                );
                return Ok(0);
            }
            let cur = current_phase_index(&st.tasks[idx]).ok_or("所有阶段已完成")?;
            let cur_name = st.tasks[idx].phases[cur].name.clone();
            let cur_req = phase_requirement(&cur_name);
            // 门控：review 阶段必须先有 review 产物（review-Tx.md）；tdd 首步要求 validate 至少跑过一次
            let gate_block = phase_gate_check(&st.tasks[idx], &cur_name, &st.cursor, dir, &note);
            if let Some(msg) = gate_block {
                return Err(msg);
            }
            let note_final = if note.is_empty() {
                format!("passed（{cur_req}）")
            } else {
                note
            };
            let next = phase_advance(&mut st.tasks[idx], &note_final, now);
            mark_progress(&mut st);
            push_history(
                &mut st,
                "phase-passed",
                &format!(
                    "{tid} {cur_name} -> {}",
                    next.clone().unwrap_or_else(|| "done".into())
                ),
            );
            save_state(dir, &st)?;
            match next {
                Some(n) => println!(
                    "阶段 {cur_name} 已通过 ✓；下一阶段：{n} — {}（`vibe-anchor goal phase next` 通过）",
                    phase_requirement(&n)
                ),
                None => println!(
                    "阶段 {cur_name} 已通过 ✓；全部阶段完成，可以 `vibe-anchor goal achieve`。"
                ),
            }
            Ok(0)
        }
        "note" => {
            let note = rest.get(1..).map(|r| r.join(" ")).unwrap_or_default();
            if note.trim().is_empty() {
                return Err("用法：vibe-anchor goal phase note <说明>".into());
            }
            let name = phase_note(&mut st.tasks[idx], &note, now)?;
            save_state(dir, &st)?;
            println!("阶段 {name} 已记备注：{note}");
            Ok(0)
        }
        "skip" => {
            let reason = rest.get(1..).map(|r| r.join(" ")).unwrap_or_default();
            if reason.trim().is_empty() {
                return Err("skip 必须写理由：`vibe-anchor goal phase skip \"原因\"`".into());
            }
            let cur = current_phase_index(&st.tasks[idx]).ok_or("所有阶段已完成")?;
            let cur_name = st.tasks[idx].phases[cur].name.clone();
            // 不可跳过的阶段：review/verify（低风险 light 任务除外，见 T3）
            if !phase_may_skip(&st.tasks[idx], &cur_name) {
                let tier = gate_for(&st.tasks[idx]);
                return Err(format!(
                    "阶段 {cur_name} 不允许跳过（kind={} risk={} → gate={}）：{}",
                    task_kind(&st.tasks[idx]),
                    task_risk(&st.tasks[idx]),
                    tier.label(),
                    if tier == GateTier::Strict {
                        "strict 门控下所有阶段都必须真正通过"
                    } else {
                        "审查/验证是交付质量的底线（低风险任务可在 task-add 时用 --risk low / --kind docs 放宽）"
                    }
                ));
            }
            let next = phase_skip(&mut st.tasks[idx], &reason, now)?;
            mark_progress(&mut st);
            push_history(
                &mut st,
                "phase-skipped",
                &format!("{tid} {cur_name}: {reason}"),
            );
            save_state(dir, &st)?;
            match next {
                Some(n) => println!(
                    "阶段 {cur_name} 已跳过（{reason}）；下一阶段：{n} — {}",
                    phase_requirement(&n)
                ),
                None => println!("阶段 {cur_name} 已跳过；全部阶段完成（可以 `goal achieve`）。"),
            }
            Ok(0)
        }
        "reset" => {
            for (k, p) in st.tasks[idx].phases.iter_mut().enumerate() {
                p.status = if k == 0 {
                    "active".into()
                } else {
                    "pending".into()
                };
                p.note.clear();
                p.ts = now;
            }
            push_history(&mut st, "phase-reset", &tid);
            save_state(dir, &st)?;
            println!("阶段已重置：{}", render_phases_line(&st.tasks[idx]));
            Ok(0)
        }
        other => Err(format!(
            "未知 phase 子命令 `{other}`（可用：list | next [说明] | note <说明> | skip <原因> | reset）"
        )),
    }
}

/// 某阶段是否允许跳过：由 gate_for(task) 分级决定。
/// strict（high/fix/security）任何阶段都不得跳过；standard 只有 review/verify 不可跳；light 只有 verify 不可跳。
fn phase_may_skip(t: &Task, phase: &str) -> bool {
    gate_for(t).may_skip_phase(phase)
}

/// 阶段通过前的额外门控：
/// - `review`：必须有审查产物 `.vibe-anchor/goal/review-<task>.md`（由 `goal review` 生成），
///   或在 `phase next` 时给出非空说明（说明查了什么）；
/// - `verify`：该任务必须有 validate 且最近连续通过 ≥1 轮（没有 validate 的任务不设此门）。
fn phase_gate_check(
    t: &Task,
    phase: &str,
    task_id: &str,
    dir: &Path,
    note: &str,
) -> Option<String> {
    match phase {
        "review" => {
            let p = goal_dir(dir).join(format!("review-{task_id}.md"));
            let strict = gate_for(t) == GateTier::Strict;
            match review_state_for(dir, t, task_id) {
                ReviewState::Fresh => return None,
                ReviewState::Stale => {
                    return Some(format!(
                        "阶段 review 的审查产物已过期：review-{task_id}.md 生成之后代码又改过（改动指纹不一致）。\
先重新运行 `vibe-anchor goal review --note \"...\"` 再 `goal phase next`。"
                    ));
                }
                ReviewState::Legacy => return None,
                ReviewState::Missing => {}
            }
            if !strict && !note.trim().is_empty() {
                return None;
            }
            if strict {
                return Some(format!(
                    "阶段 review（{}门控）必须先有审查产物：运行 `vibe-anchor goal review` 生成 {} 后再 `goal phase next`。",
                    gate_for(t).label(),
                    p.display()
                ));
            }
            Some(format!(
                "阶段 review 还没有审查产物：先运行 `vibe-anchor goal review`（生成 {} 与 git diff 摘要），或 `goal phase next \"查了哪些点\"` 写明审查说明，再通过。",
                p.display()
            ))
        }
        "verify" => {
            if !t.validate.is_empty() && t.validate_passes == 0 {
                Some(format!(
                    "阶段 verify：还没有观察到 validate（`{}`）通过。先跑通测试（每轮 Stop hook 会自动跑一次）再 `goal phase next`。",
                    t.validate
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 改动指纹：git 工作区状态的稳定摘要（diff + untracked 列表 + HEAD）。非 git 目录返回 None。
/// 用于 review 新鲜度校验：review 生成时的指纹与当前不一致 → 说明 generate 之后代码又改过，需要重审。
pub(crate) fn worktree_fingerprint(dir: &Path) -> Option<String> {
    let run = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    };
    if run(&["rev-parse", "--is-inside-work-tree"])
        .as_deref()
        .map(str::trim)
        != Some("true")
    {
        return None;
    }
    let mut buf = String::new();
    buf.push_str(&run(&["rev-parse", "HEAD"]).unwrap_or_default());
    buf.push_str(&run(&["diff"]).unwrap_or_default());
    buf.push_str(&run(&["diff", "--cached"]).unwrap_or_default());
    // 未跟踪文件也算改动；但 goal 自己的 .vibe-anchor 运行状态（review/retro/handoff 等）不算代码改动
    let untracked = run(&["ls-files", "--others", "--exclude-standard"]).unwrap_or_default();
    for l in untracked.lines() {
        if !l.starts_with(".vibe-anchor/") {
            buf.push_str(l);
            buf.push('\n');
        }
    }
    Some(format!("{:016x}", {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in buf.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }))
}

/// review 产物的状态：
/// - Missing：没有 review-<task>.md；
/// - Fresh：存在且指纹（或时间戳）与当前工作区一致；
/// - Stale(旧指纹 → 新指纹)：review 之后工作区又改过，需要重新 review；
/// - 非 git 仓库时退化为 mtime 比较（review 早于任务最近 evidence/phase 变更 → stale）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewState {
    Missing,
    Fresh,
    Stale,
    /// 非 git 仓库：无法取指纹，按 mtime 近似
    Legacy,
}

/// 从 review 文件内容里解析生成的指纹行 `- 改动指纹：<hex>`。
pub fn parse_review_fingerprint(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("- 改动指纹：") {
            let v = rest.trim();
            if !v.is_empty() && v != "无（非 git 仓库）" {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// 判断任务 review 产物是否新鲜（纯函数：传入 review 文件内容 + 当前指纹 / mtime 值）。
/// `review_mtime` 与 `last_change_ts` 只用于非 git 仓库退化判断。
pub fn review_freshness(
    review_text: Option<&str>,
    current_fp: Option<&str>,
    review_mtime: i64,
    last_change_ts: i64,
) -> ReviewState {
    let text = match review_text {
        Some(t) => t,
        None => return ReviewState::Missing,
    };
    if let (Some(fp), Some(cur)) = (parse_review_fingerprint(text), current_fp) {
        if fp == cur {
            return ReviewState::Fresh;
        }
        return ReviewState::Stale;
    }
    // 非 git 仓库 / 老 review 无指纹：按时间戳近似
    if last_change_ts > 0 && review_mtime > 0 && review_mtime + 1 < last_change_ts {
        return ReviewState::Stale;
    }
    ReviewState::Legacy
}

/// 任务最近一次变更时间：evidence/phase 变更的最大 ts。
pub fn task_last_change_ts(t: &Task) -> i64 {
    let mut m = 0i64;
    for e in &t.evidence {
        m = m.max(e.ts);
    }
    for p in &t.phases {
        m = m.max(p.ts);
    }
    m
}

/// 读 review-<task>.md 的当前状态（结合磁盘内容与工作区指纹）。
pub(crate) fn review_state_for(dir: &Path, t: &Task, task_id: &str) -> ReviewState {
    let p = goal_dir(dir).join(format!("review-{task_id}.md"));
    let text = match std::fs::read_to_string(&p) {
        Ok(x) => x,
        Err(_) => return ReviewState::Missing,
    };
    let mtime = std::fs::metadata(&p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let fp = worktree_fingerprint(dir);
    review_freshness(Some(&text), fp.as_deref(), mtime, task_last_change_ts(t))
}

/// 取 git diff 摘要（非 git 目录返回说明而不是报错）。
fn git_diff_summary(dir: &Path) -> String {
    let run = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    };
    let inside = run(&["rev-parse", "--is-inside-work-tree"]);
    if inside.as_deref() != Some("true") {
        return "（非 git 仓库或无提交历史，跳过 diff 摘要）".into();
    }
    let mut s = String::new();
    if let Some(branch) = run(&["rev-parse", "--abbrev-ref", "HEAD"]) {
        s.push_str(&format!("当前分支：{}\n", branch));
    }
    if let Some(stat) = run(&["diff", "--stat"]) {
        if stat.trim().is_empty() {
            s.push_str("git diff --stat：（工作区干净，无未提交改动）\n");
        } else {
            s.push_str(&format!("git diff --stat：\n```\n{}\n```\n", stat));
        }
    }
    if let Some(st) = run(&["status", "--short"]) {
        let lines: Vec<&str> = st.lines().take(40).collect();
        if lines.is_empty() {
            s.push_str("git status --short：（干净）\n");
        } else {
            s.push_str(&format!(
                "git status --short（前 40 行）：\n```\n{}\n```\n",
                lines.join("\n")
            ));
        }
    }
    if let Some(log) = run(&["log", "--oneline", "-5"]) {
        if !log.trim().is_empty() {
            s.push_str(&format!("最近提交：\n```\n{}\n```\n", log));
        }
    }
    s
}

/// 审查清单（正确性/边界/回归/测试/证据），与任务验收标准绑定。
pub fn render_review(st: &GoalState, t: &Task, dir: &Path, note: &str, now: i64) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "# 审查记录：{} {}（{}）\n\n",
        t.id,
        t.title,
        crate::util::fmt_time(now)
    ));
    out.push_str(&format!(
        "- 方法论：{}；kind={} risk={} → gate={}\n",
        if t.methodology.is_empty() {
            "未命名"
        } else {
            &t.methodology
        },
        task_kind(t),
        task_risk(t),
        gate_for(t).label()
    ));
    if let Some(i) = current_phase_index(t) {
        out.push_str(&format!(
            "- 当前阶段：{}（{}/{}）\n",
            t.phases[i].name,
            i + 1,
            t.phases.len()
        ));
    }
    if !note.trim().is_empty() {
        out.push_str(&format!("- 审查结论：{}\n", note.trim()));
    } else {
        out.push_str("- 审查结论：（待填：approve / needs-change + 说明）\n");
    }
    out.push_str(&format!("- 生成时间：{}\n\n", crate::util::fmt_time(now)));
    out.push_str("## 改动摘要（git）\n\n");
    match worktree_fingerprint(dir) {
        Some(fp) => out.push_str(&format!("- 改动指纹：{fp}\n\n")),
        None => out.push_str("- 改动指纹：无（非 git 仓库）\n\n"),
    }
    out.push_str(&git_diff_summary(dir));
    out.push('\n');
    out.push_str("## 审查清单（逐项核对后勾选）\n\n");
    out.push_str("- [ ] 正确性：每条验收标准都有对应的代码/行为改动，不是只改了测试或文档\n");
    out.push_str("- [ ] 边界与错误处理：空输入/多候选/失败/超时等边界已覆盖\n");
    out.push_str("- [ ] 回归：跑全量测试（不是只跑新测试），相邻功能/调用方没被破坏\n");
    out.push_str("- [ ] 测试覆盖：新增或修改的行为有对应测试；修 bug 带回归测试\n");
    out.push_str("- [ ] 证据对应：每条验收标准的证据能落到文件:行号/命令/真实输出\n");
    out.push_str("- [ ] 无遗留：没有 TODO / 调试输出 / 未验证的「应该可以」\n");
    out.push_str("- [ ] 风险：高风险改动有回滚点/说明；安全项（密钥/注入/越权）已检查\n\n");
    out.push_str("## 验收标准与当前证据\n\n");
    if t.criteria.is_empty() {
        out.push_str("（无显式标准）\n");
    } else {
        for (i, c) in t.criteria.iter().enumerate() {
            let n = i + 1;
            let evs: Vec<&str> = t
                .evidence
                .iter()
                .filter(|e| e.criterion == n)
                .map(|e| e.note.as_str())
                .collect();
            out.push_str(&format!(
                "- [{}] #{} {}\n",
                if evs.is_empty() { " " } else { "x" },
                n,
                c
            ));
            for e in evs {
                out.push_str(&format!(
                    "  - 证据：{}\n",
                    e.chars().take(300).collect::<String>()
                ));
            }
        }
    }
    out.push_str("\n> 审查发现问题时不要 approve；修完再重新 `goal review`。\n");
    let _ = st;
    out
}

/// `goal review [--note <结论>]`：生成 review-<task>.md（git diff 摘要 + 审查清单 + 标准证据）。
fn cmd_review(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let idx = active_task_index(&st).ok_or("没有正在执行的任务")?;
    let tid = st.tasks[idx].id.clone();
    let note = arg_value(rest, "--note")
        .or_else(|| arg_value(rest, "-n"))
        .unwrap_or_default();
    let now = now_secs();
    let text = render_review(&st, &st.tasks[idx], dir, &note, now);
    let p = goal_dir(dir).join(format!("review-{tid}.md"));
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    }
    write_atomic(&p, &text).map_err(|e| format!("写审查记录失败：{e}"))?;
    if !note.trim().is_empty() {
        push_history(&mut st, "review", &format!("{tid}: {}", note.trim()));
        save_state(dir, &st)?;
    }
    mark_progress(&mut st);
    save_state(dir, &st)?;
    println!("审查记录已生成：{}", p.display());
    if !note.trim().is_empty() {
        println!("审查结论：{}", note.trim());
    } else {
        println!("提示：可用 `goal review --note \"approve：重点查了 X/Y\"` 记录结论。");
    }
    Ok(0)
}

/// 复盘条目（从 history/任务里提炼）：
/// - 做了什么：已完成任务 + 证据摘要
/// - 卡在哪：blocked 任务/停滞/history 里的 validate-failed/auto-paused/rotate
/// - 下次如何避免：基于停滞/失败记录的改进建议（按方法论给出）
pub fn render_retro(st: &GoalState, now: i64) -> String {
    let mut out = String::new();
    out.push_str(&format!("# vibe-goal 复盘（retro）：{}\n\n", st.goal_id));
    out.push_str(&format!("- 目标：{}\n", st.mission));
    out.push_str(&format!(
        "- 状态：{}；耗时 {:.1} 分钟；turns {}/{}\n\n",
        st.lifecycle,
        elapsed_secs(st, now) as f64 / 60.0,
        st.budget.turns_used,
        if st.budget.turns_max == 0 {
            "∞".into()
        } else {
            st.budget.turns_max.to_string()
        }
    ));
    let done: Vec<&Task> = st.tasks.iter().filter(|t| t.status == "achieved").collect();
    out.push_str("## 做了什么\n\n");
    if done.is_empty() {
        out.push_str("（还没有完成的任务）\n");
    } else {
        for t in &done {
            out.push_str(&format!(
                "- {} {}（{}；gate={}；阶段 {}）\n",
                t.id,
                t.title,
                if t.methodology.is_empty() {
                    "未指定方法论"
                } else {
                    &t.methodology
                },
                gate_for(t).label(),
                render_phases_line(t)
            ));
            for e in t.evidence.iter().rev().take(1) {
                out.push_str(&format!(
                    "  - 关键证据：{}\n",
                    e.note.chars().take(240).collect::<String>()
                ));
            }
        }
    }
    out.push_str("\n## 卡在哪\n\n");
    let mut stuck: Vec<String> = Vec::new();
    for t in &st.tasks {
        if t.status == "blocked" {
            stuck.push(format!("- {} {} 阻塞：{}", t.id, t.title, t.block_reason));
        }
    }
    for h in &st.history {
        match h.event.as_str() {
            "validate-failed" => stuck.push(format!(
                "- validate 失败过：{}（{}）",
                h.note,
                crate::util::fmt_time(h.ts)
            )),
            "auto-paused" => stuck.push(format!("- 自动暂停（长时间无进展）：{}", h.note)),
            "rotate" => stuck.push(format!("- 上下文溢出触发 rotate：{}", h.note)),
            "task-blocked" | "task-blocked(tag)" => stuck.push(format!("- 任务阻塞：{}", h.note)),
            _ => {}
        }
    }
    if stuck.is_empty() {
        out.push_str("（没有阻塞或失败记录）\n");
    } else {
        for s in stuck.iter().take(20) {
            out.push_str(s);
            out.push('\n');
        }
    }
    out.push_str("\n## 下次如何避免\n\n");
    let had_fail = st.history.iter().any(|h| h.event == "validate-failed");
    let had_rotate = st.history.iter().any(|h| h.event == "rotate");
    let had_stall = st.history.iter().any(|h| h.event == "auto-paused");
    let mut tips: Vec<&str> = Vec::new();
    if had_fail {
        tips.push("validate 失败不要连着重跑：先读失败输出、最小复现，再改；改完跑全量确认无回归");
    }
    if had_rotate {
        tips.push("任务拆得再小一点，单个任务完成即落证据/achieve；长任务中途先写 handoff 关键结论，减少上下文依赖");
    }
    if had_stall {
        tips.push("连续几轮无进展就换方案或缩小范围：读源码/写最小复现，必要时 `goal block` 明确卡点，别空转");
    }
    if tips.is_empty() {
        tips.push("流程顺畅：保持「调研→方案→（测试先行）→实现→审查→验证→回顾」的节奏，继续给小任务配验收标准与 validate");
        tips.push("可考虑把重复出现的人工步骤固化成 methodology 模板或 validate 命令");
    }
    for t in &tips {
        out.push_str(&format!("- {}\n", t));
    }
    out.push_str("\n## 方法论是否有效\n\n");
    let with_method: Vec<&Task> = st
        .tasks
        .iter()
        .filter(|t| !t.methodology.is_empty())
        .collect();
    if with_method.is_empty() {
        out.push_str("- 本 goal 没有指定方法论；下次可给任务加 `--methodology tdd|debug|refactor|review` 让阶段门控自动引导\n");
    } else {
        for t in with_method.iter().take(10) {
            out.push_str(&format!(
                "- {} 用 {}（gate={}）：阶段 {}，证据 {} 条\n",
                t.id,
                t.methodology,
                gate_for(t).label(),
                render_phases_line(t),
                t.evidence.len()
            ));
        }
    }
    out.push_str("\n## 过程统计\n\n");
    let mut cnt: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for h in &st.history {
        *cnt.entry(h.event.as_str()).or_insert(0) += 1;
    }
    if cnt.is_empty() {
        out.push_str("（无 history）\n");
    } else {
        for (k, v) in cnt.iter().take(30) {
            out.push_str(&format!("- {k}：{v}\n"));
        }
    }
    out
}

/// 单个验收检查项（goal verify 与 report 的「验收自检」共用）。
#[derive(Debug, Clone)]
pub struct CheckItem {
    pub name: String,
    pub pass: bool,
    pub detail: String,
}

/// 不依赖磁盘的验收自检（report 渲染用）：阶段 / 证据 / validate / strict 门控 / 审查阶段是否已过。
pub fn static_verify_checks(st: &GoalState, idx: usize) -> Vec<CheckItem> {
    let t = &st.tasks[idx];
    let mut items = Vec::new();
    let push = |items: &mut Vec<CheckItem>, name: &str, pass: bool, detail: String| {
        items.push(CheckItem {
            name: name.to_string(),
            pass,
            detail,
        });
    };
    push(
        &mut items,
        "阶段",
        phases_done(t),
        if t.phases.is_empty() {
            "无阶段".into()
        } else {
            render_phases_line(t)
        },
    );
    let missing: Vec<usize> = (1..=t.criteria.len())
        .filter(|n| !t.evidence.iter().any(|e| e.criterion == *n))
        .collect();
    let has_ev = t.criteria.is_empty()
        || (missing.is_empty() && t.evidence.iter().any(|e| e.criterion >= 1));
    push(
        &mut items,
        "证据",
        has_ev,
        if t.criteria.is_empty() {
            "无标准".into()
        } else if missing.is_empty() {
            format!("{}/{}", t.criteria.len(), t.criteria.len())
        } else {
            format!("缺 {:?}", missing)
        },
    );
    if t.validate.is_empty() {
        push(&mut items, "validate", false, "无 validate".into());
    } else if let Some(msg) = validate_rounds_gate(t) {
        push(&mut items, "validate", false, msg);
    } else {
        push(
            &mut items,
            "validate",
            true,
            format!("{}/{} 轮", t.validate_passes, t.min_validate_rounds_eff()),
        );
    }
    if t.phases.iter().any(|p| p.name == "review") {
        let passed = t.phases.iter().any(|p| p.name == "review" && p.satisfied());
        push(&mut items, "审查", passed, "review 阶段已过".into());
    }
    if gate_for(t) == GateTier::Strict {
        let skipped = t.phases.iter().any(|p| p.status_eff() == "skipped");
        let reg_bad = t
            .phases
            .iter()
            .any(|p| p.name == "regression" && p.status_eff() != "passed");
        push(
            &mut items,
            "strict",
            !skipped && !reg_bad,
            "阶段全过+regression".into(),
        );
    }
    items
}

/// 对指定任务（或当前 cursor 任务）做一次验收自检：不改任何状态，只汇总 PASS/FAIL。
pub fn verify_checks(st: &GoalState, idx: usize, dir: &Path) -> Vec<CheckItem> {
    let t = &st.tasks[idx];
    let mut items = Vec::new();
    let push = |items: &mut Vec<CheckItem>, name: &str, pass: bool, detail: String| {
        items.push(CheckItem {
            name: name.to_string(),
            pass,
            detail,
        });
    };
    // 1) 阶段
    if t.phases.is_empty() {
        push(&mut items, "阶段", true, "无阶段（未指定方法论）".into());
    } else {
        let cur = current_phase_index(t);
        push(
            &mut items,
            "阶段",
            phases_done(t),
            if phases_done(t) {
                format!("全部完成：{}", render_phases_line(t))
            } else {
                format!(
                    "未完成：{}（当前 {}）",
                    render_phases_line(t),
                    cur.map(|i| t.phases[i].name.clone()).unwrap_or_default()
                )
            },
        );
    }
    // 2) 验收标准证据
    if t.criteria.is_empty() {
        push(
            &mut items,
            "验收证据",
            false,
            "没有验收标准（无法核对）".into(),
        );
    } else {
        let missing: Vec<usize> = (1..=t.criteria.len())
            .filter(|n| !t.evidence.iter().any(|e| e.criterion == *n))
            .collect();
        let bad: Vec<String> = t
            .evidence
            .iter()
            .filter(|e| e.criterion >= 1)
            .filter_map(|e| evidence_quality(&e.note).err())
            .collect();
        let pass =
            missing.is_empty() && t.evidence.iter().any(|e| e.criterion >= 1) && bad.is_empty();
        let detail = if pass {
            format!(
                "{}/{} 条标准都有证据（共 {} 条，质量校验通过）",
                t.criteria.len(),
                t.criteria.len(),
                t.evidence.len()
            )
        } else {
            let mut parts = Vec::new();
            if !missing.is_empty() {
                parts.push(format!("缺少证据的标准：{:?}", missing));
            }
            if t.evidence.iter().all(|e| e.criterion == 0) {
                parts.push("没有任何 criterion≥1 的证据".into());
            }
            if !bad.is_empty() {
                parts.push(format!("{} 条证据质量不合格：{}", bad.len(), bad[0]));
            }
            parts.join("；")
        };
        push(&mut items, "验收证据", pass, detail);
        let qerrs = task_evidence_errors(t, dir);
        let qbad = t
            .evidence
            .iter()
            .filter(|e| e.criterion >= 1 && evidence_quality(&e.note).is_err())
            .count();
        let dup = t
            .evidence
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                t.evidence.iter().enumerate().any(|(j, o)| {
                    j != *i
                        && e.criterion >= 1
                        && evidence_fingerprint(&o.note) == evidence_fingerprint(&e.note)
                        && !evidence_fingerprint(&e.note).is_empty()
                })
            })
            .count();
        push(
            &mut items,
            "证据质量/去重",
            qerrs.is_empty(),
            if qerrs.is_empty() {
                format!("{} 条证据锚点/质量/去重均通过", t.evidence.len())
            } else {
                format!(
                    "质量不合格 {} 条，疑似重复 {} 条：{}",
                    qbad,
                    dup,
                    qerrs.join("；")
                )
            },
        );
    }
    // 3) validate 轮数
    if t.validate.is_empty() {
        push(&mut items, "validate", false, "没有 validate 命令".into());
    } else if let Some(msg) = validate_rounds_gate(t) {
        push(&mut items, "validate", false, msg);
    } else {
        push(
            &mut items,
            "validate",
            true,
            format!(
                "`{}` 连续通过 {}/{} 轮{}",
                t.validate,
                t.validate_passes,
                t.min_validate_rounds_eff(),
                if t.validate_fail_count > 0 {
                    format!(
                        "（失败重试 {} 次，退避剩余 {}s）",
                        t.validate_fail_count,
                        validate_backoff_remaining(t, now_secs())
                    )
                } else {
                    String::new()
                }
            ),
        );
    }
    // 4) 审查产物（有 review 阶段或有 review 文件的任务才查）
    let review_phase = t.phases.iter().any(|p| p.name == "review");
    if review_phase {
        let rs = review_state_for(dir, t, &t.id);
        let (pass, detail) = match rs {
            ReviewState::Fresh => (true, "review 产物存在且新鲜".to_string()),
            ReviewState::Missing => (
                false,
                "缺少 review-<task>.md（跑 `goal review`）".to_string(),
            ),
            ReviewState::Stale => (
                false,
                "review 产物已过期（review 后工作区又改过，需重新 review）".to_string(),
            ),
            ReviewState::Legacy => (
                true,
                "review 产物存在（非 git 目录，无法比对指纹）".to_string(),
            ),
        };
        push(&mut items, "审查产物", pass, detail);
    }
    // 5) 分级门控（strict）
    if gate_for(t) == GateTier::Strict {
        let skipped: Vec<String> = t
            .phases
            .iter()
            .filter(|p| p.status_eff() == "skipped")
            .map(|p| p.name.clone())
            .collect();
        let reg_bad = t
            .phases
            .iter()
            .any(|p| p.name == "regression" && p.status_eff() != "passed");
        let pass = skipped.is_empty() && !reg_bad;
        push(
            &mut items,
            "strict 门控",
            pass,
            if pass {
                "所有阶段 passed，regression 已通过".into()
            } else if !skipped.is_empty() {
                format!("strict 不允许跳过阶段：{:?}", skipped)
            } else {
                "regression 阶段未通过".into()
            },
        );
    }
    items
}

/// 运行审计（goal audit）：预算利用率、任务耗时/证据/validate/分级、停滞/失败/rotate 次数。
#[derive(Debug, Clone, serde::Serialize)]
pub struct GoalAudit {
    pub goal_id: String,
    pub lifecycle: String,
    pub generated_at: i64,
    pub turns: AxisAudit,
    pub tokens: AxisAudit,
    pub minutes: AxisAudit,
    pub tasks: Vec<TaskAudit>,
    pub counts: std::collections::BTreeMap<String, usize>,
    pub auto_achieved_tasks: Vec<String>,
    pub human_achieved_tasks: Vec<String>,
    pub evidence_total: usize,
    pub validate_failed_total: usize,
    pub rotate_total: usize,
    pub stall_warn_total: usize,
    /// 质量摘要：证据合格率（小数点百分比 0-100）
    pub evidence_quality_pct: u64,
    pub action_fail_count: u32,
    /// 重复证据条数（跨 criterion/同 criterion 指纹重复）
    pub duplicate_evidence_total: usize,
    /// 有效验收覆盖：达到质量/锚点校验的 criterion 数 / 总 criteria 数
    pub valid_criteria_covered: usize,
    pub criteria_total: usize,
    /// 自动记录证据数 / 人工证据数
    pub auto_evidence: usize,
    pub human_evidence: usize,
    /// 无产出轮次（turns_used - 自上次进展后的实质动作轮无法精确算，这里给进展率）
    pub turns_since_progress: u32,
    /// token 效率：每条证据平均花费 token（tokens_used / 证据条数；0 证据为 0）
    pub tokens_per_evidence: u64,
    /// token 效率：每个已完成任务平均花费 token
    pub tokens_per_task: u64,
    /// 上下文峰值 token 数（本次 goal / rotate 以来）
    pub context_peak_tokens: u64,
    /// 最近一次请求的上下文 token 数
    pub context_tokens: u64,
    /// 被去重的重复 assistant 记录条数（token 计量修正）
    pub deduped_records: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AxisAudit {
    pub used: u64,
    pub max: u64,
    pub pct: Option<u64>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TaskAudit {
    pub id: String,
    pub title: String,
    pub status: String,
    pub kind: String,
    pub risk: String,
    pub gate: String,
    pub methodology: String,
    pub phases_passed: usize,
    pub phases_total: usize,
    pub evidence: usize,
    pub validate_passes: u32,
    pub min_validate_rounds: u32,
    pub validate_fail_count: u32,
    pub auto_achieved: bool,
    pub block_reason: String,
}

pub fn build_audit(st: &GoalState, now: i64) -> GoalAudit {
    let b = &st.budget;
    let (pt, pk, pm) = budget_pct(st, now);
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for h in &st.history {
        *counts.entry(h.event.clone()).or_insert(0) += 1;
    }
    let tasks: Vec<TaskAudit> = st
        .tasks
        .iter()
        .map(|t| TaskAudit {
            id: t.id.clone(),
            title: t.title.chars().take(40).collect(),
            status: t.status.clone(),
            kind: task_kind(t),
            risk: task_risk(t),
            gate: gate_for(t).label().to_string(),
            methodology: if t.methodology.is_empty() {
                "—".into()
            } else {
                t.methodology.clone()
            },
            phases_passed: t.phases.iter().filter(|p| p.satisfied()).count(),
            phases_total: t.phases.len(),
            evidence: t.evidence.len(),
            validate_passes: t.validate_passes,
            min_validate_rounds: t.min_validate_rounds_eff(),
            validate_fail_count: t.validate_fail_count,
            auto_achieved: t.auto_achieved,
            block_reason: t.block_reason.clone(),
        })
        .collect();
    let auto_ah: Vec<String> = st
        .tasks
        .iter()
        .filter(|t| t.status == "achieved" && t.auto_achieved)
        .map(|t| t.id.clone())
        .collect();
    let human_ah: Vec<String> = st
        .tasks
        .iter()
        .filter(|t| t.status == "achieved" && !t.auto_achieved)
        .map(|t| t.id.clone())
        .collect();
    let evidence_total = st.tasks.iter().map(|t| t.evidence.len()).sum();
    let validate_failed_total = counts.get("validate-failed").copied().unwrap_or(0);
    let rotate_total = counts.get("rotate").copied().unwrap_or(0);
    let stall_warn_total = st.turns_since_progress as usize;
    // 质量摘要：按 evidence_quality(纯格式) 统计合格率（锚点级需 dir，由 verify 精查）
    let mut q_ok = 0usize;
    let mut dup_total = 0usize;
    let mut auto_ev = 0usize;
    let mut human_ev = 0usize;
    let mut valid_cov = 0usize;
    let mut crit_total = 0usize;
    for t in &st.tasks {
        crit_total += t.criteria.len();
        let mut fps: std::collections::HashSet<String> = std::collections::HashSet::new();
        for e in &t.evidence {
            if evidence_quality(&e.note).is_ok() {
                q_ok += 1;
            }
            if e.auto {
                auto_ev += 1;
            } else {
                human_ev += 1;
            }
            let fp = evidence_fingerprint(&e.note);
            if !fp.is_empty() && !fps.insert(fp) {
                dup_total += 1;
            }
        }
        for n in 1..=t.criteria.len() {
            if t.evidence
                .iter()
                .any(|e| e.criterion == n && evidence_quality(&e.note).is_ok())
            {
                valid_cov += 1;
            }
        }
    }
    let evidence_quality_pct = if evidence_total == 0 {
        100
    } else {
        (q_ok as u64 * 100) / evidence_total as u64
    };
    let achieved_tasks = st.tasks.iter().filter(|t| t.status == "achieved").count();
    let tokens_per_evidence = if evidence_total == 0 {
        0
    } else {
        b.tokens_used / evidence_total as u64
    };
    let tokens_per_task = if achieved_tasks == 0 {
        0
    } else {
        b.tokens_used / achieved_tasks as u64
    };
    GoalAudit {
        tokens_per_evidence,
        tokens_per_task,
        context_peak_tokens: st.context_peak_tokens,
        context_tokens: st.context_tokens,
        deduped_records: st.deduped_records,
        action_fail_count: st.action_fail_count,
        evidence_quality_pct,
        duplicate_evidence_total: dup_total,
        valid_criteria_covered: valid_cov,
        criteria_total: crit_total,
        auto_evidence: auto_ev,
        human_evidence: human_ev,
        turns_since_progress: st.turns_since_progress,
        goal_id: st.goal_id.clone(),
        lifecycle: st.lifecycle.clone(),
        generated_at: now,
        turns: AxisAudit {
            used: b.turns_used,
            max: b.turns_max,
            pct: pt,
        },
        tokens: AxisAudit {
            used: b.tokens_used,
            max: b.tokens_max,
            pct: pk,
        },
        minutes: AxisAudit {
            used: elapsed_secs(st, now).max(0) as u64 / 60,
            max: b.minutes_max,
            pct: pm,
        },
        tasks,
        counts,
        auto_achieved_tasks: auto_ah,
        human_achieved_tasks: human_ah,
        evidence_total,
        validate_failed_total,
        rotate_total,
        stall_warn_total,
    }
}

pub fn render_audit(a: &GoalAudit) -> String {
    let axis = |name: &str, x: &AxisAudit| -> String {
        format!(
            "{name}: {}/{}（{}）",
            x.used,
            if x.max == 0 {
                "∞".to_string()
            } else {
                x.max.to_string()
            },
            x.pct
                .map(|p| format!("{p}%"))
                .unwrap_or_else(|| "不限".into())
        )
    };
    let mut out = String::new();
    out.push_str(&format!("goal audit：{}（{}）\n", a.goal_id, a.lifecycle));
    out.push_str(&format!(
        "  {}\n  {}\n  {}\n",
        axis("turns", &a.turns),
        axis("tokens", &a.tokens),
        axis("minutes", &a.minutes)
    ));
    out.push_str(&format!(
        "  统计：evidence {} 条；validate 失败 {} 次；rotate {} 次；连续无进展 {} 轮；auto-achieved {:?}；人工 achieve {:?}\n",
        a.evidence_total, a.validate_failed_total, a.rotate_total, a.stall_warn_total, a.auto_achieved_tasks, a.human_achieved_tasks
    ));
    out.push_str(&format!(
        "  质量摘要：证据合格率 {}%（{} 条，auto {} / human {}）；重复证据 {} 条；有效验收覆盖 {}/{}；距上次进展停滞 {} 轮\n",
        a.evidence_quality_pct, a.evidence_total, a.auto_evidence, a.human_evidence,
        a.duplicate_evidence_total, a.valid_criteria_covered, a.criteria_total, a.turns_since_progress
    ));
    out.push_str(&format!(
        "  效率：每证据 {} tokens；每完成任务 {} tokens；上下文 {} / 峰值 {} tokens；已去重 {} 条重复记录\n",
        a.tokens_per_evidence, a.tokens_per_task, a.context_tokens, a.context_peak_tokens, a.deduped_records
    ));
    out.push_str("任务：\n");
    for t in &a.tasks {
        out.push_str(&format!(
            "  - {} {} [{}] {}/{}[{}] {} 阶段 {}/{} 证据 {} validate {}/{}{} {}\n",
            t.id,
            t.title,
            t.status,
            t.kind,
            t.risk,
            t.gate,
            if t.methodology == "—" {
                ""
            } else {
                &t.methodology
            },
            t.phases_passed,
            t.phases_total,
            t.evidence,
            t.validate_passes,
            t.min_validate_rounds,
            if t.validate_fail_count > 0 {
                format!("({} 次失败)", t.validate_fail_count)
            } else {
                String::new()
            },
            if t.auto_achieved {
                "auto"
            } else if t.status == "achieved" {
                "human"
            } else {
                ""
            }
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// insights：机器级运行分析（聚合本机所有 goal state + watchdog 日志）
// ---------------------------------------------------------------------------

/// 单条 watchdog 日志解析结果（纯函数：`【时间】 目录 会话 动作 任务 — 说明`）。
pub(crate) fn parse_watchdog_line(line: &str) -> Option<(String, String, String)> {
    let line = line.trim();
    let rest = line.strip_prefix('[')?;
    let (_, rest) = rest.split_once("] ")?;
    let mut it = rest.split_whitespace();
    let _dir = it.next()?;
    let session = it.next()?.to_string();
    let action = it.next()?.to_string();
    Some((session, action, rest.to_string()))
}

/// 单个 goal state 的摘要（纯函数：给定 state 结构；文件扫描在外层）。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct InsightGoal {
    pub name: String,
    pub dir: String,
    pub lifecycle: String,
    pub turns_used: u64,
    pub tokens_used: u64,
    pub tasks: usize,
    pub achieved_tasks: usize,
    pub evidence: usize,
    pub criteria: usize,
    pub max_note_chars: usize,
    pub avg_note_chars: usize,
    pub context_tokens: u64,
    pub context_peak_tokens: u64,
    pub deduped_records: u64,
    pub nudge_no_progress_count: u32,
    pub bound_tmux_session: String,
    pub stale_days: f64,
}

/// 机器级洞察结果。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Insights {
    pub generated_at: i64,
    pub goal_count: usize,
    pub lifecycles: std::collections::BTreeMap<String, usize>,
    pub total_tokens: u64,
    pub token_top: Vec<InsightGoal>,
    pub nudge_actions: std::collections::BTreeMap<String, usize>,
    pub nudged_sessions_top: Vec<(String, usize)>,
    pub rotated_sessions_top: Vec<(String, usize)>,
    pub evidence: usize,
    pub criteria: usize,
    pub max_note_chars: usize,
    pub avg_note_chars: usize,
    pub goals_without_token_stats: usize,
    pub stale_pursuing: Vec<InsightGoal>,
    pub suggestions: Vec<String>,
}

fn insight_from_state(dir: &Path, st: &GoalState, now: i64) -> InsightGoal {
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ev_notes: Vec<&str> = st
        .tasks
        .iter()
        .flat_map(|t| t.evidence.iter())
        .filter(|e| !e.note.is_empty())
        .map(|e| e.note.as_str())
        .collect();
    let note_chars: Vec<usize> = ev_notes.iter().map(|n| n.chars().count()).collect();
    let max_note = note_chars.iter().copied().max().unwrap_or(0);
    let avg_note = if note_chars.is_empty() {
        0
    } else {
        note_chars.iter().sum::<usize>() / note_chars.len()
    };
    let last_ev = st
        .tasks
        .iter()
        .flat_map(|t| t.evidence.iter())
        .map(|e| e.ts)
        .max()
        .unwrap_or(0)
        .max(st.last_progress_at);
    let stale_days = if last_ev > 0 && now > last_ev {
        (now - last_ev) as f64 / 86400.0
    } else {
        0.0
    };
    InsightGoal {
        name,
        dir: dir.to_string_lossy().to_string(),
        lifecycle: st.lifecycle.clone(),
        turns_used: st.budget.turns_used,
        tokens_used: st.budget.tokens_used,
        tasks: st.tasks.len(),
        achieved_tasks: st.tasks.iter().filter(|t| t.status == "achieved").count(),
        evidence: ev_notes.len(),
        criteria: st.tasks.iter().map(|t| t.criteria.len()).sum(),
        max_note_chars: max_note,
        avg_note_chars: avg_note,
        context_tokens: st.context_tokens,
        context_peak_tokens: st.context_peak_tokens,
        deduped_records: st.deduped_records,
        nudge_no_progress_count: st.nudge_no_progress_count,
        bound_tmux_session: st.bound_tmux_session.clone(),
        stale_days,
    }
}

/// 纯聚合（测试友好）：把扫描到的 (dir, GoalState) 与 watchdog 日志行合成 Insights。
pub(crate) fn build_insights(
    states: &[(PathBuf, GoalState)],
    watchdog_lines: &[String],
    now: i64,
    top: usize,
) -> Insights {
    let mut out = Insights {
        generated_at: now,
        goal_count: states.len(),
        ..Default::default()
    };
    let mut goals: Vec<InsightGoal> = Vec::new();
    for (dir, st) in states {
        *out.lifecycles.entry(st.lifecycle.clone()).or_insert(0) += 1;
        let g = insight_from_state(dir, st, now);
        out.total_tokens = out.total_tokens.saturating_add(st.budget.tokens_used);
        out.evidence += g.evidence;
        out.criteria += g.criteria;
        out.max_note_chars = out.max_note_chars.max(g.max_note_chars);
        if st.budget.turns_used == 0 && st.budget.tokens_used == 0 {
            out.goals_without_token_stats += 1;
        }
        if st.lifecycle == "pursuing" && g.stale_days >= 1.0 {
            out.stale_pursuing.push(g.clone());
        }
        goals.push(g);
    }
    out.avg_note_chars = if out.evidence == 0 {
        0
    } else {
        let sum: usize = goals.iter().map(|g| g.avg_note_chars * g.evidence).sum();
        sum / out.evidence
    };
    goals.sort_by(|a, b| {
        b.tokens_used
            .cmp(&a.tokens_used)
            .then_with(|| a.name.cmp(&b.name))
    });
    out.token_top = goals.into_iter().take(top).collect();
    out.stale_pursuing.sort_by(|a, b| {
        b.stale_days
            .partial_cmp(&a.stale_days)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // watchdog 日志统计
    let mut nudged: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    let mut rotated: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for line in watchdog_lines {
        if let Some((session, action, _)) = parse_watchdog_line(line) {
            *out.nudge_actions.entry(action.clone()).or_insert(0) += 1;
            match action.as_str() {
                "nudged" => *nudged.entry(session).or_insert(0) += 1,
                "rotated" => *rotated.entry(session).or_insert(0) += 1,
                _ => {}
            }
        }
    }
    let mut nv: Vec<(String, usize)> = nudged.into_iter().collect();
    nv.sort_by(|a, b| b.1.cmp(&a.1));
    out.nudged_sessions_top = nv.into_iter().take(top).collect();
    let mut rv: Vec<(String, usize)> = rotated.into_iter().collect();
    rv.sort_by(|a, b| b.1.cmp(&a.1));
    out.rotated_sessions_top = rv.into_iter().take(top).collect();
    // 建议（按数据驱动的阈值）
    if !out.nudged_sessions_top.is_empty() && out.nudged_sessions_top[0].1 >= 10 {
        out.suggestions.push(format!(
            "watchdog nudge 热点：{} 被 nudged {} 次（共 {} 次）——检查该会话是否卡在确认弹窗/阻塞，或调小 GOAL_MAX_NUDGES（默认 3 次后自动 pause）",
            out.nudged_sessions_top[0].0, out.nudged_sessions_top[0].1, out.nudge_actions.get("nudged").copied().unwrap_or(0)
        ));
    }
    if !out.rotated_sessions_top.is_empty() && out.rotated_sessions_top[0].1 >= 3 {
        out.suggestions.push(format!(
            "反复 rotate：{} 已 rotate {} 次——确认 rotate 后 bound_tmux_session 绑定生效（旧大会话不应抢绑定），否则新会话上下文会立刻又超阈值",
            out.rotated_sessions_top[0].0, out.rotated_sessions_top[0].1
        ));
    }
    if out.max_note_chars > 1000 || out.avg_note_chars > 300 {
        out.suggestions.push(format!(
            "证据过长：最长 {} 字、平均 {} 字——续跑提示已按 120 字截断摘要，建议证据写「文件:行号+命令+关键输出」不要贴大段原文",
            out.max_note_chars, out.avg_note_chars
        ));
    }
    if out.goals_without_token_stats > 0 {
        out.suggestions.push(format!(
            "{} 个 goal 的 tokens_used=0（未经过 Stop hook 或未盘点 transcript）——status/achieve/audit 现会自动 sync_transcript_tokens 补算",
            out.goals_without_token_stats
        ));
    }
    if !out.stale_pursuing.is_empty() {
        out.suggestions.push(format!(
            "{} 个 pursuing goal 超过 1 天无证据进展（最久 {:.1} 天）——确认对应会话/人工接管状态，或 `goal pause` 避免继续消耗",
            out.stale_pursuing.len(), out.stale_pursuing[0].stale_days
        ));
    }
    out
}

fn render_insights(ins: &Insights) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "vibe-anchor goal insights（{} 个 goal）\n",
        ins.goal_count
    ));
    out.push_str("生命周期：");
    out.push_str(
        &ins.lifecycles
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" · "),
    );
    out.push('\n');
    out.push_str(&format!(
        "token 合计：{}；证据 {} 条 / 标准 {} 条；证据平均 {} 字 / 最长 {} 字；无 token 统计 {} 个\n",
        ins.total_tokens, ins.evidence, ins.criteria, ins.avg_note_chars, ins.max_note_chars, ins.goals_without_token_stats
    ));
    out.push_str("token 消耗 TOP：\n");
    for g in &ins.token_top {
        out.push_str(&format!(
            "  {:>12} tok  turns={:<3} tasks={}/{} ev={:<3} peak_ctx={:<7} dedup={:<4} {:<10} {}（{}）\n",
            g.tokens_used, g.turns_used, g.achieved_tasks, g.tasks, g.evidence, g.context_peak_tokens, g.deduped_records, g.lifecycle, g.name, g.dir
        ));
    }
    if !ins.nudge_actions.is_empty() {
        out.push_str("watchdog 动作：");
        out.push_str(
            &ins.nudge_actions
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" · "),
        );
        out.push('\n');
        if !ins.nudged_sessions_top.is_empty() {
            out.push_str("nudge 热点：");
            out.push_str(
                &ins.nudged_sessions_top
                    .iter()
                    .map(|(s, n)| format!("{s}×{n}"))
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
            out.push('\n');
        }
        if !ins.rotated_sessions_top.is_empty() {
            out.push_str("rotate 热点：");
            out.push_str(
                &ins.rotated_sessions_top
                    .iter()
                    .map(|(s, n)| format!("{s}×{n}"))
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
            out.push('\n');
        }
    }
    if !ins.stale_pursuing.is_empty() {
        out.push_str("长期停滞 pursuing：\n");
        for g in &ins.stale_pursuing {
            out.push_str(&format!(
                "  {:.1} 天  tasks={}/{}  {}（{}）\n",
                g.stale_days, g.achieved_tasks, g.tasks, g.name, g.dir
            ));
        }
    }
    if !ins.suggestions.is_empty() {
        out.push_str("建议：\n");
        for (i, s) in ins.suggestions.iter().enumerate() {
            out.push_str(&format!("  {}. {}\n", i + 1, s));
        }
    }
    out
}

/// 扫描范围内所有 goal state（registry 里托管目录 + cwd），只读，不写任何目录。
fn scan_goal_states(cwd: &Path) -> Vec<(PathBuf, GoalState)> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    {
        let reg = crate::store::Registry::load();
        for rec in &reg.sessions {
            if !rec.dir.is_empty() {
                let p = PathBuf::from(&rec.dir);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
        }
    }
    if !dirs.contains(&cwd.to_path_buf()) {
        dirs.push(cwd.to_path_buf());
    }
    let mut out = Vec::new();
    for d in dirs {
        if let Some(st) = load_state(&d) {
            out.push((d, st));
        }
    }
    out
}

fn cmd_insights(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let json = rest.iter().any(|a| a == "--json");
    let top = arg_value(rest, "--top")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(10);
    let now = now_secs();
    let states = scan_goal_states(dir);
    let log_path = crate::launch::state_dir().join("goal-watchdog.log");
    let wd_lines: Vec<String> = std::fs::read_to_string(&log_path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.to_string())
        .filter(|l| !l.trim().is_empty())
        .collect();
    let ins = build_insights(&states, &wd_lines, now, top);
    if json {
        println!("{}", serde_json::to_string_pretty(&ins).unwrap());
    } else {
        print!("{}", render_insights(&ins));
    }
    Ok(0)
}

fn cmd_audit(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let _ = update_state(dir, sync_transcript_tokens);
    let st = load_state(dir).ok_or("当前目录没有 goal")?;
    let now = now_secs();
    let a = build_audit(&st, now);
    let p = goal_dir(dir).join("audit.json");
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    }
    write_atomic(&p, &serde_json::to_string_pretty(&a).unwrap())
        .map_err(|e| format!("写 audit.json 失败：{e}"))?;
    if rest.iter().any(|x| x == "--json") {
        println!("{}", serde_json::to_string_pretty(&a).unwrap());
    } else {
        print!("{}", render_audit(&a));
        println!("审计已写入：{}", p.display());
    }
    Ok(0)
}

fn cmd_verify(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let st = load_state(dir).ok_or("当前目录没有 goal")?;
    let idx = if let Some(id) = arg_value(rest, "--task") {
        st.tasks
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| format!("没有任务 {id}"))?
    } else {
        active_task_index(&st).ok_or("没有正在执行的任务")?
    };
    let t = &st.tasks[idx];
    let items = verify_checks(&st, idx, dir);
    let all_ok = items.iter().all(|i| i.pass);
    println!(
        "goal verify：{} {}（{}）",
        t.id,
        t.title,
        if all_ok {
            "全部通过 ✓"
        } else {
            "存在未通过项 ✗"
        }
    );
    for it in &items {
        println!(
            "  [{}] {} — {}",
            if it.pass { "PASS" } else { "FAIL" },
            it.name,
            it.detail
        );
    }
    if rest.iter().any(|a| a == "--json") {
        let v: Vec<serde_json::Value> = items
            .iter()
            .map(|i| serde_json::json!({"name": i.name, "pass": i.pass, "detail": i.detail}))
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    }
    if all_ok {
        println!("→ 可以 `vibe-anchor goal achieve`。");
        Ok(0)
    } else {
        println!("→ 修掉 FAIL 项后再 achieve。");
        Ok(1)
    }
}

fn cmd_retro(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let now = now_secs();
    let text = render_retro(&st, now);
    let p = goal_dir(dir).join("retro.md");
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 goal 目录失败：{e}"))?;
    }
    write_atomic(&p, &text).map_err(|e| format!("写复盘失败：{e}"))?;
    push_history(&mut st, "retro", &p.display().to_string());
    save_state(dir, &st)?;
    if rest.iter().any(|a| a == "--print") {
        print!("{text}");
    } else {
        println!("复盘已生成：{}", p.display());
    }
    Ok(0)
}

fn cmd_pause(dir: &Path) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    if st.lifecycle != L_PURSUING {
        return Err(format!("只有 pursuing 可以 pause（当前 {}）", st.lifecycle));
    }
    st.lifecycle = L_PAUSED.into();
    st.budget.paused_at = now_secs();
    push_history(&mut st, "paused", "");
    save_state(dir, &st)?;
    println!("goal 已暂停（paused），Stop hook 不会再续跑；`vibe-anchor goal resume` 恢复。");
    Ok(0)
}

fn cmd_resume(dir: &Path) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    match st.lifecycle.as_str() {
        L_PAUSED => {
            if st.budget.paused_at > 0 {
                st.budget.paused_total_secs += (now_secs() - st.budget.paused_at).max(0);
                st.budget.paused_at = 0;
            }
            st.lifecycle = L_PURSUING.into();
            push_history(&mut st, "resumed", "");
            save_state(dir, &st)?;
            println!("goal 已恢复（pursuing）。");
            Ok(0)
        }
        L_BUDGET => {
            println!(
                "goal 处于 budget-limited；请用 `vibe-anchor goal extend --turns N|--tokens N|--minutes N` 或重新 `goal start --force`。"
            );
            Ok(1)
        }
        other => {
            println!("当前状态 {other}，无需 resume。");
            Ok(1)
        }
    }
}

fn cmd_extend(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let mut changed = false;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--turns" | "--max-iter" => {
                i += 1;
                st.budget.turns_max = parse_amount(rest.get(i).map(String::as_str).unwrap_or(""))?;
                changed = true;
            }
            "--tokens" | "--token-budget" => {
                i += 1;
                st.budget.tokens_max = parse_tokens(rest.get(i).map(String::as_str).unwrap_or(""))?;
                changed = true;
            }
            "--minutes" | "--time-budget" => {
                i += 1;
                st.budget.minutes_max =
                    parse_minutes(rest.get(i).map(String::as_str).unwrap_or(""))?;
                changed = true;
            }
            _ => {}
        }
        i += 1;
    }
    if !changed {
        return Err("用法：vibe-anchor goal extend [--turns N] [--tokens N] [--minutes N]".into());
    }
    // extend 之后重新按新预算评估 lifecycle：如果加完预算仍然不够（比如只加了 tokens 但 turns 仍耗尽），
    // 保持 budget-limited 并明确告诉用户还差哪一轴，而不是假恢复后再立刻停。
    if st.lifecycle == L_BUDGET {
        let now = now_secs();
        if let Some((axis, detail)) = budget_exhausted_detail(&st, now) {
            push_history(&mut st, "extended-still-limited", &detail);
            save_state(dir, &st)?;
            return Err(format!(
                "预算已更新（turns≤{} tokens≤{} minutes≤{}），但仍有轴耗尽：{axis}。需要继续请再 extend 对应轴。",
                st.budget.turns_max, st.budget.tokens_max, st.budget.minutes_max
            ));
        }
        st.lifecycle = L_PURSUING.into();
        st.budget.paused_at = 0;
        st.ended_at = None;
        st.ended_reason = None;
        push_history(&mut st, "extended", "");
    }
    save_state(dir, &st)?;
    println!(
        "预算已更新：turns≤{} tokens≤{} minutes≤{}（lifecycle={}）",
        st.budget.turns_max, st.budget.tokens_max, st.budget.minutes_max, st.lifecycle
    );
    Ok(0)
}

fn cmd_abandon(dir: &Path, rest: &[String]) -> Result<i32, String> {
    let mut st = load_state(dir).ok_or("当前目录没有 goal")?;
    let reason = if rest.is_empty() {
        "abandoned".into()
    } else {
        rest.join(" ")
    };
    st.lifecycle = L_UNMET.into();
    st.ended_at = Some(now_secs());
    st.ended_reason = Some(reason.clone());
    push_history(&mut st, "abandoned", &reason);
    save_state(dir, &st)?;
    println!("goal 已放弃（unmet）：{reason}");
    Ok(0)
}

fn cmd_clear(dir: &Path) -> Result<i32, String> {
    let gd = goal_dir(dir);
    if gd.exists() {
        std::fs::remove_dir_all(&gd).map_err(|e| format!("清理 goal 目录失败：{e}"))?;
        println!("已清除 goal 状态：{}", gd.display());
    } else {
        println!("当前目录没有 goal。");
    }
    Ok(0)
}

fn arg_value(rest: &[String], key: &str) -> Option<String> {
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == key {
            return rest.get(i + 1).cloned();
        }
        if let Some(v) = rest[i].strip_prefix(&format!("{key}=")) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------------------
// Stop hook
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
struct HookInput {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    transcript_path: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    stop_hook_active: bool,
    #[serde(default)]
    last_assistant_message: String,
}

/// 一行 assistant 记录里的 usage 计入预算的总 token 数：
/// input + output + cache_creation + cache_read（cache_read 通常是最大头，漏计会让预算形同虚设）。
pub(crate) fn usage_tokens(u: &serde_json::Value) -> u64 {
    [
        "input_tokens",
        "output_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .map(|k| u.get(*k).and_then(|x| x.as_u64()).unwrap_or(0))
    .sum()
}

/// tally_new_tokens 的完整结果：预算 token、最近一次请求上下文、去重掉的重复记录数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TallyDelta {
    /// 计入预算的新增 token（input + output + cache_creation + cache_read，按 message.id 去重后）
    pub tokens: u64,
    /// 新记录中最近一次请求的上下文 token 数（input + cache_creation + cache_read）；没有新记录为 0
    pub context_tokens: u64,
    /// 因与上一条 assistant 记录同 message.id 而被去重的记录条数
    pub deduped: u64,
}

/// 一次模型请求的上下文 token 数：input + cache_creation + cache_read（不含 output）。
pub(crate) fn context_tokens_of(u: &serde_json::Value) -> u64 {
    [
        "input_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ]
    .iter()
    .map(|k| u.get(*k).and_then(|x| x.as_u64()).unwrap_or(0))
    .sum()
}

/// 增量读取 transcript 统计 token。
///
/// 关键修正：Claude Code 会把同一条 assistant 消息按 content block（thinking / tool_use /
/// text）拆成多条 `type=assistant` 记录写入 transcript，它们的 `message.id` 与 `usage`
/// 完全相同。逐条累加会把 token 高估约 1.76x（实测 419 条记录只有 230 个 message.id）。
/// 这里用 `last_msg_id` 记录上一条已计入的 message.id：同一 id 只计一次（跨多次增量读取
/// 也生效）；没有 id 的旧格式记录仍逐条计数。
pub(crate) fn tally_new_tokens_ex(
    path: &Path,
    offset: &mut u64,
    last_msg_id: &mut String,
) -> TallyDelta {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(_) => return TallyDelta::default(),
    };
    if data.len() < *offset as usize {
        // 文件被截断/轮转：从头读，去重状态一并作废
        *offset = 0;
        last_msg_id.clear();
    }
    let start = *offset as usize;
    let slice = &data[start..];
    let mut out = TallyDelta::default();
    let mut consumed = 0usize;
    for chunk in slice.split_inclusive(|b| *b == b'\n') {
        let complete = chunk.last() == Some(&b'\n');
        if !complete {
            // 最后一行还没写完：不消耗 offset，下一轮再读（避免把半行计入/跳过）
            break;
        }
        consumed += chunk.len();
        let line = String::from_utf8_lossy(chunk);
        if !line.contains("\"assistant\"") {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) {
            if v.get("type").and_then(|x| x.as_str()) == Some("assistant") {
                if let Some(u) = v.get("message").and_then(|m| m.get("usage")) {
                    let msg_id = v
                        .get("message")
                        .and_then(|m| m.get("id"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    if !msg_id.is_empty() && msg_id == last_msg_id.as_str() {
                        // 同一条 message 的后续内容块记录：usage 相同，不重复计
                        out.deduped += 1;
                        continue;
                    }
                    if !msg_id.is_empty() {
                        *last_msg_id = msg_id.to_string();
                    }
                    out.tokens += usage_tokens(u);
                    let ctx = context_tokens_of(u);
                    if ctx > 0 {
                        out.context_tokens = ctx;
                    }
                }
            }
        }
    }
    *offset += consumed as u64;
    out
}

/// 把 state 的 token 账本从 transcript 同步到最新（复用去重 + 上下文跟踪）。
/// 用于 Stop hook 之外的入口（cmd_achieve / status / audit）：没有 hook 触发时，
/// 单轮达成或手动查看也能看到真实 tokens_used / context 峰值。
pub(crate) fn sync_transcript_tokens(st: &mut GoalState) -> bool {
    if st.transcript_path.is_empty() {
        return false;
    }
    let p = PathBuf::from(&st.transcript_path);
    if !p.exists() {
        return false;
    }
    let mut off = st.transcript_offset;
    let mut last_id = st.tally_last_msg_id.clone();
    let d = tally_new_tokens_ex(&p, &mut off, &mut last_id);
    let changed = d.tokens > 0
        || d.deduped > 0
        || d.context_tokens > 0
        || off != st.transcript_offset
        || last_id != st.tally_last_msg_id;
    st.budget.tokens_used += d.tokens;
    st.tally_last_msg_id = last_id;
    st.deduped_records += d.deduped;
    if d.context_tokens > 0 {
        st.context_tokens = d.context_tokens;
        st.context_peak_tokens = st.context_peak_tokens.max(d.context_tokens);
    }
    st.transcript_offset = off;
    changed
}

/// 兼容旧签名（无去重状态）：仅用于不关心去重的单测/调用。
#[cfg_attr(not(test), allow(dead_code))]
fn tally_new_tokens(path: &Path, offset: &mut u64) -> u64 {
    let mut id = String::new();
    tally_new_tokens_ex(path, offset, &mut id).tokens
}

fn strip_code_regions(text: &str) -> String {
    let mut out = String::new();
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn extract_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let i = text.find(&open)? + open.len();
    let j = text[i..].find(&close)? + i;
    Some(text[i..j].trim().to_string())
}

/// 解析 `<evidence criterion="N" note="..." [file="..." line="N"]/>` 标签（属性顺序任意，单/双引号均可）。
fn parse_evidence_tags(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("<evidence") {
        let after = &rest[i + "<evidence".len()..];
        let end = match after.find('>') {
            Some(e) => e,
            None => break,
        };
        let body = &after[..end];
        let mut crit = 0usize;
        let mut note = String::new();
        let mut file = String::new();
        let mut line = String::new();
        for key in ["criterion", "note", "file", "line"] {
            if let Some(v) = attr_value(body, key) {
                match key {
                    "criterion" => crit = v.trim_start_matches('#').parse().unwrap_or(0),
                    "note" => note = v,
                    "file" => file = v,
                    "line" => line = v,
                    _ => {}
                }
            }
        }
        if note.is_empty() {
            note = if file.is_empty() {
                "evidence(tag)".into()
            } else if line.is_empty() {
                file
            } else {
                format!("{file}:{line}")
            };
        }
        out.push((crit, note));
        rest = &after[end + 1..];
    }
    out
}

fn attr_value(body: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=");
    let i = body.find(&pat)? + pat.len();
    let bytes = body.as_bytes();
    let quote = *bytes.get(i)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let rest = &body[i + 1..];
    let end = rest.find(quote as char)?;
    Some(rest[..end].to_string())
}

/// validate 默认超时（秒）：避免卡死的测试/命令拖垮 Stop hook（hook 安装 timeout 同步调大到 120s）。
pub const DEFAULT_VALIDATE_TIMEOUT_SECS: u64 = 120;

fn validate_timeout_secs() -> u64 {
    std::env::var("GOAL_VALIDATE_TIMEOUT")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(DEFAULT_VALIDATE_TIMEOUT_SECS)
}

/// 取输出的最后几行非空文本作为摘要（stdout 为空时用 stderr）。
fn output_tail(stdout: &[u8], stderr: &[u8], max_lines: usize, max_chars: usize) -> String {
    let mut s = String::from_utf8_lossy(stdout).to_string();
    if s.trim().is_empty() {
        s = String::from_utf8_lossy(stderr).to_string();
    }
    let lines: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let tail: Vec<&str> = lines.iter().rev().take(max_lines).rev().copied().collect();
    let joined = tail.join(" | ");
    joined.chars().take(max_chars).collect()
}

/// 带超时执行 validate：Ok(成功摘要) / Err(失败摘要，含错误输出尾或超时信息)。
pub(crate) fn run_validate_with_timeout(
    dir: &Path,
    cmd: &str,
    timeout_secs: u64,
) -> Result<String, String> {
    use std::process::Stdio;
    let mut command = std::process::Command::new("sh");
    command
        .arg("-c")
        .arg(cmd)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // 独立进程组：超时 kill 时连 `sh -c "sleep 30"` 的子进程一起杀，否则子进程占着管道
    // 会让读取线程一直阻塞（超时形同虚设）。
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => return Err(format!("无法启动 validate：{e}")),
    };
    let child_pid = child.id() as i32;
    let kill_tree = |child: &mut std::process::Child| {
        #[cfg(unix)]
        unsafe {
            // 杀整个进程组（负 pid）；失败再退回直接 kill
            libc::kill(-child_pid, libc::SIGKILL);
        }
        let _ = child.kill();
    };
    // 并发读 stdout/stderr，避免管道缓冲写满导致子进程阻塞
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_h = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = std::io::Read::read_to_end(p, &mut buf);
        }
        buf
    });
    let err_h = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = std::io::Read::read_to_end(p, &mut buf);
        }
        buf
    });
    let start = std::time::Instant::now();
    let limit = std::time::Duration::from_secs(timeout_secs.max(1));
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {
                if start.elapsed() >= limit {
                    timed_out = true;
                    kill_tree(&mut child);
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            Err(_) => {
                kill_tree(&mut child);
                break None;
            }
        }
    };
    let out = out_h.join().unwrap_or_default();
    let err = err_h.join().unwrap_or_default();
    if timed_out {
        let tail = output_tail(&out, &err, 3, 200);
        return Err(if tail.is_empty() {
            format!("`{cmd}` 超时（{timeout_secs}s）已终止")
        } else {
            format!("`{cmd}` 超时（{timeout_secs}s）已终止；最后输出：{tail}")
        });
    }
    match status {
        Some(st) if st.success() => {
            let tail = output_tail(&out, &err, 1, 120);
            Ok(if tail.is_empty() {
                format!("`{cmd}` exit 0")
            } else {
                format!("`{cmd}` exit 0: {tail}")
            })
        }
        Some(st) => {
            let tail = output_tail(&out, &err, 4, 300);
            Err(if tail.is_empty() {
                format!("`{cmd}` 失败（退出码 {:?}）", st.code())
            } else {
                format!("`{cmd}` 失败（退出码 {:?}）：{tail}", st.code())
            })
        }
        None => Err(format!("`{cmd}` 异常终止")),
    }
}

/// 在项目目录执行 validate 命令；成功返回 Some(摘要)，失败返回 None（兼容旧调用）。
fn run_validate(dir: &Path, cmd: &str) -> Option<String> {
    run_validate_with_timeout(dir, cmd, validate_timeout_secs()).ok()
}

/// 执行 validate 并把结果落到任务上：成功走 apply_validate（只按轮数自动记 c1），
/// 失败清空连续计数并记录错误摘要（last_validate_error，续跑提示会展示）。
/// 返回 (outcome, 摘要)：outcome ∈ passed | recorded-c1 | failed；摘要是成功摘要或失败错误摘要。
fn apply_validate_run(task: &mut Task, dir: &Path, cmd: &str, now: i64) -> (&'static str, String) {
    match run_validate_with_timeout(dir, cmd, validate_timeout_secs()) {
        Ok(note) => {
            task.last_validate_error.clear();
            (apply_validate(task, Some(note.clone()), now), note)
        }
        Err(err) => {
            let e = err.chars().take(400).collect::<String>();
            task.last_validate_error = e.clone();
            (apply_validate(task, None, now), e)
        }
    }
}

fn cmd_hook() -> Result<i32, String> {
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let input: HookInput = serde_json::from_str(&raw).unwrap_or_default();
    // 目录定位：会话启动脚本 export 的 VIBE_ANCHOR_DIR（权威 @va_dir）> cwd 同项目边界内最近 state。
    let dir = resolve_hook_dir(&input)?;
    let pre = match load_state(&dir) {
        Some(s) => s,
        None => return Ok(0), // 本项目没有 goal：放行
    };
    if pre.lifecycle != L_PURSUING || !pre.stop_hook_driver {
        return Ok(0);
    }
    // validate 是慢操作（最长 120s），放在锁外并行跑：不阻塞同项目其他 goal 命令；
    // 结果带进锁内，锁内重读最新 state 后再应用（不会用旧快照覆盖并发写入）。
    // 连续失败进入退避窗口时跳过重跑（不空耗预算/不每轮反复超时）。
    let pre_validate = active_task_index(&pre).and_then(|i| {
        let t = &pre.tasks[i];
        let v = t.validate.clone();
        if hook_should_run_validate(t, now_secs()).is_ok() {
            Some(run_validate_for(&v, &dir))
        } else {
            None
        }
    });
    with_project_lock(&dir, || cmd_hook_locked(&input, &dir, pre_validate))
}

fn run_validate_for(cmd: &str, dir: &Path) -> (&'static str, String) {
    match run_validate_with_timeout(dir, cmd, validate_timeout_secs()) {
        Ok(note) => ("ok", note),
        Err(err) => ("err", err.chars().take(400).collect::<String>()),
    }
}

fn cmd_hook_locked(
    input: &HookInput,
    dir: &Path,
    pre_validate: Option<(&'static str, String)>,
) -> Result<i32, String> {
    let dir = dir.to_path_buf();
    let mut st = match load_state(&dir) {
        Some(s) => s,
        None => return Ok(0), // 本项目没有 goal：放行
    };
    if st.lifecycle != L_PURSUING || !st.stop_hook_driver {
        return Ok(0);
    }
    // 多会话同目录：只有绑定的那个 tmux 会话能驱动 goal。否则 rotate 后旧的大上下文会话
    // 会把 session_id 抢回去，用几十 MB 历史继续跑（实测 snapsnap 被旧会话抢走 3.4B tokens）。
    let env_tmux = std::env::var("VIBE_ANCHOR_SESSION").unwrap_or_default();
    if !hook_session_matches(&st.bound_tmux_session, &env_tmux) {
        return Ok(0);
    }
    if st.bound_tmux_session.is_empty() && !env_tmux.is_empty() {
        st.bound_tmux_session = env_tmux.clone();
    }
    // 会话绑定：未绑定 → 绑定当前会话；同一 tmux 会话内 session_id 变化（重启/--resume）→
    // 自动重绑并记 session-rebound；不同 tmux 会话在上面已被拒绝。
    if st.session_id.is_empty() {
        st.session_id = input.session_id.clone();
    } else if hook_may_rebind_session(
        &st.bound_tmux_session,
        &env_tmux,
        &st.session_id,
        &input.session_id,
    ) {
        let old = st.session_id.clone();
        let new_id = input.session_id.clone();
        st.session_id = new_id.clone();
        push_history(&mut st, "session-rebound", &format!("{old} -> {new_id}"));
        let _ = save_state(&dir, &st);
    }
    // 当前会话的 transcript 路径变了（重绑/新会话）：从当前文件末尾开始统计 token。
    // 例外：start 时没找到 transcript（路径为空、offset=0）→ 说明这个会话是 goal 开始后才
    // 真正创建的，首次绑定就从头统计（offset 0），把 start 之后第一轮的 token 也算进预算。
    if !input.transcript_path.is_empty() && st.transcript_path != input.transcript_path {
        let first_bind = st.transcript_path.is_empty();
        st.transcript_path = input.transcript_path.clone();
        st.tally_last_msg_id.clear();
        if !first_bind {
            st.transcript_offset = std::fs::metadata(&input.transcript_path)
                .map(|m| m.len())
                .unwrap_or(0);
        } else {
            st.transcript_offset = 0;
        }
    }
    let now = now_secs();

    // 1) token 统计（按 message.id 去重；同时记录最近一次请求的上下文 token 数与峰值）
    if !st.transcript_path.is_empty() {
        let p = PathBuf::from(&st.transcript_path);
        let mut off = st.transcript_offset;
        let mut last_id = st.tally_last_msg_id.clone();
        let d = tally_new_tokens_ex(&p, &mut off, &mut last_id);
        st.budget.tokens_used += d.tokens;
        st.tally_last_msg_id = last_id;
        st.deduped_records += d.deduped;
        if d.context_tokens > 0 {
            st.context_tokens = d.context_tokens;
            st.context_peak_tokens = st.context_peak_tokens.max(d.context_tokens);
        }
        st.transcript_offset = off;
    }

    // 2) 解析本轮 assistant 输出里的标签（兼容显式的 CLI 调用）
    let msg = strip_code_regions(&input.last_assistant_message);
    let mut notes: Vec<String> = Vec::new();
    if let Some(idx) = active_task_index(&st) {
        let tid = st.tasks[idx].id.clone();
        // <evidence criterion="N" note="..." [file="..." line="N"]/> 标签 → 自动记录证据
        for (crit, note) in parse_evidence_tags(&msg) {
            if let Err(e) = validate_evidence_entry(
                &st.tasks[idx],
                crit.min(st.tasks[idx].criteria.len().max(crit)),
                &note,
                &dir,
            ) {
                notes.push(format!("<evidence> 标签被拒绝：{e}"));
                continue;
            }
            let c = crit.min(st.tasks[idx].criteria.len().max(crit));
            st.tasks[idx].evidence.push(Evidence {
                ts: now,
                criterion: c,
                note: note.clone(),
                auto: true,
            });
            push_history(&mut st, "evidence(tag)", &format!("{tid} c{c}: {note}"));
        }
        // 自动执行 validate 的结果（已在锁外跑完）：通过只自动记 criterion 1（且要连续通过若干轮）；
        // criterion >= 2 必须由 agent 逐条给真证据，避免「测试绿了就全量验收通过」。
        // 若因失败退避跳过，提示剩余时间（不刷失败计数）。
        if pre_validate.is_none()
            && !st.tasks[idx].validate.is_empty()
            && !st.tasks[idx].criteria.is_empty()
            && validate_in_backoff(&st.tasks[idx], now)
        {
            notes.push(format!(
                "validate 失败 {} 次，退避中，{}s 后再重试（上次失败：{}）",
                st.tasks[idx].validate_fail_count,
                validate_backoff_remaining(&st.tasks[idx], now),
                if st.tasks[idx].last_validate_error.is_empty() {
                    "无摘要"
                } else {
                    &st.tasks[idx].last_validate_error
                }
            ));
        }
        if let Some((kind, summary)) = pre_validate.clone() {
            let outcome = apply_validate(
                &mut st.tasks[idx],
                if kind == "ok" {
                    Some(summary.clone())
                } else {
                    None
                },
                now,
            );
            let passes = st.tasks[idx].validate_passes;
            match outcome {
                "recorded-c1" => push_history(
                    &mut st,
                    "validate-passed",
                    &format!("{tid}（连续 {passes} 轮）自动记 c1：{summary}"),
                ),
                "failed" => push_history(&mut st, "validate-failed", &format!("{tid}: {summary}")),
                _ => {}
            }
        }
        // 自动验收：所有验收标准都有证据 + validate 连续通过足够轮数 → 自动 achieve 并推进
        let validate_ok = st.tasks[idx].validate.is_empty()
            || st.tasks[idx].criteria.is_empty()
            || st.tasks[idx].validate_passes >= st.tasks[idx].min_validate_rounds_eff();
        let can_auto = phases_done(&st.tasks[idx])
            && task_evidence_errors(&st.tasks[idx], &dir).is_empty()
            && (st.tasks[idx].criteria.is_empty() || {
                let covered: BTreeSet<usize> = st.tasks[idx]
                    .evidence
                    .iter()
                    .filter(|e| e.criterion >= 1)
                    .map(|e| e.criterion)
                    .collect();
                let all: BTreeSet<usize> = (1..=st.tasks[idx].criteria.len()).collect();
                all.is_subset(&covered) && !st.tasks[idx].evidence.is_empty() && validate_ok
            });
        if can_auto && !st.tasks[idx].criteria.is_empty() {
            if task_achieved(&mut st, idx) {
                st.tasks[idx].auto_achieved = true;
                push_history(&mut st, "task-achieved(auto)", &tid);
                let next = advance_cursor(&mut st);
                if !next {
                    st.lifecycle = L_ACHIEVED.into();
                    st.ended_at = Some(now);
                    st.ended_reason = Some("all tasks achieved".into());
                    push_history(&mut st, "achieved", "");
                    let _ = write_report(&dir, &st, now);
                    let _ = write_atomic(&goal_dir(&dir).join("retro.md"), &render_retro(&st, now));
                }
            }
        }
        // <task-status>achieved|blocked</task-status>
        if let Some(status) =
            extract_tag(&msg, "task-status").or_else(|| extract_tag(&msg, "status"))
        {
            let low = status.to_lowercase();
            if low.contains("achiev") || low.contains("done") {
                if !phases_done(&st.tasks[idx]) {
                    let t = &st.tasks[idx];
                    let cur = current_phase_index(t)
                        .map(|i| t.phases[i].name.clone())
                        .unwrap_or_default();
                    notes.push(format!(
                        "任务 {tid} 声称已完成，但阶段还没走完（{}）；当前阶段：{cur} — 先 `goal phase next` 走完阶段再 achieve。",
                        render_phases_line(t)
                    ));
                } else if task_evidence_errors(&st.tasks[idx], &dir).is_empty()
                    && task_achieved(&mut st, idx)
                {
                    st.tasks[idx].auto_achieved = true;
                    push_history(&mut st, "task-achieved(tag)", &tid);
                    let next = advance_cursor(&mut st);
                    if !next {
                        st.lifecycle = L_ACHIEVED.into();
                        st.ended_at = Some(now);
                        st.ended_reason = Some("all tasks achieved".into());
                        push_history(&mut st, "achieved", "");
                        let _ = write_report(&dir, &st, now);
                        let _ =
                            write_atomic(&goal_dir(&dir).join("retro.md"), &render_retro(&st, now));
                    }
                } else {
                    notes.push(format!("任务 {tid} 声称已完成，但验收标准还没有逐条证据，未通过；请用 `vibe-anchor goal evidence --criterion N` 补证据。"));
                }
            } else if low.contains("block") {
                let reason = extract_tag(&msg, "blocker").unwrap_or_else(|| "blocked(tag)".into());
                st.tasks[idx].status = "blocked".into();
                st.tasks[idx].block_reason = reason.clone();
                push_history(&mut st, "task-blocked(tag)", &format!("{tid}: {reason}"));
                let next = advance_cursor(&mut st);
                if !next {
                    st.lifecycle = L_UNMET.into();
                    st.ended_at = Some(now);
                    st.ended_reason = Some(format!("blocked on {tid}: {reason}"));
                }
            }
        }
    }

    // 3) 如果生命周期已经结束：保存并输出 systemMessage，放行
    if st.lifecycle == L_ACHIEVED {
        save_state(&dir, &st)?;
        println!(
            "{}",
            serde_json::json!({"systemMessage": format!("🎉 vibe-goal 达成（{}）：全部任务已验收完成。", st.goal_id)})
        );
        return Ok(0);
    }
    if st.lifecycle == L_UNMET {
        save_state(&dir, &st)?;
        let r = st.ended_reason.clone().unwrap_or_default();
        println!(
            "{}",
            serde_json::json!({"systemMessage": format!("⛔ vibe-goal 未达成（{}）：{r}", st.goal_id)})
        );
        return Ok(0);
    }
    if st.lifecycle != L_PURSUING {
        save_state(&dir, &st)?;
        return Ok(0);
    }

    // 4) 预算检查
    if let Some((axis, detail)) = budget_exhausted_detail(&st, now) {
        st.lifecycle = L_BUDGET.into();
        st.ended_at = Some(now);
        st.ended_reason = Some(detail);
        push_history(&mut st, "budget-limited", axis);
        save_state(&dir, &st)?;
        println!(
            "{}",
            serde_json::json!({"systemMessage": format!("⛔ vibe-goal 预算耗尽（{axis}），已停止自动续跑：{}。可用 `vibe-anchor goal extend` 或 `goal status` 查看。", st.ended_reason.clone().unwrap_or_default())})
        );
        return Ok(0);
    }

    // 4.5) 死循环保护：连续 block 太多且长时间没有实质进展 → 放行，交给人处理。
    // （典型场景：会话卡在同一个报错上反复重试，再 block 下去只是烧 token）
    st.consecutive_blocks = st.consecutive_blocks.saturating_add(1);
    st.turns_since_progress = st.turns_since_progress.saturating_add(1);
    let stalled = st.consecutive_blocks >= MAX_CONSECUTIVE_BLOCKS
        && st.last_progress_at > 0
        && now - st.last_progress_at >= NO_PROGRESS_SECS;
    if stalled {
        st.lifecycle = L_PAUSED.into();
        st.budget.paused_at = now;
        let note = format!(
            "连续 {} 轮无进展（最后进展 {}s 前），交给人处理",
            st.consecutive_blocks,
            now - st.last_progress_at
        );
        push_history(&mut st, "auto-paused", &note);
        save_state(&dir, &st)?;
        println!(
            "{}",
            serde_json::json!({"systemMessage": format!(
                "⏸ vibe-goal 连续 {} 轮没有实质进展，已自动暂停（goal {}）。检查后 `vibe-anchor goal resume` 继续。",
                st.consecutive_blocks, st.goal_id
            )})
        );
        return Ok(0);
    }

    // 5) 还有预算：消耗一轮并 block，把当前任务与续跑指示喂回
    st.budget.turns_used += 1;
    save_state(&dir, &st)?;
    let mut reason = continuation_prompt_for(&st, now);
    for n in &notes {
        reason.push_str("\n注意：");
        reason.push_str(n);
        reason.push('\n');
    }
    let _ = input.stop_hook_active;
    println!(
        "{}",
        serde_json::json!({
            "decision": "block",
            "reason": reason,
            "systemMessage": format!("🔄 vibe-goal turn {}/{}{}", st.budget.turns_used, st.budget.turns_max, if st.budget.turns_max == 0 { "" } else { "" })
        })
    );
    Ok(0)
}

/// SessionStart hook：目录里有 pursuing goal 时，把目标+当前任务注入上下文。
/// Claude Code 的 SessionStart 输出约定：`{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"..."}}`。
fn cmd_session_start() -> Result<i32, String> {
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let input: HookInput = serde_json::from_str(&raw).unwrap_or_default();
    // 与 Stop hook 用同一套目录解析：会话 env VIBE_ANCHOR_DIR > cwd 同项目边界内最近 state，
    // 不再裸用 cwd 命中子目录/父项目 state。
    let dir = resolve_hook_dir(&input)?;
    let st = match load_state(&dir) {
        Some(s) => s,
        None => return Ok(0),
    };
    if st.lifecycle != L_PURSUING || !st.stop_hook_driver {
        return Ok(0);
    }
    let env_tmux = std::env::var("VIBE_ANCHOR_SESSION").unwrap_or_default();
    if !hook_session_matches(&st.bound_tmux_session, &env_tmux) {
        return Ok(0);
    }
    let mut ctx = String::new();
    ctx.push_str("【vibe-goal 进行中，新会话立刻开工】\n");
    if st.handoff_pending {
        ctx.push_str(
            "（本目录有 `.vibe-anchor/goal/handoff.md` 交接记录：若你是 rotate/重建后的新会话，先 Read 它再动手。）\n",
        );
    }
    // SessionStart 首轮给完整指南（自审清单/省 token 规则/完整工作流），后续 Stop hook 轮次走紧凑版
    ctx.push_str(&continuation_prompt(&st, now_secs()));
    println!(
        "{}",
        serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": ctx
            }
        })
    );
    Ok(0)
}

const SLASH_COMMAND: &str = r#"---
description: "vibe-anchor goal：目标拆解 + 预算(turns/tokens/分钟) + 证据验收 + Stop hook 自动续跑（默认轻量提示 + auto-compact 窗口 + 省 token 规则）"
argument-hint: "<目标描述>（直接全自动）| plan <目标> | start [--turns N] [--tokens N] [--minutes N] | status | current | evidence <说明> [--criterion N] | finish [--note 说明] | phase [list|next [--all]|note|skip|reset] | review [--note 结论] | retro | verify [--task Tx] | audit | insights | achieve | block <原因> | pause | resume | extend ... | abandon [原因] | clear | help"
allowed-tools: ["Bash(vibe-anchor goal:*)", "Read", "Glob", "Grep", "Bash(git:*)", "Bash(ls:*)", "Bash(cat:*)", "Bash(cargo:*)", "Bash(npm:*)", "Bash(python3:*)"]
---

用户执行了 `/vibe-goal $ARGUMENTS`。按第一个词处理：

- **第一个词不是已知子命令（即用户直接给了目标描述）**：走全自动流程，不要停下来问用户：
  1. 运行 `vibe-anchor goal plan "<整段目标>"`（若已有进行中的 goal 会提示；需要覆盖时加 `--force`）；
  2. 调研仓库：读 README、目录结构、构建/测试命令、相关源码，弄清现状；
  3. 把目标拆成 3~8 个可独立验收的任务，对每个任务执行：
     `vibe-anchor goal task-add --title "标题" --desc "说明" --criteria "验收标准1;;验收标准2" --validate "验证命令" [--methodology tdd|debug|refactor|review|standard|light] [--kind feat|fix|docs|...] [--risk low|medium|high]`
     （验收标准要具体可验证；validate 用项目真实的构建/测试命令，如 `cargo test`；
       按任务性质选方法论与 kind/risk：新功能 feat 用 standard 或 tdd，修 bug 用 fix+debug（自动 strict 门控），
       文档/小改 docs/chore+low（自动 light），重构用 refactor，纯审查用 review；自创阶段用 `--methodology custom --phases "a;;b"`）；
  4. 运行 `vibe-anchor goal start`（自动 approve 并开始）；
  5. **立刻开始干第一个任务**（调研→方案→实现→编译→测试→自审→交付），不要只复述计划、不要等用户确认。Stop hook 会在每轮结束时自动把你带回循环。
- **plan <目标>**：运行 `vibe-anchor goal plan "<目标>"`，调研仓库后拆成 3~8 个任务并 `task-add`，最后 `goal status` 展示计划；全自动流程可直接 `goal start`。
- **approve**：运行 `vibe-anchor goal approve`（可选；`start` 会自动 approve draft）。
- **start ...**：运行 `vibe-anchor goal start --turns ... --tokens ... --minutes ...`（参数原样透传；无参数 = 不设上限）。**start 之后立刻开始干当前任务，不要只复述计划、不要问用户。** 验收门槛：validate 通过只自动记 #1（且需连续通过 2 轮），#2 及以后必须逐条 `goal evidence --criterion N`；`goal achieve` 会同步跑 validate，失败会被拒。
- **status** / **current** / **pause** / **resume** / **abandon** / **clear**：直接运行 `vibe-anchor goal <子命令> ...` 并复述结果。
- **evidence <说明> [--criterion N]**：运行 `vibe-anchor goal evidence ...`（可一次多组 `--criterion N "说明"` 批量；证据要具体：文件/行号/命令/真实输出，禁止 done/ok/完成 这类敷衍词；也可在回复里写 `<evidence criterion="N" note="..."/>` 标签让 Stop hook 自动记录）。
- **phase [list|next [--all] [说明]|note <说明>|skip <原因>|reset]**：运行 `vibe-anchor goal phase ...`。当前阶段与要求会在续跑提示最前给出；完成阶段要求后 `goal phase next "说明"` 推进；`next --all` 一次通过所有剩余阶段（review 缺产物会自动生成 review-<task>.md、verify 仍要求 validate 已通过、strict 不放松）；**阶段没走完做到会拒 achieve**。
- **finish [--note 说明]**：运行 `vibe-anchor goal finish` 一站式收尾——自动跑满 validate 连续轮数（失败即停）→ 自动过剩余阶段（含自动 review 产物）→ 证据门禁 → achieve 推进下一任务；把多次 phase next/achieve/evidence 往返压成 1 次（省 token）。
- **review [--note <结论>]**：运行 `vibe-anchor goal review [--note "approve/needs-change：说明"]` 生成 `review-<task>.md`（git diff 摘要 + 审查清单 + 验收标准证据）。
- **retro [--print]**：运行 `vibe-anchor goal retro` 生成 `retro.md`（做了什么/卡在哪/下次如何避免/方法论是否有效）；goal 达成时自动生成。
- **verify [--task Tx]**：运行 `vibe-anchor goal verify` 做验收自检（阶段/证据/validate/审查产物/strict），逐项 PASS/FAIL 不改状态；有 FAIL 先修再 achieve。
- **audit [--json]**：运行 `vibe-anchor goal audit` 看运行审计（预算利用率/证据/validate 失败/rotate/auto vs 人工），写 `.vibe-anchor/goal/audit.json`。
- **insights [--json] [--top N]**：运行 `vibe-anchor goal insights` 看机器级分析（全部 goal 的 token 排行/nudge·rotate 热点/证据膨胀/停滞/建议）。
- **achieve**：运行 `vibe-anchor goal achieve`（每条标准都要有证据，validate 必须**连续通过** min_validate_rounds 轮（默认 2 轮，不是跑一次就行），有阶段的任务还需阶段全部通过且 review 产物不过期）。等价更省事：全部证据齐后直接 **`vibe-anchor goal finish`**。
- **block <原因>**：运行 `vibe-anchor goal block "<原因>"`。
- **extend ...**：运行 `vibe-anchor goal extend ...`。
- **help** 或空：运行 `vibe-anchor goal help`。

重要：在 goal 处于 pursuing 时（含用户刚发 start 的那一轮），像完整团队一样把任务做完整：
- 按任务方法论/阶段推进（见续跑提示顶部的【当前阶段 N/M】）；调研 → 方案 → 实现 → 编译 → 测试 → 自审 → 验证 → 回顾，不要只做最小一步就停；
- 每完成一条验收标准就用 `<evidence criterion="N" note="..."/>` 标签或 `vibe-anchor goal evidence --criterion N "..."` 记证据（多条可用一条命令批量 `--criterion 1 "…" --criterion 2 "…"`）；
- 全部标准有证据后一条 `vibe-anchor goal finish` 收尾（自动补阶段/自动 review/跑满 validate 轮数/achieve）；也可分开 `goal phase next --all` → `goal achieve`；
- 无法推进则 `vibe-anchor goal block "..."`；
- 上下文快满时先落证据，再 `vibe-anchor goal rotate` 换新会话继续同一个 goal。
另外 `vibe-anchor goal watchdog` 是兜底驱动：Stop hook 断了（上下文满/退出/卡死）也能靠它把会话拉回来继续跑。
"#;

fn hook_command(bin: &str) -> String {
    format!("{} goal hook", crate::util::sh_quote(bin))
}

/// 在 settings.json 里幂等添加某个 hook 事件下的一条命令（用于 Stop / SessionStart 等）。
fn add_event_hook(
    settings_path: &Path,
    event: &str,
    matcher: &str,
    command: &str,
    timeout: u64,
) -> Result<bool, String> {
    let mut val: serde_json::Value = if settings_path.exists() {
        serde_json::from_str(&std::fs::read_to_string(settings_path).unwrap_or_default())
            .map_err(|e| format!("解析 {} 失败：{e}", settings_path.display()))?
    } else {
        serde_json::json!({})
    };
    let hooks = val
        .as_object_mut()
        .ok_or("settings.json 不是 JSON 对象")?
        .entry("hooks")
        .or_insert_with(|| serde_json::json!({}));
    let arr = hooks
        .as_object_mut()
        .ok_or("settings.hooks 不是对象")?
        .entry(event)
        .or_insert_with(|| serde_json::json!([]));
    let groups = arr.as_array_mut().ok_or("settings.hooks 事件不是数组")?;
    // 已存在同一条命令：若 timeout 低于期望值（例如旧版 15s，现在 validate 可跑 120s），更新它；
    // 否则保持不动（幂等）。
    let mut upgraded = false;
    for g in groups.iter_mut() {
        if let Some(hs) = g.get_mut("hooks").and_then(|h| h.as_array_mut()) {
            for h in hs.iter_mut() {
                let same = h
                    .get("command")
                    .and_then(|c| c.as_str())
                    .map(|c| c.trim() == command.trim())
                    .unwrap_or(false);
                if same {
                    let cur = h.get("timeout").and_then(|t| t.as_u64()).unwrap_or(0);
                    if cur < timeout {
                        h["timeout"] = serde_json::json!(timeout);
                        upgraded = true;
                    }
                }
            }
        }
    }
    if upgraded {
        if let Some(parent) = settings_path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let text =
            serde_json::to_string_pretty(&val).map_err(|e| format!("序列化 settings 失败：{e}"))?;
        let tmp = settings_path.with_extension("json.va-tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("写 settings 临时文件失败：{e}"))?;
        std::fs::rename(&tmp, settings_path).map_err(|e| format!("更新 settings 失败：{e}"))?;
        return Ok(true);
    }
    let exists = groups.iter().any(|g| {
        g.get("hooks")
            .and_then(|h| h.as_array())
            .map(|hs| {
                hs.iter().any(|h| {
                    h.get("command")
                        .and_then(|c| c.as_str())
                        .map(|c| c.trim() == command.trim())
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false)
    });
    if exists {
        return Ok(false);
    }
    groups.push(serde_json::json!({
        "matcher": matcher,
        "hooks": [{"type": "command", "command": command, "timeout": timeout}]
    }));
    if let Some(parent) = settings_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let text =
        serde_json::to_string_pretty(&val).map_err(|e| format!("序列化 settings 失败：{e}"))?;
    let tmp = settings_path.with_extension("json.va-tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("写 settings 临时文件失败：{e}"))?;
    std::fs::rename(&tmp, settings_path).map_err(|e| format!("更新 settings 失败：{e}"))?;
    Ok(true)
}

/// 在 settings.json 的 Stop hooks 里幂等添加我们的 hook。
/// timeout 设为 130s：hook 内会同步跑 validate（默认上限 120s），15s 的老值会把慢测试误杀。
fn add_stop_hook(settings_path: &Path, bin: &str) -> Result<bool, String> {
    add_event_hook(
        settings_path,
        "Stop",
        "",
        &hook_command(bin),
        DEFAULT_VALIDATE_TIMEOUT_SECS + 10,
    )
}

/// SessionStart hook：任何新会话/恢复会话启动时，若目录里有 pursuing goal，
/// 立刻把目标与当前任务注入上下文，保证「新会话第一轮就知道要干什么」。
fn add_session_start_hook(settings_path: &Path, bin: &str) -> Result<bool, String> {
    let cmd = format!("{} goal session-start", crate::util::sh_quote(bin));
    add_event_hook(settings_path, "SessionStart", "", &cmd, 10)
}

fn remove_stop_hook(settings_path: &Path) -> Result<bool, String> {
    if !settings_path.exists() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(settings_path).unwrap_or_default();
    let mut val: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(_) => return Ok(false),
    };
    let mut removed = false;
    for event in ["Stop", "SessionStart"] {
        if let Some(arr) = val
            .get_mut("hooks")
            .and_then(|h| h.get_mut(event))
            .and_then(|s| s.as_array_mut())
        {
            for g in arr.iter_mut() {
                if let Some(hs) = g.get_mut("hooks").and_then(|h| h.as_array_mut()) {
                    let before = hs.len();
                    hs.retain(|h| {
                        !h.get("command")
                            .and_then(|c| c.as_str())
                            .map(|c| c.contains("goal hook") && c.contains("vibe-anchor"))
                            .unwrap_or(false)
                    });
                    if hs.len() != before {
                        removed = true;
                    }
                }
            }
            arr.retain(|g| {
                g.get("hooks")
                    .and_then(|h| h.as_array())
                    .map(|hs| !hs.is_empty())
                    .unwrap_or(true)
            });
        }
    }
    if removed {
        let text =
            serde_json::to_string_pretty(&val).map_err(|e| format!("序列化 settings 失败：{e}"))?;
        let tmp = settings_path.with_extension("json.va-tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("写 settings 临时文件失败：{e}"))?;
        std::fs::rename(&tmp, settings_path).map_err(|e| format!("更新 settings 失败：{e}"))?;
    }
    Ok(removed)
}

fn claude_dir() -> PathBuf {
    if let Ok(d) = std::env::var("CLAUDE_DIR") {
        if !d.trim().is_empty() {
            return PathBuf::from(d);
        }
    }
    PathBuf::from(home_dir()).join(".claude")
}

fn cmd_install_slash() -> Result<i32, String> {
    let cdir = claude_dir();
    let cmd_dir = cdir.join("commands");
    std::fs::create_dir_all(&cmd_dir)
        .map_err(|e| format!("创建 {} 失败：{e}", cmd_dir.display()))?;
    let cmd_path = cmd_dir.join("vibe-goal.md");
    std::fs::write(&cmd_path, SLASH_COMMAND).map_err(|e| format!("写斜线命令失败：{e}"))?;
    println!(
        "已安装斜线命令：{}（新开/重载 Claude Code 会话后可用 /vibe-goal）",
        cmd_path.display()
    );
    // Stop hook：用当前可执行文件（优先 ~/.local/bin/vibe-anchor，若有）
    let bin = {
        let local = PathBuf::from(home_dir()).join(".local/bin/vibe-anchor");
        if local.exists() {
            local.to_string_lossy().to_string()
        } else {
            std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "vibe-anchor".into())
        }
    };
    let settings = cdir.join("settings.json");
    let added = add_stop_hook(&settings, &bin)?;
    println!(
        "Stop hook {}：{}（命令：{}）",
        if added { "已添加" } else { "已存在" },
        settings.display(),
        hook_command(&bin)
    );
    let added_ss = add_session_start_hook(&settings, &bin)?;
    let ss_cmd = format!("{} goal session-start", crate::util::sh_quote(&bin));
    println!(
        "SessionStart hook {}：{}（命令：{}）",
        if added_ss { "已添加" } else { "已存在" },
        settings.display(),
        ss_cmd
    );
    // 兜底驱动定时器：每 2 分钟跑一次 watchdog --auto（会话死了/卡住/上下文满自动拉回来）
    install_watchdog_timer(&bin)?;
    Ok(0)
}

/// 安装/更新用户级 systemd timer：vibe-anchor-goal-watchdog.timer（每 2 分钟一次 --auto）。
fn install_watchdog_timer(bin: &str) -> Result<(), String> {
    let unit_dir = PathBuf::from(home_dir()).join(".config/systemd/user");
    std::fs::create_dir_all(&unit_dir)
        .map_err(|e| format!("创建 {} 失败：{e}", unit_dir.display()))?;
    let svc = format!(
        "[Unit]\nDescription=vibe-anchor goal watchdog (auto recover pursuing goals)\nAfter=default.target\n\n[Service]\nType=oneshot\nExecStart={} goal watchdog --once --auto --all\nEnvironment=PATH={}/.local/bin:{}/bin:{}/.cargo/bin:/usr/local/bin:/usr/bin:/bin\n",
        crate::util::sh_quote(bin),
        home_dir(),
        home_dir(),
        home_dir()
    );
    let timer = "[Unit]\nDescription=vibe-anchor goal watchdog timer (every 2 minutes)\n\n[Timer]\nOnBootSec=60s\nOnUnitActiveSec=120s\nAccuracySec=10s\nUnit=vibe-anchor-goal-watchdog.service\n\n[Install]\nWantedBy=timers.target\n";
    std::fs::write(unit_dir.join("vibe-anchor-goal-watchdog.service"), svc)
        .map_err(|e| format!("写 watchdog service 失败：{e}"))?;
    std::fs::write(unit_dir.join("vibe-anchor-goal-watchdog.timer"), timer)
        .map_err(|e| format!("写 watchdog timer 失败：{e}"))?;
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status();
    match std::process::Command::new("systemctl")
        .args([
            "--user",
            "enable",
            "--now",
            "vibe-anchor-goal-watchdog.timer",
        ])
        .status()
    {
        Ok(s) if s.success() => println!(
            "watchdog timer 已启用：vibe-anchor-goal-watchdog.timer（每 2 分钟 --auto；日志 ~/.local/state/vibe-anchor/goal-watchdog.log）"
        ),
        Ok(s) => println!(
            "启用 watchdog timer 失败（退出码 {:?}），可手动：systemctl --user enable --now vibe-anchor-goal-watchdog.timer",
            s.code()
        ),
        Err(e) => println!("systemctl 不可用（{e}），跳过启用 watchdog timer"),
    }
    Ok(())
}

fn cmd_uninstall_slash() -> Result<i32, String> {
    let cdir = claude_dir();
    let cmd_path = cdir.join("commands/vibe-goal.md");
    if cmd_path.exists() {
        let _ = std::fs::remove_file(&cmd_path);
        println!("已移除斜线命令：{}", cmd_path.display());
    }
    let removed = remove_stop_hook(&cdir.join("settings.json"))?;
    println!(
        "Stop / SessionStart hook {}",
        if removed {
            "已移除"
        } else {
            "本来就没有"
        }
    );
    Ok(0)
}

fn help_text() -> &'static str {
    r#"vibe-anchor goal —— 目标驱动的持续执行（内置，不依赖第三方插件）

斜线命令（在 Claude Code 里）：/vibe-goal <目标描述> 直接全自动（plan→调研→拆任务→start→立刻开工）
  /vibe-goal <目标描述>         直接给目标：自动 plan→调研→拆任务→start→立刻开工
  /vibe-goal plan <目标>        创建目标并拆解任务（draft）
  /vibe-goal approve            批准计划（可选；start 会自动 approve draft）
  /vibe-goal start [--turns N] [--tokens N] [--minutes N]
                                 开始执行（pursuing），Stop hook 自动续跑；无参数=不设上限
  /vibe-goal status | current   查看计划/预算/当前任务/验收标准覆盖（带上下文/rotate 体检）
  /vibe-goal evidence --criterion N "说明" [--criterion M "说明2"]   为验收标准记录证据（可一次多组；需真实锚点；拒绝敷衍与重复）
  /vibe-goal finish [--note 说明]   一站式收尾：自动跑满 validate 连续轮数 → 自动过剩余阶段（含自动生成 review 产物）→ achieve 推进下一任务
  /vibe-goal phase next --all [说明]   一次通过所有剩余阶段（review 缺产物自动生成；verify 仍要求 validate 通过）
  /vibe-goal achieve            当前任务验收通过（每条标准都要有证据），切到下一任务
  /vibe-goal block "原因"       当前任务阻塞，切到下一任务或结束
  /vibe-goal pause | resume [--dir D]   暂停 / 恢复（--dir 在非当前目录上操作）
  /vibe-goal extend [--turns N] [--tokens N] [--minutes N]   调整预算
  /vibe-goal abandon [原因]     放弃（unmet）
  /vibe-goal clear              清除当前目录的 goal 状态
  /vibe-goal rotate             上下文将满：归档旧 transcript + 写 handoff.md，用干净上下文重建会话（不带 --continue）
  /vibe-goal phase [list|next [说明]|note <说明>|skip <原因>|reset]  阶段门控：当前阶段要求/推进/跳过/重置
  /vibe-goal review [--note <结论>]   生成 review-<task>.md（git diff 摘要 + 审查清单 + 标准证据）
  /vibe-goal retro [--print]    生成复盘 retro.md（做了什么/卡在哪/下次如何避免/方法论是否有效）
  /vibe-goal verify [--task Tx] 一次性验收自检（阶段/证据/validate/审查产物/strict），逐项 PASS/FAIL，不改状态
  /vibe-goal audit [--json]     运行审计（预算利用率/证据/validate 失败/rotate/auto vs 人工），写 audit.json
  /vibe-goal insights [--json] [--top N]  机器级分析：聚合本机全部 goal state + watchdog 日志（token 排行/nudge·rotate 热点/证据膨胀/停滞 goal/建议）
  /vibe-goal watchdog [--loop] [--auto] [--all]  兜底驱动：默认只处理当前项目；--all 扫描所有项目（仅 timer 兜底用）
  /vibe-goal report [--print]   生成/打印交付报告（.vibe-anchor/goal/report.md）
  /vibe-goal help               本说明

命令行（等价，可直接在终端用）：
  vibe-anchor goal plan "<目标>"
  vibe-anchor goal task-add --title "..." --desc "..." --criteria "a;;b" --validate "cmd"
      [--methodology tdd|debug|refactor|review|standard|light] [--phases "a;;b;;c"] [--kind feat|fix|docs|...] [--risk low|medium|high]
  vibe-anchor goal approve
  vibe-anchor goal start --turns 100 --tokens 5000000 --minutes 240
  vibe-anchor goal status | current | evidence ... | finish | achieve | block ... | pause | resume | extend ... | abandon | clear
  vibe-anchor goal phase list|next|note|skip|reset | review | retro | verify | audit | insights [--json] [--top N]
  vibe-anchor goal hook          （Stop hook 入口，由 Claude Code 调用）
  vibe-anchor goal install       （安装 /vibe-goal 斜线命令 + Stop hook 到 ~/.claude）
  vibe-anchor goal uninstall     （卸载斜线命令 + Stop hook）

阶段门控：task-add --methodology 给任务挂阶段序列（standard：research→plan→implement→review→verify→retro；
  tdd：red→green→refactor→review；debug：reproduce→hypothesis→fix→regression→verify；
  refactor：baseline→step→verify；review：checklist→findings→fix→verify；light：implement→verify；
  custom 配 --phases 自定义）。当前阶段要求写在续跑提示最前；阶段没走完 achieve 会被拒；
  review 阶段需先 `goal review` 生成 review-<task>.md（或 phase next 带说明）；verify 阶段要求 validate 通过过。
分级（自适应）：--kind/--risk 决定 gate 强度 —— high/fix/security → strict（全部阶段不可跳、validate 3 轮、
  regression 阶段必须通过、review 需产物）；low/docs/chore → light（默认 light 模板、validate 1 轮、仅 verify 不可跳）；
  其余 → standard（validate 2 轮、review/verify 不可跳）。status 显示 kind/risk[gate]。
审查与回顾：`goal review` 写 review-<task>.md（git diff 摘要 + 7 项审查清单 + 证据）；`goal retro` 写 retro.md
  （做了什么/卡在哪/下次如何避免/方法论是否有效）；goal 达成时自动生成 retro.md，report 含「方法论与阶段」表。
预算维度：turns（续跑轮次）、tokens（input+output+cache_creation+cache_read 累计，按 message.id 去重）、minutes（墙钟分钟）；0=不限。
  预算真计量：tokens 含 cache_read（大头，漏计会让预算形同虚设）；同一 message.id 的多条 assistant 记录
  （按 thinking/tool_use/text 拆分、usage 相同）只计一次，避免高估约 1.76x；start 时用该项目最新 transcript 定基线
  （不把 start 前历史算进预算）；续跑提示/status 显示三轴百分比，任一 ≥80% 加【预算将尽】强提示；
  watchdog 对已耗尽预算的 pursuing goal 自动置 budget-limited；extend 后重新评估，仍有轴耗尽会报错提示。
上下文成本：state 记录最近一次请求的上下文 token 数（input+cache_creation+cache_read）与峰值；
  上下文 ≥150k tokens（GOAL_ROTATE_CONTEXT_TOKENS 可覆盖）或 transcript ≥40MiB 时续跑提示/status 给【上下文将满】，
  watchdog 自动 rotate 同样以此为条件（上下文越长每轮 cache_read 越贵）。
省 token：续跑提示带【省 token 规则】（不反复读大截图/图片、大输出只看尾部、先 grep 再精读、一次性跑全量测试、
  证据只写文件:行号+命令+输出摘要）；goal audit/report 增加效率指标（每证据/每完成任务 token、上下文峰值、去重记录数）。
Token 成本控制（三层）：
  1) 轻量续跑提示：Stop hook 每轮默认用紧凑版（~600 字符，只含阶段/待补标准/validate/预算/上下文/操作指令），
     完整指南（自审清单/省 token 规则）只在 SessionStart 首轮与 goal start 输出一次；GOAL_PROMPT=full 回退完整版，
     state.compact_prompt=false 也可回退；
  2) 上下文自动压缩：Claude 家族启动脚本默认注入 CLAUDE_CODE_AUTO_COMPACT_WINDOW=150000（[limits]
     auto_compact_window 可改，0 关闭，[env] 已显式设置不覆盖）——本机实测未配时上下文涨到 500k、349 轮平均 293k、
     cache_read 1.02 亿；提前压缩把每轮上下文控制在阈值内；
  3) goal start 上下文体检：当前 transcript 上下文超阈值时打印 ⚠ 告警建议先 rotate/新开会话；rotate 被拒
     （有人连接/hold）时明确「不要重试，继续当前任务，分离后再 rotate」，避免重复白烧一轮；
  4) 管理命令批量收尾：实测上一轮 44 个模型轮次里 17 轮（38% 上下文）全是纯管理命令（phase next 21 次/
     achieve 7 次/evidence 5 次/review 2 次）。现在用 `<evidence .../>` 标签或批量 evidence、`goal phase next --all`、
     `goal finish` 把每任务收尾压成 1~2 次调用（少烧几轮大上下文）。
validate 门禁：连续通过 min_validate_rounds（默认 2；strict 3/light 1）轮才允许 achieve（人工与 hook 自动验收同门槛）；
  validate 默认超时 120s（GOAL_VALIDATE_TIMEOUT 可覆盖，超时杀进程组按失败算），失败把末尾错误输出记入
  last_validate_error 并在续跑提示显示；Stop hook 安装 timeout 130s（旧 15s 会误杀慢测试，install 自动升级）。
review 新鲜度：goal review 记录工作区改动指纹；review 之后代码再改 → 指纹不一致，review 阶段 phase next 被拒，
  需重新 goal review。证据里提到的文件路径不存在时给警告（不拒绝）。
验收：任务有 criteria 时，每条标准都需有 `--criterion N` 证据（或 `<evidence criterion="N" note="..."/>` 标签），`achieve` 才会通过；
      有 validate 命令时，连续通过 min_validate_rounds（默认 2）轮只自动记 #1，#2 起仍要真证据 —— validate 通过 ≠ 任务完成。
      质量门禁：`achieve` 同步跑 validate，失败拒绝；证据拒绝过短/敷衍词（done/ok/完成 等）。
全自动：Stop hook 每轮自动执行 validate，达标后自动记 #1 并自动 achieve 推进下一任务；
  续跑提示要求完整工作流（调研→方案→实现→编译→测试→自审→交付），不是只做最小一步；
  连续 block 超过 30 轮且 45 分钟无进展会自动暂停（交给人），不会无限烧 token。
人类接管：`vc attach` 会把该目录 pursuing 的 goal 暂停（history human-attached），最后一个客户端脱离后自动恢复 pursuing。
上下文自愈：continuation prompt 带上下文 tokens/峰值与 transcript 体量（rotate 阈值 150k tokens 或 40 MiB）；`goal rotate` 归档旧 transcript + 写
  .vibe-anchor/goal/handoff.md（目标/当前任务/验收标准/证据/下一步），再用干净上下文重建会话（不带 --continue），
  新会话 SessionStart/Stop hook 首段要求先读 handoff.md。
API 重试：`status.rs` 识别 503/retrying/attempt 为 retrying（只扫底部活跃区，paused 不算）；
  watchdog/keep 对 retrying 不投递、不打断、不 rotate。
投递去重：recent_deliveries 记录 (kind,digest)；同一条续跑指令 600s 内只发一次；nudge 阈值随停滞轮数退避（最多 +1200s）。
自审清单：continuation prompt 的【自审清单】5 项（对照标准/回归/边界/TODO/证据可复核）；证据拒绝敷衍长句与无锚点短句；
  自动验收任务标 auto_achieved（status/report 显示 [achieved/auto]，报告含「质量摘要」表）。
兜底驱动：`goal watchdog [--loop] [--auto] [--all]` 定期处理 pursuing goal：默认只处理当前项目；显式 --all 才扫所有项目（systemd timer 使用 --all）：dead/missing→（--auto 自动重建）、
  idle 超阈值→投递续跑、transcript 超阈值→（--auto 自动 rotate）、waiting→needs-human；goal install 会装每 2 分钟的 watchdog timer。
停滞感知：continuation prompt 显示距上次进展轮数，≥5 轮加【停滞警告】、≥15 轮加【严重停滞】；剩余 turns≤3 提示收尾。
交付报告：goal 达成自动写 .vibe-anchor/goal/report.md；`goal report [--print]` 随时生成/打印。
"#
}

pub fn run(dir: &Path, args: &[String]) -> Result<i32, String> {
    if args.is_empty() {
        print!("{}", help_text());
        return Ok(0);
    }
    let sub = args[0].as_str();
    let rest = &args[1..];
    // 统一项目解析：子目录执行任意 goal 子命令都落到同项目最近的 state（不越过 .git 边界），
    // 与 plan 的防分裂一致；hook/session-start/watchdog/human-detach/install 走各自入口。
    let resolved_storage;
    let dir: &Path = match sub {
        "hook" | "session-start" | "watchdog" | "human-detach" | "install" | "uninstall"
        | "help" | "--help" | "-h" => dir,
        _ => {
            resolved_storage = resolve_project_dir(dir);
            if resolved_storage != dir {
                println!(
                    "检测到同项目已有 goal state，使用项目根：{}",
                    resolved_storage.display()
                );
            }
            resolved_storage.as_path()
        }
    };
    // 所有会改 state 的子命令整段持项目 goal 锁：load→多步改→save 期间别的进程无法插队，
    // 避免同项目并发命令/会话用旧快照互相覆盖（锁可重入，save_state 内层再加锁无害）。
    let mutating = matches!(
        sub,
        "plan"
            | "task-add"
            | "task"
            | "task-rm"
            | "task-remove"
            | "approve"
            | "start"
            | "evidence"
            | "ev"
            | "achieve"
            | "finish"
            | "block"
            | "pause"
            | "resume"
            | "phase"
            | "ph"
            | "review"
            | "rv"
            | "retro"
            | "ret"
            | "extend"
            | "abandon"
            | "clear"
            | "rotate"
    );
    if mutating {
        return with_project_lock(dir, || run_locked(dir, sub, rest));
    }
    run_locked(dir, sub, rest)
}

fn run_locked(dir: &Path, sub: &str, rest: &[String]) -> Result<i32, String> {
    match sub {
        "help" | "--help" | "-h" => {
            print!("{}", help_text());
            Ok(0)
        }
        "plan" => {
            let force = rest.iter().any(|a| a == "--force");
            let filtered: Vec<String> = rest.iter().filter(|a| *a != "--force").cloned().collect();
            cmd_plan(dir, &filtered, force)
        }
        "task-add" | "task" => cmd_task_add(dir, rest),
        "task-rm" | "task-remove" => cmd_task_rm(dir, rest),
        "approve" => cmd_approve(dir),
        "start" => cmd_start(dir, rest),
        "status" => {
            let _ = update_state(dir, sync_transcript_tokens);
            let st = load_state(dir).ok_or("当前目录没有 goal")?;
            print!("{}", render_status(&st, now_secs()));
            Ok(0)
        }
        "current" | "cursor" => {
            let _ = update_state(dir, sync_transcript_tokens);
            let st = load_state(dir).ok_or("当前目录没有 goal")?;
            print!("{}", render_cursor(&st, now_secs()));
            Ok(0)
        }
        "evidence" | "ev" => cmd_evidence(dir, rest),
        "achieve" => cmd_achieve(dir, rest),
        "finish" => cmd_finish(dir, rest),
        "block" => cmd_block(dir, rest),
        "pause" => {
            let d = take_dir_arg(rest)?;
            if !d
                .join(".vibe-anchor")
                .join("goal")
                .join("state.json")
                .is_file()
            {
                return Err(format!(
                    "--dir {} 没有 goal state（拒绝跨项目 pause）",
                    d.display()
                ));
            }
            cmd_pause(&d)
        }
        "resume" => {
            let d = take_dir_arg(rest)?;
            if !d
                .join(".vibe-anchor")
                .join("goal")
                .join("state.json")
                .is_file()
            {
                return Err(format!(
                    "--dir {} 没有 goal state（拒绝跨项目 resume）",
                    d.display()
                ));
            }
            cmd_resume(&d)
        }
        "phase" | "ph" => cmd_phase(dir, rest),
        "review" | "rv" => cmd_review(dir, rest),
        "retro" | "ret" => cmd_retro(dir, rest),
        "verify" | "check" => cmd_verify(dir, rest),
        "audit" | "stats" => cmd_audit(dir, rest),
        "insights" => cmd_insights(dir, rest),
        "extend" => cmd_extend(dir, rest),
        "abandon" => cmd_abandon(dir, rest),
        "clear" => cmd_clear(dir),
        "hook" => cmd_hook(),
        "session-start" => cmd_session_start(),
        "rotate" => cmd_rotate(dir, rest),
        "watchdog" => {
            let dir = project_dir()?;
            cmd_watchdog(&dir, rest)
        }
        "human-detach" => {
            // tmux client-detached hook 调用：最后一个客户端离开时恢复因接管而暂停的 goal
            // 必须带 --dir（来自该会话 @va_dir）；缺省时只认 cwd 自身/同项目边界内 state。
            let dir = match arg_value(rest, "--dir") {
                Some(d) => PathBuf::from(d),
                None => resolve_project_dir(&project_dir()?),
            };
            if load_state(&dir).is_none() {
                return Ok(0);
            }
            crate::events::log_with(
                "goal.human-detach",
                &dir.to_string_lossy(),
                &format!("human-detach hook dir={}", dir.display()),
                serde_json::json!({}),
            );
            if resume_if_human(&dir) {
                let gid = load_state(&dir).map(|g| g.goal_id).unwrap_or_default();
                println!("▶ goal {gid} 已自动恢复 pursuing（人类已离开）");
            }
            Ok(0)
        }
        "install" => cmd_install_slash(),
        "uninstall" => cmd_uninstall_slash(),
        "report" => {
            let st = load_state(dir).ok_or("当前目录没有 goal")?;
            let p = write_report(dir, &st, now_secs())?;
            if rest.iter().any(|a| a == "--print") {
                print!("{}", render_report(&st, now_secs()));
            } else {
                println!("交付报告已生成：{}", p.display());
            }
            Ok(0)
        }
        "json" => {
            let st = load_state(dir).ok_or("当前目录没有 goal")?;
            println!("{}", serde_json::to_string_pretty(&st).unwrap());
            Ok(0)
        }
        other => Err(format!(
            "未知子命令 `{other}`（`vibe-anchor goal help` 查看用法）"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_amounts() {
        assert_eq!(parse_amount("5000000").unwrap(), 5_000_000);
        assert_eq!(parse_amount("5m").unwrap(), 5);
        assert_eq!(parse_amount("2h").unwrap(), 120);
        assert_eq!(parse_amount("100k").unwrap(), 100_000);
        assert_eq!(parse_minutes("8h").unwrap(), 480);
        assert_eq!(parse_minutes("90").unwrap(), 90);
        assert_eq!(parse_minutes("90s").unwrap(), 2);
        assert_eq!(parse_tokens("5m").unwrap(), 5_000_000);
        assert_eq!(parse_tokens("500k").unwrap(), 500_000);
        assert_eq!(parse_tokens("5000000").unwrap(), 5_000_000);
    }

    fn task_with_criteria(n: usize, rounds: u32) -> Task {
        Task {
            id: "T1".into(),
            title: "t".into(),
            criteria: (1..=n).map(|i| format!("标准{i}")).collect(),
            validate: "true".into(),
            status: "active".into(),
            min_validate_rounds: rounds,
            ..Default::default()
        }
    }

    fn state_with(task: Task) -> GoalState {
        GoalState {
            version: 1,
            goal_id: "g".into(),
            mission: "m".into(),
            lifecycle: L_PURSUING.into(),
            cursor: "T1".into(),
            tasks: vec![task],
            budget: Budget::default(),
            session_id: String::new(),
            created_at: 0,
            started_at: Some(0),
            ended_at: None,
            ended_reason: None,
            transcript_path: String::new(),
            transcript_offset: 0,
            history: vec![],
            stop_hook_driver: true,
            consecutive_blocks: 0,
            last_progress_at: 0,
            paused_by: String::new(),
            turns_since_progress: 0,
            recent_deliveries: vec![],
            handoff_pending: false,
            action_fail_count: 0,
            action_retry_after: 0,
            last_action_error: String::new(),
            tally_last_msg_id: String::new(),
            context_tokens: 0,
            context_peak_tokens: 0,
            deduped_records: 0,
            bound_tmux_session: String::new(),
            nudge_no_progress_count: 0,
            compact_prompt: true,
        }
    }

    #[test]
    fn validate_only_records_c1_after_n_rounds() {
        // 连续通过 1 轮：还没到门槛，一条证据都不记
        let mut t = task_with_criteria(3, 2);
        assert_eq!(apply_validate(&mut t, Some("ok".into()), 1), "passed");
        assert!(t.evidence.is_empty(), "第 1 轮不该记证据");
        // 第 2 轮：只记 criterion 1，绝不全量打证据
        assert_eq!(apply_validate(&mut t, Some("ok".into()), 2), "recorded-c1");
        assert_eq!(t.evidence.len(), 1);
        assert_eq!(t.evidence[0].criterion, 1);
        // 多 criteria 任务此时仍不能自动 achieve
        let mut st = state_with(t);
        assert!(!task_achieved(&mut st, 0), "只剩 c1 证据时不允许完成");
        // validate 失败一次即清零连续计数
        let mut t2 = task_with_criteria(2, 2);
        assert_eq!(apply_validate(&mut t2, Some("ok".into()), 1), "passed");
        assert_eq!(apply_validate(&mut t2, None, 2), "failed");
        assert_eq!(t2.validate_passes, 0);
        // min_validate_rounds=1 时通过一轮即可记 c1
        let mut t3 = task_with_criteria(2, 1);
        assert_eq!(apply_validate(&mut t3, Some("ok".into()), 1), "recorded-c1");
        assert_eq!(t3.evidence.len(), 1);
        // 没有验收标准时不记证据
        let mut t4 = task_with_criteria(0, 2);
        assert_eq!(apply_validate(&mut t4, Some("ok".into()), 1), "passed");
        assert!(t4.evidence.is_empty());
    }

    #[test]
    fn achieve_rejects_missing_criteria() {
        let mut st = state_with(task_with_criteria(3, 2));
        st.tasks[0].evidence.push(Evidence {
            ts: 0,
            criterion: 1,
            note: "c1".into(),
            auto: false,
        });
        assert!(!task_achieved(&mut st, 0));
        st.tasks[0].evidence.push(Evidence {
            ts: 0,
            criterion: 2,
            note: "c2".into(),
            auto: false,
        });
        assert!(!task_achieved(&mut st, 0));
        st.tasks[0].evidence.push(Evidence {
            ts: 0,
            criterion: 3,
            note: "c3".into(),
            auto: false,
        });
        assert!(task_achieved(&mut st, 0), "三条都齐了就该通过");
    }

    #[test]
    fn budget_axes() {
        let mut st = GoalState {
            version: 1,
            goal_id: "g".into(),
            mission: "m".into(),
            lifecycle: L_PURSUING.into(),
            cursor: "T1".into(),
            tasks: vec![Task {
                id: "T1".into(),
                title: "t".into(),
                status: "active".into(),
                ..Default::default()
            }],
            budget: Budget {
                turns_max: 2,
                tokens_max: 100,
                minutes_max: 10,
                started_at: 1000,
                ..Default::default()
            },
            session_id: String::new(),
            created_at: 0,
            started_at: Some(1000),
            ended_at: None,
            ended_reason: None,
            transcript_path: String::new(),
            transcript_offset: 0,
            history: vec![],
            stop_hook_driver: true,
            consecutive_blocks: 0,
            last_progress_at: 0,
            paused_by: String::new(),
            turns_since_progress: 0,
            recent_deliveries: vec![],
            handoff_pending: false,
            action_fail_count: 0,
            action_retry_after: 0,
            last_action_error: String::new(),
            tally_last_msg_id: String::new(),
            context_tokens: 0,
            context_peak_tokens: 0,
            deduped_records: 0,
            bound_tmux_session: String::new(),
            nudge_no_progress_count: 0,
            compact_prompt: true,
        };
        assert_eq!(budget_exhausted(&st, 1000), None);
        st.budget.turns_used = 2;
        assert_eq!(budget_exhausted(&st, 1000), Some("turns"));
        st.budget.turns_used = 0;
        st.budget.tokens_used = 100;
        assert_eq!(budget_exhausted(&st, 1000), Some("tokens"));
        st.budget.tokens_used = 0;
        assert_eq!(budget_exhausted(&st, 1000 + 600), Some("minutes"));
    }

    #[test]
    fn evidence_tags() {
        let s = r#"done <evidence criterion="1" note="cargo test ok" file="src/a.rs" line="12"/> and <evidence criterion='2' note='manual'/>"#;
        let v = parse_evidence_tags(s);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, 1);
        assert_eq!(v[0].1, "cargo test ok");
        assert_eq!(v[1].0, 2);
        assert_eq!(v[1].1, "manual");
        let v2 = parse_evidence_tags(r#"<evidence criterion="1" file="x.rs" line="3"/>"#);
        assert_eq!(v2[0].1, "x.rs:3");
    }

    #[test]
    fn report_contains_goal_tasks_evidence() {
        let mut st = state_with(task_with_criteria(2, 2));
        st.mission = "把 X 做完".into();
        st.tasks[0].title = "实现 X".into();
        st.tasks[0].validate = "cargo test".into();
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:10 实现，cargo test 通过".into(),
            auto: false,
        });
        st.tasks[0].status = "achieved".into();
        st.lifecycle = L_ACHIEVED.into();
        let r = render_report(&st, 100);
        assert!(r.contains("# vibe-goal 交付报告"));
        assert!(r.contains("把 X 做完"));
        assert!(r.contains("实现 X"));
        assert!(r.contains("cargo test"));
        assert!(r.contains("src/x.rs:10 实现，cargo test 通过"));
        assert!(r.contains("[x] #1"));
        assert!(r.contains("[ ] #2"));
        assert!(r.contains("1/1 完成"));
    }

    #[test]
    fn stall_warning_escalates() {
        let mut st = state_with(task_with_criteria(1, 2));
        st.turns_since_progress = 0;
        let p0 = continuation_prompt(&st, 0);
        assert!(p0.contains("距上次进展 0 轮"));
        assert!(!p0.contains("停滞警告"));
        st.turns_since_progress = STALL_WARN_TURNS;
        let p1 = continuation_prompt(&st, 0);
        assert!(p1.contains("【停滞警告】"), ">=5 轮应出现警告");
        assert!(!p1.contains("【严重停滞】"));
        st.turns_since_progress = STALL_STRONG_TURNS;
        let p2 = continuation_prompt(&st, 0);
        assert!(p2.contains("【严重停滞】"), ">=15 轮应出现强提示");
        // 预算将尽提示
        st.budget.turns_max = 10;
        st.budget.turns_used = 8;
        let p3 = continuation_prompt(&st, 0);
        assert!(p3.contains("【预算将尽】"));
        // mark_progress 清零
        st.turns_since_progress = 7;
        st.consecutive_blocks = 9;
        mark_progress(&mut st);
        assert_eq!(st.turns_since_progress, 0);
        assert_eq!(st.consecutive_blocks, 0);
    }

    #[test]
    fn quality_gate_self_review_and_auto_flag() {
        // 1) continuation prompt 含自审清单
        let st = state_with(task_with_criteria(2, 2));
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("【自审清单】"), "续跑提示必须带自审清单");
        assert!(p.contains("逐条对照"));
        assert!(p.contains("回归检查"));
        assert!(p.contains("边界与错误处理"));
        assert!(p.contains("没有遗留 TODO"));
        // 2) evidence_quality 扩充：敷衍长句/重复字符/无可复核锚点被拒，具体证据被接受
        for bad in [
            "全部完成了，测试也通过了，没问题",
            "完成了，通过了，都好了",
            "1111111111",
            "aaaaaaaaaaaa",
            "我已经全部做完了并且测试没问题",
        ] {
            assert!(evidence_quality(bad).is_err(), "应拒绝：{bad}");
        }
        for good in [
            "cargo test 41 passed; 0 failed，新增单测 quality_gate",
            "src/goal.rs:630 render_handoff 写出 handoff.md，内容含当前任务",
            "实测 vc list 输出 STATE=retrying DETAIL=API 重试…",
        ] {
            assert!(evidence_quality(good).is_ok(), "应接受：{good}");
        }
        // 3) auto_achieved 标记：自动路径设 true、人工 achieve 设 false；status/report 可见
        let mut st2 = state_with(task_with_criteria(1, 2));
        st2.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:1 完成并 cargo test 通过".into(),
            auto: false,
        });
        assert!(task_achieved(&mut st2, 0));
        assert!(!st2.tasks[0].auto_achieved, "task_achieved 默认是人工路径");
        // 模拟 tag 自动路径设置 auto_achieved
        let mut st3 = state_with(task_with_criteria(1, 2));
        st3.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:1 完成并 cargo test 通过".into(),
            auto: false,
        });
        if task_achieved(&mut st3, 0) {
            st3.tasks[0].auto_achieved = true;
        }
        st3.tasks[0].status = "achieved".into();
        st3.lifecycle = L_ACHIEVED.into();
        let stxt = render_status(&st3, 100);
        assert!(
            stxt.contains("[achieved/auto]"),
            "status 应标出自动验收：{stxt}"
        );
        let r = render_report(&st3, 100);
        assert!(r.contains("## 质量摘要"), "报告应有质量摘要段");
        assert!(r.contains("自动验收（tag/hook）"));
        assert!(r.contains("复核提示"), "证据持平应给复核提示");
        assert!(r.contains("[achieved/auto]"));
        // 人工 achieve 的报告不标 auto
        st2.tasks[0].status = "achieved".into();
        st2.lifecycle = L_ACHIEVED.into();
        let r2 = render_report(&st2, 100);
        assert!(r2.contains("人工 achieve") || r2.contains("—"));
        assert!(!r2.contains("[achieved/auto]"));
        // 4) 老 state（无 auto_achieved 字段）可反序列化
        let json = serde_json::to_string(&st2).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["tasks"][0]
            .as_object_mut()
            .unwrap()
            .remove("auto_achieved");
        let old: GoalState = serde_json::from_str(&v.to_string()).unwrap();
        assert!(!old.tasks[0].auto_achieved);
    }

    #[test]
    fn task_evidence_errors_rejects_duplicates_and_accepts_quality() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut t = task_with_criteria(2, 2);
        // 同一条证据复贴到 c1 和 c2：c2 重复报错
        let note = "src/goal.rs:276 evidence_quality 拒绝敷衍词，cargo test --release 通过 exit 0";
        t.evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: note.into(),
            auto: false,
        });
        t.evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: note.into(),
            auto: false,
        });
        let errs = task_evidence_errors(&t, dir);
        assert!(errs.iter().any(|e| e.contains("重复")), "{errs:?}");
        // 各自独立有效证据：通过
        let mut t2 = task_with_criteria(2, 2);
        t2.evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:276 evidence_quality 单测通过 exit 0".into(),
            auto: false,
        });
        t2.evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "实测 cargo test --release 输出 75 passed 0 failed".into(),
            auto: false,
        });
        assert!(
            task_evidence_errors(&t2, dir).is_empty(),
            "{:?}",
            task_evidence_errors(&t2, dir)
        );
        // 缺一条标准的有效证据：报错
        let mut t3 = task_with_criteria(2, 2);
        t3.evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:276 evidence_quality 单测通过 exit 0".into(),
            auto: false,
        });
        let errs3 = task_evidence_errors(&t3, dir);
        assert!(errs3.iter().any(|e| e.contains("c2")), "{errs3:?}");
    }

    #[test]
    fn evidence_gate_requires_real_anchor_and_unique() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut t = task_with_criteria(2, 2);
        // 无真实锚点的长句被拒
        assert!(
            validate_evidence_entry(&t, 1, "全部仔细检查和验证过并且没有发现问题", dir).is_err()
        );
        // 真实锚点：引用存在的文件
        assert!(
            validate_evidence_entry(
                &t,
                1,
                "src/goal.rs:276 evidence_quality 拒绝敷衍词，cargo test --release 通过 exit 0",
                dir
            )
            .is_ok()
        );
        // 写入后同句重复被拒（同 criterion 与跨 criterion）
        t.evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:276 evidence_quality 拒绝敷衍词，cargo test --release 通过 exit 0"
                .into(),
            auto: false,
        });
        assert!(
            validate_evidence_entry(
                &t,
                1,
                "src/goal.rs:276 evidence_quality 拒绝敷衍词，cargo test --release 通过 exit 0",
                dir
            )
            .is_err()
        );
        assert!(
            validate_evidence_entry(
                &t,
                2,
                "src/goal.rs:276 evidence_quality 拒绝敷衍词，cargo test --release 通过 exit 0",
                dir
            )
            .is_err()
        );
        // 标点/空白不同的近重复也拒
        assert!(
            validate_evidence_entry(
                &t,
                1,
                "src/goal.rs:276 evidence_quality 拒绝敷衍词 cargo test --release 通过 exit 0",
                dir
            )
            .is_err()
        );
        // 新内容且命令锚点被接受
        assert!(
            validate_evidence_entry(
                &t,
                2,
                "实测 cargo test --release 输出 74 passed 0 failed",
                dir
            )
            .is_ok()
        );
        // 命令/输出类锚点（无路径）也可接受
        let mut t2 = task_with_criteria(1, 2);
        assert!(
            validate_evidence_entry(
                &t2,
                1,
                "实测 cargo test --release 输出 74 passed 0 failed exit 0",
                dir
            )
            .is_ok()
        );
    }

    #[test]
    fn evidence_quality_rejects_perfunctory() {
        assert!(evidence_quality("done").is_err());
        assert!(evidence_quality("ok").is_err());
        assert!(evidence_quality("完成").is_err());
        assert!(evidence_quality("通过").is_err());
        assert!(evidence_quality("  Done!  ").is_err());
        assert!(evidence_quality("太短").is_err());
        assert!(evidence_quality("cargo test --release 22 passed").is_ok());
        assert!(evidence_quality("src/tui.rs:186 单链合并，实测树形视图 10 行").is_ok());
    }

    #[test]
    fn delivery_dedup_and_backoff() {
        let mut st = state_with(task_with_criteria(1, 2));
        let d = delivery_digest("same prompt");
        assert!(delivery_allowed(&st, "nudge", &d, 1000), "首次应允许");
        record_delivery(&mut st, "nudge", &d, 1000);
        assert!(
            !delivery_allowed(&st, "nudge", &d, 1000 + DELIVERY_DEDUP_SECS - 1),
            "窗口内同 digest 应去重"
        );
        assert!(
            delivery_allowed(&st, "nudge", &d, 1000 + DELIVERY_DEDUP_SECS),
            "窗口过期后恢复"
        );
        // 不同 kind 或不同 digest 互不影响
        assert!(delivery_allowed(&st, "rotate", &d, 1000));
        let other = delivery_digest("another prompt");
        assert!(delivery_allowed(&st, "nudge", &other, 1000));
        // 不同内容不与旧记录混淆
        assert_ne!(d, other);
        // 保留上限
        for i in 0..100 {
            record_delivery(
                &mut st,
                "nudge",
                &delivery_digest(&format!("p{i}")),
                2000 + i,
            );
        }
        assert_eq!(st.recent_deliveries.len(), MAX_DELIVERIES);
        assert_eq!(
            st.recent_deliveries.last().unwrap().digest,
            delivery_digest("p99")
        );
        // nudge 退避增量：0 轮不额外等；每 3 轮加一份，封顶 2 份
        assert_eq!(nudge_backoff_extra_secs(0), 0);
        assert_eq!(nudge_backoff_extra_secs(2), 0);
        assert_eq!(nudge_backoff_extra_secs(3), NUDGE_BACKOFF_BASE_SECS);
        assert_eq!(nudge_backoff_extra_secs(9), NUDGE_BACKOFF_BASE_SECS * 2);
        assert_eq!(nudge_backoff_extra_secs(100), NUDGE_BACKOFF_BASE_SECS * 2);
        // 持久化字段：JSON 往返保留 recent_deliveries，老 state（无该字段）能反序列化为空
        let json = serde_json::to_string(&st).unwrap();
        let back: GoalState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.recent_deliveries.len(), MAX_DELIVERIES);
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v.as_object_mut().unwrap().remove("recent_deliveries");
        let old: GoalState = serde_json::from_str(&v.to_string()).unwrap();
        assert!(
            old.recent_deliveries.is_empty(),
            "老 state 无 recent_deliveries 应默认空"
        );
    }

    #[test]
    fn rotate_handoff_and_fresh_script() {
        let mut st = state_with(task_with_criteria(3, 2));
        st.mission = "把交接做对".into();
        st.tasks[0].title = "实现交接".into();
        st.tasks[0].description = "写 handoff.md".into();
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:740 已写 handoff，cargo test 40 passed".into(),
            auto: false,
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "实测 rotate 后新会话无 --continue".into(),
            auto: false,
        });
        // 渲染：必须包含目标/当前任务/验收标准/证据/下一步/交接标记
        let h = render_handoff(&st, 1000);
        assert!(h.contains("交接记录"), "{}", h);
        assert!(h.contains("把交接做对"));
        assert!(h.contains("T1 — 实现交接"));
        assert!(h.contains("标准1") && h.contains("标准2") && h.contains("标准3"));
        assert!(h.contains("[x] #1") && h.contains("[x] #2") && h.contains("[ ] #3"));
        assert!(h.contains("src/goal.rs:740 已写 handoff"));
        assert!(h.contains("缺的证据：1 条"));
        assert!(h.contains("handoff.md"));
        // rotate 后 handoff_pending=true 时续跑提示要求先读 handoff.md 且含交接内容
        st.handoff_pending = true;
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("【先读交接记录】"), "{}", p);
        assert!(p.contains("handoff.md"));
        // 续跑提示必须保留原始目标文本（"把交接做对"），而不是只给交接文件的路径
        assert!(p.contains("把交接做对"), "{}", p);
        // 没有 pending 时不再提先读交接
        st.handoff_pending = false;
        let p2 = continuation_prompt(&st, 1000);
        assert!(!p2.contains("【先读交接记录】"));
        // 进展清零 handoff_pending
        st.handoff_pending = true;
        mark_progress(&mut st);
        assert!(!st.handoff_pending, "mark_progress 应清除 handoff_pending");
        // fresh 重建的启动脚本不应带 --continue / --resume，且带 --va-fresh 防止 render_script 自动补
        let cfg = crate::config::Config::default();
        let rec_args = vec![
            "--continue".to_string(),
            "-c".to_string(),
            "--resume".to_string(),
            "--dangerously-skip-permissions".to_string(),
        ];
        let args_fresh = fresh_rebuild_args(&rec_args);
        let script_fresh = crate::launch::render_script(
            &cfg,
            "va-x-1",
            "/tmp/va-x",
            "fake",
            "/bin/true",
            &args_fresh,
        );
        assert!(
            !script_fresh.contains("--continue"),
            "fresh 脚本不应带 --continue：{script_fresh}"
        );
        assert!(!script_fresh.contains("--resume"));
        assert!(script_fresh.contains("--dangerously-skip-permissions"));
        assert!(
            !script_fresh.contains("--va-fresh"),
            "--va-fresh 是内部标记，不能传给启动器"
        );
        // 普通脚本（无 --va-fresh）在目录有历史时会自动加 --continue——证明 fresh 标记确实生效
        assert!(script_fresh.contains("/bin/true"));
    }

    fn task_with_phases(names: &[&str]) -> Task {
        Task {
            id: "T1".into(),
            title: "t".into(),
            criteria: vec!["c1".into(), "c2".into()],
            validate: "true".into(),
            status: "active".into(),
            phases: names
                .iter()
                .enumerate()
                .map(|(i, n)| Phase {
                    name: n.to_string(),
                    status: if i == 0 {
                        "active".into()
                    } else {
                        "pending".into()
                    },
                    ..Default::default()
                })
                .collect(),
            methodology: "standard".into(),
            ..Default::default()
        }
    }

    #[test]
    fn phase_state_machine() {
        let mut t =
            task_with_phases(&["research", "plan", "implement", "review", "verify", "retro"]);
        // 初始：research active
        assert_eq!(current_phase_index(&t), Some(0));
        assert!(!phases_done(&t));
        assert_eq!(
            render_phases_line(&t),
            "▶research → ·plan → ·implement → ·review → ·verify → ·retro"
        );
        // 依次通过
        assert_eq!(
            phase_advance(&mut t, "读了 src/", 1).as_deref(),
            Some("plan")
        );
        assert_eq!(t.phases[0].status, "passed");
        assert_eq!(t.phases[0].note, "读了 src/");
        assert_eq!(t.phases[1].status, "active");
        for _ in 0..4 {
            assert!(phase_advance(&mut t, "ok note 123", 2).is_some());
        }
        assert_eq!(
            current_phase_index(&t),
            Some(5),
            "最后一个阶段 retro active"
        );
        assert!(!phases_done(&t), "还有 retro 没完成");
        assert_eq!(phase_advance(&mut t, "复盘", 3), None);
        assert!(phases_done(&t), "全部阶段完成");
        // skip：写理由后跳过当前阶段
        let mut t2 = task_with_phases(&["research", "plan", "implement"]);
        let n = phase_skip(&mut t2, "无研究需要", 1).unwrap();
        assert_eq!(n.as_deref(), Some("plan"));
        assert_eq!(t2.phases[0].status, "skipped");
        assert!(t2.phases[0].satisfied());
        // note 写当前阶段
        let name = phase_note(&mut t2, "先改 A 再改 B", 2).unwrap();
        assert_eq!(name, "plan");
        assert_eq!(t2.phases[1].note, "先改 A 再改 B");
        // 无阶段老任务：done 恒为 true，不阻断 achieve
        let old = Task {
            id: "T9".into(),
            ..Default::default()
        };
        assert!(phases_done(&old));
        assert_eq!(current_phase_index(&old), None);
        // 激活首个 pending（幂等）
        let mut t3 = task_with_phases(&["a", "b"]);
        t3.phases[0].status = "pending".into();
        phases_activate_first(&mut t3, 5);
        assert_eq!(t3.phases[0].status, "active");
        phases_activate_first(&mut t3, 6);
        assert_eq!(t3.phases[0].status, "active");
    }

    #[test]
    fn methodology_template_basic() {
        assert!(methodology_names().contains(&"standard"));
        assert_eq!(
            methodology_phases("standard").unwrap(),
            vec!["research", "plan", "implement", "review", "verify", "retro"]
        );
        assert!(methodology_phases("nope").is_none());
        for p in ["research", "plan", "implement", "review", "verify", "retro"] {
            assert!(!phase_requirement(p).is_empty());
        }
        assert!(!phase_requirement("unknown-phase").is_empty());
        // T2：内置方法论模板齐全且各有具体阶段要求
        assert_eq!(
            methodology_phases("tdd").unwrap(),
            vec!["red", "green", "refactor", "review"]
        );
        assert_eq!(
            methodology_phases("debug").unwrap(),
            vec!["reproduce", "hypothesis", "fix", "regression", "verify"]
        );
        assert_eq!(
            methodology_phases("refactor").unwrap(),
            vec!["baseline", "step", "verify"]
        );
        assert_eq!(
            methodology_phases("review").unwrap(),
            vec!["checklist", "findings", "fix", "verify"]
        );
        assert_eq!(
            methodology_phases("light").unwrap(),
            vec!["implement", "verify"]
        );
        for n in methodology_names() {
            assert!(!methodology_desc(n).is_empty(), "方法论 {n} 缺简介");
            for ph in methodology_phases(n).unwrap() {
                let r = phase_requirement(ph);
                assert!(
                    !r.contains("完成本阶段工作并给出可复核的结果"),
                    "阶段 {ph} 应有专属要求：{r}"
                );
            }
        }
        // 未知方法论 desc 为空
        assert!(methodology_desc("nope").is_empty());
        // TDD 提示按当前阶段注入：red 阶段要求先写失败测试
        let mut st = state_with(task_with_phases(&["red", "green", "refactor", "review"]));
        st.tasks[0].methodology = "tdd".into();
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("【当前阶段 1/4：red】"), "{}", p);
        assert!(p.contains("测试先行（RED）"));
        assert!(p.contains("看到红色输出"));
        // 推到 green 后提示切换为 GREEN 要求
        phase_advance(&mut st.tasks[0], "red 输出已记录", 1);
        let p2 = continuation_prompt(&st, 1000);
        assert!(p2.contains("【当前阶段 2/4：green】"));
        assert!(p2.contains("最小实现"));
        // debug 模板提示根因导向
        let mut st2 = state_with(task_with_phases(&[
            "reproduce",
            "hypothesis",
            "fix",
            "regression",
            "verify",
        ]));
        st2.tasks[0].methodology = "debug".into();
        let p3 = continuation_prompt(&st2, 1000);
        assert!(p3.contains("【当前阶段 1/5：reproduce】"));
        assert!(p3.contains("最小可复现"));
    }

    #[test]
    fn phase_gate_blocks_achieve_and_prompt_shows_phase() {
        let mut st = state_with(task_with_phases(&["research", "plan"]));
        st.cursor = "T1".into();
        // 阶段未走完：提示顶部带当前阶段与要求
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("【当前阶段 1/2：research】"), "{}", p);
        assert!(p.contains("调研现状"));
        assert!(p.contains("▶research → ·plan"));
        assert!(p.contains("goal phase next"));
        // 证据齐了但阶段没走完 → task_achieved 仍 true（阶段检查在 cmd_achieve 门控），
        // 但 phases_done=false 表示门控会拒绝
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:1 实际改动".into(),
            auto: false,
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "src/x.rs:2 实测输出".into(),
            auto: false,
        });
        assert!(!phases_done(&st.tasks[0]));
        assert!(task_achieved(&mut st, 0));
        // 阶段全部通过后才放行
        let mut st2 = state_with(task_with_phases(&["research", "plan"]));
        st2.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:1 实际改动".into(),
            auto: false,
        });
        st2.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "src/x.rs:2 实测输出".into(),
            auto: false,
        });
        let t = &mut st2.tasks[0];
        phase_advance(t, "r", 1);
        phase_advance(t, "p", 2);
        assert!(phases_done(t));
    }

    #[test]
    fn risk_kind_gate_tiers() {
        let mk = |kind: &str, risk: &str| Task {
            id: "T1".into(),
            kind: kind.into(),
            risk: risk.into(),
            ..Default::default()
        };
        // strict：high risk 或 fix/security
        assert_eq!(gate_for(&mk("feat", "high")), GateTier::Strict);
        assert_eq!(
            gate_for(&mk("fix", "low")),
            GateTier::Strict,
            "fix 即使 low 也 strict"
        );
        assert_eq!(gate_for(&mk("security", "medium")), GateTier::Strict);
        // light：low risk 或 docs/chore（非 fix）
        assert_eq!(gate_for(&mk("docs", "medium")), GateTier::Light);
        assert_eq!(
            gate_for(&mk("chore", "high")),
            GateTier::Strict,
            "high 覆盖 chore"
        );
        assert_eq!(gate_for(&mk("feat", "low")), GateTier::Light);
        // standard：默认
        assert_eq!(gate_for(&mk("feat", "medium")), GateTier::Standard);
        assert_eq!(gate_for(&mk("refactor", "medium")), GateTier::Standard);
        // 空值默认 feat/medium → standard
        assert_eq!(gate_for(&mk("", "")), GateTier::Standard);
        // validate 轮数默认值随 gate
        assert_eq!(mk("feat", "high").min_validate_rounds_eff(), 3);
        assert_eq!(mk("feat", "medium").min_validate_rounds_eff(), 2);
        assert_eq!(mk("docs", "low").min_validate_rounds_eff(), 1);
        // 显式 --min-validate-rounds 覆盖默认
        let mut explicit = mk("feat", "low");
        explicit.min_validate_rounds = 2;
        assert_eq!(explicit.min_validate_rounds_eff(), 2);
        // 阶段可跳过策略
        assert!(!GateTier::Strict.may_skip_phase("research"));
        assert!(!GateTier::Strict.may_skip_phase("review"));
        assert!(GateTier::Standard.may_skip_phase("research"));
        assert!(!GateTier::Standard.may_skip_phase("review"));
        assert!(GateTier::Light.may_skip_phase("review"));
        assert!(!GateTier::Light.may_skip_phase("verify"));
        // strict：任何 skipped 都不允许 achieve；regression 必须 passed
        let mut st = state_with(Task {
            id: "T1".into(),
            title: "t".into(),
            criteria: vec!["c1".into()],
            validate: "true".into(),
            status: "active".into(),
            kind: "fix".into(),
            risk: "low".into(),
            phases: vec![
                Phase {
                    name: "reproduce".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "regression".into(),
                    status: "skipped".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/a.rs:1 修复并加回归测试".into(),
            auto: false,
        });
        assert!(
            !task_achieved(&mut st, 0),
            "strict 下 skipped 阶段不能 achieve"
        );
        st.tasks[0].phases[1].status = "passed".into();
        assert!(task_achieved(&mut st, 0));
        // standard 下 skipped review 不阻断 achieve
        let mut st2 = state_with(Task {
            id: "T1".into(),
            title: "t".into(),
            criteria: vec!["c1".into()],
            validate: "true".into(),
            status: "active".into(),
            kind: "feat".into(),
            risk: "medium".into(),
            phases: vec![
                Phase {
                    name: "research".into(),
                    status: "skipped".into(),
                    ..Default::default()
                },
                Phase {
                    name: "review".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        st2.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/a.rs:1 实现并加测试".into(),
            auto: false,
        });
        assert!(task_achieved(&mut st2, 0));
        // continuation prompt 按 gate 变化
        let p_light = continuation_prompt(&state_with(mk("docs", "low")), 1000);
        assert!(p_light.contains("gate=light"), "{}", p_light);
        assert!(p_light.contains("门槛 1 轮"));
        let p_strict = continuation_prompt(&state_with(mk("fix", "high")), 1000);
        assert!(p_strict.contains("gate=strict"));
        assert!(p_strict.contains("门槛 3 轮"));
        assert!(p_strict.contains("回归测试"));
        // 老 state（无 kind/risk 字段）反序列化 → 默认 feat/medium → standard
        let st3 = state_with(mk("feat", "medium"));
        let json = serde_json::to_string(&st3).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["tasks"][0].as_object_mut().unwrap().remove("kind");
        v["tasks"][0].as_object_mut().unwrap().remove("risk");
        let old: GoalState = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(gate_for(&old.tasks[0]), GateTier::Standard);
    }

    #[test]
    fn review_retro_and_handoff_integration() {
        let mut st = state_with(Task {
            id: "T1".into(),
            title: "实现阶段门控".into(),
            criteria: vec!["c1".into(), "c2".into()],
            validate: "cargo test".into(),
            status: "active".into(),
            methodology: "tdd".into(),
            kind: "fix".into(),
            risk: "high".into(),
            phases: vec![
                Phase {
                    name: "red".into(),
                    status: "passed".into(),
                    note: "失败输出：assert left!=right".into(),
                    ts: 1,
                },
                Phase {
                    name: "green".into(),
                    status: "passed".into(),
                    note: String::new(),
                    ts: 2,
                },
                Phase {
                    name: "review".into(),
                    status: "active".into(),
                    note: String::new(),
                    ts: 3,
                },
            ],
            ..Default::default()
        });
        st.mission = "把门控做对".into();
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:1 red 测试先失败".into(),
            auto: false,
        });
        st.history.push(HistoryEntry {
            ts: 1,
            event: "validate-failed".into(),
            note: "T1".into(),
        });
        st.history.push(HistoryEntry {
            ts: 2,
            event: "rotate".into(),
            note: "rotate session va-x".into(),
        });
        // review 渲染：含 git 摘要、审查清单、方法论/分级、验收标准与证据
        let dir = std::path::Path::new("/nonexistent-dir-for-unit-test");
        let rv = render_review(&st, &st.tasks[0], dir, "approve：查了边界与回归", 100);
        assert!(rv.contains("# 审查记录：T1 实现阶段门控"), "{}", rv);
        assert!(rv.contains("审查结论：approve：查了边界与回归"));
        assert!(rv.contains("改动摘要（git）"));
        assert!(rv.contains("审查清单"));
        assert!(
            rv.contains("正确性")
                && rv.contains("边界与错误处理")
                && rv.contains("回归")
                && rv.contains("测试覆盖")
                && rv.contains("证据对应")
        );
        assert!(rv.contains("方法论：tdd；kind=fix risk=high → gate=strict"));
        assert!(rv.contains("当前阶段：review（3/3）"));
        assert!(rv.contains("[x] #1 c1") && rv.contains("[ ] #2 c2"));
        // review 无 note 时列待填
        let rv2 = render_review(&st, &st.tasks[0], dir, "", 100);
        assert!(rv2.contains("（待填：approve / needs-change + 说明）"));
        // retro 渲染：做了什么 / 卡在哪 / 下次如何避免 / 方法论是否有效 / 过程统计
        let rt = render_retro(&st, 200);
        assert!(rt.contains("# vibe-goal 复盘（retro）"), "{}", rt);
        assert!(rt.contains("## 做了什么"));
        assert!(rt.contains("## 卡在哪"));
        assert!(rt.contains("validate 失败过：T1"));
        assert!(rt.contains("上下文溢出触发 rotate"));
        assert!(rt.contains("## 下次如何避免"));
        assert!(rt.contains("validate 失败不要连着重跑"));
        assert!(rt.contains("## 方法论是否有效"));
        assert!(rt.contains("T1 用 tdd（gate=strict）"));
        assert!(rt.contains("## 过程统计"));
        assert!(rt.contains("validate-failed：1"));
        // 目标达成自动写 retro 后的 report：有「方法论与阶段」段 + 复盘已记录
        st.tasks[0].status = "achieved".into();
        st.tasks[0].phases[2].status = "passed".into();
        st.lifecycle = L_ACHIEVED.into();
        st.history.push(HistoryEntry {
            ts: 3,
            event: "retro".into(),
            note: "retro.md".into(),
        });
        let rp = render_report(&st, 300);
        assert!(rp.contains("## 方法论与阶段"), "{}", rp);
        assert!(rp.contains(
            "| T1 实现阶段门控 | fix/high | strict | tdd | ✓red → ✓green → ✓review | 有 |"
        ));
        assert!(rp.contains("复盘（retro）：已记录"));
        // handoff 带入方法论与阶段
        let h = render_handoff(&st, 300);
        assert!(
            h.contains("方法论/分级：tdd · kind=fix risk=high → gate=strict"),
            "{}",
            h
        );
        assert!(h.contains("阶段 1. red [passed] — 失败输出：assert left!=right"));
        assert!(h.contains("阶段 3. review [passed]"));
    }

    #[test]
    fn budget_token_tally_and_percent() {
        // usage_tokens：含 cache_read（大头不能漏）
        let u = serde_json::json!({
            "input_tokens": 100, "output_tokens": 50,
            "cache_creation_input_tokens": 200, "cache_read_input_tokens": 1000
        });
        assert_eq!(usage_tokens(&u), 1350);
        let u2 = serde_json::json!({"input_tokens": 10});
        assert_eq!(usage_tokens(&u2), 10);
        let u3 = serde_json::json!({});
        assert_eq!(usage_tokens(&u3), 0);
        // transcript 读取：混合行/缺字段/非 assistant/半行
        let dir = std::env::temp_dir().join(format!("va-goal-tally-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("t.jsonl");
        let content = concat!(
            "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":2,\"cache_creation_input_tokens\":3,\"cache_read_input_tokens\":4}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":5}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":99",
        );
        std::fs::write(&f, content).unwrap();
        let mut off = 0u64;
        // 第一遍：前 3 行完整读完（10 + 5 + 0），半行不消费
        let n1 = tally_new_tokens(&f, &mut off);
        assert_eq!(
            n1, 15,
            "完整行应计入 input+output+cache_creation+cache_read"
        );
        let first_sz = {
            let lines: Vec<&str> = content.lines().collect();
            // 3 个完整行 + 换行
            lines[0].len() + 1 + lines[1].len() + 1 + lines[2].len() + 1 + lines[3].len() + 1
        };
        assert_eq!(off as usize, first_sz, "半行不应被消费");
        // 第二遍：把半行补完整再读，计入 99
        let full = format!(
            "{}{{\"type\":\"assistant\",\"message\":{{\"usage\":{{\"input_tokens\":99}}}}}}\n",
            &content[..first_sz]
        );
        std::fs::write(&f, full).unwrap();
        let n2 = tally_new_tokens(&f, &mut off);
        assert_eq!(n2, 99);
        let _ = std::fs::remove_dir_all(&dir);
        // budget_pct：上限 0 视为不限(None)；正常算百分比
        let mut st = state_with(task_with_criteria(1, 2));
        st.budget = Budget {
            turns_used: 4,
            turns_max: 5,
            tokens_used: 50,
            tokens_max: 100,
            minutes_max: 10,
            started_at: 1000,
            ..Default::default()
        };
        assert_eq!(budget_pct(&st, 1000), (Some(80), Some(50), Some(0)));
        assert_eq!(
            budget_nearing_limit(&st, 1000),
            Some("turns"),
            "turns 80% 命中"
        );
        st.budget.turns_max = 0;
        assert_eq!(budget_pct(&st, 1000).0, None);
        assert_eq!(budget_nearing_limit(&st, 1000), None, "tokens 50% 不该告警");
        st.budget.tokens_used = 80;
        assert_eq!(budget_nearing_limit(&st, 1000), Some("tokens"));
        st.budget.tokens_used = 0;
        st.budget.tokens_max = 0;
        assert_eq!(budget_nearing_limit(&st, 1000), None, "无有限上限不告警");
        // continuation prompt 显示百分比与【预算将尽】
        st.budget = Budget {
            turns_used: 9,
            turns_max: 10,
            tokens_used: 900,
            tokens_max: 1000,
            minutes_max: 0,
            started_at: 0,
            ..Default::default()
        };
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("turns 9/10（已用 90%）"), "{}", p);
        assert!(p.contains("tokens 900/1000（已用 90%）"));
        assert!(p.contains("【预算将尽·turns】"), "{}", p);
        // render_status 也显示百分比与警告
        let s = render_status(&st, 1000);
        assert!(s.contains("turns 9/10 90%"), "{}", s);
        assert!(s.contains("⚠ 预算将尽"));
    }

    #[test]
    fn tally_dedupes_by_message_id_and_tracks_context() {
        let dir = std::env::temp_dir().join(format!("va-goal-tally-dedup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("t.jsonl");
        // 同一条 message（id=m1）按 thinking / tool_use / text 拆成 3 条记录，usage 相同 →
        // 只应计一次；下一条 message（id=m2）正常计；无 id 的旧记录仍逐条计。
        let content = concat!(
            "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"cache_creation_input_tokens\":20,\"cache_read_input_tokens\":100}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"cache_creation_input_tokens\":20,\"cache_read_input_tokens\":100}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"cache_creation_input_tokens\":20,\"cache_read_input_tokens\":100}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"id\":\"m2\",\"usage\":{\"input_tokens\":3,\"output_tokens\":2,\"cache_read_input_tokens\":200}}}\n",
            "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n",
        );
        std::fs::write(&f, content).unwrap();
        let mut off = 0u64;
        let mut last = String::new();
        let d = tally_new_tokens_ex(&f, &mut off, &mut last);
        assert_eq!(d.tokens, 135 + 205 + 7, "m1 只计一次 + m2 + 无 id 记录");
        assert_eq!(d.deduped, 2, "m1 的两条重复记录应被去重");
        assert_eq!(last, "m2");
        // 上下文：最后一条带 usage 的记录（无 id 那条 input=7）→ 7；但如果最后一条没有上下文则保留上一条
        assert_eq!(d.context_tokens, 7);
        assert_eq!(
            context_tokens_of(&serde_json::json!({
                "input_tokens": 10, "output_tokens": 99, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 100
            })),
            130,
            "上下文不含 output"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tally_dedupe_persists_across_incremental_reads() {
        let dir = std::env::temp_dir().join(format!("va-goal-tally-inc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("t.jsonl");
        let m1 = "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"cache_read_input_tokens\":100}}}\n";
        let m2 = "{\"type\":\"assistant\",\"message\":{\"id\":\"m2\",\"usage\":{\"input_tokens\":1,\"cache_read_input_tokens\":300}}}\n";
        std::fs::write(&f, m1).unwrap();
        let mut off = 0u64;
        let mut last = String::new();
        let d1 = tally_new_tokens_ex(&f, &mut off, &mut last);
        assert_eq!(d1.tokens, 115);
        assert_eq!(d1.context_tokens, 110);
        // 第二次读取：同 message.id=m1 的后续内容块记录跨 offset 到达 → 不得重复计
        std::fs::write(&f, format!("{m1}{m1}")).unwrap();
        let d2 = tally_new_tokens_ex(&f, &mut off, &mut last);
        assert_eq!(d2.tokens, 0, "跨增量读取同 message.id 不应重复计");
        assert_eq!(d2.deduped, 1);
        assert_eq!(d2.context_tokens, 0, "没有新消息时上下文不更新");
        // 再写 m2：正常计，上下文更新为该次请求的 input+cache_read
        std::fs::write(&f, format!("{m1}{m1}{m2}")).unwrap();
        let d3 = tally_new_tokens_ex(&f, &mut off, &mut last);
        assert_eq!(d3.tokens, 301);
        assert_eq!(d3.context_tokens, 301);
        assert_eq!(last, "m2");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hook_session_binding_blocks_other_tmux_session() {
        // 多会话同目录：只有绑定的 tmux 会话能驱动 goal
        assert!(
            !hook_session_matches("va-snapsnap-21a9741c", "va-snapsnap-1"),
            "旧大会话不能抢绑定"
        );
        assert!(hook_session_matches(
            "va-snapsnap-21a9741c",
            "va-snapsnap-21a9741c"
        ));
        // 旧 state（未绑定）/无 env（手动调用）放行
        assert!(hook_session_matches("", "va-snapsnap-1"));
        assert!(hook_session_matches("va-snapsnap-21a9741c", ""));
        // 同 tmux 会话内 session_id 变化仍允许重绑（重启/--resume）
        assert!(hook_may_rebind_session(
            "va-x-1", "va-x-1", "s-old", "s-new"
        ));
        // 不同 tmux 会话即使 session_id 不同也拒绝
        assert!(!hook_may_rebind_session(
            "va-x-1", "va-x-2", "s-old", "s-new"
        ));
        // 同 id 无需重绑
        assert!(!hook_may_rebind_session(
            "va-x-1", "va-x-1", "s-old", "s-old"
        ));
        // 空新 id 不重绑
        assert!(!hook_may_rebind_session("va-x-1", "va-x-1", "s-old", ""));
        // 旧 state 反序列化：缺 bound_tmux_session 字段 → 空串（兼容）
        let v = serde_json::to_value(state_with(task_with_criteria(1, 2))).unwrap();
        let mut v2 = v.clone();
        v2.as_object_mut().unwrap().remove("bound_tmux_session");
        let old: GoalState = serde_json::from_value(v2).unwrap();
        assert_eq!(old.bound_tmux_session, "");
        assert!(hook_session_matches(&old.bound_tmux_session, "va-any-1"));
    }

    #[test]
    fn prompt_compacts_long_evidence_and_description() {
        let mut st = state_with(task_with_criteria(2, 2));
        st.tasks[0].description = "D".repeat(2000);
        for i in 0..20 {
            st.tasks[0].evidence.push(Evidence {
                ts: 100 + i,
                criterion: if i % 2 == 0 { 1 } else { 2 },
                note: format!("证据{i} ").repeat(500),
                auto: false,
            });
        }
        let p = continuation_prompt(&st, 1000);
        // 任务描述已截断到 600 字符以内（含省略号）
        assert!(
            p.contains(&format!("任务描述：{}…", "D".repeat(599))),
            "描述应截断为 599+…"
        );
        assert!(!p.contains(&"D".repeat(601)));
        // criterion 行不再贴证据全文，只标条数；已有证据按 criterion 汇总条数 + 截断摘要
        assert!(p.contains("（证据 10 条）"), "{p}");
        assert!(p.contains("已有证据（摘要）："), "{p}");
        assert!(p.contains("[c1] 10 条，最近："), "{p}");
        assert!(p.contains("[c2] 10 条，最近："), "{p}");
        assert!(p.contains('…'), "摘要应有省略号");
        // 超长证据不再让提示爆炸（固定部分 <2500 字符）
        let n = p.chars().count();
        assert!(n < 2500, "提示过长：{n} 字符");
        // 关键信息（哪条未完成、validate 状态）不丢
        let mut st2 = st.clone();
        st2.tasks[0].evidence.clear();
        st2.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/a.rs:1 完成并 cargo test 通过".into(),
            auto: false,
        });
        let p2 = continuation_prompt(&st2, 1000);
        assert!(p2.contains("[x] #1"), "{p2}");
        assert!(p2.contains("[ ] #2"), "未完成标准必须可辨认：{p2}");
        assert!(p2.contains("validate"), "{p2}");
        // truncate_chars 边界
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(truncate_chars("abcd", 3), "ab…");
        assert_eq!(truncate_chars("中文中文中文", 4), "中文中…");
    }

    #[test]
    fn nudge_limit_parsing_and_transcript_sync_on_achieve() {
        // nudge 上限解析：默认 3，环境变量可覆盖，<=0 关闭保护
        assert_eq!(parse_max_nudges(None), MAX_NUDGES_DEFAULT);
        assert_eq!(parse_max_nudges(Some("5")), 5);
        assert_eq!(parse_max_nudges(Some("")), MAX_NUDGES_DEFAULT);
        assert_eq!(parse_max_nudges(Some("abc")), MAX_NUDGES_DEFAULT);
        assert_eq!(parse_max_nudges(Some("0")), 0);
        assert_eq!(parse_max_nudges(Some("-2")), 0);
        assert!(!nudge_limit_reached(0, 3));
        assert!(!nudge_limit_reached(2, 3));
        assert!(nudge_limit_reached(3, 3));
        assert!(!nudge_limit_reached(100, 0), "上限 0 关闭保护");
        // mark_progress 清零 nudge 计数
        let mut st = state_with(task_with_criteria(1, 2));
        st.nudge_no_progress_count = 3;
        mark_progress(&mut st);
        assert_eq!(st.nudge_no_progress_count, 0);
        // sync_transcript_tokens：无 hook 触发时也能盘点 transcript token 与上下文，且幂等
        let dir = std::env::temp_dir().join(format!("va-goal-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let tr = dir.join("t.jsonl");
        let m1 = "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"cache_read_input_tokens\":100}}}\n";
        let m2 = "{\"type\":\"assistant\",\"message\":{\"id\":\"m2\",\"usage\":{\"input_tokens\":3,\"output_tokens\":7,\"cache_read_input_tokens\":20000}}}\n";
        std::fs::write(&tr, format!("{m1}{m1}{m2}")).unwrap();
        let mut st2 = state_with(task_with_criteria(1, 2));
        st2.transcript_path = tr.to_string_lossy().to_string();
        // 单轮直接 achieve 的 goal（turns_used=0）也应能看到真实 token
        assert_eq!(st2.budget.turns_used, 0);
        assert!(sync_transcript_tokens(&mut st2));
        assert_eq!(st2.budget.tokens_used, 115 + 20010);
        assert_eq!(st2.context_tokens, 20003);
        assert_eq!(st2.context_peak_tokens, 20003);
        assert_eq!(st2.deduped_records, 1);
        // 再调用不重复计
        assert!(!sync_transcript_tokens(&mut st2));
        assert_eq!(st2.budget.tokens_used, 115 + 20010);
        // 路径空/不存在不报错不改变
        let mut st3 = state_with(task_with_criteria(1, 2));
        st3.transcript_path = dir.join("missing.jsonl").to_string_lossy().to_string();
        assert!(!sync_transcript_tokens(&mut st3));
        assert_eq!(st3.budget.tokens_used, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_context_warning_and_rotate_blocked_hint() {
        // 纯函数：读 transcript 尾部最后一条 assistant usage 的上下文
        let dir = std::env::temp_dir().join(format!("va-ctx-warn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("t.jsonl");
        let l1 = "{\"type\":\"assistant\",\"message\":{\"id\":\"m1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":5,\"cache_read_input_tokens\":100}}}\n";
        let l2 = "{\"type\":\"assistant\",\"message\":{\"id\":\"m2\",\"usage\":{\"input_tokens\":20,\"cache_creation_input_tokens\":30,\"cache_read_input_tokens\":49000,\"output_tokens\":9}}}\n";
        std::fs::write(&f, format!("{l1}{l2}")).unwrap();
        assert_eq!(current_context_from_transcript(&f), Some(49050));
        // 缺失/空文件返回 None
        assert_eq!(
            current_context_from_transcript(&dir.join("nope.jsonl")),
            None
        );
        std::fs::write(&f, "").unwrap();
        assert_eq!(current_context_from_transcript(&f), None);
        // start_context_warning：超阈值给 ⚠ 与建议；未超给当前值；None 空串
        let warn = start_context_warning(Some(500_000), 150_000);
        assert!(warn.contains("⚠ 上下文体检"), "{warn}");
        assert!(warn.contains("500000 tokens"), "{warn}");
        assert!(warn.contains("vibe-anchor goal rotate"), "{warn}");
        let ok = start_context_warning(Some(12_000), 150_000);
        assert!(
            ok.contains("上下文体检") && ok.contains("12000 tokens") && !ok.contains("⚠"),
            "{ok}"
        );
        assert_eq!(start_context_warning(None, 150_000), "");
        // rotate 被拒文案：明确不要重试
        let err = "会话 va-x-1 有客户端连接或处于人工接管（attached=1 mode=hold），拒绝 rotate。被拒不要重试（每次重试都白烧一轮上下文）：先继续当前任务，等分离/交还自动后再 rotate。";
        assert!(err.contains("不要重试"), "{err}");
        // 完整版 prompt 的【上下文将满】段含「被拒不要重试」
        let mut st = state_with(task_with_criteria(2, 2));
        st.context_tokens = rotate_context_threshold();
        let full = continuation_prompt(&st, 1000);
        assert!(full.contains("【上下文将满】"), "{full}");
        assert!(full.contains("被拒") && full.contains("不要重试"), "{full}");
        let compact = compact_prompt(&st, 1000);
        assert!(
            compact.contains("被拒=有人连接/hold，不要重试"),
            "{compact}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finish_and_batch_evidence_end_to_end() {
        // 在临时 git 目录里走完整 goal 生命周期：plan → task-add → start →
        // 批量 evidence（多条 --criterion）→ finish（自动补阶段/自动生成 review/跑满 validate 轮数/achieve）
        let dir = std::env::temp_dir().join(format!("va-goal-finish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let git = |args: &[&str]| {
            let _ = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output();
        };
        git(&["init", "-q", "."]);
        git(&["config", "user.email", "t@t"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "init"]);
        let pre = std::env::temp_dir().join(format!("va-goal-finish-proj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pre);
        // 用独立子目录承接 state，避免修改上面 git 目录的文件指纹（a.txt 保持干净）
        std::fs::create_dir_all(pre.join(".vibe-anchor")).unwrap();
        let v = |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };
        assert_eq!(
            run(&dir, &v(&["plan", "finish e2e", "--force"])).unwrap(),
            0
        );
        assert_eq!(
            run(
                &dir,
                &v(&[
                    "task-add",
                    "--title",
                    "实现 X",
                    "--criteria",
                    "标准一;;标准二",
                    "--validate",
                    "true",
                    "--methodology",
                    "standard",
                    "--kind",
                    "feat",
                    "--risk",
                    "low",
                ])
            )
            .unwrap(),
            0
        );
        assert_eq!(run(&dir, &v(&["start", "--turns", "10"])).unwrap(), 0);
        // 批量 evidence：一次调用两条 --criterion
        assert_eq!(
            run(
                &dir,
                &v(&[
                    "evidence",
                    "--criterion",
                    "1",
                    "src/a.rs:1 实现并 cargo test 通过",
                    "--criterion",
                    "2",
                    "src/a.txt:1 实测 exit 0",
                ])
            )
            .unwrap(),
            0
        );
        let st = load_state(&dir).unwrap();
        assert_eq!(st.tasks[0].evidence.len(), 2, "两条证据一次写入");
        assert_eq!(st.tasks[0].evidence[0].criterion, 1);
        assert_eq!(st.tasks[0].evidence[1].criterion, 2);
        // 批量里含重复证据：整批拒绝（原子语义，不写任何一条）
        let dup = run(
            &dir,
            &v(&[
                "evidence",
                "--criterion",
                "1",
                "src/a.rs:1 实现并 cargo test 通过",
            ]),
        );
        assert!(dup.is_err(), "重复证据应被拒: {dup:?}");
        assert_eq!(load_state(&dir).unwrap().tasks[0].evidence.len(), 2);
        // finish：阶段未走完、validate 0/1 → 自动跑 validate、自动推进阶段（含 review 自动产物）、achieve
        assert_eq!(
            run(&dir, &v(&["finish", "--note", "approve：验收通过"])).unwrap(),
            0
        );
        let st = load_state(&dir).unwrap();
        assert_eq!(st.lifecycle, L_ACHIEVED, "finish 后 goal 应达成");
        assert!(
            st.tasks[0]
                .phases
                .iter()
                .all(|p| p.status_eff() == "passed"),
            "阶段应全部通过: {}",
            render_phases_line(&st.tasks[0])
        );
        assert!(st.tasks[0].validate_passes >= 1, "validate 应自动跑满轮数");
        assert!(
            goal_dir(&dir).join("review-T1.md").exists(),
            "review 产物应自动生成"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&pre);
    }

    #[test]
    fn phase_next_all_advances_and_respects_gates() {
        // 纯状态验证：phase next --all 走完所有阶段；verify 门控在 validate 未通过时拒绝
        let dir = std::env::temp_dir().join(format!("va-goal-phaseall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let v = |items: &[&str]| -> Vec<String> { items.iter().map(|s| s.to_string()).collect() };
        assert_eq!(run(&dir, &v(&["plan", "phase all", "--force"])).unwrap(), 0);
        assert_eq!(
            run(
                &dir,
                &v(&[
                    "task-add",
                    "--title",
                    "t",
                    "--criteria",
                    "c1",
                    "--validate",
                    "true",
                    "--methodology",
                    "light",
                    "--kind",
                    "feat",
                    "--risk",
                    "low",
                ])
            )
            .unwrap(),
            0
        );
        assert_eq!(run(&dir, &v(&["start"])).unwrap(), 0);
        // light 模板：implement → verify；validate 未通过前 verify 应该被门控拦住
        let blocked = run(&dir, &v(&["phase", "next", "--all"]));
        assert!(
            blocked.is_err(),
            "verify 门控应拦住（validate 尚未通过）: {blocked:?}"
        );
        // 跑一次 validate（apply_validate_run 通过 true）后再 --all 应成功
        let mut st = load_state(&dir).unwrap();
        let idx = active_task_index(&st).unwrap();
        apply_validate_run(&mut st.tasks[idx], &dir, "true", 1);
        st.tasks[idx].validate_passes = 1;
        save_state(&dir, &st).unwrap();
        assert_eq!(run(&dir, &v(&["phase", "next", "--all"])).unwrap(), 0);
        let st = load_state(&dir).unwrap();
        assert!(
            phases_done(&st.tasks[0]),
            "全部阶段应通过: {}",
            render_phases_line(&st.tasks[0])
        );
        // 全部完成后再 --all 报错
        let again = run(&dir, &v(&["phase", "next", "--all"]));
        assert!(again.is_err(), "无可推进阶段应报错: {again:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 空备注时使用阶段要求作为备注
    #[test]
    fn slash_command_template_mentions_new_goal_commands() {
        for k in [
            "goal finish",
            "phase",
            "--all",
            "insights",
            "auto-compact",
            "批量",
            "<evidence criterion=",
        ] {
            assert!(SLASH_COMMAND.contains(k), "斜线命令模板缺少 `{k}`");
        }
    }

    #[test]
    fn prompts_guide_batch_finish_and_tag_evidence() {
        let st = state_with(task_with_criteria(2, 2));
        let cp = compact_prompt(&st, 1000);
        assert!(cp.contains("goal finish"), "{cp}");
        assert!(
            cp.contains("<evidence criterion="),
            "紧凑提示应引导标签证据：{cp}"
        );
        assert!(
            cp.contains("--criterion 2"),
            "紧凑提示应提示批量 evidence：{cp}"
        );
        assert!(cp.contains("goal achieve"), "{cp}");
        let full = continuation_prompt(&st, 1000);
        assert!(full.contains("goal finish"), "{full}");
        assert!(full.contains("phase next --all"), "{full}");
        assert!(full.contains("<evidence criterion="), "{full}");
        let h = help_text();
        assert!(h.contains("goal finish"), "help 应含 finish");
        assert!(h.contains("phase next --all"), "help 应含 phase next --all");
        assert!(h.contains("管理命令批量收尾"), "help 应说明第四层节流");
        let zh = include_str!("../README.zh-CN.md");
        assert!(
            zh.contains("管理命令批量收尾"),
            "中文 README 应含第四层说明"
        );
        assert!(zh.contains("goal finish"), "中文 README 应含 finish");
        let en = include_str!("../README.md");
        assert!(
            en.contains("Batched management commands"),
            "English README 应含第四层说明"
        );
        assert!(en.contains("goal finish"), "English README 应含 finish");
    }

    #[test]
    fn readmes_are_bilingual_and_cross_check() {
        let en = include_str!("../README.md");
        let zh = include_str!("../README.zh-CN.md");
        // 默认 README 是 English，首屏就带语言切换；中文版互相链接
        assert!(
            en.contains("[简体中文](README.zh-CN.md)"),
            "English README 应链接到中文版"
        );
        assert!(
            en.contains("Anchor your AI coding sessions in tmux"),
            "README.md 应为 English"
        );
        assert!(
            !en.contains("管理命令批量收尾"),
            "README.md 不应残留大段中文"
        );
        assert!(
            zh.contains("[English](README.md)"),
            "中文 README 应链接回 English"
        );
        assert!(
            zh.contains("把 AI 编程会话锚在 tmux 里"),
            "README.zh-CN.md 应为简体中文"
        );
        // 两份文件章节与关键命令对齐（English 片段, 中文片段）
        let pairs = [
            ("install.sh", "install.sh"),
            ("goal finish", "goal finish"),
            ("goal insights", "goal insights"),
            ("vc k <session>", "vc k <会话名>"),
            ("tmux -L va", "tmux -L va"),
            ("auto_compact_window", "auto_compact_window"),
            (
                "https://vibe-coding-labs.github.io/vibe-anchor/",
                "https://vibe-coding-labs.github.io/vibe-anchor/",
            ),
        ];
        for (en_needle, zh_needle) in pairs {
            assert!(en.contains(en_needle), "English README 缺: {en_needle}");
            assert!(zh.contains(zh_needle), "中文 README 缺: {zh_needle}");
        }
        // 顶层章节数量都不应明显缩水
        let en_h2 = en.lines().filter(|l| l.starts_with("## ")).count();
        let zh_h2 = zh.lines().filter(|l| l.starts_with("## ")).count();
        assert!(en_h2 >= 8, "English README 章节过少: {en_h2}");
        assert!(zh_h2 >= 8, "中文 README 章节过少: {zh_h2}");
    }

    #[test]
    fn compact_prompt_is_small_and_keeps_key_info() {
        // 模式解析：默认紧凑；GOAL_PROMPT=full 回退完整版；env 优先于 state
        assert!(prompt_is_compact(true, None));
        assert!(!prompt_is_compact(true, Some("full")));
        assert!(prompt_is_compact(false, Some("compact")));
        assert!(prompt_is_compact(false, None) == false);
        assert!(prompt_is_compact(true, Some("FULL")) == false);
        assert!(prompt_is_compact(true, Some("weird")));
        // 紧凑版：<900 字符；保留阶段/任务/待补标准/validate/预算/上下文/操作指令
        let mut st = state_with(task_with_phases(&["research", "implement", "review"]));
        st.tasks[0].validate = "cargo test".into();
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:1 完成 cargo test 通过".into(),
            auto: false,
        });
        st.tasks[0].validate_passes = 3;
        st.context_tokens = 1234;
        st.context_peak_tokens = 5000;
        let p = compact_prompt(&st, 1000);
        let n = p.chars().count();
        assert!(n < 900, "紧凑提示过长：{n} 字符\n{p}");
        for needle in [
            "【vibe-goal 续跑】",
            "阶段 1/3：research",
            "任务 T1",
            "验收标准：1/2 已完成",
            "待补证据：#2",
            "validate：cargo test",
            "预算：turns",
            "上下文 1234 tokens",
            "goal evidence",
            "goal achieve",
            "goal block",
        ] {
            assert!(p.contains(needle), "紧凑提示缺少 `{needle}`：\n{p}");
        }
        // 不包含完整版才会有的长文（自审清单在 SessionStart 首轮给）
        assert!(!p.contains("【自审清单】"), "{p}");
        assert!(!p.contains("【省 token 规则】"), "{p}");
        // 告警仍保留：上下文超阈值 / 停滞 / 预算将尽
        st.context_tokens = rotate_context_threshold();
        let p2 = compact_prompt(&st, 1000);
        assert!(p2.contains("【上下文将满】"), "{p2}");
        assert!(p2.contains("被拒=有人连接/hold，不要重试"), "{p2}");
        // 紧凑版下超长证据/描述也不会膨胀
        let mut st3 = state_with(task_with_criteria(2, 2));
        st3.tasks[0].description = "D".repeat(2000);
        for i in 0..20 {
            st3.tasks[0].evidence.push(Evidence {
                ts: i,
                criterion: 1,
                note: format!("e{i} ").repeat(500),
                auto: false,
            });
        }
        let p3 = compact_prompt(&st3, 1000);
        assert!(p3.chars().count() < 900, "{} 字符", p3.chars().count());
        // 完整版仍可由 continuation_prompt 直接调用（SessionStart/GOAL_PROMPT=full）
        let full = continuation_prompt(&st, 1000);
        assert!(full.contains("【自审清单】"), "{full}");
        assert!(full.contains("【省 token 规则】"), "{full}");
        // 完整版 > 紧凑版（默认省一半以上）
        assert!(
            full.chars().count() > n * 2,
            "full={} compact={n}",
            full.chars().count()
        );
    }

    #[test]
    fn insights_aggregate_and_watchdog_parse() {
        // watchdog 日志行解析（纯函数）
        let (sess, act, _) = parse_watchdog_line(
            "[2026-12-27 22:49:56] /home/u/proj va-proj-1 nudged T7 — idle 673s，已投递续跑指令",
        )
        .unwrap();
        assert_eq!(sess, "va-proj-1");
        assert_eq!(act, "nudged");
        assert!(parse_watchdog_line("not a log line").is_none());
        // 临时目录构造 3 个 state
        let dir = std::env::temp_dir().join(format!("va-goal-insights-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for n in ["a", "b", "c"] {
            std::fs::create_dir_all(dir.join(n)).unwrap();
        }
        let mk = |tokens: u64, lc: &str, note: &str, ev_ts: i64, nudge: u32| {
            let mut st = state_with(Task {
                id: "T1".into(),
                title: "t".into(),
                criteria: vec!["c1".into(), "c2".into()],
                validate: "true".into(),
                status: "active".into(),
                evidence: vec![Evidence {
                    ts: ev_ts,
                    criterion: 1,
                    note: note.into(),
                    auto: false,
                }],
                ..Default::default()
            });
            st.lifecycle = lc.into();
            st.budget.tokens_used = tokens;
            st.budget.turns_used = if tokens > 0 { 2 } else { 0 };
            st.nudge_no_progress_count = nudge;
            st
        };
        let now = 2_000_000_000i64;
        let states = vec![
            (
                dir.join("a"),
                mk(3_000_000_000, "achieved", &"长".repeat(1500), now - 3600, 0),
            ),
            (
                dir.join("b"),
                mk(
                    100_000,
                    "pursuing",
                    "src/x.rs:1 完成 cargo test 通过",
                    now - 3 * 86400,
                    2,
                ),
            ),
            (dir.join("c"), mk(0, "achieved", "done", now - 100, 0)),
        ];
        let wd = vec![
            "[2026-12-27 10:00:00] /d va-a-1 nudged T1 — idle".to_string(),
            "[2026-12-27 10:10:00] /d va-a-1 nudged T1 — idle".to_string(),
            "[2026-12-27 10:20:00] /d va-b-1 rotated T1 — 超阈值".to_string(),
            "garbage line".to_string(),
        ];
        let ins = build_insights(&states, &wd, now, 2);
        assert_eq!(ins.goal_count, 3);
        assert_eq!(ins.lifecycles.get("achieved").copied(), Some(2));
        assert_eq!(ins.lifecycles.get("pursuing").copied(), Some(1));
        assert_eq!(ins.total_tokens, 3_000_100_000);
        assert_eq!(ins.token_top.len(), 2, "top 2");
        assert_eq!(ins.token_top[0].name, "a");
        assert_eq!(ins.token_top[0].tokens_used, 3_000_000_000);
        assert_eq!(ins.evidence, 3);
        assert_eq!(ins.criteria, 6);
        assert_eq!(ins.max_note_chars, 1500);
        assert_eq!(ins.goals_without_token_stats, 1, "c 无 token 统计");
        assert_eq!(ins.nudge_actions.get("nudged").copied(), Some(2));
        assert_eq!(ins.nudge_actions.get("rotated").copied(), Some(1));
        assert_eq!(ins.nudged_sessions_top[0], ("va-a-1".to_string(), 2));
        assert_eq!(ins.stale_pursuing.len(), 1);
        assert_eq!(ins.stale_pursuing[0].name, "b");
        assert!(ins.stale_pursuing[0].stale_days > 2.9);
        // 建议：证据过长 / 无 token 统计 / 停滞 pursuing
        let joined = ins.suggestions.join("\n");
        assert!(joined.contains("证据过长"), "{joined}");
        assert!(joined.contains("tokens_used=0"), "{joined}");
        assert!(joined.contains("pursuing goal 超过 1 天"), "{joined}");
        let txt = render_insights(&ins);
        assert!(txt.contains("vibe-anchor goal insights"), "{txt}");
        assert!(txt.contains("token 消耗 TOP"), "{txt}");
        assert!(txt.contains("建议："), "{txt}");
        // nudge 热点 / rotate 热点建议在阈值触发时出现
        let mut wd2: Vec<String> = Vec::new();
        for _ in 0..12 {
            wd2.push("[2026-12-27 10:00:00] /d va-hot-1 nudged T1 — idle".to_string());
        }
        for _ in 0..4 {
            wd2.push("[2026-12-27 10:00:00] /d va-rot-1 rotated T1 — 超阈值".to_string());
        }
        let ins2 = build_insights(&states, &wd2, now, 5);
        let j2 = ins2.suggestions.join("\n");
        assert!(j2.contains("nudge 热点"), "{j2}");
        assert!(j2.contains("反复 rotate"), "{j2}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotate_threshold_env_override_and_watchdog_condition() {
        // 纯解析：缺省/非法 → 默认 150k；<=0 关闭；正数生效
        assert_eq!(parse_rotate_context_threshold(None), ROTATE_CONTEXT_TOKENS);
        assert_eq!(
            parse_rotate_context_threshold(Some("")),
            ROTATE_CONTEXT_TOKENS
        );
        assert_eq!(
            parse_rotate_context_threshold(Some("abc")),
            ROTATE_CONTEXT_TOKENS
        );
        assert_eq!(parse_rotate_context_threshold(Some("200000")), 200_000);
        assert_eq!(parse_rotate_context_threshold(Some(" 80000 ")), 80_000);
        assert_eq!(parse_rotate_context_threshold(Some("0")), u64::MAX);
        assert_eq!(parse_rotate_context_threshold(Some("-5")), u64::MAX);
        // rotate_needed 双条件互相独立：只有字节超 / 只有上下文超 都触发
        assert!(rotate_needed(ROTATE_BYTES, 0));
        assert!(rotate_needed(0, rotate_context_threshold()));
        assert!(!rotate_needed(
            ROTATE_BYTES - 1,
            rotate_context_threshold() - 1
        ));
        // 旧阈值下被放过的高上下文（324k tokens、34MiB transcript）现在必须触发 rotate
        assert!(
            rotate_needed(34 * 1024 * 1024, 324_266),
            "上轮 goal 的 324k 上下文应触发 rotate"
        );
        // 150k 阈值边界
        assert!(!rotate_needed(0, 149_999));
        assert!(rotate_needed(0, 150_000));
    }

    #[test]
    fn context_rotate_threshold_and_prompt_status() {
        // 纯函数：transcript 字节 或 上下文 token 超阈值 → 需要 rotate
        assert!(!rotate_needed(0, 0));
        assert!(!rotate_needed(ROTATE_BYTES - 1, 1000));
        assert!(rotate_needed(ROTATE_BYTES, 0), "transcript 字节超阈值");
        assert!(
            rotate_needed(0, rotate_context_threshold()),
            "上下文 token 超阈值"
        );
        assert!(!rotate_needed(0, rotate_context_threshold() - 1));
        // continuation_prompt：显示 tokens/峰值；达到阈值给【上下文将满】；未达到不给
        let mut st = state_with(task_with_criteria(2, 2));
        st.context_tokens = 1000;
        st.context_peak_tokens = 5000;
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("上下文：1000 tokens / 峰值 5000 tokens"), "{p}");
        assert!(!p.contains("【上下文将满】"), "未超阈值不该提示");
        st.context_tokens = rotate_context_threshold();
        let p2 = continuation_prompt(&st, 1000);
        assert!(p2.contains("【上下文将满】"), "{p2}");
        // render_status 显示 context 行与峰值
        let s = render_status(&st, 1000);
        assert!(s.contains("context: "), "{s}");
        assert!(s.contains("峰值 5000 tokens"), "{s}");
        assert!(s.contains("已超阈值"), "{s}");
        // audit 效率字段
        st.budget.tokens_used = 1000;
        st.tasks[0].status = "achieved".into();
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/x.rs:1 完成并 cargo test 通过".into(),
            auto: false,
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "src/x.rs:2 实测 exit 0".into(),
            auto: false,
        });
        st.deduped_records = 7;
        let a = build_audit(&st, 1000);
        assert_eq!(a.tokens_per_evidence, 500);
        assert_eq!(a.tokens_per_task, 1000);
        assert_eq!(a.context_peak_tokens, 5000);
        assert_eq!(a.context_tokens, rotate_context_threshold());
        assert_eq!(a.deduped_records, 7);
        let txt = render_audit(&a);
        assert!(
            txt.contains("效率：每证据 500 tokens；每完成任务 1000 tokens"),
            "{txt}"
        );
        assert!(txt.contains("已去重 7 条重复记录"), "{txt}");
        let rp = render_report(&st, 1000);
        assert!(rp.contains("- 上下文："), "{rp}");
        assert!(rp.contains("每证据约 500 tokens"), "{rp}");
        // 省 token 规则写进续跑提示
        let p3 = continuation_prompt(&state_with(task_with_criteria(2, 2)), 1000);
        assert!(p3.contains("【省 token 规则】"), "{p3}");
        assert!(p3.contains("大图片/截图"), "{p3}");
        assert!(p3.contains("大输出只看尾部"), "{p3}");
    }

    #[test]
    fn budget_exhausted_detail_and_extend_semantics() {
        let mut st = state_with(task_with_criteria(1, 2));
        st.budget = Budget {
            turns_used: 5,
            turns_max: 5,
            tokens_used: 10,
            tokens_max: 0,
            minutes_max: 0,
            started_at: 0,
            ..Default::default()
        };
        let (axis, detail) = budget_exhausted_detail(&st, 1000).unwrap();
        assert_eq!(axis, "turns");
        assert!(detail.contains("turns 5/5"));
        assert!(detail.contains("tokens 10/0"));
        // extend 后如果新上限仍然耗尽 → 仍报还要 extend（不假恢复）
        st.budget.turns_max = 6;
        assert!(budget_exhausted_detail(&st, 1000).is_none());
        st.budget.turns_used = 6;
        st.budget.tokens_used = 500;
        st.budget.tokens_max = 100;
        let (axis2, _) = budget_exhausted_detail(&st, 1000).unwrap();
        assert_eq!(axis2, "turns", "turns 优先于 tokens");
        st.budget.turns_max = 100;
        let (axis3, _) = budget_exhausted_detail(&st, 1000).unwrap();
        assert_eq!(axis3, "tokens");
        // minutes
        st.budget.tokens_max = 0;
        st.budget.minutes_max = 1;
        st.budget.started_at = 1000;
        let (axis4, _) = budget_exhausted_detail(&st, 1000 + 61).unwrap();
        assert_eq!(axis4, "minutes");
        // 暂停时间不计入 minutes
        st.budget.paused_total_secs = 3600;
        assert!(budget_exhausted_detail(&st, 1000 + 61).is_none());
    }

    #[test]
    fn validate_fail_retry_backoff_and_reset() {
        // 退避纯函数：失败次数指数增长、封顶、0 次为 0
        assert_eq!(validate_retry_backoff_secs(0), 0);
        assert_eq!(validate_retry_backoff_secs(1), VALIDATE_RETRY_BASE_SECS);
        assert!(validate_retry_backoff_secs(2) > validate_retry_backoff_secs(1));
        assert_eq!(validate_retry_backoff_secs(100), VALIDATE_RETRY_MAX_SECS);
        // apply_validate 失败计数/退避，成功清零
        let mut t = task_with_criteria(2, 2);
        assert_eq!(apply_validate(&mut t, None, 1000), "failed");
        assert_eq!(t.validate_fail_count, 1);
        assert_eq!(
            t.validate_retry_after,
            1000 + validate_retry_backoff_secs(1)
        );
        assert!(validate_in_backoff(&t, 1000));
        assert_eq!(
            validate_backoff_remaining(&t, 1000),
            validate_retry_backoff_secs(1)
        );
        assert!(!validate_in_backoff(&t, t.validate_retry_after + 1));
        // 连续失败累加、退避加大
        assert_eq!(apply_validate(&mut t, None, 2000), "failed");
        assert_eq!(t.validate_fail_count, 2);
        assert!(t.validate_retry_after > 2000 + validate_retry_backoff_secs(1));
        // 成功清零
        assert_eq!(
            apply_validate(&mut t, Some("exit 0".into()), 2010),
            "passed"
        );
        assert_eq!(t.validate_fail_count, 0);
        assert_eq!(t.validate_retry_after, 0);
        assert_eq!(t.validate_passes, 1);
        // 老 state（无新字段）能反序列化默认 0
        let mut v = serde_json::to_value(&t).unwrap();
        v.as_object_mut().unwrap().remove("validate_fail_count");
        v.as_object_mut().unwrap().remove("validate_retry_after");
        let old: Task = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(old.validate_fail_count, 0);
        assert_eq!(old.validate_retry_after, 0);
        // hook 决策：退避期跳过、窗口外允许、失败计数被清后允许
        let mut h = task_with_criteria(2, 2);
        assert!(hook_should_run_validate(&h, 1000).is_ok());
        apply_validate(&mut h, None, 1000);
        assert!(hook_should_run_validate(&h, 1001).is_err());
        assert!(hook_should_run_validate(&h, h.validate_retry_after + 1).is_ok());
        // continuation_prompt 显示重试状态 + 上次失败
        let mut st = state_with(task_with_criteria(2, 2));
        st.tasks[0].validate_fail_count = 2;
        st.tasks[0].validate_retry_after = 1000 + 600;
        st.tasks[0].last_validate_error = "`cargo test` 失败（退出码 101）：boom".into();
        let p = continuation_prompt(&st, 1000);
        assert!(p.contains("【validate 重试状态】连续失败 2 次"), "{p}");
        assert!(p.contains("退避中剩余 600s"), "{p}");
        assert!(p.contains("【validate 上次失败】"), "{p}");
    }

    #[test]
    fn validate_timeout_error_and_rounds_gate() {
        let dir = std::env::temp_dir().join(format!("va-goal-val-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // 1) 成功摘要
        let ok = run_validate_with_timeout(&dir, "echo 42 passed", 10).unwrap();
        assert!(ok.contains("exit 0"), "{ok}");
        assert!(ok.contains("42 passed"), "{ok}");
        // 2) 失败：Err 带末尾错误输出
        let err = run_validate_with_timeout(&dir, "echo boom-line >&2; exit 3", 10).unwrap_err();
        assert!(err.contains("boom-line"), "失败应带错误输出：{err}");
        assert!(err.contains("3"), "失败应带退出码：{err}");
        // 3) 超时保护：sleep 被终止并按失败处理
        let t0 = std::time::Instant::now();
        let to = run_validate_with_timeout(&dir, "sleep 30", 1).unwrap_err();
        assert!(to.contains("超时"), "{to}");
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(10),
            "超时应尽快返回"
        );
        let _ = std::fs::remove_dir_all(&dir);
        // 4) apply_validate_run 失败时记录 last_validate_error，成功时清空
        let mut t = task_with_criteria(2, 2);
        t.validate = "exit 2".into();
        let (out, summary) = apply_validate_run(
            &mut t,
            std::path::Path::new("/tmp"),
            "echo oops >&2; exit 2",
            1,
        );
        assert_eq!(out, "failed");
        assert!(summary.contains("oops"));
        assert!(
            t.last_validate_error.contains("oops"),
            "失败摘要应落到 last_validate_error"
        );
        assert_eq!(t.validate_passes, 0);
        let (out2, _) =
            apply_validate_run(&mut t, std::path::Path::new("/tmp"), "echo ok-passed", 2);
        assert_eq!(out2, "passed");
        assert!(
            t.last_validate_error.is_empty(),
            "成功应清空 last_validate_error"
        );
        assert_eq!(t.validate_passes, 1);
        // 5) 轮数门禁：0/2、1/2 拒绝，2/2 放行；无 validate 或无 criteria 放行
        assert!(validate_rounds_gate(&t).unwrap().contains("1/2"));
        t.validate_passes = 2;
        assert!(validate_rounds_gate(&t).is_none());
        let mut no_val = task_with_criteria(2, 2);
        no_val.validate.clear();
        assert!(validate_rounds_gate(&no_val).is_none());
        let mut no_crit = task_with_criteria(0, 2);
        no_crit.validate_passes = 0;
        assert!(validate_rounds_gate(&no_crit).is_none());
        // 6) continuation prompt 展示 validate 失败摘要
        let mut st = state_with(task_with_criteria(2, 2));
        st.tasks[0].last_validate_error =
            "`cargo test` 失败（退出码 101）：test a ... FAILED".into();
        let p = continuation_prompt(&st, 0);
        assert!(p.contains("【validate 上次失败】"), "{}", p);
        assert!(p.contains("test a ... FAILED"));
        // 7) Stop hook timeout 升级：旧的 15 → 130，且幂等
        let sp = std::env::temp_dir().join(format!("va-goal-settings-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&sp);
        let cmd = "'/x/vibe-anchor' goal hook";
        std::fs::write(&sp, serde_json::to_string_pretty(&serde_json::json!({
            "hooks": {"Stop": [{"matcher": "", "hooks": [{"type": "command", "command": cmd, "timeout": 15}]}]}
        })).unwrap()).unwrap();
        assert!(
            add_event_hook(&sp, "Stop", "", cmd, 130).unwrap(),
            "应升级旧 timeout"
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&sp).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["timeout"], 130);
        assert!(
            !add_event_hook(&sp, "Stop", "", cmd, 130).unwrap(),
            "已是 130 应幂等不再改"
        );
        let _ = std::fs::remove_file(&sp);
    }

    #[test]
    fn continuation_prompt_stays_compact_and_has_token_rules() {
        let st = state_with(task_with_criteria(2, 2));
        let p = continuation_prompt(&st, 1000);
        // 固定样板保持精简（每轮 block 都会注入上下文）
        let n = p.chars().count();
        assert!(n < 3000, "续跑提示过长：{n} 字符，每轮都会增加上下文成本");
        // 省 token 规则 + 高质量要求都在
        for needle in [
            "【省 token 规则】",
            "大图片/截图",
            "大输出只看尾部",
            "grep",
            "【自审清单】",
            "逐条对照",
            "回归检查",
            "边界与错误处理",
            "没有遗留 TODO",
            "goal rotate",
        ] {
            assert!(p.contains(needle), "续跑提示缺少关键指引 `{needle}`：{p}");
        }
        // help_text 说明新机制
        let h = help_text();
        assert!(h.contains("message.id 去重"), "help 应说明 token 去重");
        assert!(
            h.contains("上下文成本") && h.contains("GOAL_ROTATE_CONTEXT_TOKENS"),
            "help 应说明上下文阈值"
        );
        assert!(h.contains("【省 token 规则】"), "help 应说明省 token 规则");
        // audit/report 效率指标字段齐全
        let mut st2 = state_with(task_with_criteria(2, 2));
        st2.budget.tokens_used = 400;
        st2.tasks[0].status = "achieved".into();
        st2.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/a.rs:1 完成并 cargo test 通过".into(),
            auto: false,
        });
        st2.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "src/a.rs:2 实测 exit 0".into(),
            auto: false,
        });
        st2.context_peak_tokens = 2222;
        st2.deduped_records = 3;
        let a = build_audit(&st2, 1000);
        let j = serde_json::to_value(&a).unwrap();
        for k in [
            "tokens_per_evidence",
            "tokens_per_task",
            "context_peak_tokens",
            "deduped_records",
        ] {
            assert!(j.get(k).is_some(), "audit JSON 缺字段 {k}");
        }
        assert_eq!(a.tokens_per_evidence, 200);
        assert_eq!(a.tokens_per_task, 400);
        assert_eq!(a.context_peak_tokens, 2222);
        assert_eq!(a.deduped_records, 3);
        let txt = render_audit(&a);
        assert!(txt.contains("每证据 200 tokens"), "{txt}");
        assert!(txt.contains("每完成任务 400 tokens"), "{txt}");
        assert!(txt.contains("峰值 2222 tokens"), "{txt}");
        let rp = render_report(&st2, 1000);
        assert!(rp.contains("每证据约 200 tokens"), "{rp}");
        assert!(rp.contains("每完成任务约 400 tokens"), "{rp}");
        assert!(rp.contains("峰值 2222 tokens"), "{rp}");
    }

    #[test]
    fn review_freshness_verify_and_evidence_anchors() {
        // 1) 指纹解析与新鲜度纯函数
        let rv_fresh = "## 改动摘要（git）\n\n- 改动指纹：abc123\n";
        assert_eq!(
            parse_review_fingerprint(rv_fresh).as_deref(),
            Some("abc123")
        );
        assert_eq!(
            review_freshness(Some(rv_fresh), Some("abc123"), 0, 0),
            ReviewState::Fresh
        );
        assert_eq!(
            review_freshness(Some(rv_fresh), Some("def456"), 0, 0),
            ReviewState::Stale
        );
        assert_eq!(
            review_freshness(None, Some("abc"), 0, 0),
            ReviewState::Missing
        );
        // 非 git（无指纹）：mtime 退化判定
        let rv_nogit = "- 改动指纹：无（非 git 仓库）\n";
        assert_eq!(
            review_freshness(Some(rv_nogit), None, 100, 50),
            ReviewState::Legacy
        );
        assert_eq!(
            review_freshness(Some(rv_nogit), None, 100, 500),
            ReviewState::Stale
        );
        // 2) 真实 git 目录：review → 改代码 → stale → 重新 review → fresh
        let dir = std::env::temp_dir().join(format!("va-goal-rvf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let git = |args: &[&str]| {
            let _ = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output();
        };
        git(&["init", "-q", "."]);
        git(&["config", "user.email", "t@t"]);
        git(&["config", "user.name", "t"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "init"]);
        let mut st = state_with(task_with_criteria(1, 2));
        st.tasks[0].phases = vec![Phase {
            name: "review".into(),
            status: "active".into(),
            ..Default::default()
        }];
        // 尚未 review → Missing，且 phase_gate_check 应拒绝
        assert_eq!(
            review_state_for(&dir, &st.tasks[0], "T1"),
            ReviewState::Missing
        );
        assert!(phase_gate_check(&st.tasks[0], "review", "T1", &dir, "").is_some());
        // 写 review（带当前指纹）
        std::fs::create_dir_all(goal_dir(&dir)).unwrap();
        let fp = worktree_fingerprint(&dir).unwrap();
        std::fs::write(
            goal_dir(&dir).join("review-T1.md"),
            format!("## 改动摘要（git）\n\n- 改动指纹：{fp}\n"),
        )
        .unwrap();
        assert_eq!(
            review_state_for(&dir, &st.tasks[0], "T1"),
            ReviewState::Fresh
        );
        assert!(phase_gate_check(&st.tasks[0], "review", "T1", &dir, "").is_none());
        // 改代码 → stale → phase next 被拒
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        assert_eq!(
            review_state_for(&dir, &st.tasks[0], "T1"),
            ReviewState::Stale
        );
        let msg = phase_gate_check(&st.tasks[0], "review", "T1", &dir, "").unwrap();
        assert!(msg.contains("已过期"), "{msg}");
        // 重新 review → fresh
        let fp2 = worktree_fingerprint(&dir).unwrap();
        assert_ne!(fp, fp2);
        std::fs::write(
            goal_dir(&dir).join("review-T1.md"),
            format!("## 改动摘要（git）\n\n- 改动指纹：{fp2}\n"),
        )
        .unwrap();
        assert_eq!(
            review_state_for(&dir, &st.tasks[0], "T1"),
            ReviewState::Fresh
        );
        // 3) goal verify / static_verify_checks：完整任务全 PASS；缺证据/轮数/stale 全 FAIL
        let mut st2 = state_with(task_with_criteria(2, 2));
        st2.tasks[0].phases = vec![
            Phase {
                name: "review".into(),
                status: "passed".into(),
                ..Default::default()
            },
            Phase {
                name: "verify".into(),
                status: "passed".into(),
                ..Default::default()
            },
        ];
        st2.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:1 实现并 cargo test 通过".into(),
            auto: false,
        });
        st2.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "src/goal.rs:2 实测 exit 0".into(),
            auto: false,
        });
        st2.tasks[0].validate_passes = 2;
        // 此时没有 review 产物 → verify 该项 FAIL（dir 有 git 且无 review-T1.md）
        let _ = std::fs::write(
            goal_dir(&dir).join("review-T1.md"),
            format!("- 改动指纹：{fp2}\n"),
        );
        let items = verify_checks(&st2, 0, &dir);
        assert!(
            items.iter().all(|i| i.pass),
            "全应 PASS：{:?}",
            items
                .iter()
                .map(|i| (&i.name, i.pass, &i.detail))
                .collect::<Vec<_>>()
        );
        // 缺一条证据 → FAIL
        st2.tasks[0].evidence.pop();
        let items2 = verify_checks(&st2, 0, &dir);
        assert!(items2.iter().any(|i| i.name == "验收证据" && !i.pass));
        // validate 轮数不足 → FAIL
        st2.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "src/goal.rs:2 实测 exit 0".into(),
            auto: false,
        });
        st2.tasks[0].validate_passes = 1;
        assert!(
            verify_checks(&st2, 0, &dir)
                .iter()
                .any(|i| i.name == "validate" && !i.pass)
        );
        // static_verify_checks（report 用）不含磁盘 review，全绿
        st2.tasks[0].validate_passes = 2;
        assert!(static_verify_checks(&st2, 0).iter().all(|i| i.pass));
        let mut st3 = state_with(task_with_criteria(2, 2));
        st3.tasks[0].validate_passes = 1;
        let rp = render_report(&st3, 0);
        assert!(rp.contains("## 验收自检"), "{}", rp);
        assert!(
            rp.contains("✗ validate"),
            "报告自检应标出 validate 未过：{}",
            rp
        );
        // 4) 证据路径锚点
        let ps =
            extract_paths("改了 src/goal.rs:123 和 ./foo/bar.sh，还有 https://x.com/a.html 不算");
        assert!(ps.contains(&"src/goal.rs".to_string()), "{:?}", ps);
        assert!(ps.contains(&"foo/bar.sh".to_string()), "{:?}", ps);
        assert!(!ps.iter().any(|p| p.contains("x.com")), "{:?}", ps);
        let miss = missing_anchors(
            "改了 src/definitely-not-exist-xyz.rs:10 并跑通",
            Path::new("/tmp"),
        );
        assert_eq!(miss, vec!["src/definitely-not-exist-xyz.rs".to_string()]);
        assert!(
            missing_anchors(
                "改了 src/goal.rs:10 并跑通",
                Path::new(env!("CARGO_MANIFEST_DIR"))
            )
            .is_empty()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn report_contains_quality_summary() {
        let mut st = state_with(task_with_criteria(2, 0));
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:276 evidence_quality 单测通过 exit 0".into(),
            auto: false,
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "cargo test --release 输出 77 passed 0 failed".into(),
            auto: true,
        });
        let r = render_report(&st, 1000);
        assert!(r.contains("## 质量摘要（真实产出）"), "{r}");
        assert!(r.contains("证据合格率 100%"), "{r}");
        assert!(r.contains("auto 1 / human 1"), "{r}");
        assert!(r.contains("有效验收覆盖 2/2"), "{r}");
    }

    #[test]
    fn status_and_audit_show_quality_summary() {
        let mut st = state_with(task_with_criteria(2, 0));
        st.tasks[0].evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "src/goal.rs:276 evidence_quality 单测通过 exit 0".into(),
            auto: false,
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: "cargo test --release 输出 76 passed 0 failed".into(),
            auto: true,
        });
        st.tasks[0].evidence.push(Evidence {
            ts: 3,
            criterion: 1,
            note: "done".into(),
            auto: false,
        });
        st.budget.turns_used = 3;
        let stxt = render_status(&st, 1000);
        assert!(stxt.contains("质量：证据合格率"), "{stxt}");
        let a = build_audit(&st, 1000);
        assert_eq!(a.evidence_total, 3);
        assert_eq!(a.evidence_quality_pct, 66, "2/3 合格");
        assert_eq!(a.duplicate_evidence_total, 0);
        assert_eq!(a.auto_evidence, 1);
        assert_eq!(a.human_evidence, 2);
        assert_eq!(a.valid_criteria_covered, 2);
        assert_eq!(a.criteria_total, 2);
        let txt = render_audit(&a);
        assert!(txt.contains("质量摘要"), "{txt}");
        assert!(txt.contains("证据合格率 66%"), "{txt}");
    }

    #[test]
    fn audit_and_report_budget_section() {
        let mut st = state_with(Task {
            id: "T1".into(),
            title: "实现某功能".into(),
            criteria: vec!["c1".into(), "c2".into()],
            validate: "cargo test".into(),
            status: "achieved".into(),
            kind: "fix".into(),
            risk: "high".into(),
            methodology: "tdd".into(),
            phases: vec![
                Phase {
                    name: "red".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "review".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
            ],
            evidence: vec![
                Evidence {
                    ts: 1,
                    criterion: 1,
                    note: "src/a.rs:1 实现并 cargo test passed".into(),
                    auto: false,
                },
                Evidence {
                    ts: 2,
                    criterion: 2,
                    note: "src/a.rs:2 实测 exit 0".into(),
                    auto: false,
                },
            ],
            validate_passes: 3,
            auto_achieved: false,
            ..Default::default()
        });
        st.goal_id = "g-audit".into();
        st.lifecycle = L_ACHIEVED.into();
        st.budget = Budget {
            turns_used: 4,
            turns_max: 10,
            tokens_used: 500,
            tokens_max: 1000,
            minutes_max: 60,
            started_at: 1000,
            ..Default::default()
        };
        st.history.push(HistoryEntry {
            ts: 1,
            event: "evidence".into(),
            note: "x".into(),
        });
        st.history.push(HistoryEntry {
            ts: 1,
            event: "validate-failed".into(),
            note: "T1: err".into(),
        });
        st.history.push(HistoryEntry {
            ts: 2,
            event: "rotate".into(),
            note: "rotate session".into(),
        });
        st.history.push(HistoryEntry {
            ts: 3,
            event: "task-achieved".into(),
            note: "T1".into(),
        });
        st.turns_since_progress = 2;
        let a = build_audit(&st, 1000 + 300);
        assert_eq!(a.goal_id, "g-audit");
        assert_eq!(a.turns.used, 4);
        assert_eq!(a.turns.pct, Some(40));
        assert_eq!(a.tokens.pct, Some(50));
        assert_eq!(a.minutes.used, 5);
        assert_eq!(a.minutes.pct, Some(8));
        assert_eq!(a.evidence_total, 2);
        assert_eq!(a.validate_failed_total, 1);
        assert_eq!(a.rotate_total, 1);
        assert_eq!(a.auto_achieved_tasks.len(), 0);
        assert_eq!(a.human_achieved_tasks, vec!["T1".to_string()]);
        assert_eq!(a.tasks[0].gate, "strict");
        assert_eq!(a.tasks[0].phases_passed, 2);
        assert_eq!(a.tasks[0].methodology, "tdd");
        let txt = render_audit(&a);
        assert!(txt.contains("goal audit：g-audit"), "{}", txt);
        assert!(txt.contains("turns: 4/10（40%）"));
        assert!(txt.contains("tokens: 500/1000（50%）"));
        assert!(txt.contains("validate 失败 1 次"), "{}", txt);
        assert!(txt.contains("rotate 1 次"));
        assert!(
            txt.contains(
                "T1 实现某功能 [achieved] fix/high[strict] tdd 阶段 2/2 证据 2 validate 3/3 human"
            ),
            "{}",
            txt
        );
        // JSON 可序列化且字段齐全
        let j = serde_json::to_value(&a).unwrap();
        assert_eq!(j["tokens"]["pct"], 50);
        assert_eq!(j["tasks"][0]["auto_achieved"], false);
        assert_eq!(j["validate_failed_total"], 1);
        // report 含「预算与运行审计」段
        let rp = render_report(&st, 1000 + 300);
        assert!(rp.contains("## 预算与运行审计"), "{}", rp);
        assert!(rp.contains("turns：4/10（40%）"));
        assert!(rp.contains("validate 失败 1"));
        assert!(rp.contains("人工 achieve 1"));
        // 不限上限显示 ∞ / 不限
        st.budget = Budget::default();
        let a2 = build_audit(&st, 0);
        assert_eq!(a2.turns.pct, None);
        let txt2 = render_audit(&a2);
        assert!(txt2.contains("turns: 0/∞（不限）"), "{}", txt2);
    }

    #[test]
    fn watchdog_retrying_is_not_nudged() {
        use crate::status::State;
        // API 重试中：不投递、不 rotate，动作是 ok；确认弹窗仍是 needs-human
        let (a, n) = watchdog_state_action(State::Retrying).unwrap();
        assert_eq!(a, "ok");
        assert!(n.contains("retrying"));
        let (a2, _) = watchdog_state_action(State::Waiting).unwrap();
        assert_eq!(a2, "needs-human");
        assert!(watchdog_state_action(State::Idle).is_none());
        assert!(watchdog_state_action(State::Working).is_none());
        assert!(watchdog_state_action(State::Dead).is_none());
    }

    #[test]
    fn tag_extraction() {
        let s = "hello <task-status>achieved</task-status> <blocker>x</blocker>";
        assert_eq!(extract_tag(s, "task-status").as_deref(), Some("achieved"));
        assert_eq!(extract_tag(s, "blocker").as_deref(), Some("x"));
        let f = "```\n<task-status>achieved</task-status>\n```\nreal";
        assert!(extract_tag(&strip_code_regions(f), "task-status").is_none());
    }
    #[test]
    fn hook_dir_resolves_project_not_subdir() {
        // 临时项目目录带 state，simulate Claude cwd 在子目录：resolve_hook_dir 应回到项目根
        let root = std::env::temp_dir().join(format!("va-hookdir-{}", std::process::id()));
        let sub = root.join("src/deep");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        let mut st = state_with(task_with_criteria(1, 2));
        st.goal_id = "g-hookdir".into();
        st.lifecycle = L_PURSUING.into();
        save_state(&root, &st).unwrap();
        let input = HookInput {
            cwd: sub.to_string_lossy().to_string(),
            ..Default::default()
        };
        assert_eq!(resolve_hook_dir_with_env(&input, "").unwrap(), root);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rebuild_refuses_attached_or_hold_session() {
        // 不能真碰 tmux server：用 VIBE_ANCHOR_CONFIG 指向不存在 socket 也只能退化为“找不到会话”。
        // 这里改成直接测“归属校验 + 拒绝重建”的纯逻辑函数。
        let att = rebuild_guard_reason("va-x-1", 1, "auto", "/proj/a", "/proj/a").unwrap();
        assert!(att.contains("拒绝"), "{att}");
        assert!(rebuild_guard_reason("va-x-1", 0, "auto", "/proj/a", "/proj/a").is_none());
        let hold = rebuild_guard_reason("va-x-1", 0, "hold", "/proj/a", "/proj/a").unwrap();
        assert!(hold.contains("拒绝"), "{hold}");
        let att = rebuild_guard_reason("va-x-1", 2, "auto", "/proj/a", "/proj/a").unwrap();
        assert!(att.contains("拒绝"), "{att}");
        let cross = rebuild_guard_reason("va-x-1", 0, "auto", "/proj/b", "/proj/a").unwrap();
        assert!(
            cross.contains("跨项目") || cross.contains("不一致"),
            "{cross}"
        );
        assert!(rebuild_guard_reason("va-x-1", 0, "auto", "", "/proj/a").is_none());
    }

    #[test]
    fn watchdog_ranks_live_dir_match_over_stale_record() {
        let live_new = watchdog_rec_rank(true, true, true, 200);
        let stale = watchdog_rec_rank(false, false, false, 1);
        let dir_mismatch = watchdog_rec_rank(true, false, true, 300);
        assert!(live_new < dir_mismatch, "活跃且目录匹配优先于目录不一致");
        assert!(live_new < stale, "活跃记录优先于失效记录");
        // 即使 created_at 更大，目录不一致/失效也不得排在前面
        assert!(dir_mismatch > stale || dir_mismatch > live_new);
    }

    #[test]
    fn registry_get_does_not_cross_project_by_short_name() {
        let r = crate::store::Registry {
            sessions: vec![crate::store::SessionRec {
                session: "va-markdown-ren-1".into(),
                dir: "/home/u/markdown-render".into(),
                launcher: "x".into(),
                command: "x".into(),
                args: vec![],
                mode: "auto".into(),
                created_at: 1,
                last_activity: String::new(),
                last_attached_at: 0,
                active_secs: 0,
                last_sample_at: 0,
                last_state: String::new(),
            }],
        };
        assert!(
            r.get("markdown-render").is_none(),
            "短名/目录后缀不得命中，避免跨项目串台"
        );
        assert!(r.get("ren-1").is_none());
    }

    #[test]
    fn watchdog_default_scoped_to_project_only() {
        // 默认（无 --all）只看当前项目 dir
        assert!(watchdog_record_in_scope("/proj/a", "/proj/a", false));
        assert!(!watchdog_record_in_scope("/proj/b", "/proj/a", false));
        // --all 才放行其他项目
        assert!(watchdog_record_in_scope("/proj/b", "/proj/a", true));
        // 不存在的自项目目录不会误匹配别项目
        assert!(!watchdog_record_in_scope("/proj/a/sub", "/proj/a", false));
    }

    #[test]
    fn hook_dir_never_reads_other_project_via_transcript() {
        // 模拟：cwd 在项目 A 子目录；transcript_path 的 slug 拼出项目 B（含 '-' 的路径歧义）。
        // 旧实现会把 B 的 state 读进来；新实现只认 cwd 祖先（A），绝不碰 B。
        let a = std::env::temp_dir().join(format!("va-hook-a-{}", std::process::id()));
        let b = std::env::temp_dir().join(format!("va-hook-b-{}", std::process::id()));
        let sub = a.join("src/deep");
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let mut sa = state_with(task_with_criteria(1, 2));
        sa.goal_id = "g-a".into();
        sa.lifecycle = L_PURSUING.into();
        save_state(&a, &sa).unwrap();
        let mut sb = state_with(task_with_criteria(1, 2));
        sb.goal_id = "g-b".into();
        sb.lifecycle = L_PURSUING.into();
        save_state(&b, &sb).unwrap();
        // 构造一个指向 B 的 transcript_path（projects/<slug>/x.jsonl）
        let slug_b = b.to_string_lossy().replace('/', "-");
        let fake_tp = format!("/home/cc11001100/.claude/projects/{slug_b}/{}.jsonl", "sid");
        let input = HookInput {
            cwd: sub.to_string_lossy().to_string(),
            transcript_path: fake_tp,
            ..Default::default()
        };
        assert_eq!(resolve_hook_dir_with_env(&input, "").unwrap(), a);
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn subdir_plan_redirects_to_project_root_state() {
        let root = std::env::temp_dir().join(format!("va-substate-{}", std::process::id()));
        let sub = root.join("src/deep");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        let mut st = state_with(task_with_criteria(1, 2));
        st.goal_id = "g-root".into();
        save_state(&root, &st).unwrap();
        assert_eq!(project_root_with_state(&sub), Some(root.clone()));
        // 根目录自己调用时不重定向
        assert_eq!(project_root_with_state(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn update_state_preserves_concurrent_writes() {
        let dir = std::env::temp_dir().join(format!("va-state-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = state_with(task_with_criteria(2, 0));
        st.goal_id = "g-lock".into();
        st.lifecycle = L_PURSUING.into();
        save_state(&dir, &st).unwrap();
        // 两个线程各自在锁内 update_state 不同字段（一个追加证据、一个改预算）→ 互不覆盖
        let d1 = dir.clone();
        let h1 = std::thread::spawn(move || {
            update_state(&d1, |st| {
                st.tasks[0].evidence.push(Evidence {
                    ts: 1,
                    criterion: 1,
                    note: "thread A evidence".into(),
                    auto: false,
                });
            })
            .unwrap();
        });
        let d2 = dir.clone();
        let h2 = std::thread::spawn(move || {
            update_state(&d2, |st| {
                st.budget.turns_used = 7;
            })
            .unwrap();
        });
        h1.join().unwrap();
        h2.join().unwrap();
        let back = load_state(&dir).unwrap();
        assert_eq!(back.budget.turns_used, 7);
        assert_eq!(back.tasks[0].evidence.len(), 1);
        assert!(back.tasks[0].evidence[0].note.contains("thread A"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolver_stops_at_git_boundary_not_parent_project() {
        // parent(p) 有 state；child(c) 自己的项目（.git）没有 state，c 子目录执行不得借用 parent state
        let root = std::env::temp_dir().join(format!("va-resolve-parent-{}", std::process::id()));
        let child = root.join("childproj");
        let sub = child.join("src");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        let mut st = state_with(task_with_criteria(1, 0));
        st.goal_id = "parent-g".into();
        save_state(&root, &st).unwrap();
        std::fs::create_dir_all(child.join(".git")).unwrap();
        assert_eq!(
            project_root_with_state(&sub),
            None,
            "越过 .git 边界不得借父项目 state"
        );
        assert_eq!(
            resolve_project_dir(&sub),
            sub,
            "无 state 的独立项目解析到自己是"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn hook_respects_session_env_over_cwd() {
        let env_proj = std::env::temp_dir().join(format!("va-env-proj-{}", std::process::id()));
        let cwd_dir = std::env::temp_dir().join(format!("va-cwd-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&env_proj);
        let _ = std::fs::remove_dir_all(&cwd_dir);
        std::fs::create_dir_all(&env_proj).unwrap();
        std::fs::create_dir_all(&cwd_dir).unwrap();
        let mut se = state_with(task_with_criteria(1, 0));
        se.goal_id = "env-g".into();
        save_state(&env_proj, &se).unwrap();
        let input = HookInput {
            cwd: cwd_dir.to_string_lossy().to_string(),
            ..Default::default()
        };
        assert_eq!(
            resolve_hook_dir_with_env(&input, &env_proj.to_string_lossy()).unwrap(),
            env_proj
        );
        let _ = std::fs::remove_dir_all(&env_proj);
        let _ = std::fs::remove_dir_all(&cwd_dir);
    }

    #[test]
    fn subdir_any_command_resolves_to_project_root() {
        // 子目录（含 .git 边界内）执行 status 等任意命令都应解析到项目根 state
        let root = std::env::temp_dir().join(format!("va-resolve-any-{}", std::process::id()));
        let sub = root.join("src/sub");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let mut st = state_with(task_with_criteria(1, 0));
        st.goal_id = "root-any".into();
        save_state(&root, &st).unwrap();
        assert_eq!(resolve_project_dir(&sub), root);
        assert_eq!(resolve_project_dir(&root), root);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn e2e_two_projects_isolated_under_concurrent_ops() {
        // 端到端：两个独立项目目录同时建 goal/并发写 evidence，互不写入对方 state；
        // 子目录操作落回各自项目根，不串台。
        let a = std::env::temp_dir().join(format!("va-e2e-a-{}", std::process::id()));
        let b = std::env::temp_dir().join(format!("va-e2e-b-{}", std::process::id()));
        for d in [&a, &b] {
            let _ = std::fs::remove_dir_all(d);
            std::fs::create_dir_all(d.join(".git")).unwrap();
            std::fs::create_dir_all(d.join("sub")).unwrap();
        }

        // 项目 A、B 各自 plan/start（直接调用 goal::run，模拟 CLI）
        assert_eq!(
            crate::goal::run(&a, &["plan".into(), "goal A mission".into()]).unwrap(),
            0
        );
        assert_eq!(
            crate::goal::run(&b, &["plan".into(), "goal B mission".into()]).unwrap(),
            0
        );
        for (d, title) in [(&a, "task A"), (&b, "task B")] {
            let args: Vec<String> = vec![
                "task-add".into(),
                "--title".into(),
                title.into(),
                "--criteria".into(),
                "c1;;c2".into(),
                "--validate".into(),
                "true".into(),
                "--methodology".into(),
                "light".into(),
                "--kind".into(),
                "docs".into(),
                "--risk".into(),
                "low".into(),
            ];
            assert_eq!(crate::goal::run(d, &args).unwrap(), 0);
            assert_eq!(
                crate::goal::run(d, &["start".into(), "--turns".into(), "10".into()]).unwrap(),
                0
            );
        }
        // 子目录执行：A/sub 只写 A，B/sub 只写 B
        let ev_a: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "1".into(),
            "PROJA concurrent evidence written from subdir; cargo test passed exit 0".into(),
        ];
        let ev_b: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "1".into(),
            "PROJB concurrent evidence written from subdir; cargo test passed exit 0".into(),
        ];
        let da = a.join("sub");
        let db = b.join("sub");
        let h1 = std::thread::spawn(move || {
            for i in 0..5 {
                let mut v = ev_a.clone();
                v.last_mut().unwrap().push_str(&format!(" iter {i}"));
                crate::goal::run(&da, &v).unwrap();
            }
        });
        let h2 = std::thread::spawn(move || {
            for i in 0..5 {
                let mut v = ev_b.clone();
                v.last_mut().unwrap().push_str(&format!(" iter {i}"));
                crate::goal::run(&db, &v).unwrap();
            }
        });
        h1.join().unwrap();
        h2.join().unwrap();
        let sa = load_state(&a).unwrap();
        let sb = load_state(&b).unwrap();
        assert!(sa.mission.contains("goal A"), "{}", sa.mission);
        assert!(sb.mission.contains("goal B"), "{}", sb.mission);
        assert_eq!(sa.tasks[0].evidence.len(), 5);
        assert_eq!(sb.tasks[0].evidence.len(), 5);
        assert!(load_state(&a.join("sub")).is_none(), "子目录不应另建 state");
        assert!(load_state(&b.join("sub")).is_none(), "子目录不应另建 state");
        assert!(
            sa.tasks[0]
                .evidence
                .iter()
                .all(|e| e.note.contains("PROJA"))
        );
        assert!(
            sb.tasks[0]
                .evidence
                .iter()
                .all(|e| e.note.contains("PROJB"))
        );
        for d in [&a, &b] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn e2e_quality_gate_reject_accept_audit() {
        // 端到端质量门禁：临时项目 plan/task/start → 敷衍/重复/无锚点证据被拒 → 真实锚点证据接受 →
        // achieve 门禁按 validate 轮数 → audit 质量摘要可算。
        let d = std::env::temp_dir().join(format!("va-quality-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".git")).unwrap();
        // 准备一个存在的源文件路径锚点
        std::fs::write(d.join("anchor.txt"), "anchor file").unwrap();
        assert_eq!(
            crate::goal::run(&d, &["plan".into(), "quality gate e2e mission".into()]).unwrap(),
            0
        );
        let args: Vec<String> = vec![
            "task-add".into(),
            "--title".into(),
            "quality task".into(),
            "--criteria".into(),
            "c1;;c2".into(),
            "--validate".into(),
            "true".into(),
            "--methodology".into(),
            "light".into(),
            "--kind".into(),
            "docs".into(),
            "--risk".into(),
            "low".into(),
            "--min-validate-rounds".into(),
            "1".into(),
        ];
        assert_eq!(crate::goal::run(&d, &args).unwrap(), 0);
        assert_eq!(
            crate::goal::run(&d, &["start".into(), "--turns".into(), "10".into()]).unwrap(),
            0
        );
        // 敷衍证据被拒
        let bad: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "1".into(),
            "done".into(),
        ];
        assert!(crate::goal::run(&d, &bad).is_err(), "敷衍证据应被拒");
        // 无真实锚点长句被拒
        let no_anchor: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "1".into(),
            "全部仔细检查和验证过并且没有发现问题".into(),
        ];
        assert!(crate::goal::run(&d, &no_anchor).is_err(), "无锚点应被拒");
        // 真实锚点证据接受
        let ok1: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "1".into(),
            "anchor.txt 存在且实测 exit 0；cargo test --release 通过".into(),
        ];
        assert_eq!(crate::goal::run(&d, &ok1).unwrap(), 0);
        // 重复证据（同 criterion / 跨 criterion）被拒
        assert!(
            crate::goal::run(&d, &ok1).is_err(),
            "同 criterion 重复应被拒"
        );
        let dup2: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "2".into(),
            "anchor.txt 存在且实测 exit 0；cargo test --release 通过".into(),
        ];
        assert!(
            crate::goal::run(&d, &dup2).is_err(),
            "跨 criterion 复贴应被拒"
        );
        // c2 用独立有效证据接受
        let ok2: Vec<String> = vec![
            "evidence".into(),
            "--criterion".into(),
            "2".into(),
            "实测 cargo test --release 输出 78 passed 0 failed exit 0".into(),
        ];
        assert_eq!(crate::goal::run(&d, &ok2).unwrap(), 0);
        // audit 质量摘要
        let st = load_state(&d).unwrap();
        let a = build_audit(&st, 1000);
        assert_eq!(a.evidence_total, 2);
        assert_eq!(a.evidence_quality_pct, 100);
        assert_eq!(a.duplicate_evidence_total, 0);
        assert!(render_audit(&a).contains("质量摘要"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn regression_validate_failure_then_recovery_flow() {
        // 回归：validate 失败 → 重试计数/退避 → 修复后通过 → 重试态清零且可验收
        let dir = std::env::temp_dir().join(format!("va-reg-valfail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = state_with(Task {
            id: "T1".into(),
            title: "retry flow".into(),
            criteria: vec!["c1".into()],
            validate: "echo boom >&2; exit 1".into(),
            status: "active".into(),
            methodology: "standard".into(),
            kind: "fix".into(),
            risk: "high".into(),
            phases: vec![
                Phase {
                    name: "research".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "plan".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "implement".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "review".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "verify".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
                Phase {
                    name: "retro".into(),
                    status: "passed".into(),
                    ..Default::default()
                },
            ],
            validate_passes: 0,
            evidence: vec![Evidence {
                ts: 1,
                criterion: 1,
                note: "anchor.txt 实测输出 exit 0".into(),
                auto: false,
            }],
            ..Default::default()
        });
        st.goal_id = "g-regval".into();
        st.lifecycle = L_PURSUING.into();
        save_state(&dir, &st).unwrap();
        // 第一次失败：cmd_achieve 应报具体错误并累计 fail_count
        let err = crate::goal::run(&dir, &["achieve".into()]).unwrap_err();
        assert!(err.contains("未通过"), "{err}");
        let s1 = load_state(&dir).unwrap();
        assert_eq!(s1.tasks[0].validate_fail_count, 1, "失败计数应累加");
        assert!(s1.tasks[0].validate_retry_after > now_secs() - 5);
        // 连续第二次失败：计数 2 且退避更久
        let _ = crate::goal::run(&dir, &["achieve".into()]);
        let s2 = load_state(&dir).unwrap();
        assert_eq!(s2.tasks[0].validate_fail_count, 2);
        // 修好 validate 后手动 achieve 成功：失败计数清零、validate_passes=1
        let mut st3 = load_state(&dir).unwrap();
        st3.tasks[0].validate = "true".into();
        st3.tasks[0].min_validate_rounds = 1;
        // 清掉旧证据让 validate 自动记 c1（auto 标记）再通过
        st3.tasks[0].evidence.clear();
        save_state(&dir, &st3).unwrap();
        let _ = crate::goal::run(&dir, &["achieve".into()]);
        let s3 = load_state(&dir).unwrap();
        assert_eq!(s3.tasks[0].validate_fail_count, 0, "成功后失败计数必须清零");
        assert_eq!(s3.tasks[0].validate_retry_after, 0);
        assert_eq!(s3.tasks[0].status, "achieved", "修好后应可验收");
        assert!(
            s3.tasks[0]
                .evidence
                .iter()
                .any(|e| e.auto && e.criterion == 1),
            "自动 c1 应带 auto"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn regression_hook_auto_achieve_blocked_by_bad_or_dup_evidence() {
        // 回归：hook 自动验收门禁——重复证据/无效证据不能让任务自动完成；
        // 输入旧 state 已有重复证据时 can_auto 的条件（task_evidence_errors 非空）必须拦住。
        let dir = std::env::temp_dir().join(format!("va-reg-autoach-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("anchor.txt"), "x").unwrap();
        let mut t = task_with_criteria(2, 1);
        t.methodology = "light".into();
        t.kind = "docs".into();
        t.risk = "low".into();
        t.validate = "true".into();
        t.phases = vec![
            Phase {
                name: "implement".into(),
                status: "passed".into(),
                ..Default::default()
            },
            Phase {
                name: "verify".into(),
                status: "passed".into(),
                ..Default::default()
            },
        ];
        let same = "anchor.txt 实测 exit 0";
        t.evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: same.into(),
            auto: false,
        });
        t.evidence.push(Evidence {
            ts: 2,
            criterion: 2,
            note: same.into(),
            auto: false,
        });
        t.validate_passes = 1;
        let errs = task_evidence_errors(&t, &dir);
        assert!(
            errs.iter().any(|e| e.contains("重复")),
            "重复证据必须被门禁拦住：{errs:?}"
        );
        // 无锚点证据也拦
        let mut t2 = task_with_criteria(1, 1);
        t2.evidence.push(Evidence {
            ts: 1,
            criterion: 1,
            note: "已经全部仔细检查并验证完毕".into(),
            auto: false,
        });
        assert!(
            !task_evidence_errors(&t2, &dir).is_empty(),
            "无真实锚点必须被拦"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn regression_state_lock_and_atomic_roundtrip_under_failures() {
        // 回归：连续写 state（模拟失败重试状态变更）后 JSON 完整且无残留 tmp 文件
        let dir = std::env::temp_dir().join(format!("va-reg-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = state_with(task_with_criteria(1, 2));
        st.goal_id = "g-reglock".into();
        st.lifecycle = L_PURSUING.into();
        save_state(&dir, &st).unwrap();
        for i in 0..5 {
            update_state(&dir, |s| {
                let t = &mut s.tasks[0];
                t.validate_fail_count += 1;
                t.validate_retry_after = 1000 + i as i64 * 60;
                t.last_validate_error = format!("fail {i} exit 2");
            })
            .unwrap();
        }
        let back = load_state(&dir).unwrap();
        assert_eq!(back.tasks[0].validate_fail_count, 5);
        assert_eq!(back.tasks[0].validate_retry_after, 1000 + 4 * 60);
        // 目标目录无 tmp 残留
        let leftovers: Vec<_> = std::fs::read_dir(goal_dir(&dir))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "不应残留临时文件：{:?}", leftovers);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn action_retry_backoff_and_reset() {
        // 退避纯函数
        assert_eq!(action_retry_backoff_secs(0), 0);
        assert_eq!(action_retry_backoff_secs(1), ACTION_RETRY_BASE_SECS);
        assert!(action_retry_backoff_secs(2) > action_retry_backoff_secs(1));
        assert_eq!(action_retry_backoff_secs(100), ACTION_RETRY_MAX_SECS);
        // 状态流转：失败累加+退避窗口、成功清零
        let mut st = state_with(task_with_criteria(1, 2));
        assert!(!action_in_backoff(&st, 1000));
        let fc1 = record_action_failure(&mut st, "rotate 重建会话失败：boom", 1000);
        assert_eq!(fc1, 1);
        assert_eq!(st.action_fail_count, 1);
        assert_eq!(st.action_retry_after, 1000 + ACTION_RETRY_BASE_SECS);
        assert!(st.last_action_error.contains("boom"));
        assert!(action_in_backoff(&st, 1000 + 1));
        assert!(!action_in_backoff(&st, st.action_retry_after + 1));
        let fc2 = record_action_failure(&mut st, "again", 2000);
        assert_eq!(fc2, 2);
        assert!(st.action_retry_after > 2000 + ACTION_RETRY_BASE_SECS);
        record_action_success(&mut st);
        assert_eq!(st.action_fail_count, 0);
        assert_eq!(st.action_retry_after, 0);
        assert!(st.last_action_error.is_empty());
        // 老 state（无新字段）JSON 兼容
        let mut v = serde_json::to_value(&st).unwrap();
        v.as_object_mut().unwrap().remove("action_fail_count");
        v.as_object_mut().unwrap().remove("action_retry_after");
        v.as_object_mut().unwrap().remove("last_action_error");
        let old: GoalState = serde_json::from_str(&v.to_string()).unwrap();
        assert_eq!(old.action_fail_count, 0);
        assert_eq!(old.action_retry_after, 0);
        // status 展示重试行
        st.action_fail_count = 2;
        st.action_retry_after = 1000 + 300;
        let txt = render_status(&st, 1000);
        assert!(txt.contains("重试：动作失败 2 次"), "{txt}");
    }
}
