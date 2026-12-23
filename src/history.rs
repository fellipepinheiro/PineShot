//! Histórico de capturas e envios (%APPDATA%\PineShot\history.json).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct HistoryItem {
    pub id: u64,
    pub time: String,
    pub kind: String,
    pub file_path: Option<PathBuf>,
    pub url: Option<String>,
    pub short_url: Option<String>,
    pub deletion_url: Option<String>,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct History {
    pub items: Vec<HistoryItem>,
    next_id: u64,
}

const MAX_ITEMS: usize = 1000;

fn path() -> PathBuf {
    crate::config::config_dir().join("history.json")
}

impl History {
    pub fn load() -> Self {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path(), json);
        }
    }

    pub fn add(&mut self, mut item: HistoryItem) -> u64 {
        self.next_id = self.next_id.max(self.items.iter().map(|i| i.id).max().unwrap_or(0)) + 1;
        item.id = self.next_id;
        if item.time.is_empty() {
            item.time = chrono::Local::now().format("%d/%m/%Y %H:%M:%S").to_string();
        }
        self.items.insert(0, item);
        self.items.truncate(MAX_ITEMS);
        self.save();
        self.next_id
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut HistoryItem> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
        self.save();
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.save();
    }
}
