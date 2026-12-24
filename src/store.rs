//! 持久化 registry：~/.local/state/vibe-anchor/sessions.json。
//! tmux 里带 @va_dir 的会话即使 registry 丢了也能被 discover 回来。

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

impl Registry {
    pub fn load() -> Self {
        match std::fs::read_to_string(registry_path()) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_default(),
            Err(_) => Registry::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path = registry_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建状态目录失败 {}：{e}", parent.display()))?;
        }
        let text =
            serde_json::to_string_pretty(self).map_err(|e| format!("序列化 registry 失败：{e}"))?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("写入 registry 失败：{e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("更新 registry 失败：{e}"))?;
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&SessionRec> {
        self.sessions
            .iter()
            .find(|s| s.session == key || s.dir == key || s.dir.ends_with(&format!("/{key}")))
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut SessionRec> {
        self.sessions
            .iter_mut()
            .find(|s| s.session == key || s.dir == key || s.dir.ends_with(&format!("/{key}")))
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
