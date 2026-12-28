//! 持久化 registry：~/.local/state/vibe-anchor/sessions.json。
//! tmux 里带 @va_dir 的会话即使 registry 丢了也能被 discover 回来。
//!
//! 并发安全：所有“读-改-写”都必须走 `Registry::update`（flock 排他锁 + 锁内重读最新文件 +
//! 原子 rename），否则长命令（如 attach 阻塞期间）拿着旧快照写回会覆盖掉其他项目刚写入的记录。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::launch::state_dir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRec {
    pub session: String,
    pub dir: String,
    pub launcher: String,
    pub command: String,
    pub args: Vec<String>,
    pub mode: String,
    pub created_at: i64,
    #[serde(default)]
    pub last_activity: String,
    #[serde(default)]
    pub last_attached_at: i64,
    /// 累计活跃秒数（working 状态期间累加）
    #[serde(default)]
    pub active_secs: i64,
    /// 上次采样时间（用于计算两次 list/ensure 之间的活跃增量）
    #[serde(default)]
    pub last_sample_at: i64,
    /// 上次采样时的状态（working / idle / ...）
    #[serde(default)]
    pub last_state: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Registry {
    pub sessions: Vec<SessionRec>,
}

pub fn registry_path() -> PathBuf {
    state_dir().join("sessions.json")
}

fn save_to(path: &std::path::Path, reg: &Registry) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建状态目录失败 {}：{e}", parent.display()))?;
    }
    let text =
        serde_json::to_string_pretty(reg).map_err(|e| format!("序列化 registry 失败：{e}"))?;
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| format!("写入 registry 失败：{e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("更新 registry 失败：{e}"))?;
    Ok(())
}

