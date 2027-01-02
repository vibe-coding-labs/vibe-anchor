//! 自动更新：从 GitHub Releases 检查新版本、下载当前平台归档、校验 SHA256，
//! 替换本地已安装的二进制后自动执行 `install` 刷新软链与补全。
//!
//! HTTP 一律走 `curl` 子进程（与 `install.sh` 一致，不引入 TLS 依赖）；
//! 平台归档的命名与 `.github/workflows/release.yml` 打包规则保持一致：
//! `vibe-anchor-<版本>-<target-triple>.tar.gz` + `SHA256SUMS`。
//!
//! 可覆盖的环境变量：
//!   VIBE_ANCHOR_REPO             仓库（默认 vibe-coding-labs/vibe-anchor）
//!   VIBE_ANCHOR_API_URL          releases/latest 的 JSON 地址（e2e/镜像用）
//!   VIBE_ANCHOR_RELEASE_BASE_URL 归档下载基址（也认 VIBE_ANCHOR_BASE_URL）
//!   VIBE_ANCHOR_BIN_PATH         要替换的二进制路径（默认当前可执行文件）
//!   VIBE_ANCHOR_TARGET           强制指定 target-triple
//!   VIBE_ANCHOR_TARGET_LIBC      Linux 下用 gnu（默认）还是 musl
//!   VIBE_ANCHOR_CURL             curl 可执行文件（测试注入假 curl 用）
//!   VIBE_ANCHOR_GITHUB_TOKEN     可选 GitHub token（只发给 api.github.com，避开 API 限流）

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

pub const DEFAULT_REPO: &str = "vibe-coding-labs/vibe-anchor";

/// 跨进程更新锁文件名（放在 state_dir 下）：同一时刻只允许一个 update 流程
/// 下载/校验/替换目标二进制，避免并发替换把二进制写坏。
pub const UPDATE_LOCK_FILE: &str = "update.lock";
/// 更新锁：O_EXCL 创建，内容记录 pid/token/time，超过 600 秒的过期锁可回收，
/// Drop 只删除 token 与自身一致的锁（`util::FileLock` 已实现全部语义）。
pub type UpdateLock = crate::util::FileLock;

/// 锁文件路径（跟随 VIBE_ANCHOR_STATE_DIR / XDG_STATE_HOME）。
pub fn update_lock_path() -> PathBuf {
    crate::launch::state_dir().join(UPDATE_LOCK_FILE)
}

#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
    /// 只检查是否有新版本，不下载
    pub check: bool,
    /// 已是最新也重新下载安装
    pub force: bool,
    /// 安装指定版本（v0.2.0 / 0.2.0）
    pub version: Option<String>,
    /// 只打印计划，不下载不替换
    pub dry_run: bool,
    /// 指定要替换的二进制（默认 VIBE_ANCHOR_BIN_PATH 或当前可执行文件）
    pub bin: Option<String>,
    /// 输出 JSON
    pub json: bool,
}

/// GitHub Releases 的 latest 响应里我们关心的部分。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub assets: Vec<String>,
}

impl Release {
    /// `v0.2.0` → `0.2.0`
    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }
}

fn env_var(names: &[&str]) -> Option<String> {
    for n in names {
        if let Ok(v) = std::env::var(n) {
            let v = v.trim().to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
    }
    None
}

pub fn repo() -> String {
    env_var(&["VIBE_ANCHOR_REPO"]).unwrap_or_else(|| DEFAULT_REPO.to_string())
}

/// API 地址：默认 GitHub 官方 releases/latest。
pub fn api_url(override_url: Option<&str>, repo: &str) -> String {
    match override_url.map(str::trim) {
        Some(u) if !u.is_empty() => u.to_string(),
        _ => format!("https://api.github.com/repos/{repo}/releases/latest"),
    }
}

/// 归档下载基址：`<base>/<tag>/<asset>`，默认 GitHub 释放下载地址。
pub fn release_base(override_base: Option<&str>, repo: &str, tag: &str) -> String {
    match override_base.map(str::trim) {
        Some(b) if !b.is_empty() => format!("{}/{tag}", b.trim_end_matches('/')),
        _ => format!("https://github.com/{repo}/releases/download/{tag}"),
    }
}

pub fn asset_url(base: &str, name: &str) -> String {
    format!("{base}/{name}")
}

/// 归档名：与 release.yml 的打包规则一致。
pub fn asset_name(version: &str, triple: &str) -> String {
    format!("vibe-anchor-{version}-{triple}.tar.gz")
}

/// 平台映射：(os, arch, libc) → Rust target triple。未知平台返回 None。
pub fn target_triple(os: &str, arch: &str, libc: &str) -> Option<&'static str> {
    let arch = match arch {
        "x86_64" | "amd64" => "x86_64",
        "aarch64" | "arm64" => "aarch64",
        _ => return None,
    };
    match (os, arch) {
        ("linux", "x86_64") if libc == "musl" => Some("x86_64-unknown-linux-musl"),
        ("linux", "aarch64") if libc == "musl" => Some("aarch64-unknown-linux-musl"),
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-gnu"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        _ => None,
    }
}

/// 本机该怎么更新：VIBE_ANCHOR_TARGET 显式指定优先，否则按 OS/ARCH/LIBC 推断。
pub fn host_target() -> Result<String, String> {
    if let Some(t) = env_var(&["VIBE_ANCHOR_TARGET"]) {
        return Ok(t);
    }
    let libc = env_var(&["VIBE_ANCHOR_TARGET_LIBC"]).unwrap_or_default();
    target_triple(std::env::consts::OS, std::env::consts::ARCH, &libc)
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "不支持的平台：{}/{}（可用 VIBE_ANCHOR_TARGET=<triple> 指定，或从源码安装）",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        })
}

/// 版本号归一化成 `v<版本>`；`v0.2.0`、`0.2.0` 都接受。
pub fn normalize_tag(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    let t = t.strip_prefix('v').unwrap_or(t);
    let ok = !t.is_empty()
        && t.chars().next().is_some_and(|c| c.is_ascii_digit())
        && t.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-');
    if !ok {
        return Err(format!(
            "版本号不合法：{raw}（要 v0.2.0 或 0.2.0 这种形式）"
        ));
    }
    Ok(format!("v{t}"))
}

fn split_version(v: &str) -> (Vec<u64>, Option<String>) {
    let s = v.trim();
    let s = s
        .strip_prefix('v')
        .or_else(|| s.strip_prefix('V'))
        .unwrap_or(s);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (s, None),
    };
    let nums = core
        .split('.')
        .map(|p| p.parse::<u64>().unwrap_or(0))
        .collect::<Vec<_>>();
    (nums, pre)
}

/// 语义化版本比较：主版本三段数字升序；预发布（-alpha）低于同版本正式版。
pub fn cmp_versions(a: &str, b: &str) -> Ordering {
    let (na, pa) = split_version(a);
    let (nb, pb) = split_version(b);
    for i in 0..3 {
        let x = na.get(i).copied().unwrap_or(0);
        let y = nb.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => continue,
            o => return o,
        }
    }
    match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => x.cmp(&y),
    }
}

