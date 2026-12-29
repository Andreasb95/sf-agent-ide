use async_channel::Sender;
use gpui_kit::{Context, EventEmitter};

use super::protocol::{
    AgentStatus, EventLevel, HarnessCommand, HarnessEvent, PipelineStage, QuarantineAction,
    QuarantineResolution,
};

#[derive(Debug, Clone, PartialEq)]
pub struct AgentRow {
    pub agent_id: String,
    pub role: String,
    pub model: String,
    pub task: String,
    pub status: AgentStatus,
    pub tokens: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingHumanGate {
    pub gate_id: String,
    pub title: String,
    pub description: String,
    pub spec_markdown: String,
    pub planned_files: Vec<String>,
    pub is_deploy_gate: bool,
    pub is_org_selection_gate: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QuarantineItem {
    pub id: String,
    pub file_path: String,
    pub guard_rule: String,
    pub reason: String,
    pub diff: String,
    pub resolution: Option<QuarantineResolution>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelfHealingItem {
    pub id: String,
    pub title: String,
    pub rationale: String,
    pub rule_diff: String,
    pub resolved: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct RecordedEvent {
    pub seq: usize,
    pub level: EventLevel,
    pub summary: String,
    pub event: HarnessEvent,
}

/// Pure, UI-independent state derived deterministically from `HarnessEvent`s.
#[derive(Debug, Clone, Default)]
pub struct HarnessStoreState {
    pub sidecar_connected: bool,
    pub sidecar_status_message: String,
    pub active_run_id: Option<String>,
    pub feature_request: Option<String>,
    pub stage: PipelineStage,
    pub status_message: String,
    pub agents: Vec<AgentRow>,
    pub active_gate: Option<PendingHumanGate>,
    pub quarantine: Vec<QuarantineItem>,
    pub self_healing: Vec<SelfHealingItem>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub cost_usd: f64,
    pub event_log: Vec<RecordedEvent>,
    pub replay_cursor: Option<usize>,
}

impl HarnessStoreState {
    /// Deterministic state reducer: every incoming `HarnessEvent` mutates state purely.
    pub fn apply(&mut self, event: &HarnessEvent) {
        let seq = self.event_log.len();
        self.event_log.push(RecordedEvent {
            seq,
            level: event.level(),
            summary: event.summary(),
            event: event.clone(),
        });
        self.apply_without_logging(event);
    }

    fn apply_without_logging(&mut self, event: &HarnessEvent) {
        match event {
            HarnessEvent::SidecarStatus { connected, message } => {
                self.sidecar_connected = *connected;
                self.sidecar_status_message = message.clone();
            }
            HarnessEvent::RunStarted {
                run_id,
                feature_request,
                ..
            } => {
                self.active_run_id = Some(run_id.clone());
                self.feature_request = Some(feature_request.clone());
                self.stage = PipelineStage::Architect;
                self.status_message = format!("Run {run_id} started");
                self.agents.clear();
                self.active_gate = None;
                self.quarantine.clear();
                self.self_healing.clear();
                self.input_tokens = 0;
                self.output_tokens = 0;
                self.total_tokens = 0;
                self.cost_usd = 0.0;
            }
            HarnessEvent::StageChanged { stage, message } => {
                self.stage = *stage;
                if !message.is_empty() {
                    self.status_message = message.clone();
                }
            }
            HarnessEvent::AgentUpdated {
                agent_id,
                role,
                model,
                task,
                status,
                tokens,
                duration_ms,
            } => {
                if let Some(existing) = self.agents.iter_mut().find(|a| a.agent_id == *agent_id) {
                    if !role.is_empty() {
                        existing.role = role.clone();
                    }
                    if !model.is_empty() {
                        existing.model = model.clone();
                    }
                    if !task.is_empty() {
                        existing.task = task.clone();
                    }
                    existing.status = *status;
                    if *tokens > 0 {
                        existing.tokens = *tokens;
                    }
                    if *duration_ms > 0 {
                        existing.duration_ms = *duration_ms;
                    }
                } else {
                    self.agents.push(AgentRow {
                        agent_id: agent_id.clone(),
                        role: role.clone(),
                        model: model.clone(),
                        task: task.clone(),
                        status: *status,
                        tokens: *tokens,
                        duration_ms: *duration_ms,
                    });
                }
            }
            HarnessEvent::HumanGateRequired {
                gate_id,
                title,
                description,
                spec_markdown,
                planned_files,
                is_deploy_gate,
                is_org_selection_gate,
            } => {
                self.stage = PipelineStage::HumanGate;
                self.status_message = title.clone();
                self.active_gate = Some(PendingHumanGate {
                    gate_id: gate_id.clone(),
                    title: title.clone(),
                    description: description.clone(),
                    spec_markdown: spec_markdown.clone(),
                    planned_files: planned_files.clone(),
                    is_deploy_gate: *is_deploy_gate,
                    is_org_selection_gate: *is_org_selection_gate,
                });
            }
            HarnessEvent::HumanGateResolved { gate_id } => {
                if self
                    .active_gate
                    .as_ref()
                    .is_some_and(|g| g.gate_id == *gate_id)
                {
                    self.active_gate = None;
                }
            }
            HarnessEvent::QuarantineTriggered {
                id,
                file_path,
                guard_rule,
                reason,
                diff,
            } => {
                if let Some(existing) = self.quarantine.iter_mut().find(|q| q.id == *id) {
                    existing.file_path = file_path.clone();
                    existing.guard_rule = guard_rule.clone();
                    existing.reason = reason.clone();
                    existing.diff = diff.clone();
                    existing.resolution = None;
                } else {
                    self.quarantine.push(QuarantineItem {
                        id: id.clone(),
                        file_path: file_path.clone(),
                        guard_rule: guard_rule.clone(),
                        reason: reason.clone(),
                        diff: diff.clone(),
                        resolution: None,
                    });
                }
            }
            HarnessEvent::QuarantineResolved { id, resolution } => {
                if let Some(item) = self.quarantine.iter_mut().find(|q| q.id == *id) {
                    item.resolution = Some(*resolution);
                }
            }
            HarnessEvent::SelfHealingProposal {
                id,
                title,
                rationale,
                rule_diff,
            } => {
                if !self.self_healing.iter().any(|s| s.id == *id) {
                    self.self_healing.push(SelfHealingItem {
                        id: id.clone(),
                        title: title.clone(),
                        rationale: rationale.clone(),
                        rule_diff: rule_diff.clone(),
                        resolved: None,
                    });
                }
            }
            HarnessEvent::SelfHealingResolved { id, applied } => {
                if let Some(item) = self.self_healing.iter_mut().find(|s| s.id == *id) {
                    item.resolved = Some(*applied);
                }
            }
            HarnessEvent::UsageUpdated {
                input_tokens,
                output_tokens,
                total_tokens,
                cost_usd,
            } => {
                self.input_tokens = *input_tokens;
                self.output_tokens = *output_tokens;
                self.total_tokens = if *total_tokens > 0 {
                    *total_tokens
                } else {
                    input_tokens + output_tokens
                };
                self.cost_usd = *cost_usd;
            }
            HarnessEvent::LogEvent { message, .. } => {
                if self.status_message.is_empty() {
                    self.status_message = message.clone();
                }
            }
            HarnessEvent::RunFinished {
                success,
                aborted,
                error,
            } => {
                self.active_gate = None;
                if *aborted {
                    self.stage = PipelineStage::Aborted;
                    self.status_message = "Run aborted".to_string();
                } else if *success {
                    self.stage = PipelineStage::Completed;
                    self.status_message = "Run completed".to_string();
                } else {
                    self.stage = PipelineStage::Failed;
                    self.status_message = error
                        .clone()
                        .unwrap_or_else(|| "Run failed".to_string());
                }
            }
        }
    }

    pub fn unresolved_quarantine_count(&self) -> usize {
        self.quarantine
            .iter()
            .filter(|q| q.resolution.is_none())
            .count()
    }

    pub fn pending_self_healing_count(&self) -> usize {
        self.self_healing
            .iter()
            .filter(|s| s.resolved.is_none())
            .count()
    }

    /// Reconstructs state at `replay_cursor` (or current state if `None`) for post-mortem replay.
    pub fn state_at_replay(&self) -> Self {
        let Some(cursor) = self.replay_cursor else {
            return self.clone();
        };
        let mut replayed = Self::default();
        let end = (cursor + 1).min(self.event_log.len());
        for entry in &self.event_log[..end] {
            replayed.apply_without_logging(&entry.event);
        }
        replayed.event_log = self.event_log[..end].to_vec();
        replayed.replay_cursor = Some(cursor);
        replayed
    }
}

/// Central GPUI entity holding the single source of truth for the AI Command Center.
pub struct HarnessStore {
    pub state: HarnessStoreState,
    cmd_tx: Option<Sender<HarnessCommand>>,
}

impl EventEmitter<HarnessEvent> for HarnessStore {}

impl HarnessStore {
    pub fn new(cmd_tx: Option<Sender<HarnessCommand>>) -> Self {
        Self {
            state: HarnessStoreState::default(),
            cmd_tx,
        }
    }

    pub fn set_command_sender(&mut self, cmd_tx: Sender<HarnessCommand>) {
        self.cmd_tx = Some(cmd_tx);
    }

    /// Applies an incoming `HarnessEvent`, emits it to subscribers, and notifies observers.
    pub fn apply_event(&mut self, event: HarnessEvent, cx: &mut Context<Self>) {
        self.state.apply(&event);
        cx.emit(event);
        cx.notify();
    }

    pub fn send_command(&self, cmd: HarnessCommand) -> Result<(), String> {
        let Some(tx) = &self.cmd_tx else {
            return Err("Sidecar command channel is not connected".to_string());
        };
        tx.try_send(cmd)
            .map_err(|err| format!("Failed to enqueue command: {err}"))
    }

    pub fn set_replay_cursor(&mut self, cursor: Option<usize>, cx: &mut Context<Self>) {
        self.state.replay_cursor = cursor.map(|c| c.min(self.state.event_log.len().saturating_sub(1)));
        cx.notify();
    }

    pub fn clear_log(&mut self, cx: &mut Context<Self>) {
        self.state.event_log.clear();
        self.state.replay_cursor = None;
        cx.notify();
    }

    pub fn approve_active_gate(
        &self,
        edited_spec: Option<String>,
        feedback: Option<String>,
    ) -> Result<(), String> {
        let gate_id = self
            .state
            .active_gate
            .as_ref()
            .map(|g| g.gate_id.clone())
            .ok_or_else(|| "No active human gate".to_string())?;
        self.send_command(HarnessCommand::ApproveGate {
            gate_id,
            edited_spec,
            feedback,
        })
    }

    pub fn reject_active_gate(&self, feedback: String) -> Result<(), String> {
        let gate_id = self
            .state
            .active_gate
            .as_ref()
            .map(|g| g.gate_id.clone())
            .ok_or_else(|| "No active human gate".to_string())?;
        self.send_command(HarnessCommand::RejectGate { gate_id, feedback })
    }

    pub fn resolve_quarantine(
        &self,
        id: String,
        action: QuarantineAction,
        patched_content: Option<String>,
    ) -> Result<(), String> {
        self.send_command(HarnessCommand::ResolveQuarantine {
            id,
            action,
            patched_content,
        })
    }
}

/// Deterministic mock sequence specified in Section 5 for testing & offline UI verification.
pub fn mock_harness_sequence() -> Vec<HarnessEvent> {
    vec![
        HarnessEvent::SidecarStatus {
            connected: true,
            message: "MockHarness RPC ready".to_string(),
        },
        HarnessEvent::RunStarted {
            run_id: "run-mock-001".to_string(),
            feature_request: "Add AccountTriggerHandler with bulkified validation".to_string(),
            flow_mode: Some("SDD".to_string()),
        },
        HarnessEvent::StageChanged {
            stage: PipelineStage::Architect,
            message: "Architect drafting technical specification...".to_string(),
        },
        HarnessEvent::HumanGateRequired {
            gate_id: "gate-arch-1".to_string(),
            title: "Approve Architect Spec: AccountTriggerHandler".to_string(),
            description: "Review planned Apex classes and trigger guardrails before launching swarm.".to_string(),
            spec_markdown: "# Technical Spec\n\n- Implement `AccountTriggerHandler.cls`\n- Enforce bulkification & FLS checks\n- Add `AccountTriggerHandlerTest.cls` (>= 85% coverage)".to_string(),
            planned_files: vec![
                "force-app/main/default/classes/AccountTriggerHandler.cls".to_string(),
                "force-app/main/default/classes/AccountTriggerHandlerTest.cls".to_string(),
            ],
            is_deploy_gate: false,
            is_org_selection_gate: false,
        },
        HarnessEvent::HumanGateResolved {
            gate_id: "gate-arch-1".to_string(),
        },
        HarnessEvent::StageChanged {
            stage: PipelineStage::Swarm,
            message: "Swarm executing 2 work packages".to_string(),
        },
        HarnessEvent::AgentUpdated {
            agent_id: "dev-1".to_string(),
            role: "Developer".to_string(),
            model: "gemini-2.5-pro".to_string(),
            task: "Implement AccountTriggerHandler".to_string(),
            status: AgentStatus::Running,
            tokens: 18420,
            duration_ms: 4200,
        },
        HarnessEvent::AgentUpdated {
            agent_id: "test-1".to_string(),
            role: "Tester".to_string(),
            model: "gemini-2.5-flash".to_string(),
            task: "Write bulkified unit tests".to_string(),
            status: AgentStatus::Pending,
            tokens: 0,
            duration_ms: 0,
        },
        HarnessEvent::QuarantineTriggered {
            id: "q-1".to_string(),
            file_path: "force-app/main/default/classes/AccountTriggerHandler.cls".to_string(),
            guard_rule: "no-soql-in-loops".to_string(),
            reason: "Detected SOQL query inside for-loop on line 24".to_string(),
            diff: "@@ -22,4 +22,6 @@\n for (Account acc : newList) {\n-    // TODO\n+    List<Contact> cs = [SELECT Id FROM Contact WHERE AccountId = :acc.Id];\n }\n".to_string(),
        },
        HarnessEvent::StageChanged {
            stage: PipelineStage::SelfHealing,
            message: "Generated 1 rule proposal".to_string(),
        },
        HarnessEvent::SelfHealingProposal {
            id: "sh-1".to_string(),
            title: "Enforce pre-query map pattern in Apex triggers".to_string(),
            rationale: "Swarm developer queried inside loop; adding explicit rule to CYCLE_RULES.md prevents recurrence.".to_string(),
            rule_diff: "+ Always collect parent IDs into a Set<Id> before querying related SObjects.".to_string(),
        },
        HarnessEvent::UsageUpdated {
            input_tokens: 14200,
            output_tokens: 4220,
            total_tokens: 18420,
            cost_usd: 0.0412,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reducer_handles_mock_sequence_deterministically() {
        let mut state = HarnessStoreState::default();
        for ev in mock_harness_sequence() {
            state.apply(&ev);
        }

        assert!(state.sidecar_connected);
        assert_eq!(state.active_run_id.as_deref(), Some("run-mock-001"));
        assert_eq!(state.stage, PipelineStage::SelfHealing);
        assert!(state.active_gate.is_none());
        assert_eq!(state.agents.len(), 2);
        assert_eq!(state.unresolved_quarantine_count(), 1);
        assert_eq!(state.pending_self_healing_count(), 1);
        assert_eq!(state.total_tokens, 18420);
        assert_eq!(state.event_log.len(), 12);
    }

    #[test]
    fn replay_cursor_reconstructs_historical_stage() {
        let mut state = HarnessStoreState::default();
        for ev in mock_harness_sequence() {
            state.apply(&ev);
        }
        // Index 3 is HumanGateRequired before HumanGateResolved (index 4).
        state.replay_cursor = Some(3);
        let at_gate = state.state_at_replay();
        assert_eq!(at_gate.stage, PipelineStage::HumanGate);
        assert!(at_gate.active_gate.is_some());
        assert_eq!(at_gate.agents.len(), 0);
    }

    #[test]
    fn store_sends_commands_over_async_channel() {
        let (tx, rx) = async_channel::unbounded();
        let mut store = HarnessStore::new(Some(tx));
        store.state.apply(&HarnessEvent::HumanGateRequired {
            gate_id: "gate-99".to_string(),
            title: "Approve".to_string(),
            description: String::new(),
            spec_markdown: String::new(),
            planned_files: Vec::new(),
            is_deploy_gate: false,
            is_org_selection_gate: false,
        });
        store
            .approve_active_gate(Some("# Edited".to_string()), None)
            .expect("approve command");
        let cmd = rx.try_recv().expect("received command");
        assert!(matches!(
            cmd,
            HarnessCommand::ApproveGate {
                gate_id,
                edited_spec: Some(_),
                feedback: None,
            } if gate_id == "gate-99"
        ));
    }
}
