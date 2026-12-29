use billes_harness_adapter::{BridgeCommand, BridgeEvent, GateKind, GateResponse, PackageStatus};
use serde::{Deserialize, Serialize};

/// Deterministic pipeline stages shown in Mission Control HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineStage {
    #[default]
    Idle,
    Architect,
    HumanGate,
    Swarm,
    Validation,
    SelfHealing,
    Completed,
    Aborted,
    Failed,
}

impl PipelineStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Architect => "Architect",
            Self::HumanGate => "Human Gate",
            Self::Swarm => "Swarm",
            Self::Validation => "Validation",
            Self::SelfHealing => "Self-Healing",
            Self::Completed => "Completed",
            Self::Aborted => "Aborted",
            Self::Failed => "Failed",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Architect | Self::HumanGate | Self::Swarm | Self::Validation | Self::SelfHealing
        )
    }
}

/// Execution status of a swarm agent row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    #[default]
    Pending,
    Running,
    Paused,
    Passed,
    Failed,
    Aborted,
}

impl AgentStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Running => "Running",
            Self::Paused => "Paused",
            Self::Passed => "Passed",
            Self::Failed => "Failed",
            Self::Aborted => "Aborted",
        }
    }
}

/// Filterable log level for Event Stream & Replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventLevel {
    #[default]
    Info,
    Warn,
    Error,
    Quarantine,
    Agent,
}

impl EventLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Quarantine => "quarantine",
            Self::Agent => "agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineAction {
    Discard,
    Patch,
    ForceApply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineResolution {
    Discarded,
    Patched,
    ForceApplied,
}

/// Inbound NDJSON events from the TypeScript agent harness (`--mode=rpc` or `bridge`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HarnessEvent {
    SidecarStatus {
        connected: bool,
        message: String,
    },
    RunStarted {
        run_id: String,
        feature_request: String,
        #[serde(default)]
        flow_mode: Option<String>,
    },
    StageChanged {
        stage: PipelineStage,
        #[serde(default)]
        message: String,
    },
    AgentUpdated {
        agent_id: String,
        #[serde(default)]
        role: String,
        #[serde(default)]
        model: String,
        #[serde(default)]
        task: String,
        status: AgentStatus,
        #[serde(default)]
        tokens: u64,
        #[serde(default)]
        duration_ms: u64,
    },
    HumanGateRequired {
        gate_id: String,
        title: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        spec_markdown: String,
        #[serde(default)]
        planned_files: Vec<String>,
        #[serde(default)]
        is_deploy_gate: bool,
        #[serde(default)]
        is_org_selection_gate: bool,
    },
    HumanGateResolved {
        gate_id: String,
    },
    QuarantineTriggered {
        id: String,
        file_path: String,
        guard_rule: String,
        reason: String,
        #[serde(default)]
        diff: String,
    },
    QuarantineResolved {
        id: String,
        resolution: QuarantineResolution,
    },
    SelfHealingProposal {
        id: String,
        title: String,
        rationale: String,
        #[serde(default)]
        rule_diff: String,
    },
    SelfHealingResolved {
        id: String,
        applied: bool,
    },
    UsageUpdated {
        #[serde(default)]
        input_tokens: u64,
        #[serde(default)]
        output_tokens: u64,
        #[serde(default)]
        total_tokens: u64,
        #[serde(default)]
        cost_usd: f64,
    },
    LogEvent {
        level: EventLevel,
        #[serde(default)]
        source: String,
        message: String,
        #[serde(default)]
        timestamp: String,
    },
    RunFinished {
        success: bool,
        #[serde(default)]
        aborted: bool,
        #[serde(default)]
        error: Option<String>,
    },
}