/// 解析 GitHub releases/latest 响应。
pub fn parse_latest_json(body: &str) -> Result<Release, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("解析 GitHub API 响应失败：{e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "GitHub API 响应缺少 tag_name".to_string())?;
    normalize_tag(tag)?;
    let tag = if tag.starts_with('v') {
        tag.to_string()
    } else {
        format!("v{tag}")
    };
    let assets = v
        .get("assets")
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.get("name").and_then(|n| n.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(Release { tag, assets })
}

/// 在 SHA256SUMS 里找某个资产名的校验和（`条数: hash  name` 或 `hash *name`）。
pub fn find_checksum(sums: &str, name: &str) -> Option<String> {
    for line in sums.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(file)) = (parts.next(), parts.next()) else {
            continue;
        };
        let file = file.trim_start_matches('*');
        if file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// 计算文件 SHA256（与 install.sh 一样借系统工具，不引入加密依赖）。
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let tools: &[&[&str]] = &[&["sha256sum"], &["shasum", "-a", "256"]];
    let mut last_err = String::from("找不到 sha256sum 或 shasum");
    for tool in tools {
        match Command::new(tool[0]).args(&tool[1..]).arg(path).output() {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let hash = stdout
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if hash.len() == 64 {
                    return Ok(hash);
                }
                last_err = format!("{} 输出异常：{}", tool[0], stdout.trim());
            }
            Ok(out) => {
                last_err = format!(
                    "{} 失败：{}",
                    tool[0],
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Err(e) => last_err = format!("{} 不可用：{e}", tool[0]),
        }
    }
    Err(last_err)
}

/// 校验文件是否匹配 SHA256SUMS 中对应条目；不匹配直接返回错误（调用方必须中止替换）。
pub fn verify_checksum(file: &Path, sums_path: &Path) -> Result<String, String> {
    let name = file
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let sums = fs::read_to_string(sums_path).map_err(|e| format!("读取 SHA256SUMS 失败：{e}"))?;
    let expected =
        find_checksum(&sums, &name).ok_or_else(|| format!("SHA256SUMS 中没有 {name} 的条目"))?;
    let actual = sha256_file(file)?;
    if expected != actual {
        return Err(format!(
            "SHA256 校验失败：{name} expected={expected} actual={actual}"
        ));
    }
    Ok(actual)
}

fn curl_bin() -> String {
    env_var(&["VIBE_ANCHOR_CURL"]).unwrap_or_else(|| "curl".to_string())
}

fn run_curl(args: &[String]) -> Result<std::process::Output, String> {
    Command::new(curl_bin()).args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!(
                "找不到 {}（自动更新需要 curl；或设 VIBE_ANCHOR_CURL 指向它）",
                curl_bin()
            )
        } else {
            format!("执行 curl 失败：{e}")
        }
    })
}

fn fetch_latest(repo: &str) -> Result<Release, String> {
    let url = api_url(env_var(&["VIBE_ANCHOR_API_URL"]).as_deref(), repo);
    fetch_release_at(&url)
}

/// 请求 GitHub Releases 的 `/releases/latest` 并解析。
///
/// 匿名 GitHub API 每 IP 每小时只有 60 次额度，用完后回 403 限流；这时退回
/// `https://github.com/<repo>/releases/latest` 的 302 重定向解析 tag —— 网页入口
/// 没有 API 额度，自动更新只需要 tag 与下载地址，不需要 assets 列表（下载前还有
/// 一次 HEAD 存在性校验兜底）。
fn fetch_release_at(url: &str) -> Result<Release, String> {
    let mut args: Vec<String> = vec![
        "-fsSL".into(),
        "--max-time".into(),
        "30".into(),
        "-H".into(),
        "Accept: application/vnd.github+json".into(),
        "-H".into(),
        "User-Agent: vibe-anchor-update".into(),
    ];
    // 可选：GitHub API 对未认证请求限流（每 IP 每小时 60 次）；
    // 设置后只作用于 api.github.com（curl 不会把 Authorization 带到重定向后的下载地址）。
    if let Some(tok) = env_var(&["VIBE_ANCHOR_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]) {
        args.push("-H".into());
        args.push(format!("Authorization: Bearer {tok}"));
    }
    args.push(url.to_string());
    let out = run_curl(&args)?;
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        // 只有 403（典型是未认证额度耗尽）才退到重定向解析；404/网络错误照常报错。
        if stderr.contains("403")
            && let Some(repo) = repo_from_api_url(url)
        {
            return latest_tag_from_redirect(&repo).map(|tag| Release {
                tag,
                assets: Vec::new(),
            });
        }
        return Err(format!("请求 {url} 失败：{stderr}"));
    }
    parse_latest_json(&String::from_utf8_lossy(&out.stdout))
}

/// 探测资产是否存在（HEAD 请求；404 等失败返回 false）。
fn asset_exists(url: &str) -> bool {
    run_curl(&[
        "-fsSLI".into(),
        "-o".into(),
        "/dev/null".into(),
        "--max-time".into(),
        "30".into(),
        url.to_string(),
    ])
    .map(|o| o.status.success())
    .unwrap_or(false)
}

/// 从 `<repo>/releases/latest` 的重定向地址解析最新 tag（GitHub 会 302 到 /releases/tag/<tag>）。
fn latest_tag_from_redirect(repo: &str) -> Result<String, String> {
    let url = env_var(&["VIBE_ANCHOR_LATEST_REDIRECT_URL"])
        .unwrap_or_else(|| format!("https://github.com/{repo}/releases/latest"));
    let out = run_curl(&[
        "-fsSLI".into(),
        "-o".into(),
        "/dev/null".into(),
        "-w".into(),
        "%{url_effective}".into(),
        "--max-time".into(),
        "30".into(),
        url.clone(),
    ])?;
    if !out.status.success() {
        return Err(format!("无法解析最新 release 版本（{url}）"));
    }
    let eff = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let tag = eff.rsplit('/').next().unwrap_or("");
    normalize_tag(tag).map_err(|_| format!("无法解析最新 release tag（{eff}）"))
}

