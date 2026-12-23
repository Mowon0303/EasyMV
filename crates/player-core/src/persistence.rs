use crate::model::AudioRouting;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::warn;

const MAX_REMEMBERED_FILES: usize = 200;
const MAX_HISTORY_ENTRIES: usize = 50;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub path: PathBuf,
    pub title: String,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub last_played_ms: u64,
}

impl HistoryEntry {
    pub fn progress(&self) -> f32 {
        if self.duration_sec > 0.01 {
            (self.position_sec / self.duration_sec).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    pub fn display_name(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        self.path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("未命名视频")
            .to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedState {
    pub default_volume: f32,
    pub audio_routing: AudioRouting,
    /// Map normalized path string -> last playback position (seconds).
    #[serde(default)]
    pub resume_positions: HashMap<String, f64>,
    /// Recently played videos (most recent first). Only records files explicitly opened by user.
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    /// Privacy switch: when false, opening files will not add to history or resume map.
    #[serde(default = "default_true")]
    pub record_history: bool,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            default_volume: 85.0,
            audio_routing: AudioRouting::FollowFocus,
            resume_positions: HashMap::new(),
            history: Vec::new(),
            record_history: true,
        }
    }
}

impl PersistedState {
    pub fn config_path() -> Option<PathBuf> {
        if let Ok(custom_dir) = std::env::var("EASYMV_CONFIG_DIR") {
            if !custom_dir.trim().is_empty() {
                return Some(PathBuf::from(custom_dir).join("state.json"));
            }
        }
        // Never touch real user config during `cargo test`.
        if cfg!(test) {
            return None;
        }
        ProjectDirs::from("com", "EasyMV", "EasyMV")
            .map(|dirs| dirs.config_dir().join("state.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = fs::write(&path, json) {
                    warn!("Failed to persist EasyMV state: {e}");
                }
            }
            Err(e) => warn!("Failed to serialize EasyMV state: {e}"),
        }
    }

    pub fn get_resume(&self, path: &Path) -> Option<f64> {
        let key = normalize_key(path);
        self.resume_positions.get(&key).copied().filter(|&p| p > 3.0)
    }

    pub fn update_resume(&mut self, path: &Path, pos_sec: f64, duration_sec: f64) {
        if !self.record_history {
            return;
        }
        let key = normalize_key(path);
        // Also keep matching history entry's progress fresh.
        if let Some(entry) = self
            .history
            .iter_mut()
            .find(|e| normalize_key(&e.path) == key)
        {
            entry.position_sec = pos_sec.max(0.0);
            if duration_sec > 0.0 {
                entry.duration_sec = duration_sec;
            }
        }

        // Clear resume point if near start (<3s) or near end (<5s left).
        if duration_sec < 15.0 || pos_sec < 3.0 || (duration_sec - pos_sec) < 5.0 {
            self.resume_positions.remove(&key);
            return;
        }
        if self.resume_positions.len() >= MAX_REMEMBERED_FILES
            && !self.resume_positions.contains_key(&key)
        {
            if let Some(first_key) = self.resume_positions.keys().next().cloned() {
                self.resume_positions.remove(&first_key);
            }
        }
        self.resume_positions.insert(key, pos_sec);
    }

    /// Record a video opened by the user at the top of playback history.
    pub fn record_played(&mut self, path: &Path, title: &str, pos_sec: f64, duration_sec: f64) {
        if !self.record_history {
            return;
        }
        let key = normalize_key(path);
        let prev_dur = self
            .history
            .iter()
            .find(|e| normalize_key(&e.path) == key)
            .map(|e| e.duration_sec)
            .unwrap_or(0.0);

        self.history.retain(|e| normalize_key(&e.path) != key);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        let clean_title = if !title.is_empty() {
            title.to_string()
        } else {
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("未命名视频")
                .to_string()
        };

        self.history.insert(
            0,
            HistoryEntry {
                path: path.to_path_buf(),
                title: clean_title,
                position_sec: pos_sec.max(0.0),
                duration_sec: if duration_sec > 0.0 {
                    duration_sec
                } else {
                    prev_dur
                },
                last_played_ms: now_ms,
            },
        );
        self.history.truncate(MAX_HISTORY_ENTRIES);
    }

    pub fn remove_history(&mut self, index: usize) -> bool {
        if index < self.history.len() {
            let removed = self.history.remove(index);
            self.resume_positions.remove(&normalize_key(&removed.path));
            true
        } else {
            false
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.resume_positions.clear();
    }
}

fn normalize_key(path: &Path) -> String {
    path.to_string_lossy().to_ascii_lowercase()
}