impl HarnessEvent {
    pub fn level(&self) -> EventLevel {
        match self {
            Self::QuarantineTriggered { .. } | Self::QuarantineResolved { .. } => {
                EventLevel::Quarantine
            }
            Self::AgentUpdated { .. } => EventLevel::Agent,
            Self::HumanGateRequired { .. } => EventLevel::Warn,
            Self::RunFinished {
                success: false, ..
            } => EventLevel::Error,
            Self::LogEvent { level, .. } => *level,
            _ => EventLevel::Info,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::SidecarStatus { connected, message } => {
                let tag = if *connected { "connected" } else { "disconnected" };
                format!("Sidecar {tag}: {message}")
            }
            Self::RunStarted {
                run_id,
                feature_request,
                ..
            } => format!("Run {run_id} started: {feature_request}"),
            Self::StageChanged { stage, message } => {
                if message.is_empty() {
                    format!("Stage -> {}", stage.label())
                } else {
                    format!("Stage -> {}: {message}", stage.label())
                }
            }
            Self::AgentUpdated {
                agent_id,
                model,
                status,
                task,
                tokens,
                ..
            } => format!(
                "Agent {agent_id} [{model}] {} ({tokens} tok) — {task}",
                status.label()
            ),
            Self::HumanGateRequired { gate_id, title, .. } => {
                format!("Human Gate [{gate_id}]: {title}")
            }
            Self::HumanGateResolved { gate_id } => format!("Human Gate resolved [{gate_id}]"),
            Self::QuarantineTriggered {
                file_path,
                guard_rule,
                reason,
                ..
            } => format!("Quarantine [{guard_rule}] on {file_path}: {reason}"),
            Self::QuarantineResolved { id, resolution } => {
                format!("Quarantine {id} resolved ({resolution:?})")
            }
            Self::SelfHealingProposal { id, title, .. } => {
                format!("Self-Healing proposal [{id}]: {title}")
            }
            Self::SelfHealingResolved { id, applied } => {
                let verb = if *applied { "applied" } else { "dismissed" };
                format!("Self-Healing {id} {verb}")
            }
            Self::UsageUpdated {
                total_tokens,
                cost_usd,
                ..
            } => format!("Usage: {total_tokens} tokens (${cost_usd:.4})"),
            Self::LogEvent {
                source, message, ..
            } => {
                if source.is_empty() {
                    message.clone()
                } else {
                    format!("[{source}] {message}")
                }
            }
            Self::RunFinished {
                success,
                aborted,
                error,
            } => {
                if *aborted {
                    "Run aborted".to_string()
                } else if *success {
                    "Run finished successfully".to_string()
                } else {
                    format!("Run failed: {}", error.as_deref().unwrap_or("unknown error"))
                }
            }
        }
    }
}

/// Outbound NDJSON commands sent from the IDE to the TypeScript agent harness.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HarnessCommand {
    StartSpecRun {
        feature_request: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        flow_mode: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        workspace_root: Option<String>,
    },
    ApproveGate {
        gate_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        edited_spec: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        feedback: Option<String>,
    },
    RejectGate {
        gate_id: String,
        feedback: String,
    },
    PauseAgent {
        agent_id: String,
    },
    AbortAgent {
        agent_id: String,
    },
    ResolveQuarantine {
        id: String,
        action: QuarantineAction,
        #[serde(skip_serializing_if = "Option::is_none")]
        patched_content: Option<String>,
    },
    ResolveSelfHealing {
        id: String,
        apply: bool,
    },
    AbortAll,
    RestartSidecar,
}

impl HarnessCommand {
    /// Converts a Command Center command into a `billes_harness_adapter::BridgeCommand` when compatible.
    pub fn to_bridge_command(&self) -> Option<BridgeCommand> {
        match self {
            Self::StartSpecRun {
                feature_request,
                flow_mode,
                workspace_root,
            } => Some(BridgeCommand::StartRun {
                request_id: None,
                params: billes_harness_adapter::StartRunParams {
                    feature_request: Some(feature_request.clone()),
                    flow_mode: flow_mode.clone(),
                    workspace_root: workspace_root.clone(),
                    ..Default::default()
                },
            }),
            Self::ApproveGate {
                gate_id, feedback, ..
            } => Some(BridgeCommand::RespondGate {
                request_id: None,
                gate_id: gate_id.clone(),
                value: match feedback {
                    Some(fb) if !fb.trim().is_empty() => GateResponse::Review {
                        action: "approve".to_string(),
                        feedback: Some(fb.clone()),
                    },
                    _ => GateResponse::review_approve(),
                },
            }),
            Self::RejectGate { gate_id, feedback } => Some(BridgeCommand::RespondGate {
                request_id: None,
                gate_id: gate_id.clone(),
                value: GateResponse::review_revise(feedback.clone()),
            }),
            Self::AbortAll => Some(BridgeCommand::CancelRun { request_id: None }),
            _ => None,
        }
    }
}

