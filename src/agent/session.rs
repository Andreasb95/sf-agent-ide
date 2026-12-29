use crate::harness_bridge::AgentStepTelemetry;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AgentMode {
    Ask,
    #[default]
    Agent,
    #[serde(alias = "Swarm")]
    Harness,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HarnessPackageItem {
    pub package_id: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub specialty: Option<String>,
    pub status: String,
    pub cycle: u32,
    #[serde(default)]
    pub error_summary: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FilePatchProposal {
    pub file_path: String,
    pub title: String,
    pub unified_diff: String,
    pub proposed_text: String,
    #[serde(default)]
    pub accepted: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentChangeSet {
    pub title: String,
    pub patches: Vec<FilePatchProposal>,
    #[serde(default)]
    pub verify_command: Option<String>,
    #[serde(skip)]
    pub expanded_files: HashSet<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PendingToolApproval {
    pub call_id: String,
    pub tool_name: String,
    pub args_summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolActivityItem {
    pub call_id: String,
    pub tool_name: String,
    pub args_summary: String,
    pub status: String,
    pub result_summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceCheckpoint {
    pub id: String,
    pub label: String,
    pub file_snapshots: HashMap<String, Option<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentTimelineEntry {
    pub timestamp: String,
    pub role: String,
    #[serde(default)]
    pub package_id: Option<String>,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    pub status: String,
    #[serde(default)]
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextWindowBreakdownSummary {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub used_tokens: u64,
    #[serde(default)]
    pub max_tokens: u64,
    #[serde(default)]
    pub system_tokens: u64,
    #[serde(default)]
    pub tools_tokens: u64,
    #[serde(default)]
    pub user_tokens: u64,
    #[serde(default)]
    pub assistant_tokens: u64,
    #[serde(default)]
    pub tool_results_tokens: u64,
    #[serde(default)]
    pub calibrated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRoutingDecisionSummary {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub tier: String,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub matched_rule: Option<String>,
    #[serde(default)]
    pub attempt_number: Option<u32>,
    #[serde(default)]
    pub fallback_used: bool,
    #[serde(default)]
    pub fallback_from: Option<String>,
    #[serde(default)]
    pub escalation_reason: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub thinking_budget_tokens: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentSession {
    pub id: String,
    pub title: String,
    pub mode: AgentMode,
    pub messages: Vec<(String, String)>,
    pub timeline: Vec<(String, String)>,
    pub steps: Vec<AgentStepTelemetry>,
    #[serde(default)]
    pub tool_activities: Vec<ToolActivityItem>,
    #[serde(default)]
    pub pending_tool_approval: Option<PendingToolApproval>,
    #[serde(default)]
    pub pending_changeset: Option<AgentChangeSet>,
    #[serde(default)]
    pub checkpoints: Vec<WorkspaceCheckpoint>,
    #[serde(default)]
    pub total_tokens: u64,
    #[serde(default)]
    pub attached_files: Vec<String>,
    #[serde(default)]
    pub harness_cycle: Option<(u32, u32)>,
    #[serde(default)]
    pub harness_packages: Vec<HarnessPackageItem>,
    #[serde(default)]
    pub harness_stage: Option<(i32, String)>,
    #[serde(default)]
    pub harness_cost_usd: f64,
    #[serde(default)]
    pub harness_context_used: u64,
    #[serde(default)]
    pub harness_context_max: u64,
    #[serde(default)]
    pub harness_context_breakdown: Option<ContextWindowBreakdownSummary>,
    #[serde(default)]
    pub harness_models: HashMap<String, (String, String)>,
    #[serde(default)]
    pub harness_routing_decisions: HashMap<String, ModelRoutingDecisionSummary>,
    #[serde(default)]
    pub timeline_entries: Vec<AgentTimelineEntry>,
    #[serde(skip)]
    pub streaming_buffer: String,
    #[serde(skip)]
    pub queued_prompts: VecDeque<String>,
}

impl AgentSession {
    pub fn new(id: impl Into<String>, mode: AgentMode) -> Self {
        Self {
            id: id.into(),
            title: "New Thread".to_string(),
            mode,
            messages: vec![(
                "Agent Chat".to_string(),
                "Agent Chat ready. Use `@file`, `@symbol`, `@problems`, `@diff`, or `/harness` to run Ask, Agent, or Bille's Agent Harness.".to_string(),
            )],
            timeline: Vec::new(),
            steps: Vec::new(),
            tool_activities: Vec::new(),
            pending_tool_approval: None,
            pending_changeset: None,
            checkpoints: Vec::new(),
            total_tokens: 0,
            attached_files: Vec::new(),
            harness_cycle: None,
            harness_packages: Vec::new(),
            harness_stage: None,
            harness_cost_usd: 0.0,
            harness_context_used: 0,
            harness_context_max: 0,
            harness_context_breakdown: None,
            harness_models: HashMap::new(),
            harness_routing_decisions: HashMap::new(),
            timeline_entries: Vec::new(),
            streaming_buffer: String::new(),
            queued_prompts: VecDeque::new(),
        }
    }

    pub fn enqueue_prompt(&mut self, prompt: impl Into<String>) -> bool {
        let trimmed = prompt.into().trim().to_string();
        if trimmed.is_empty() {
            return false;
        }
        self.queued_prompts.push_back(trimmed);
        true
    }

    pub fn dequeue_next_prompt(&mut self) -> Option<String> {
        self.queued_prompts.pop_front()
    }

    pub fn promote_queued_prompt(&mut self, idx: usize) -> bool {
        if idx == 0 || idx >= self.queued_prompts.len() {
            return false;
        }
        self.queued_prompts.swap(idx - 1, idx);
        true
    }

    pub fn remove_queued_prompt(&mut self, idx: usize) -> Option<String> {
        self.queued_prompts.remove(idx)
    }

    pub fn clear_queued_prompts(&mut self) {
        self.queued_prompts.clear();
    }

    pub fn push_timeline_entry(&mut self, entry: AgentTimelineEntry) {
        self.timeline_entries.push(entry);
        if self.timeline_entries.len() > 500 {
            let drain_count = self.timeline_entries.len() - 500;
            self.timeline_entries.drain(0..drain_count);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionStore {
    pub sessions: Vec<AgentSession>,
    pub active_idx: usize,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self {
            sessions: vec![AgentSession::new("thread-1", AgentMode::Agent)],
            active_idx: 0,
        }
    }
}

fn workspace_hash(workspace_root: &Path) -> u64 {
    let s = workspace_root.to_string_lossy();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn session_file_path(workspace_root: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(
        PathBuf::from(home)
            .join(".billes-ide")
            .join("sessions")
            .join(format!("{:016x}.json", workspace_hash(workspace_root))),
    )
}

impl SessionStore {
    pub fn load_for_workspace(workspace_root: &Path) -> Self {
        let Some(path) = session_file_path(workspace_root) else {
            return Self::default();
        };
        let mut store: Self = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if store.sessions.is_empty() {
            store.sessions.push(AgentSession::new("thread-1", AgentMode::Agent));
            store.active_idx = 0;
        }
        if store.active_idx >= store.sessions.len() {
            store.active_idx = 0;
        }
        store
    }

    pub fn save_for_workspace(&self, workspace_root: &Path) {
        let Some(path) = session_file_path(workspace_root) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn active(&self) -> &AgentSession {
        &self.sessions[self.active_idx.min(self.sessions.len().saturating_sub(1))]
    }

    pub fn active_mut(&mut self) -> &mut AgentSession {
        let idx = self.active_idx.min(self.sessions.len().saturating_sub(1));
        &mut self.sessions[idx]
    }

    pub fn create_new_session(&mut self, mode: AgentMode) -> &mut AgentSession {
        let next_num = self.sessions.len() + 1;
        let id = format!("thread-{next_num}");
        self.sessions.insert(0, AgentSession::new(id, mode));
        if self.sessions.len() > 20 {
            self.sessions.truncate(20);
        }
        self.active_idx = 0;
        self.active_mut()
    }

    pub fn find_by_id_mut(&mut self, id: &str) -> Option<&mut AgentSession> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    pub fn clear_active_session(&mut self) {
        let mode = self.active().mode;
        let id = self.active().id.clone();
        *self.active_mut() = AgentSession::new(id, mode);
    }

    pub fn delete_active_session(&mut self) {
        if self.sessions.len() <= 1 {
            self.clear_active_session();
            return;
        }
        let idx = self.active_idx.min(self.sessions.len() - 1);
        self.sessions.remove(idx);
        if self.active_idx >= self.sessions.len() {
            self.active_idx = self.sessions.len() - 1;
        }
    }

    pub fn rename_active_session(&mut self, new_title: impl Into<String>) {
        let trimmed = new_title.into().trim().to_string();
        if !trimmed.is_empty() {
            self.active_mut().title = trimmed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_store_roundtrip_and_new_thread() {
        let mut store = SessionStore::default();
        store.active_mut().title = "Fix Apex FLS".to_string();
        store.active_mut().checkpoints.push(WorkspaceCheckpoint {
            id: "cp-1".to_string(),
            label: "Before FLS patch".to_string(),
            file_snapshots: HashMap::from([("LeadService.cls".to_string(), Some("old".to_string()))]),
        });
        let json = serde_json::to_string(&store).unwrap();
        let restored: SessionStore = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.active().title, "Fix Apex FLS");
        assert_eq!(restored.active().checkpoints.len(), 1);

        let mut store2 = restored;
        store2.create_new_session(AgentMode::Harness);
        assert_eq!(store2.sessions.len(), 2);
        assert_eq!(store2.active().mode, AgentMode::Harness);
        store2.rename_active_session("Build Lead Trigger");
        assert_eq!(store2.active().title, "Build Lead Trigger");
        store2.delete_active_session();
        assert_eq!(store2.sessions.len(), 1);
    }

    #[test]
    fn queued_prompts_fifo_promote_remove_and_serde_skip() {
        let mut sess = AgentSession::new("thread-1", AgentMode::Agent);
        assert!(!sess.enqueue_prompt("   \n\t  "));
        assert!(sess.enqueue_prompt("  First follow-up  "));
        assert!(sess.enqueue_prompt("Second follow-up"));
        assert!(sess.enqueue_prompt("Third follow-up"));
        assert_eq!(sess.queued_prompts.len(), 3);

        // Promote index 2 -> index 1; index 0 and out-of-bounds are no-ops.
        assert!(!sess.promote_queued_prompt(0));
        assert!(!sess.promote_queued_prompt(5));
        assert!(sess.promote_queued_prompt(2));
        assert_eq!(sess.queued_prompts[1], "Third follow-up");
        assert_eq!(sess.queued_prompts[2], "Second follow-up");

        // Remove middle item
        assert_eq!(sess.remove_queued_prompt(1).as_deref(), Some("Third follow-up"));
        assert_eq!(sess.remove_queued_prompt(9), None);

        // Dequeue FIFO
        assert_eq!(sess.dequeue_next_prompt().as_deref(), Some("First follow-up"));
        assert_eq!(sess.dequeue_next_prompt().as_deref(), Some("Second follow-up"));
        assert_eq!(sess.dequeue_next_prompt(), None);

        // Serde skip ensures queued prompts do not persist across restarts
        assert!(sess.enqueue_prompt("Transient prompt"));
        let json = serde_json::to_string(&sess).unwrap();
        let restored: AgentSession = serde_json::from_str(&json).unwrap();
        assert!(restored.queued_prompts.is_empty());

        sess.clear_queued_prompts();
        assert!(sess.queued_prompts.is_empty());
    }

    #[test]
    fn harness_telemetry_roundtrip_and_backwards_compat() {
        let mut session = AgentSession::new("s-1", AgentMode::Harness);
        session.harness_context_breakdown = Some(ContextWindowBreakdownSummary {
            role: "developer".to_string(),
            model: Some("claude-sonnet-4.5".to_string()),
            used_tokens: 15000,
            max_tokens: 128000,
            system_tokens: 3000,
            tools_tokens: 4000,
            user_tokens: 2000,
            assistant_tokens: 3500,
            tool_results_tokens: 2500,
            calibrated: true,
        });
        session.harness_routing_decisions.insert(
            "architect".to_string(),
            ModelRoutingDecisionSummary {
                model: "claude-opus-4.5".to_string(),
                tier: "architect".to_string(),
                profile: Some("quality".to_string()),
                matched_rule: Some("high-complexity".to_string()),
                attempt_number: Some(1),
                fallback_used: false,
                fallback_from: None,
                escalation_reason: None,
                reasoning_effort: Some("high".to_string()),
                thinking_budget_tokens: Some(4096),
            },
        );
        let json = serde_json::to_string(&session).expect("serialize");
        let restored: AgentSession = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored.harness_context_breakdown, session.harness_context_breakdown);
        assert_eq!(restored.harness_routing_decisions, session.harness_routing_decisions);

        // Legacy session JSON without new fields must still deserialize cleanly.
        let legacy_json = r#"{
            "id": "legacy-1",
            "title": "Old",
            "mode": "Ask",
            "messages": [],
            "timeline": [],
            "steps": []
        }"#;
        let legacy: AgentSession = serde_json::from_str(legacy_json).expect("legacy deserialize");
        assert!(legacy.harness_context_breakdown.is_none());
        assert!(legacy.harness_routing_decisions.is_empty());
    }
}
