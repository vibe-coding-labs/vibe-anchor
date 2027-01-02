//! 自动更新的「调度层」：开关判定、按间隔缓存、后台 tick 与自动安装。
//!
//! 真正的下载/校验/替换在 `update.rs`（`vibe-anchor update` 子命令），
//! 这里只负责决定「现在该不该去 GitHub 看一下」，并复用同一套检查与安装逻辑。
//!
//! 设计约束：
//! - **默认开启**：`[update].enabled` 默认 true，连 GitHub Releases 检测新版本；
//! - **不阻塞**：CLI 启动时的检查只做「到期就后台拉起 `vc _tick`」，绝不在用户命令路径上
//!   等网络；真正的请求跑在独立子进程里（systemd update.timer 每分钟也会调它）；
//! - **按间隔节流**：检查结果写 `<state>/update-check.json`，未到 `interval_hours` 不发请求；
//! - **失败不破坏**：网络失败只记一条带 error 的状态与事件，不删旧状态、不换二进制；
//!   自动安装复用 `update::run`（SHA256 校验 + `.prev` 备份 + `--version` 自检回滚）。
//!
//! 环境变量（优先级高于配置文件）：
//!   VIBE_ANCHOR_AUTO_UPDATE=0|off|false|no        关闭自动更新
//!   VIBE_ANCHOR_AUTO_UPDATE=1|on|true|yes|force   强制开启（即使配置写了 false）
//!   VIBE_ANCHOR_UPDATE_INTERVAL_HOURS=N           覆盖检查间隔

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::config::UpdateConfig;
use crate::events;
use crate::launch::state_dir;
use crate::util::now_secs;

pub const CHECK_FILE: &str = "update-check.json";
pub const LOCK_FILE: &str = "update-tick.lock";
/// 锁的过期时间：持锁进程崩溃不会永久卡住后续检查（与 `util::FileLock` 共用）。
pub const LOCK_STALE_SECS: i64 = crate::util::LOCK_STALE_SECS;