/// Converts an existing `billes_harness_adapter::BridgeEvent` into one or more `HarnessEvent`s.
pub fn from_bridge_event(ev: BridgeEvent) -> Option<HarnessEvent> {
    match ev {
        BridgeEvent::BridgeReady {
            protocol_version,
            workspace_root,
        } => Some(HarnessEvent::SidecarStatus {
            connected: true,
            message: format!("protocol {protocol_version} ({workspace_root})"),
        }),
        BridgeEvent::BridgeError { message, .. } => Some(HarnessEvent::LogEvent {
            level: EventLevel::Error,
            source: "bridge".to_string(),
            message,
            timestamp: String::new(),
        }),
        BridgeEvent::RunStarted {
            feature_request,
            flow_mode,
            resume_spec_id,
            ..
        } => Some(HarnessEvent::RunStarted {
            run_id: resume_spec_id.unwrap_or_else(|| "live-run".to_string()),
            feature_request,
            flow_mode,
        }),
        BridgeEvent::Status {
            message,
            stage_index,
        } => {
            let stage = match stage_index {
                0 | 1 => PipelineStage::Architect,
                2 => PipelineStage::HumanGate,
                3 => PipelineStage::Swarm,
                4 => PipelineStage::Validation,
                5 => PipelineStage::SelfHealing,
                _ => PipelineStage::Architect,
            };
            Some(HarnessEvent::StageChanged { stage, message })
        }
        BridgeEvent::PackageStatus {
            package_id,
            title,
            specialty,
            status,
            ..
        } => {
            let agent_status = match status {
                PackageStatus::Pending => AgentStatus::Pending,
                PackageStatus::Running => AgentStatus::Running,
                PackageStatus::Passed => AgentStatus::Passed,
                PackageStatus::Failed => AgentStatus::Failed,
            };
            Some(HarnessEvent::AgentUpdated {
                agent_id: package_id,
                role: specialty.unwrap_or_else(|| "worker".to_string()),
                model: String::new(),
                task: title,
                status: agent_status,
                tokens: 0,
                duration_ms: 0,
            })
        }
        BridgeEvent::GateRequest {
            gate_id,
            kind,
            title,
            description,
            is_deploy_gate,
            is_org_selection_gate,
            ..
        } => {
            let _ = kind == GateKind::Review;
            Some(HarnessEvent::HumanGateRequired {
                gate_id,
                title,
                description: description.clone(),
                spec_markdown: description,
                planned_files: Vec::new(),
                is_deploy_gate: is_deploy_gate.unwrap_or(false),
                is_org_selection_gate: is_org_selection_gate.unwrap_or(false),
            })
        }
        BridgeEvent::GateResolved { gate_id } => Some(HarnessEvent::HumanGateResolved { gate_id }),
        BridgeEvent::RunFinished {
            success,
            error,
            aborted,
        } => Some(HarnessEvent::RunFinished {
            success,
            aborted: aborted.unwrap_or(false),
            error,
        }),
        BridgeEvent::EvalProgress { message } => Some(HarnessEvent::LogEvent {
            level: EventLevel::Info,
            source: "eval".to_string(),
            message,
            timestamp: String::new(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndjson_round_trip_event_and_command() {
        let ev = HarnessEvent::HumanGateRequired {
            gate_id: "gate-42".to_string(),
            title: "Approve Architect Spec".to_string(),
            description: "Review planned files".to_string(),
            spec_markdown: "# Spec\n- Add AccountService".to_string(),
            planned_files: vec!["force-app/main/default/classes/AccountService.cls".to_string()],
            is_deploy_gate: false,
            is_org_selection_gate: false,
        };
        let line = serde_json::to_string(&ev).expect("serialize event");
        assert!(line.contains("\"type\":\"human_gate_required\""));
        let decoded: HarnessEvent = serde_json::from_str(&line).expect("deserialize event");
        assert_eq!(decoded.summary(), "Human Gate [gate-42]: Approve Architect Spec");

        let cmd = HarnessCommand::ApproveGate {
            gate_id: "gate-42".to_string(),
            edited_spec: Some("# Updated".to_string()),
            feedback: None,
        };
        let cmd_json = serde_json::to_string(&cmd).expect("serialize cmd");
        assert!(cmd_json.contains("\"type\":\"approve_gate\""));
        let bridge_cmd = cmd.to_bridge_command().expect("bridge command");
        assert!(matches!(bridge_cmd, BridgeCommand::RespondGate { .. }));
    }
}