/// 从默认 API 地址 `https://api.github.com/repos/<owner>/<repo>/releases/latest`
/// 里取出 `<owner>/<repo>`；自定义 `VIBE_ANCHOR_API_URL` 或格式不符时返回 None。
fn repo_from_api_url(url: &str) -> Option<String> {
    let path = url.split_once("/repos/")?.1;
    let repo = path.split_once("/releases/")?.0;
    (!repo.trim().is_empty()).then(|| repo.to_string())
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let out = run_curl(&[
        "-fsSL".into(),
        "--retry".into(),
        "3".into(),
        "--max-time".into(),
        "300".into(),
        "-o".into(),
        dest.to_string_lossy().into_owned(),
        url.to_string(),
    ])?;
    if !out.status.success() {
        return Err(format!(
            "下载 {} 失败：{}",
            url,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// 解开归档并找到里面的 vibe-anchor 可执行文件。
fn extract_binary(archive: &Path, dir: &Path) -> Result<PathBuf, String> {
    let status = Command::new("tar")
        .arg("-C")
        .arg(dir)
        .arg("-xzf")
        .arg(archive)
        .status()
        .map_err(|e| format!("解压失败（需要 tar）：{e}"))?;
    if !status.success() {
        return Err(format!(
            "解压 {} 失败（tar 退出码 {status}）",
            archive.display()
        ));
    }
    find_named(dir, "vibe-anchor")
        .ok_or_else(|| format!("归档里没有 vibe-anchor 可执行文件：{}", archive.display()))
}

fn find_named(dir: &Path, name: &str) -> Option<PathBuf> {
    let rd = fs::read_dir(dir).ok()?;
    for ent in rd.flatten() {
        let p = ent.path();
        if p.is_dir() {
            if let Some(f) = find_named(&p, name) {
                return Some(f);
            }
        } else if p.file_name().is_some_and(|n| n == name) {
            return Some(p);
        }
    }
    None
}

fn set_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perm = fs::metadata(path)
            .map_err(|e| format!("读取权限失败：{e}"))?
            .permissions();
        perm.set_mode(0o755);
        fs::set_permissions(path, perm).map_err(|e| format!("设置执行权限失败：{e}"))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

/// 替换目标二进制：先把旧文件 rename 成 `<目标>.prev`（原子备份，便于回滚），
/// 再把每进程唯一的临时文件 rename 覆盖目标。临时文件名带 pid + 进程内序号 +
/// 纳秒时间，并发调用也不会互相踩踏；任何一步失败都会清理自己的临时文件。
/// `path` 后追加后缀（保留原名全部字符，不替换扩展名）。
fn suffix_path(path: &Path, suffix: &str) -> PathBuf {
    let mut p = path.to_path_buf();
    let mut name = p.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    p.set_file_name(name);
    p
}

/// 临时文件唯一后缀：pid + 纳秒时间 + 进程内自增序号。
fn unique_new_suffix() -> String {
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, AtomicOrdering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(".new.{}.{}.{}", std::process::id(), nanos, seq)
}

fn replace_binary(new_bin: &Path, target: &Path) -> Result<Option<PathBuf>, String> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("创建目录失败 {}：{e}", parent.display()))?;
    }
    // 先把自己的新版本完整写到唯一临时文件（避免运行中的二进制被就地写入触发 ETXTBSY）。
    let tmp = suffix_path(target, &unique_new_suffix());
    if let Err(e) = fs::copy(new_bin, &tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "写入新版本失败 {}：{e}（权限不足可用 sudo 重跑）",
            tmp.display()
        ));
    }
    if let Err(e) = set_executable(&tmp) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    // .prev 备份通过 rename 生成（原子挪走旧文件，而不是先 copy 一份再覆盖）。
    // 备份命名不能直接用 with_extension("prev")（不带点的文件名会被换成怪路径）。
    let prev = suffix_path(target, ".prev");
    let mut had_prev = false;
    match fs::rename(target, &prev) {
        Ok(()) => had_prev = true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // 首次安装或并发调用中旧文件已被挪走：没有旧版本可备份。
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(format!("备份旧版本失败 {}：{e}", prev.display()));
        }
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        // 换新失败时尽量把旧版本放回原位，避免把安装弄丢。
        if had_prev {
            let _ = fs::rename(&prev, target);
        }
        return Err(format!("替换 {} 失败：{e}", target.display()));
    }
    Ok(if had_prev { Some(prev) } else { None })
}

/// 跑目标二进制 `--version` 并返回其输出（带 INTERNAL_ENV 防止触发派生 tick）。
fn probe_binary_version(target: &Path) -> Option<String> {
    let out = Command::new(target)
        .arg("--version")
        .env(crate::INTERNAL_ENV, "1")
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if stdout.contains("vibe-anchor") {
        Some(stdout)
    } else {
        None
    }
}

/// `--version` 输出里的版本号（第二个空白分隔词）是否等于 `latest`。
fn version_output_matches(output: &str, latest: &str) -> bool {
    output.split_whitespace().nth(1) == Some(latest)
}

fn resolve_target_bin(explicit: Option<&str>) -> Result<PathBuf, String> {
    if let Some(b) = explicit {
        return crate::util::normalize_abs(b);
    }
    if let Some(p) = env_var(&["VIBE_ANCHOR_BIN_PATH"]) {
        return crate::util::normalize_abs(&p);
    }
    let exe = std::env::current_exe().map_err(|e| format!("取当前可执行文件路径失败：{e}"))?;
    fs::canonicalize(&exe).map_err(|e| format!("解析 {} 失败：{e}", exe.display()))
}

fn tmp_dir() -> PathBuf {
    std::env::temp_dir().join(format!(
        "vibe-anchor-update-{}-{}",
        std::process::id(),
        crate::util::now_secs()
    ))
}

/// `--check` 的只读检查结果（自动更新的 tick 也走这里，不经过子命令，避免递归）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckOutcome {
    pub current: String,
    pub latest: String,
    pub tag: String,
    pub update_available: bool,
    pub asset: String,
    pub asset_url: String,
}

/// 只读检查：拉 GitHub Releases 的 latest，比较版本。不下载、不替换。
pub fn check_latest() -> Result<CheckOutcome, String> {
    let repo = repo();
    let current = env!("CARGO_PKG_VERSION").to_string();
    let release = fetch_latest(&repo)?;
    let latest = release.version().to_string();
    let newer = cmp_versions(&latest, &current) == Ordering::Greater;
    let triple = host_target()?;
    let asset = asset_name(release.version(), &triple);
    let base = release_base(
        env_var(&["VIBE_ANCHOR_RELEASE_BASE_URL", "VIBE_ANCHOR_BASE_URL"]).as_deref(),
        &repo,
        &release.tag,
    );
    let asset_url = asset_url(&base, &asset);
    Ok(CheckOutcome {
        current,
        latest,
        tag: release.tag,
        update_available: newer,
        asset,
        asset_url,
    })
}

/// 入口：返回进程退出码。
/// `--check`：已是最新 0、有新版本 2（便于脚本判断）、出错 1。
/// 同时把成功/失败写进 events.log（update.install / update.failed，失败带 error 字段），
/// 便于事后按日志定位自动升级或手动升级出了什么问题。
pub fn run(opts: &UpdateOptions) -> Result<i32, String> {
    let r = run_inner(opts);
    if let Err(e) = &r {
        crate::events::log_with(
            "update.failed",
            &crate::events::current_session_env(),
            &format!("更新失败：{e}"),
            json!({
                "version": opts.version.clone().unwrap_or_default(),
                "error": e.clone(),
            }),
        );
    }
    r
}