fn env_flag(names: &[&str]) -> Option<String> {
    for n in names {
        if let Ok(v) = std::env::var(n) {
            let v = v.trim().to_ascii_lowercase();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

/// `VIBE_ANCHOR_AUTO_UPDATE` 的解析：显式关 → Some(false)，显式开 → Some(true)，未设 → None。
pub fn env_override() -> Option<bool> {
    let raw = env_flag(&["VIBE_ANCHOR_AUTO_UPDATE"])?;
    match raw.as_str() {
        "0" | "off" | "false" | "no" | "disable" | "disabled" => Some(false),
        "1" | "on" | "true" | "yes" | "enable" | "enabled" | "force" => Some(true),
        _ => None,
    }
}

/// 最终生效的开关：环境变量显式设置优先，否则取配置（默认 true）。
pub fn is_enabled(cfg: &UpdateConfig) -> bool {
    env_override().unwrap_or(cfg.enabled)
}

/// 最终生效的检查间隔小时数：`VIBE_ANCHOR_UPDATE_INTERVAL_HOURS` 优先。
pub fn interval_hours(cfg: &UpdateConfig) -> u64 {
    env_flag(&["VIBE_ANCHOR_UPDATE_INTERVAL_HOURS"])
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(cfg.interval_hours)
}

pub fn check_path() -> PathBuf {
    state_dir().join(CHECK_FILE)
}

/// 上次检查的落盘内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckState {
    pub last_check: i64,
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    pub latest_url: String,
    /// 上次检查的失败信息（非空表示上次失败了）
    pub error: String,
    /// 上一次 tick 是否真的请求了 GitHub（false = 未到期/刚检查过）
    pub checked: bool,
}

impl CheckState {
    pub fn to_json(&self) -> Value {
        json!({
            "last_check": self.last_check,
            "current": self.current,
            "latest": self.latest,
            "update_available": self.update_available,
            "latest_url": self.latest_url,
            "error": self.error,
            "checked": self.checked,
        })
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        let last_check = v.get("last_check")?.as_i64()?;
        let current = v.get("current")?.as_str()?.to_string();
        let latest = v.get("latest")?.as_str()?.to_string();
        let update_available = v
            .get("update_available")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let latest_url = v
            .get("latest_url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let error = v
            .get("error")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let checked = v.get("checked").and_then(|x| x.as_bool()).unwrap_or(true);
        Some(CheckState {
            last_check,
            current,
            latest,
            update_available,
            latest_url,
            error,
            checked,
        })
    }
}

/// 读上次检查状态：文件缺失/损坏都视为「从未检查」（不会因此阻断 tick）。
pub fn read_state(path: &Path) -> Option<CheckState> {
    let text = fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    CheckState::from_json(&v)
}

/// 原子写状态：先写 `<file>.tmp` 再 rename，避免半截 JSON 被下次读到。
pub fn write_state(path: &Path, st: &CheckState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建状态目录失败 {}：{e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, st.to_json().to_string())
        .map_err(|e| format!("写入 {} 失败：{e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("替换 {} 失败：{e}", path.display()))
}

/// 是否已到检查时间。规则：
/// - 从未检查过 → 立即检查；
/// - 有上次记录（无论成败；失败同样节流，避免网络故障时狂试）→ 距离上次 ≥ interval 小时；
/// - `interval_hours = 0` 表示关闭定时检查（永不 due）。
pub fn is_due(prev: Option<&CheckState>, interval: u64, now: i64) -> bool {
    if interval == 0 {
        return false;
    }
    let Some(st) = prev else {
        return true;
    };
    let age = now.saturating_sub(st.last_check);
    age >= (interval as i64).saturating_mul(3600)
}

/// tick 互斥锁：并发命令 / 定时器同时到期时，只让一个真的去请求 GitHub。
/// 底层复用 `util::FileLock`（O_EXCL + pid/token 内容 + 过期回收前校验持有者 +
/// Drop 只删 token 匹配的锁），不会误删别人刚新建的锁。
pub type TickLock = crate::util::FileLock;

/// 锁文件当前是否被一个**未过期**的持有者占用（判定语义与 `FileLock` 回收过期锁一致）：
/// - 文件不存在 → false（没有 tick 在跑）；
/// - 文件存在且 mtime 已超过 `LOCK_STALE_SECS` → false（崩溃残留，可被回收）；
/// - 文件存在且未过期 → true（另一个 tick 正在跑，不要重复派生）。
pub fn tick_running(lock_path: &Path, now: i64) -> bool {
    match fs::metadata(lock_path) {
        Ok(meta) => !crate::util::lock_is_stale(&meta, now),
        Err(_) => false,
    }
}

/// 检查结果（`update::check_latest` 的语义化摘要）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeOutcome {
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    pub latest_url: String,
}

/// 调 GitHub Releases 检查是否有新版本（只读，不下载）。
///
/// 走 `update` 模块的纯检查函数而不是再起一个 `update` 子进程：
/// 子进程启动又会触发自动更新检查，形成递归。
pub fn probe() -> Result<ProbeOutcome, String> {
    crate::update::check_latest().map(|o| ProbeOutcome {
        current: o.current,
        latest: o.latest,
        update_available: o.update_available,
        latest_url: o.asset_url,
    })
}

/// 一次真正的 tick（`vc _tick` 调这里）：取锁 → 到期才请求 → 落状态 →（可选）自动安装。
///
/// 返回 `true` 表示确实发了请求（e2e/单测用它断言「未到期不发请求」）。
/// 任何失败都吞掉并记事件：tick 是后台节流器，不能把 timer 单元弄成 failed。
pub fn tick(cfg: &UpdateConfig) -> bool {
    if !is_enabled(cfg) {
        return false;
    }
    let interval = interval_hours(cfg);
    let path = check_path();
    let prev = read_state(&path);
    let now = now_secs();
    if !is_due(prev.as_ref(), interval, now) {
        return false;
    }
    let lock_path = state_dir().join(LOCK_FILE);
    let Some(_lock) = TickLock::acquire(&lock_path) else {
        return false;
    };
    // 抢锁后再判一次：另一次 tick 可能刚写完状态。
    let prev = read_state(&path);
    if !is_due(prev.as_ref(), interval, now_secs()) {
        return false;
    }

    let st = match probe() {
        Ok(p) => CheckState {
            last_check: now_secs(),
            current: p.current,
            latest: p.latest.clone(),
            update_available: p.update_available,
            latest_url: p.latest_url,
            error: String::new(),
            checked: false,
        },
        Err(e) => CheckState {
            last_check: now_secs(),
            current: env!("CARGO_PKG_VERSION").to_string(),
            latest: String::new(),
            update_available: false,
            latest_url: String::new(),
            error: e,
            checked: false,
        },
    };
    record(&st, true);
    let ok = st.error.is_empty();
    if ok && st.update_available && cfg.auto_install {
        // 复用完整 update 流程：SHA256 校验、.prev 备份、--version 自检回滚。
        // 用 --version 指定刚查到的 tag，省一次 API 请求，也避免检查与安装之间版本漂移。
        // force=true：检查与安装之间安装目录可能已被用户手动换过版本，
        // 对同一目标重复替换是幂等的（SHA256 仍会校验），不能因为「已是最新」就跳过自动安装。
        let opts = crate::update::UpdateOptions {
            version: Some(st.latest.clone()),
            force: true,
            ..Default::default()
        };
        match crate::update::run(&opts) {
            Ok(_) => events::log(
                "auto-update-install",
                "",
                &format!("已自动更新到 {}", st.latest),
            ),
            Err(e) => {
                events::log("auto-update-install", "", &format!("自动更新失败：{e}"));
                eprintln!("自动更新失败：{e}");
            }
        }
    } else if ok && st.update_available {
        println!(
            "自动更新：发现新版本 {}（已关闭自动安装，运行 `vc up` 更新）",
            st.latest
        );
    } else if !ok {
        eprintln!("自动更新检查失败：{}", st.error);
    }
    true
}

/// 落盘 + 记事件（tick 与显式 `_tick` 共用）。
pub fn record(st: &CheckState, checked: bool) {
    let final_state = CheckState {
        checked,
        ..st.clone()
    };
    let _ = write_state(&check_path(), &final_state);
    let st = &final_state;
    events::log_with(
        "auto-update-check",
        "",
        &format!(
            "ok={} checked={} latest={} update_available={}",
            st.error.is_empty(),
            checked,
            st.latest,
            st.update_available
        ),
        json!({
            "ok": st.error.is_empty(),
            "checked": checked,
            "current": st.current,
            "latest": st.latest,
            "update_available": st.update_available,
            "error": st.error,
        }),
    );
}

/// CLI 启动时调：到期就拉起**独立后台** `vc _tick`，不在用户命令路径上等网络。
/// 未到期 / 开关关闭 / 平台不支持 / 已有 tick 在跑都直接返回，不做任何 IO。
pub fn spawn_background_if_due(cfg: &UpdateConfig) {
    if !is_enabled(cfg) {
        return;
    }
    // 只读一次状态文件判断是否到期：未到期就不派生进程（每 ~24h 才起一次）。
    let prev = read_state(&check_path());
    if !is_due(prev.as_ref(), interval_hours(cfg), now_secs()) {
        return;
    }
    // 后台 tick 自己会抢锁；这里先探测一次锁，有 tick 在跑就不再派生，
    // 避免并发（如脚本里连调多个 vc）拉起一串重复进程。
    // 注意：只有「未过期的锁」才算有 tick 在跑。崩溃残留的过期锁若不视为失效，
    // 派生的判断会一直早退，直到过期锁被回收，自动升级整个卡住。
    let lock_path = state_dir().join(LOCK_FILE);
    if tick_running(&lock_path, now_secs()) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    // 子进程输出丢弃：它是后台节流器，不能污染用户当前命令的 stdout。
    cmd.arg("_tick")
        .env(crate::INTERNAL_ENV, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let _ = cmd.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(last: i64, err: &str) -> CheckState {
        CheckState {
            last_check: last,
            current: "0.2.0".into(),
            latest: "v0.3.0".into(),
            update_available: true,
            latest_url: "http://x/y.tar.gz".into(),
            error: err.into(),
            checked: true,
        }
    }

    /// 开关：默认开、显式关两条路径。
    #[test]
    fn enabled_defaults_on() {
        assert!(is_enabled(&UpdateConfig::default()), "默认必须开启自动更新");
        assert!(!is_enabled(&UpdateConfig {
            enabled: false,
            ..UpdateConfig::default()
        }));
    }

    #[test]
    fn is_due_respects_interval() {
        let hour = 3600;
        // 从未检查 → 立即
        assert!(is_due(None, 24, 1_000_000));
        // 刚检查过 → 不到期
        assert!(!is_due(Some(&st(1_000_000, "")), 24, 1_000_000 + hour));
        // 满 24 小时 → 到期
        assert!(is_due(Some(&st(1_000_000, "")), 24, 1_000_000 + 24 * hour));
        // 上次失败也节流（不会每 tick 重试）
        assert!(!is_due(
            Some(&st(1_000_000, "net down")),
            1,
            1_000_000 + 600
        ));
        assert!(is_due(
            Some(&st(1_000_000, "net down")),
            1,
            1_000_000 + hour
        ));
        // interval=0 关闭定时检查
        assert!(!is_due(None, 0, 1_000_000));
    }

    #[test]
    fn state_roundtrips_and_corruption_is_ignored() {
        let dir = std::env::temp_dir().join(format!("va-auf-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(CHECK_FILE);
        let s = st(42, "");
        write_state(&p, &s).unwrap();
        assert_eq!(read_state(&p).unwrap(), s);
        // 坏 JSON / 缺字段都视为从未检查
        fs::write(&p, "{not json").unwrap();
        assert_eq!(read_state(&p), None);
        fs::write(&p, r#"{"last_check":1}"#).unwrap();
        assert_eq!(read_state(&p), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_is_exclusive_and_stale_lock_is_reclaimed() {
        let dir = std::env::temp_dir().join(format!("va-auf-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(LOCK_FILE);
        let first = TickLock::acquire(&p).expect("首次拿锁");
        assert!(TickLock::acquire(&p).is_none(), "同一时刻只允许一个 tick");
        drop(first);
        assert!(TickLock::acquire(&p).is_some(), "释放后可再次拿锁");
        // 模拟崩溃残留的旧锁：超过 LOCK_STALE_SECS 应被回收
        fs::write(&p, "1").unwrap();
        let old = std::time::SystemTime::now()
            - std::time::Duration::from_secs(LOCK_STALE_SECS as u64 + 60);
        set_mtime(&p, old);
        assert!(TickLock::acquire(&p).is_some(), "过期锁应被回收后重新拿到");
        // 时钟回拨/未来时间戳的锁不算过期（age 饱和为 0）
        let future = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        fs::write(&p, "1").unwrap();
        set_mtime(&p, future);
        assert!(TickLock::acquire(&p).is_none(), "未来时间戳的锁不应被回收");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 另一进程持有且未过期：acquire 必须返回 None，且不能删/改这把锁；
    /// 该进程 Drop 自己的锁时，若路径上已经是别人新建的锁（token 不同），不能误删。
    #[test]
    fn tick_lock_respects_other_holder_and_drop_never_deletes_foreign_lock() {
        let dir = std::env::temp_dir().join(format!("va-auf-tick-hold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(LOCK_FILE);
        // 模拟另一进程持有未过期锁（内容含 pid 与 token）
        fs::write(&p, "pid=424242 token=other-holder-token time=1700000000\n").unwrap();
        assert!(
            TickLock::acquire(&p).is_none(),
            "另一进程持有且未过期时应返回 None"
        );
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            "pid=424242 token=other-holder-token time=1700000000\n",
            "不能改动别人持有的锁"
        );

        // 验证 Drop 只删 token 相同的锁：
        let stale = dir.join("other-path.lock");
        fs::write(&stale, "pid=424242 token=holder-1 time=1700000000\n").unwrap();
        let old = std::time::SystemTime::now()
            - std::time::Duration::from_secs(LOCK_STALE_SECS as u64 + 60);
        set_mtime(&stale, old);
        let ours = TickLock::acquire(&stale).expect("过期锁被回收后自己拿到锁");
        let ours_content = fs::read_to_string(&stale).unwrap();
        let ours_token = crate::util::lock_field(&ours_content, "token")
            .expect("新锁含 token")
            .to_string();
        assert!(
            ours_content.contains(&format!("pid={}", std::process::id())),
            "锁内容应含 pid：{ours_content}"
        );
        // 模拟锁过期后别人在同一路径新建了锁：内容 token 已变
        fs::write(&stale, "pid=999 token=someone-else time=1\n").unwrap();
        drop(ours);
        assert_eq!(
            fs::read_to_string(&stale).unwrap(),
            "pid=999 token=someone-else time=1\n",
            "Drop 不得误删别人新建的锁"
        );
        assert_ne!(ours_token, "someone-else");
        let _ = fs::remove_dir_all(&dir);
    }

    /// `tick_running`：不存在 → false；未过期锁（有 tick 在跑）→ true；
    /// 过期锁（崩溃残留，可回收）→ false，不能因此永久阻断后台派生的自动升级。
    #[test]
    fn tick_running_ignores_missing_and_stale_lock() {
        let dir = std::env::temp_dir().join(format!("va-auf-running-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(LOCK_FILE);
        let now = crate::util::now_secs();
        assert!(!tick_running(&p, now), "锁不存在时没有 tick 在跑");
        fs::write(&p, "pid=1 token=live time=1\n").unwrap();
        assert!(tick_running(&p, now), "未过期锁应视为有 tick 在跑");
        let old = std::time::SystemTime::now()
            - std::time::Duration::from_secs(LOCK_STALE_SECS as u64 + 60);
        set_mtime(&p, old);
        assert!(!tick_running(&p, now), "过期锁不应阻断后台派生 tick");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 用 `File::set_modified` 设置 mtime：纯 std，不依赖是否装了 `touch -d @epoch`
    /// （BSD/macOS 的 `touch -d` 不认 `@epoch`，早期版本正是因此在本机绿、CI 红）。
    fn set_mtime(p: &Path, t: std::time::SystemTime) {
        std::fs::File::options()
            .write(true)
            .open(p)
            .expect("打开锁文件")
            .set_modified(t)
            .expect("设置 mtime");
    }
}
