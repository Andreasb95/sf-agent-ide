use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MemoryLayer {
    Session,
    #[default]
    Project,
    Workflow,
}

impl MemoryLayer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Project => "Project",
            Self::Workflow => "Workflow",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryItem {
    pub id: String,
    pub layer: MemoryLayer,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AgentMemoryStore {
    pub items: Vec<MemoryItem>,
    #[serde(skip)]
    next_seq: u64,
}

impl AgentMemoryStore {
    fn storage_path(workspace_root: &Path) -> PathBuf {
        workspace_root.join(".billes-ide").join("memory.json")
    }

    pub fn load_for_workspace(workspace_root: &Path) -> Self {
        let path = Self::storage_path(workspace_root);
        let mut store = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<AgentMemoryStore>(&raw).ok())
            .unwrap_or_default();
        store.next_seq = store.items.len() as u64 + 1;
        store
    }

    pub fn save_for_workspace(&self, workspace_root: &Path) {
        let path = Self::storage_path(workspace_root);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // Persist Project & Workflow memories; Session memories are ephemeral
        let persisted = AgentMemoryStore {
            items: self
                .items
                .iter()
                .filter(|m| m.layer != MemoryLayer::Session)
                .cloned()
                .collect(),
            next_seq: self.next_seq,
        };
        if let Ok(json) = serde_json::to_string_pretty(&persisted) {
            let _ = fs::write(&path, json);
        }
    }

    pub fn add_item(
        &mut self,
        layer: MemoryLayer,
        title: impl Into<String>,
        content: impl Into<String>,
        tags: Vec<String>,
        pinned: bool,
    ) {
        self.next_seq += 1;
        self.items.push(MemoryItem {
            id: format!("mem-{}", self.next_seq),
            layer,
            title: title.into(),
            content: content.into(),
            tags,
            pinned,
        });
    }

    pub fn delete_item(&mut self, id: &str) {
        self.items.retain(|m| m.id != id);
    }

    pub fn toggle_pin(&mut self, id: &str) {
        if let Some(item) = self.items.iter_mut().find(|m| m.id == id) {
            item.pinned = !item.pinned;
        }
    }

    pub fn select_relevant(&self, query: &str, max_items: usize) -> Vec<&MemoryItem> {
        let q_words: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|w| w.len() >= 3)
            .map(|w| w.to_lowercase())
            .collect();

        let mut scored: Vec<(&MemoryItem, i32)> = self
            .items
            .iter()
            .map(|item| {
                let mut score = if item.pinned { 100 } else { 0 };
                let hay = format!("{} {} {}", item.title, item.content, item.tags.join(" "))
                    .to_lowercase();
                for w in &q_words {
                    if hay.contains(w) {
                        score += 20;
                    }
                }
                if item.layer == MemoryLayer::Project {
                    score += 5;
                }
                (item, score)
            })
            .filter(|(_, s)| *s > 0)
            .collect();

        scored.sort_by_key(|a| std::cmp::Reverse(a.1));
        scored.into_iter().take(max_items).map(|(m, _)| m).collect()
    }

    pub fn format_for_prompt(&self, query: &str, max_items: usize) -> String {
        let selected = self.select_relevant(query, max_items);
        if selected.is_empty() {
            return String::new();
        }
        let mut out = String::from("\n--- PERSISTENT AGENT MEMORY ---\n");
        for m in selected {
            out.push_str(&format!(
                "- [{}] {}: {}\n",
                m.layer.label(),
                m.title,
                m.content
            ));
        }
        out
    }
}