impl Registry {
    pub fn load() -> Self {
        match std::fs::read_to_string(registry_path()) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_default(),
            Err(_) => Registry::default(),
        }
    }

    /// 在排他锁内重读最新文件、执行修改闭包、原子写回。
    /// 禁止在闭包里再调用 update/save（会死锁在同一个锁文件上）。
    pub fn update<R>(f: impl FnOnce(&mut Registry) -> R) -> Result<R, String> {
        Self::update_at(&registry_path(), f)
    }

    /// 同 update，但显式指定 registry 文件路径（便于测试隔离，不碰真实 state）。
    pub fn update_at<R>(
        path: &std::path::Path,
        f: impl FnOnce(&mut Registry) -> R,
    ) -> Result<R, String> {
        let lp = path.with_extension("json.lock");
        if let Some(parent) = lp.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建状态目录失败 {}：{e}", parent.display()))?;
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lp)
            .map_err(|e| format!("打开 registry 锁 {} 失败：{e}", lp.display()))?;
        {
            use std::os::unix::io::AsRawFd;
            loop {
                let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
                if rc == 0 {
                    break;
                }
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::Interrupted {
                    return Err(format!("registry 加锁失败：{err}"));
                }
            }
        }
        let mut reg = match std::fs::read_to_string(path) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_default(),
            Err(_) => Registry::default(),
        };
        let out = f(&mut reg);
        let save_rc = save_to(path, &reg);
        {
            use std::os::unix::io::AsRawFd;
            unsafe {
                libc::flock(file.as_raw_fd(), libc::LOCK_UN);
            }
        }
        save_rc?;
        Ok(out)
    }

    pub fn save(&self) -> Result<(), String> {
        Self::update_at(&registry_path(), |reg| *reg = self.clone())
    }

    fn save_unlocked(&self) -> Result<(), String> {
        save_to(&registry_path(), self)
    }

    /// 按会话名精确查找（旧的 `dir == key || dir.ends_with("/key")` 会让同名目录/短名串到别的项目，
    /// 这里只认完整 session 名；需要按目录找请用 `get_by_dir`）。
    pub fn get(&self, key: &str) -> Option<&SessionRec> {
        self.sessions.iter().find(|s| s.session == key)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut SessionRec> {
        self.sessions.iter_mut().find(|s| s.session == key)
    }

    pub fn get_by_dir(&self, dir: &str) -> Option<&SessionRec> {
        self.sessions.iter().find(|s| s.dir == dir)
    }

    pub fn upsert(&mut self, rec: SessionRec) {
        if let Some(pos) = self.sessions.iter().position(|s| s.session == rec.session) {
            self.sessions[pos] = rec;
        } else {
            self.sessions.push(rec);
        }
    }

    pub fn remove(&mut self, session: &str) {
        self.sessions.retain(|s| s.session != session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(session: &str, dir: &str, created_at: i64) -> SessionRec {
        SessionRec {
            session: session.into(),
            dir: dir.into(),
            launcher: "claude".into(),
            command: "claude".into(),
            args: vec![],
            mode: "auto".into(),
            created_at,
            last_activity: String::new(),
            last_attached_at: 0,
            active_secs: 0,
            last_sample_at: 0,
            last_state: String::new(),
        }
    }

    #[test]
    fn update_merges_concurrent_records_without_overwrite() {
        let tmp = std::env::temp_dir().join(format!("va-store-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("sessions.json");
        save_to(
            &path,
            &Registry {
                sessions: vec![rec("va-a-1", "/proj/a", 1)],
            },
        )
        .unwrap();

        // 进程 A 拿到旧快照（只含 a），稍后再基于旧快照做什么都不该影响进程 B 写入的记录：
        // 走 update_at 的闭包永远在锁内重读最新文件。
        let mut seen_a = 0;
        Registry::update_at(&path, |reg| {
            seen_a = reg.sessions.len();
            reg.get_mut("va-a-1").unwrap().mode = "hold".into();
        })
        .unwrap();
        assert_eq!(seen_a, 1);
        // 并发加入 B
        Registry::update_at(&path, |reg| reg.upsert(rec("va-b-1", "/proj/b", 2))).unwrap();
        // A 再 update：锁内重读到 2 条，B 不能被覆盖掉
        Registry::update_at(&path, |reg| {
            reg.get_mut("va-a-1").unwrap().last_sample_at = 100;
        })
        .unwrap();
        let reg = Registry {
            sessions: serde_json::from_str::<Registry>(&std::fs::read_to_string(&path).unwrap())
                .unwrap()
                .sessions,
        };
        assert_eq!(reg.sessions.len(), 2, "B 记录不应被 A 的过期闭包覆盖");
        assert_eq!(reg.get("va-a-1").unwrap().mode, "hold");
        assert_eq!(reg.get("va-b-1").unwrap().created_at, 2);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parallel_threads_do_not_lose_records() {
        let tmp = std::env::temp_dir().join(format!("va-store-par-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let path = tmp.join("sessions.json");
        save_to(&path, &Registry::default()).unwrap();
        let path1 = path.clone();
        let h1 = std::thread::spawn(move || {
            for i in 0..60 {
                Registry::update_at(&path1, |reg| reg.upsert(rec(&format!("va-a-{i}"), "/a", i)))
                    .unwrap();
            }
        });
        let path2 = path.clone();
        let h2 = std::thread::spawn(move || {
            for i in 0..60 {
                Registry::update_at(&path2, |reg| reg.upsert(rec(&format!("va-b-{i}"), "/b", i)))
                    .unwrap();
            }
        });
        h1.join().unwrap();
        h2.join().unwrap();
        let reg: Registry = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(reg.sessions.len(), 120, "并发写入不得互相覆盖");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn get_is_exact_session_only() {
        let r = Registry {
            sessions: vec![rec("va-foo-1", "/proj/markdown-ren", 1)],
        };
        assert!(r.get("va-foo-1").is_some());
        // 旧实现会命中 dir 后缀，导致按短名串到别的项目；现在必须精确匹配 session。
        assert!(r.get("foo-1").is_none());
        assert!(r.get("markdown-ren").is_none());
        assert_eq!(
            r.get_by_dir("/proj/markdown-ren").unwrap().session,
            "va-foo-1"
        );
    }
}
