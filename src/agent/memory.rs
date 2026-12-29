use crate::theme::CobaltForgePalette;
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};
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

#[allow(clippy::too_many_arguments)]
pub fn render_memory_inspector(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    divider: egui::Color32,
    store: &mut AgentMemoryStore,
    draft_layer: &mut MemoryLayer,
    draft_title: &mut String,
    draft_content: &mut String,
    filter_query: &mut String,
) -> bool {
    let mut changed = false;

    egui::Frame::new()
        .fill(p.surface_low)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .stroke(Stroke::new(1.0_f32, divider))
        .show(ui, |ui| {
            ui.label(
                RichText::new("ADD AGENT MEMORY")
                    .color(p.secondary)
                    .strong()
                    .size(10.5),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(draft_layer, MemoryLayer::Session, "Session");
                ui.selectable_value(draft_layer, MemoryLayer::Project, "Project");
                ui.selectable_value(draft_layer, MemoryLayer::Workflow, "Workflow");
            });
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(draft_title)
                    .desired_width(ui.available_width())
                    .hint_text("Title (e.g. Trigger Framework Rule)"),
            );
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::multiline(draft_content)
                    .desired_rows(2)
                    .desired_width(ui.available_width())
                    .hint_text("Convention, decision, or lesson learned..."),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let can_add = !draft_title.trim().is_empty() && !draft_content.trim().is_empty();
                if ui
                    .add_enabled(can_add, egui::Button::new("＋ Save Memory"))
                    .clicked()
                {
                    store.add_item(
                        *draft_layer,
                        draft_title.trim(),
                        draft_content.trim(),
                        Vec::new(),
                        true,
                    );
                    draft_title.clear();
                    draft_content.clear();
                    changed = true;
                }
            });
        });

    ui.add_space(8.0);

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(filter_query)
                .desired_width(ui.available_width())
                .hint_text("Filter memories..."),
        );
    });
    ui.add_space(6.0);

    let q = filter_query.trim().to_lowercase();
    let mut delete_id: Option<String> = None;
    let mut pin_id: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("agent_memory_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let matching: Vec<_> = store
                .items
                .iter()
                .filter(|m| {
                    q.is_empty()
                        || m.title.to_lowercase().contains(&q)
                        || m.content.to_lowercase().contains(&q)
                        || m.layer.label().to_lowercase().contains(&q)
                })
                .collect();

            if matching.is_empty() {
                ui.label(
                    RichText::new("Ingen gemte memories endnu. Tilføj projektkonventioner eller session-noter ovenfor.")
                        .color(p.on_surface_variant)
                        .size(10.8),
                );
                return;
            }

            for m in matching {
                egui::Frame::new()
                    .fill(p.surface_container)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .stroke(Stroke::new(1.0_f32, divider))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let badge_col = match m.layer {
                                MemoryLayer::Session => p.accent_cyan,
                                MemoryLayer::Project => p.primary,
                                MemoryLayer::Workflow => p.secondary,
                            };
                            ui.label(
                                RichText::new(format!("[{}]", m.layer.label()))
                                    .color(badge_col)
                                    .strong()
                                    .size(9.8),
                            );
                            ui.label(
                                RichText::new(&m.title)
                                    .color(p.on_surface)
                                    .strong()
                                    .size(10.8),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                                        delete_id = Some(m.id.clone());
                                    }
                                    let pin_lbl = if m.pinned { "📌" } else { "Pin" };
                                    if ui
                                        .small_button(pin_lbl)
                                        .on_hover_text("Pin/unpin memory")
                                        .clicked()
                                    {
                                        pin_id = Some(m.id.clone());
                                    }
                                },
                            );
                        });
                        ui.label(
                            RichText::new(&m.content)
                                .color(p.on_surface_variant)
                                .size(10.2),
                        );
                    });
                ui.add_space(4.0);
            }
        });

    if let Some(id) = pin_id {
        store.toggle_pin(&id);
        changed = true;
    }
    if let Some(id) = delete_id {
        store.delete_item(&id);
        changed = true;
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_persists_project_and_scores_relevance() {
        let tmp = std::env::temp_dir().join("billes_ide_memory_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut store = AgentMemoryStore::default();
        store.add_item(
            MemoryLayer::Project,
            "Apex Naming",
            "All services must use AccountService pattern",
            vec!["apex".to_string()],
            true,
        );
        store.add_item(
            MemoryLayer::Session,
            "Temp note",
            "Remember to run tests",
            vec![],
            false,
        );
        store.save_for_workspace(&tmp);

        let loaded = AgentMemoryStore::load_for_workspace(&tmp);
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].title, "Apex Naming");

        let prompt_ctx = loaded.format_for_prompt("AccountService", 3);
        assert!(prompt_ctx.contains("Apex Naming"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