fn run_inner(opts: &UpdateOptions) -> Result<i32, String> {
    let repo = repo();
    let current = env!("CARGO_PKG_VERSION").to_string();
    let explicit_tag = opts.version.as_deref().map(normalize_tag).transpose()?;
    let release = match &explicit_tag {
        Some(tag) => Release {
            tag: tag.clone(),
            assets: Vec::new(),
        },
        None => fetch_latest(&repo)?,
    };
    let latest = release.version().to_string();
    let newer = cmp_versions(&latest, &current) == Ordering::Greater;

    let triple = host_target()?;
    let asset = asset_name(release.version(), &triple);
    let base = release_base(
        env_var(&["VIBE_ANCHOR_RELEASE_BASE_URL", "VIBE_ANCHOR_BASE_URL"]).as_deref(),
        &repo,
        &release.tag,
    );
    let url = asset_url(&base, &asset);

    if opts.check {
        if opts.json {
            println!(
                "{}",
                json!({
                    "ok": true,
                    "current": current,
                    "latest": latest,
                    "tag": release.tag,
                    "update_available": newer,
                    "asset": asset,
                    "url": url,
                })
            );
        } else {
            println!("当前版本：v{current}");
            println!(
                "最新版本：{}（{}）",
                release.tag,
                if newer {
                    "有新版本"
                } else {
                    "已是最新"
                }
            );
            if newer {
                println!("运行 `vibe-anchor update` 更新（或 `vc up`）。");
            }
        }
        // 有新版本 → 2（脚本可据此自动更新）；已是最新 → 0。
        return Ok(if newer { 2 } else { 0 });
    }

    let do_install = opts.force || newer || explicit_tag.is_some();
    if !do_install {
        if opts.json {
            println!(
                "{}",
                json!({"ok": true, "current": current, "latest": latest, "update_available": false, "installed": false})
            );
        } else {
            println!("已是最新版：v{current}（如需重装：vibe-anchor update --force）");
        }
        return Ok(0);
    }

    if !release.assets.is_empty() {
        if !release.assets.iter().any(|a| a == &asset) {
            return Err(format!(
                "release {} 没有当前平台产物 {asset}（可用 --version 指定其他版本，或 VIBE_ANCHOR_TARGET 指定三元组）",
                release.tag
            ));
        }
    } else if !asset_exists(&url) && explicit_tag.is_none() {
        // GitHub API 偶尔被限流/响应精简时 assets 可能为空：先用 HEAD 确认，
        // 仍 404 再看 releases/latest 重定向解析出的 tag（比如 latest 指向别的 tag）。
        let tag = latest_tag_from_redirect(&repo)?;
        return run_inner(&UpdateOptions {
            version: Some(tag),
            ..opts.clone()
        });
    }

    let target = resolve_target_bin(opts.bin.as_deref())?;
    if opts.dry_run {
        let plan = json!({
            "ok": true,
            "current": current,
            "latest": latest,
            "tag": release.tag,
            "asset": asset,
            "url": url,
            "bin": target.to_string_lossy(),
            "dry_run": true,
            "installed": false,
        });
        if opts.json {
            println!("{plan}");
        } else {
            println!("将下载：{url}");
            println!("将替换：{}", target.display());
            if target.exists() {
                println!(
                    "旧版本会备份为：{}",
                    suffix_path(&target, ".prev").display()
                );
            }
        }
        return Ok(0);
    }

    // 跨进程更新锁：下载/校验/替换全程持有，并发时后来者直接提示而不碰目标二进制。
    let lock_path = update_lock_path();
    let Some(_lock) = UpdateLock::acquire(&lock_path) else {
        return Err(format!(
            "另一个更新正在进行（锁文件 {} 被占用），请稍后重试",
            lock_path.display()
        ));
    };
    // 拿锁后再看一次目标二进制：并发/重复触发时，前一个进程可能刚装好同一版本，
    // 幂等跳过避免重复替换与重复记录 update.install（显式 --force 仍允许重装）。
    if !opts.force
        && let Some(v) = probe_binary_version(&target)
        && version_output_matches(&v, &latest)
    {
        if opts.json {
            println!(
                "{}",
                json!({"ok": true, "current": current, "latest": latest, "update_available": false, "installed": false})
            );
        } else {
            println!("已是最新版：v{latest}（{} 已就位）", target.display());
        }
        return Ok(0);
    }

    let dir = tmp_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败 {}：{e}", dir.display()))?;
    let result = install_into(&dir, &url, &asset, &target);
    let _ = fs::remove_dir_all(&dir);
    let installed = result?;
    crate::events::log_with(
        "update.install",
        &crate::events::current_session_env(),
        &format!("已升级到 {latest}（{}）", target.display()),
        json!({
            "current": current,
            "latest": latest,
            "tag": release.tag,
            "asset": asset,
            "url": url,
            "target": target.to_string_lossy(),
            "prev": installed.to_string_lossy(),
        }),
    );

    if opts.json {
        println!(
            "{}",
            json!({
                "ok": true,
                "current": current,
                "latest": latest,
                "tag": release.tag,
                "asset": asset,
                "url": url,
                "bin": target.to_string_lossy(),
                "installed": true,
                "prev": installed.to_string_lossy(),
            })
        );
    }
    Ok(0)
}

/// 下载 → 校验 → 解压 → 替换 → 刷新安装（软链/补全/shell hook）。
fn install_into(dir: &Path, url: &str, asset: &str, target: &Path) -> Result<PathBuf, String> {
    let archive = dir.join(asset);
    let sums = dir.join("SHA256SUMS");
    println!("下载 {url}");
    download(url, &archive)?;
    let sums_url = asset_url(
        url.rsplit_once('/').map(|x| x.0).unwrap_or(url),
        "SHA256SUMS",
    );
    download(&sums_url, &sums)?;
    let hash = verify_checksum(&archive, &sums)?;
    println!("SHA256 校验通过：{asset} ({hash})");

    let bin = extract_binary(&archive, dir)?;
    // 首次装到新路径时没有旧版本可备份，prev 为 None。
    let prev = replace_binary(&bin, target)?;
    let prev_label = match &prev {
        Some(p) => p.display().to_string(),
        None => "（无旧版本）".to_string(),
    };
    println!("已替换 {}（旧版本备份：{prev_label}）", target.display());

    // 安全预案：新二进制若连 `--version` 都跑不起来（架构/动态库不兼容、被截断），
    // 自动回滚到刚备份的旧版本并报错，避免把能用的安装彻底弄坏。
    // 自检必须在刷新软链之前做：一旦 install 把软链指向坏二进制，回滚就失去意义了。
    // 判据用 `--version`（任何历史版本都有），不用只在新版里存在的新参数。
    let version = match probe_binary_version(target) {
        Some(v) => v,
        None => {
            if let Some(p) = &prev {
                let _ = fs::copy(p, target);
                let _ = set_executable(target);
            }
            return Err(format!(
                "新版本无法运行（`--version` 失败），已回滚：{prev_label}"
            ));
        }
    };
    println!("新版本：{version}");
    println!("刷新软链 / 补全 / shell hook（vibe-anchor install）");
    // 子进程带 INTERNAL_ENV：否则 install 进程启动时的自动更新 tick 会再查一次，
    // 刚更新完就发起网络请求既无意义又可能递归（update → install → tick）。
    // 自更新发生在 systemd 管理的机器上：带上 `--systemd`（与 install.sh 一致）刷新
    // ensure/update 单元与内层 tmux server 的专用持有单元（vibe-anchor-tmux.service，
    // 2027-01-01 全部会话同时退出事故的根治），否则新版本升级后持有单元永远装不上。
    // 没有 systemd 的机器（systemctl 不可用）由 install_with 自己降级为提示，不致命。
    match Command::new(target)
        .args(["install", "--systemd"])
        .env(crate::INTERNAL_ENV, "1")
        .output()
    {
        Ok(o) if o.status.success() => {
            let out = String::from_utf8_lossy(&o.stdout);
            for line in out.lines().filter(|l| !l.trim().is_empty()) {
                println!("{line}");
            }
        }
        Ok(o) => println!(
            "警告：install 刷新失败（{}），可手动运行 `vibe-anchor install`",
            String::from_utf8_lossy(&o.stderr).trim()
        ),
        Err(e) => println!("警告：install 刷新失败（{e}），可手动运行 `vibe-anchor install`"),
    }
    Ok(prev.unwrap_or_else(|| target.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// 改进程级环境变量的测试必须串行（cargo test 默认并行跑）。
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// T5 验收 #2：release.yml 的构建矩阵与 update.rs 的 asset_name/target_triple 逐项对齐。
    /// 矩阵里的 4 个 target 必须都能由 target_triple 从 (os, arch, libc) 生成，
    /// 且 asset_name(version, triple) 与 release.yml 的 `vibe-anchor-${version}-${target}` 一致；
    /// musl 变体不在默认矩阵内，由 VIBE_ANCHOR_TARGET_LIBC=musl 显式选择（有单独单测）。
    #[test]
    fn release_matrix_targets_align_with_update_asset_names() {
        let yml = fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml"),
        )
        .expect("读取 .github/workflows/release.yml 失败");
        // 提取 matrix include 里 `target: <triple>` 的 4 个三元组（去重保序）。
        let mut targets: Vec<String> = Vec::new();
        for line in yml.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("target:") {
                let triple = rest.trim();
                if !triple.is_empty() && !targets.iter().any(|x| x == triple) {
                    targets.push(triple.to_string());
                }
            }
        }
        let mut targets_sorted = targets.clone();
        targets_sorted.sort();
        assert_eq!(
            targets_sorted,
            vec![
                "aarch64-apple-darwin",
                "aarch64-unknown-linux-gnu",
                "x86_64-apple-darwin",
                "x86_64-unknown-linux-gnu",
            ],
            "release.yml 构建矩阵应恰好是这 4 个 target，实际：{targets:?}"
        );
        // 每个矩阵 target 都必须能由 target_triple(os, arch, "")（Linux 默认 gnu）生成。
        let cases: [(&str, &str, &str); 4] = [
            ("x86_64-unknown-linux-gnu", "linux", "x86_64"),
            ("aarch64-unknown-linux-gnu", "linux", "aarch64"),
            ("aarch64-apple-darwin", "macos", "aarch64"),
            ("x86_64-apple-darwin", "macos", "x86_64"),
        ];
        for (triple, os, arch) in cases {
            assert!(targets.iter().any(|t| t == triple), "矩阵缺少 {triple}");
            assert_eq!(
                target_triple(os, arch, ""),
                Some(triple),
                "target_triple({os}, {arch}, \"\") 应与矩阵 {triple} 一致"
            );
            let asset = asset_name("0.2.0", triple);
            assert_eq!(asset, format!("vibe-anchor-0.2.0-{triple}.tar.gz"));
            // release.yml 打包规则：name="vibe-anchor-${version}-${{ matrix.target }}" + .tar.gz
            assert!(
                yml.contains("name=\"vibe-anchor-${version}-${{ matrix.target }}"),
                "release.yml 资产命名规则变化，请同步 asset_name"
            );
        }
        // musl：不在默认矩阵内，需显式 VIBE_ANCHOR_TARGET_LIBC=musl 选择，且不会被默认 host_target() 选中。
        assert_eq!(
            target_triple("linux", "x86_64", "musl"),
            Some("x86_64-unknown-linux-musl")
        );
        assert_eq!(
            target_triple("linux", "aarch64", "musl"),
            Some("aarch64-unknown-linux-musl")
        );
        assert!(!targets.iter().any(|t| t.contains("musl")));
        assert_eq!(
            asset_name("0.2.0", "x86_64-unknown-linux-musl"),
            "vibe-anchor-0.2.0-x86_64-unknown-linux-musl.tar.gz"
        );
    }

    #[test]
    fn platform_mapping_covers_gnu_musl_and_macos() {
        assert_eq!(
            target_triple("linux", "x86_64", ""),
            Some("x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            target_triple("linux", "amd64", ""),
            Some("x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            target_triple("linux", "aarch64", ""),
            Some("aarch64-unknown-linux-gnu")
        );
        assert_eq!(
            target_triple("linux", "x86_64", "musl"),
            Some("x86_64-unknown-linux-musl")
        );
        assert_eq!(
            target_triple("linux", "aarch64", "musl"),
            Some("aarch64-unknown-linux-musl")
        );
        assert_eq!(
            target_triple("macos", "x86_64", ""),
            Some("x86_64-apple-darwin")
        );
        assert_eq!(
            target_triple("macos", "aarch64", ""),
            Some("aarch64-apple-darwin")
        );
        assert_eq!(
            target_triple("macos", "arm64", ""),
            Some("aarch64-apple-darwin")
        );
        assert_eq!(target_triple("windows", "x86_64", ""), None);
        assert_eq!(target_triple("linux", "riscv64", ""), None);
    }

    #[test]
    fn url_and_asset_follow_release_layout() {
        assert_eq!(
            asset_name("0.2.0", "x86_64-unknown-linux-gnu"),
            "vibe-anchor-0.2.0-x86_64-unknown-linux-gnu.tar.gz"
        );
        assert_eq!(
            release_base(None, "vibe-coding-labs/vibe-anchor", "v0.2.0"),
            "https://github.com/vibe-coding-labs/vibe-anchor/releases/download/v0.2.0"
        );
        // 覆盖基址（e2e 指到 127.0.0.1 本地静态服务）去掉尾部斜杠再拼 tag
        assert_eq!(
            release_base(Some("http://127.0.0.1:9/rel/"), "o/r", "v0.2.0"),
            "http://127.0.0.1:9/rel/v0.2.0"
        );
        assert_eq!(
            api_url(None, "o/r"),
            "https://api.github.com/repos/o/r/releases/latest"
        );
        assert_eq!(
            api_url(Some("http://127.0.0.1:9/latest.json"), "o/r"),
            "http://127.0.0.1:9/latest.json"
        );
        assert_eq!(
            asset_url(
                "http://127.0.0.1:9/rel/v0.2.0",
                "vibe-anchor-0.2.0-x86_64-unknown-linux-gnu.tar.gz"
            ),
            "http://127.0.0.1:9/rel/v0.2.0/vibe-anchor-0.2.0-x86_64-unknown-linux-gnu.tar.gz"
        );
    }

    #[test]
    fn version_compare_and_normalize() {
        assert_eq!(normalize_tag("0.2.0").unwrap(), "v0.2.0");
        assert_eq!(normalize_tag("v0.2.0").unwrap(), "v0.2.0");
        assert!(normalize_tag("abc").is_err());
        assert_eq!(cmp_versions("0.2.0", "0.1.0"), Ordering::Greater);
        assert_eq!(cmp_versions("v0.2.0", "0.2.0"), Ordering::Equal);
        assert_eq!(cmp_versions("0.1.0", "0.2.0"), Ordering::Less);
        assert_eq!(cmp_versions("0.10.0", "0.9.0"), Ordering::Greater);
        assert_eq!(cmp_versions("0.2.0-alpha", "0.2.0"), Ordering::Less);
        assert_eq!(cmp_versions("0.2.0", "0.2.0-beta"), Ordering::Greater);
    }

    #[test]
    fn github_token_is_only_added_when_set() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // 环境里没有 token 时不带 Authorization 头
        for k in ["VIBE_ANCHOR_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
            unsafe { std::env::remove_var(k) };
        }
        assert!(env_var(&["VIBE_ANCHOR_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]).is_none());
        unsafe { std::env::set_var("VIBE_ANCHOR_GITHUB_TOKEN", "  ") };
        assert!(
            env_var(&["VIBE_ANCHOR_GITHUB_TOKEN"]).is_none(),
            "空白 token 视为未设置"
        );
        unsafe { std::env::set_var("VIBE_ANCHOR_GITHUB_TOKEN", "t0ken") };
        assert_eq!(
            env_var(&["VIBE_ANCHOR_GITHUB_TOKEN"]).as_deref(),
            Some("t0ken")
        );
        unsafe { std::env::remove_var("VIBE_ANCHOR_GITHUB_TOKEN") };
    }

    #[test]
    fn repo_from_default_api_url_is_extracted() {
        assert_eq!(
            repo_from_api_url(
                "https://api.github.com/repos/vibe-coding-labs/vibe-anchor/releases/latest"
            ),
            Some("vibe-coding-labs/vibe-anchor".to_string())
        );
        // 自定义 API 地址（本地 fake server）不参与 403 兜底：那里没有网页重定向。
        assert_eq!(repo_from_api_url("http://127.0.0.1:8123/api"), None);
        assert_eq!(
            repo_from_api_url("https://api.github.com/repos/x/y/tags"),
            None
        );
    }

    #[test]
    fn latest_tag_from_redirect_url_parsing() {
        // 模拟 curl -w '%{url_effective}' 输出：GitHub 会把 /releases/latest 302 到 /releases/tag/vX
        let eff = "https://github.com/vibe-coding-labs/vibe-anchor/releases/tag/v0.1.0";
        assert_eq!(
            normalize_tag(eff.rsplit('/').next().unwrap()).unwrap(),
            "v0.1.0"
        );
        let eff = "https://github.com/vibe-coding-labs/vibe-anchor/releases/tag/v0.2.0";
        assert_eq!(
            normalize_tag(eff.rsplit('/').next().unwrap()).unwrap(),
            "v0.2.0"
        );
    }

    #[test]
    fn parse_latest_json_reads_tag_and_assets() {
        let body = r#"{"tag_name":"v0.2.0","assets":[{"name":"vibe-anchor-0.2.0-x86_64-unknown-linux-gnu.tar.gz"},{"name":"SHA256SUMS"}]}"#;
        let r = parse_latest_json(body).unwrap();
        assert_eq!(r.tag, "v0.2.0");
        assert_eq!(r.version(), "0.2.0");
        assert_eq!(r.assets.len(), 2);
        assert!(r.assets.iter().any(|a| a == "SHA256SUMS"));
        assert!(parse_latest_json(r#"{"assets":[]}"#).is_err());
        assert!(parse_latest_json("not json").is_err());
    }

    #[test]
    fn checksum_lookup_supports_both_sum_formats() {
        let sums = "aaaa\n\
            0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  vibe-anchor-0.2.0-x86_64-unknown-linux-gnu.tar.gz\n\
            fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210 *SHA256SUMS\n";
        assert_eq!(
            find_checksum(sums, "vibe-anchor-0.2.0-x86_64-unknown-linux-gnu.tar.gz").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            find_checksum(sums, "SHA256SUMS").as_deref(),
            Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
        );
        assert_eq!(find_checksum(sums, "nope.tar.gz"), None);
    }

    #[test]
    fn sha256_file_matches_known_vector_and_detects_mismatch() {
        let dir = std::env::temp_dir().join(format!("va-sha-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.txt");
        fs::write(&f, "abc").unwrap();
        // 空文件 → e3b0c442...；"abc" → ba7816bf...
        assert_eq!(
            sha256_file(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sums = dir.join("SHA256SUMS");
        fs::write(&sums, format!("{}  a.txt\n", "0".repeat(64))).unwrap();
        let err = verify_checksum(&f, &sums).unwrap_err();
        assert!(err.contains("SHA256 校验失败"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 假 curl：API 返回 JSON；资产写成垃圾字节；SHA256SUMS 给出错误哈希。
    /// 覆盖「下载后校验不过必须中止、不能替换二进制」。
    #[test]
    fn bad_checksum_aborts_before_replacing_binary() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("va-upd-badsum-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let fake_curl = dir.join("curl");
        fs::write(
            &fake_curl,
            r#"#!/bin/sh
out=""; url=""
while [ $# -gt 0 ]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    -fsSL|--retry|--max-time|-H) shift 2 ;;
    *) url="$1"; shift ;;
  esac
done
case "$url" in
  *SHA256SUMS) printf '0000000000000000000000000000000000000000000000000000000000000000  %s\n' "vibe-anchor-9.9.9-x86_64-unknown-linux-gnu.tar.gz" > "$out" ;;
  *.tar.gz) printf 'garbage' > "$out" ;;
  *) printf '{"tag_name":"v9.9.9","assets":[]}' ;;
esac
"#,
        )
        .unwrap();
        set_executable(&fake_curl).unwrap();

        let target = dir.join("vibe-anchor");
        fs::write(&target, "OLD-BINARY").unwrap();
        set_executable(&target).unwrap();

        let state = dir.join("state");
        unsafe {
            std::env::set_var("VIBE_ANCHOR_CURL", &fake_curl);
            std::env::set_var("VIBE_ANCHOR_TARGET", "x86_64-unknown-linux-gnu");
            std::env::set_var("VIBE_ANCHOR_BIN_PATH", &target);
            std::env::set_var("VIBE_ANCHOR_STATE_DIR", &state);
            std::env::remove_var("VIBE_ANCHOR_RELEASE_BASE_URL");
            std::env::remove_var("VIBE_ANCHOR_BASE_URL");
            std::env::remove_var("VIBE_ANCHOR_API_URL");
        }
        let opts = UpdateOptions {
            version: Some("v9.9.9".into()),
            json: true,
            ..Default::default()
        };
        let err = run(&opts).unwrap_err();
        assert!(err.contains("SHA256 校验失败"), "{err}");
        // 关键：旧二进制原封不动，也没有 .prev/.new 残留
        assert_eq!(fs::read_to_string(&target).unwrap(), "OLD-BINARY");
        assert!(!suffix_path(&target, ".new").exists());
        assert!(!suffix_path(&target, ".prev").exists());
        // 失败路径必须写一条 update.failed 事件，error 字段带真实原因（校验和失败）。
        let events = crate::events::read_lines_at(&state.join("events.log"));
        let failed: Vec<serde_json::Value> = events
            .iter()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v.get("event").and_then(|e| e.as_str()) == Some("update.failed"))
            .collect();
        assert_eq!(failed.len(), 1, "应恰好记一条 update.failed：{events:#?}");
        let ev = &failed[0];
        assert_eq!(ev.get("version").and_then(|v| v.as_str()), Some("v9.9.9"));
        let err_field = ev.get("error").and_then(|v| v.as_str()).unwrap_or("");
        assert!(
            err_field.contains("SHA256 校验失败"),
            "error 字段应记录失败原因：{ev}"
        );
        // 坏校验和路径不应写 update.install 成功事件。
        assert!(
            !events
                .iter()
                .any(|l| l.contains("\"event\":\"update.install\"")),
            "校验失败时不应记 update.install：{events:#?}"
        );
        unsafe {
            std::env::remove_var("VIBE_ANCHOR_CURL");
            std::env::remove_var("VIBE_ANCHOR_TARGET");
            std::env::remove_var("VIBE_ANCHOR_BIN_PATH");
            std::env::remove_var("VIBE_ANCHOR_STATE_DIR");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// 成功路径：真的下载、校验、替换一个假的新版本二进制，断言写 update.install 事件
    /// （带 current/latest/target 字段），且不写 update.failed。
    #[test]
    fn successful_update_records_install_event() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("va-upd-oksum-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 造一个假 release 归档：里面是可执行的 vibe-anchor 9.9.9（--version 输出含 vibe-anchor）。
        let pkg = dir.join("pack/vibe-anchor-9.9.9-x86_64-unknown-linux-gnu");
        fs::create_dir_all(&pkg).unwrap();
        let fake_bin = pkg.join("vibe-anchor");
        fs::write(
            &fake_bin,
            "#!/bin/sh\ncase \"${1:-}\" in\n  --version) echo 'vibe-anchor 9.9.9 (test)' ;;\n  install) echo 'INSTALLED-BY-FAKE' ;;\nesac\n",
        )
        .unwrap();
        set_executable(&fake_bin).unwrap();
        let asset = asset_name("9.9.9", "x86_64-unknown-linux-gnu");
        let tar_path = dir.join("pack").join(&asset);
        let st = Command::new("tar")
            .arg("-C")
            .arg(dir.join("pack"))
            .args(["-czf", &tar_path.to_string_lossy()])
            .arg("vibe-anchor-9.9.9-x86_64-unknown-linux-gnu")
            .status()
            .unwrap();
        assert!(st.success(), "构造 tar.gz 失败");
        let sum = sha256_file(&tar_path).unwrap();
        let sums = dir.join("pack/SHA256SUMS");
        fs::write(&sums, format!("{sum}  {asset}\n")).unwrap();

        // 假 curl：把归档与 SHA256SUMS 按 URL 后缀复制到 -o 目标；API 返回 latest JSON。
        let fake_curl = dir.join("curl");
        fs::write(
            &fake_curl,
            format!(
                "#!/bin/sh\nout=\"\"; url=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    -o) out=\"$2\"; shift 2 ;;\n    -fsSL|--retry|--max-time|-H) shift 2 ;;\n    *) url=\"$1\"; shift ;;\n  esac\ndone\ncase \"$url\" in\n  *SHA256SUMS) cp '{}' \"$out\" ;;\n  *.tar.gz) cp '{}' \"$out\" ;;\n  *) printf '{{\"tag_name\":\"v9.9.9\",\"assets\":[{{\"name\":\"{}\"}},{{\"name\":\"SHA256SUMS\"}}]}}' ;;\nesac\n",
                sums.display(),
                tar_path.display(),
                asset
            ),
        )
        .unwrap();
        set_executable(&fake_curl).unwrap();

        let target = dir.join("vibe-anchor");
        fs::write(&target, "OLD-BINARY").unwrap();
        set_executable(&target).unwrap();
        let state = dir.join("state");
        unsafe {
            std::env::set_var("VIBE_ANCHOR_CURL", &fake_curl);
            std::env::set_var("VIBE_ANCHOR_TARGET", "x86_64-unknown-linux-gnu");
            std::env::set_var("VIBE_ANCHOR_BIN_PATH", &target);
            std::env::set_var("VIBE_ANCHOR_STATE_DIR", &state);
            std::env::remove_var("VIBE_ANCHOR_RELEASE_BASE_URL");
            std::env::remove_var("VIBE_ANCHOR_BASE_URL");
            std::env::remove_var("VIBE_ANCHOR_API_URL");
        }
        let opts = UpdateOptions {
            version: Some("v9.9.9".into()),
            force: true,
            json: true,
            ..Default::default()
        };
        let code = run(&opts).expect("更新应成功");
        assert_eq!(code, 0);
        let ver = Command::new(&target).arg("--version").output().unwrap();
        assert!(
            String::from_utf8_lossy(&ver.stdout).contains("vibe-anchor 9.9.9"),
            "目标二进制应已替换为新版本"
        );
        let events = crate::events::read_lines_at(&state.join("events.log"));
        let installed: Vec<serde_json::Value> = events
            .iter()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|v| v.get("event").and_then(|e| e.as_str()) == Some("update.install"))
            .collect();
        assert_eq!(
            installed.len(),
            1,
            "成功应记一条 update.install：{events:#?}"
        );
        let ev = &installed[0];
        assert_eq!(ev.get("latest").and_then(|v| v.as_str()), Some("9.9.9"));
        assert_eq!(ev.get("tag").and_then(|v| v.as_str()), Some("v9.9.9"));
        assert_eq!(
            ev.get("target").and_then(|v| v.as_str()),
            Some(target.to_string_lossy().as_ref())
        );
        assert!(
            !events
                .iter()
                .any(|l| l.contains("\"event\":\"update.failed\"")),
            "成功路径不应写 update.failed：{events:#?}"
        );
        unsafe {
            std::env::remove_var("VIBE_ANCHOR_CURL");
            std::env::remove_var("VIBE_ANCHOR_TARGET");
            std::env::remove_var("VIBE_ANCHOR_BIN_PATH");
            std::env::remove_var("VIBE_ANCHOR_STATE_DIR");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// 更新锁语义：内容含 pid 与 token；持锁期间第二个进程 acquire 返回 None 且不改锁；
    /// 超过 600 秒的过期锁被回收；Drop 只删 token 与自身相同的锁。
    #[test]
    fn update_lock_records_pid_token_and_reclaims_only_stale_lock() {
        let dir = std::env::temp_dir().join(format!("va-upd-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join(UPDATE_LOCK_FILE);

        let first = UpdateLock::acquire(&p).expect("首次拿锁");
        let content = fs::read_to_string(&p).unwrap();
        assert!(
            content.contains(&format!("pid={}", std::process::id())),
            "锁内容应含 pid：{content}"
        );
        assert!(
            crate::util::lock_field(&content, "token").is_some(),
            "锁内容应含 token：{content}"
        );
        assert!(
            crate::util::lock_field(&content, "time").is_some(),
            "锁内容应含时间：{content}"
        );
        let first_token = crate::util::lock_field(&content, "token")
            .unwrap()
            .to_string();

        // 持锁期间第二个进程（再次 acquire）拿不到锁，锁内容不被改动。
        assert!(UpdateLock::acquire(&p).is_none(), "持锁期间应返回 None");
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            content,
            "持锁期间锁内容不得被改动"
        );

        // Drop 只删 token 相同的锁：把内容换成别人的 token，drop 后锁仍在。
        fs::write(&p, "pid=999 token=other token-time=1\n").unwrap();
        drop(first);
        assert!(p.exists(), "token 不同时 Drop 不得删锁");
        assert_eq!(
            fs::read_to_string(&p).unwrap(),
            "pid=999 token=other token-time=1\n"
        );

        // 刚写的锁（未过期）不能被回收，acquire 返回 None。
        assert!(UpdateLock::acquire(&p).is_none(), "未过期锁应返回 None");

        // 超过 LOCK_STALE_SECS 的过期锁应被回收并可重新拿到。
        let stale = dir.join("stale.lock");
        fs::write(&stale, "pid=1 token=old\n").unwrap();
        let old = std::time::SystemTime::now()
            - std::time::Duration::from_secs(crate::util::LOCK_STALE_SECS as u64 + 60);
        fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let second = UpdateLock::acquire(&stale).expect("过期锁应被回收后重新拿到");
        let new_content = fs::read_to_string(&stale).unwrap();
        assert_ne!(
            crate::util::lock_field(&new_content, "token"),
            Some("old"),
            "回收后应写入自己的 token"
        );
        assert_ne!(first_token, "old");
        drop(second);
        assert!(!stale.exists(), "Drop 应删除自己持有的锁");

        // 锁路径默认跟随 state_dir（改环境变量必须持 ENV_LOCK，避免干扰其他测试）。
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = std::env::var_os("VIBE_ANCHOR_STATE_DIR");
        unsafe { std::env::set_var("VIBE_ANCHOR_STATE_DIR", &dir) };
        assert_eq!(update_lock_path(), dir.join(UPDATE_LOCK_FILE));
        match saved {
            Some(v) => unsafe { std::env::set_var("VIBE_ANCHOR_STATE_DIR", v) },
            None => unsafe { std::env::remove_var("VIBE_ANCHOR_STATE_DIR") },
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// replace_binary 并发调用：临时文件名唯一（含 pid）不互相踩踏；
    /// 全部结束后目标二进制可执行且是某个新版本，无 `.new.*` 临时文件残留，`.prev` 备份由 rename 生成。
    #[test]
    fn replace_binary_concurrent_calls_leave_no_temp_files_and_target_runs() {
        let dir = std::env::temp_dir().join(format!("va-upd-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("vibe-anchor");
        fs::write(&target, "#!/bin/sh\necho 'vibe-anchor 0.0.1 (old)'\n").unwrap();
        set_executable(&target).unwrap();

        let pid = std::process::id();
        let mut handles = Vec::new();
        for i in 0..8 {
            let dir2 = dir.clone();
            handles.push(std::thread::spawn(move || {
                let src = dir2.join(format!("src-{i}"));
                fs::write(
                    &src,
                    format!("#!/bin/sh\necho 'vibe-anchor 9.9.{i} (new)'\n"),
                )
                .unwrap();
                set_executable(&src).unwrap();
                replace_binary(&src, &dir2.join("vibe-anchor"))
            }));
        }
        for h in handles {
            h.join().unwrap().expect("并发 replace_binary 不应报错");
        }
        // 目标可执行且输出版本属于某个新版本。
        let out = Command::new(&target).arg("--version").output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("vibe-anchor 9.9."),
            "目标应是某个新版本：{stdout}"
        );
        assert!(out.status.success());
        // 无残留临时文件（新名带 pid + 纳秒 + 序号）。
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("vibe-anchor.new"))
            .collect();
        assert!(leftovers.is_empty(), "不应有临时文件残留：{leftovers:?}");
        // .prev 备份存在且可执行（rename 生成的旧版本之一）。
        let prev = suffix_path(&target, ".prev");
        assert!(prev.exists(), "应有 .prev 备份");
        let out_prev = Command::new(&prev).arg("--version").output().unwrap();
        assert!(out_prev.status.success(), ".prev 应仍可执行");
        let _ = fs::remove_dir_all(&dir);
    }

    /// 并发 update 进程：同一目标二进制同时起多个 update（各自独立进程，共享 state_dir 锁），
    /// 只有一个进程真正安装成功并记 update.install，其余返回「另一个更新正在进行」且不改目标。
    #[test]
    fn concurrent_update_processes_only_one_installs() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("va-upd-conc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 构造假 release：一个可执行的 9.9.9 假二进制，install 故意 sleep 一下拉长持锁窗口。
        let pkg = dir.join("pack/vibe-anchor-9.9.9-x86_64-unknown-linux-gnu");
        fs::create_dir_all(&pkg).unwrap();
        let fake_bin = pkg.join("vibe-anchor");
        fs::write(
            &fake_bin,
            "#!/bin/sh\ncase \"${1:-}\" in\n  --version) echo 'vibe-anchor 9.9.9 (test)' ;;\n  install) sleep 0.4; echo 'INSTALLED-BY-FAKE' ;;\nesac\n",
        )
        .unwrap();
        set_executable(&fake_bin).unwrap();
        let asset = asset_name("9.9.9", "x86_64-unknown-linux-gnu");
        let tar_path = dir.join("pack").join(&asset);
        let st = Command::new("tar")
            .arg("-C")
            .arg(dir.join("pack"))
            .args(["-czf", &tar_path.to_string_lossy()])
            .arg("vibe-anchor-9.9.9-x86_64-unknown-linux-gnu")
            .status()
            .unwrap();
        assert!(st.success());
        let sum = sha256_file(&tar_path).unwrap();
        let sums = dir.join("pack/SHA256SUMS");
        fs::write(&sums, format!("{sum}  {asset}\n")).unwrap();
        let fake_curl = dir.join("curl");
        fs::write(
            &fake_curl,
            format!(
                "#!/bin/sh\nout=\"\"; url=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in\n    -o) out=\"$2\"; shift 2 ;;\n    -fsSL|--retry|--max-time|-H) shift 2 ;;\n    *) url=\"$1\"; shift ;;\n  esac\ndone\ncase \"$url\" in\n  *SHA256SUMS) cp '{}' \"$out\" ;;\n  *.tar.gz) cp '{}' \"$out\" ;;\n  *) printf '{{\"tag_name\":\"v9.9.9\",\"assets\":[{{\"name\":\"{}\"}},{{\"name\":\"SHA256SUMS\"}}]}}' ;;\nesac\n",
                sums.display(),
                tar_path.display(),
                asset
            ),
        )
        .unwrap();
        set_executable(&fake_curl).unwrap();

        let target = dir.join("vibe-anchor");
        fs::write(&target, "#!/bin/sh\necho 'vibe-anchor 0.0.1 (old)'\n").unwrap();
        set_executable(&target).unwrap();
        let state = dir.join("state");
        let exe = std::env::current_exe().unwrap();
        // cargo test 的可执行文件是测试二进制，不是 vibe-anchor；用当前 build 产物。
        let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/release/vibe-anchor");
        assert!(
            bin.exists(),
            "需要先 cargo build --release：{}",
            bin.display()
        );
        let _ = exe;

        // 真正并发 spawn：不立刻 wait，全部启动后再统一收集输出。
        let mut children = Vec::new();
        for _ in 0..6 {
            let child = Command::new(&bin)
                .args(["update", "--version", "9.9.9", "--bin"])
                .arg(&target)
                .env("VIBE_ANCHOR_CURL", &fake_curl)
                .env("VIBE_ANCHOR_TARGET", "x86_64-unknown-linux-gnu")
                .env("VIBE_ANCHOR_BIN_PATH", &target)
                .env("VIBE_ANCHOR_STATE_DIR", &state)
                .env("VIBE_ANCHOR_AUTO_UPDATE", "0")
                .env_remove("VIBE_ANCHOR_RELEASE_BASE_URL")
                .env_remove("VIBE_ANCHOR_BASE_URL")
                .env_remove("VIBE_ANCHOR_API_URL")
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("spawn update");
            children.push(child);
        }
        let outputs: Vec<_> = children
            .into_iter()
            .map(|c| c.wait_with_output().unwrap())
            .collect();
        let _ok_count = outputs.iter().filter(|o| o.status.success()).count();
        let busy_count = outputs
            .iter()
            .filter(|o| String::from_utf8_lossy(&o.stderr).contains("另一个更新正在进行"))
            .count();
        // 持锁窗口内到场的进程明确提示；锁释放后迟到的进程走幂等跳过。
        // 无论哪种，目标版本必须正确且成功安装只发生一次。
        let skipped = outputs
            .iter()
            .filter(|o| {
                let so = String::from_utf8_lossy(&o.stdout);
                so.contains("已是最新版") || so.contains("已就位")
            })
            .count();
        assert!(
            busy_count + skipped >= 1,
            "其余进程应提示忙碌或幂等跳过（busy={busy_count}, skipped={skipped}）：{outputs:?}"
        );
        let ver = Command::new(&target).arg("--version").output().unwrap();
        assert!(
            String::from_utf8_lossy(&ver.stdout).contains("vibe-anchor 9.9.9"),
            "目标应升级到 9.9.9"
        );
        let events = crate::events::read_lines_at(&state.join("events.log"));
        let installs = events
            .iter()
            .filter(|l| l.contains("\"event\":\"update.install\""))
            .count();
        assert_eq!(installs, 1, "update.install 应恰好 1 条：{events:#?}");
        assert!(
            !state.join(UPDATE_LOCK_FILE).exists(),
            "结束后不得残留 update.lock"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
