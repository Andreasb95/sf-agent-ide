use billes_harness_adapter::{
    BridgeCommand, BridgeEvent, FactoryJob, FactoryJobAction, FactoryWorkerStatus, GateKind,
    GateResponse, PackageStatus,
};
use serde::{Deserialize, Serialize};

/// Deterministic pipeline stages shown in Mission Control HUD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessConfigProfile {
    #[serde(default)]
    pub provider_override: Option<String>,
    #[serde(default)]
    pub model_override: Option<String>,
    #[serde(default)]
    pub routing_profile: Option<String>,
    #[serde(default)]
    pub dev_org: Option<String>,
    #[serde(default)]
    pub base_branch: Option<String>,
    #[serde(default = "default_true")]
    pub use_worktrees: bool,
    #[serde(default)]
    pub auto_approve_spec: bool,
    #[serde(default)]
    pub skip_tests: bool,
    #[serde(default)]
    pub force_spec_to_pr: bool,
}

fn default_true() -> bool {
    true
}

impl Default for HarnessConfigProfile {
    fn default() -> Self {
        Self {
            provider_override: None,
            model_override: None,
            routing_profile: None,
            dev_org: None,
            base_branch: None,
            use_worktrees: true,
            auto_approve_spec: false,
            skip_tests: false,
            force_spec_to_pr: false,
        }
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalRunStatus {
    #[default]
    Idle,
    Running,
    Passed,
    Failed,
}

impl EvalRunStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Running => "Running",
            Self::Passed => "Passed",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalScenarioSummary {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub feature_request: String,
    #[serde(default)]
    pub last_passed: Option<bool>,
    #[serde(default)]
    pub last_score: Option<f64>,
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
    ImprovementsLoaded {
        items: Vec<(String, String, String, String)>,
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
    EvalScenariosLoaded {
        scenarios: Vec<EvalScenarioSummary>,
    },
    EvalStarted {
        scenario_ids: Vec<String>,
        #[serde(default)]
        provider: String,
    },
    EvalProgress {
        message: String,
    },
    EvalFinished {
        success: bool,
        #[serde(default)]
        pass_rate: Option<f64>,
        #[serde(default)]
        total_cases: usize,
        #[serde(default)]
        passed_cases: usize,
        #[serde(default)]
        markdown_path: Option<String>,
        #[serde(default)]
        error: Option<String>,
    },
    FactoryUpdated {
        jobs: Vec<FactoryJob>,
        worker: FactoryWorkerStatus,
    },
    ConfigLoaded {
        #[serde(default)]
        available_providers: Vec<String>,
        #[serde(default)]
        available_models: Vec<String>,
        #[serde(default)]
        model_override: Option<String>,
        #[serde(default)]
        quality_config: Option<serde_json::Value>,
        #[serde(default)]
        role_policies: Option<serde_json::Value>,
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
            }
            | Self::EvalFinished {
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
            Self::ImprovementsLoaded { items } => {
                format!("Loaded {} improvement proposals", items.len())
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
            Self::EvalScenariosLoaded { scenarios } => {
                format!("Loaded {} eval scenarios", scenarios.len())
            }
            Self::EvalStarted {
                scenario_ids,
                provider,
            } => format!("Eval started ({} scenarios via {provider})", scenario_ids.len()),
            Self::EvalProgress { message } => format!("[eval] {message}"),
            Self::EvalFinished {
                success,
                passed_cases,
                total_cases,
                error,
                ..
            } => {
                if *success {
                    format!("Eval finished: {passed_cases}/{total_cases} passed")
                } else {
                    format!(
                        "Eval failed ({passed_cases}/{total_cases}): {}",
                        error.as_deref().unwrap_or("see report")
                    )
                }
            }
            Self::FactoryUpdated { jobs, worker } => format!(
                "Factory updated: {} jobs (worker {})",
                jobs.len(),
                if worker.running { "running" } else { "stopped" }
            ),
            Self::ConfigLoaded {
                available_providers,
                available_models,
                ..
            } => format!(
                "Config loaded: {} providers, {} models",
                available_providers.len(),
                available_models.len()
            ),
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
        #[serde(flatten, default)]
        config: HarnessConfigProfile,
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
    RunEvals {
        #[serde(skip_serializing_if = "Option::is_none")]
        scenario_ids: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        provider: Option<String>,
    },
    FactoryRefresh,
    FactoryStartWorker {
        #[serde(skip_serializing_if = "Option::is_none")]
        concurrency: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        dev_org: Option<String>,
    },
    FactoryStopWorker,
    FactoryEnqueue {
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        feature_request: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        dev_org: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        base_branch: Option<String>,
        #[serde(default)]
        auto_approve_spec: bool,
    },
    FactoryIngestInbox,
    FactoryJobAction {
        job_id: String,
        action: FactoryJobAction,
    },
    FetchConfig,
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
                config,
            } => Some(BridgeCommand::StartRun {
                request_id: None,
                params: billes_harness_adapter::StartRunParams {
                    feature_request: Some(feature_request.clone()),
                    flow_mode: flow_mode.clone(),
                    workspace_root: workspace_root.clone(),
                    provider_override: config.provider_override.clone(),
                    model_override: config.model_override.clone(),
                    routing_profile: config.routing_profile.clone(),
                    dev_org: config.dev_org.clone(),
                    base_branch: config.base_branch.clone(),
                    use_worktrees: Some(config.use_worktrees),
                    auto_approve_spec: Some(config.auto_approve_spec),
                    skip_tests: Some(config.skip_tests),
                    force_spec_to_pr: Some(config.force_spec_to_pr),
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
            Self::FactoryRefresh => Some(BridgeCommand::ApiRequest {
                request_id: "factory-refresh".to_string(),
                method: "GET".to_string(),
                endpoint: "/api/factory/jobs".to_string(),
                body: None,
            }),
            Self::FactoryStartWorker {
                concurrency,
                dev_org,
            } => Some(BridgeCommand::ApiRequest {
                request_id: "factory-worker-start".to_string(),
                method: "POST".to_string(),
                endpoint: "/api/factory/worker".to_string(),
                body: Some(serde_json::json!({
                    "action": "start",
                    "concurrency": concurrency,
                    "devOrg": dev_org,
                })),
            }),
            Self::FactoryStopWorker => Some(BridgeCommand::ApiRequest {
                request_id: "factory-worker-stop".to_string(),
                method: "POST".to_string(),
                endpoint: "/api/factory/worker".to_string(),
                body: Some(serde_json::json!({ "action": "stop" })),
            }),
            Self::FactoryEnqueue {
                title,
                feature_request,
                dev_org,
                base_branch,
                auto_approve_spec,
            } => Some(BridgeCommand::ApiRequest {
                request_id: "factory-enqueue".to_string(),
                method: "POST".to_string(),
                endpoint: "/api/factory/jobs".to_string(),
                body: Some(serde_json::json!({
                    "title": title,
                    "featureRequest": feature_request,
                    "devOrg": dev_org,
                    "baseBranch": base_branch,
                    "autoApproveSpec": auto_approve_spec,
                })),
            }),
            Self::FactoryIngestInbox => Some(BridgeCommand::ApiRequest {
                request_id: "factory-ingest".to_string(),
                method: "POST".to_string(),
                endpoint: "/api/factory/jobs/ingest".to_string(),
                body: Some(serde_json::json!({})),
            }),
            Self::FactoryJobAction { job_id, action } => Some(BridgeCommand::ApiRequest {
                request_id: format!("factory-action-{job_id}"),
                method: "POST".to_string(),
                endpoint: "/api/factory/jobs/action".to_string(),
                body: Some(serde_json::json!({
                    "jobId": job_id,
                    "action": action.as_str(),
                })),
            }),
            Self::FetchConfig => Some(BridgeCommand::ApiRequest {
                request_id: "fetch-config".to_string(),
                method: "GET".to_string(),
                endpoint: "/api/config".to_string(),
                body: None,
            }),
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
        BridgeEvent::ImprovementsUpdated { proposals } => {
            let mut items = Vec::new();
            if let Some(arr) = proposals.as_array() {
                for (idx, p) in arr.iter().enumerate() {
                    let id = p
                        .get("id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("imp-{idx}"));
                    let title = p
                        .get("title")
                        .or_else(|| p.get("summary"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("Improvement proposal")
                        .to_string();
                    let rationale = p
                        .get("rationale")
                        .or_else(|| p.get("reason"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let rule_diff = p
                        .get("ruleDiff")
                        .or_else(|| p.get("diff"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    items.push((id, title, rationale, rule_diff));
                }
            }
            Some(HarnessEvent::ImprovementsLoaded { items })
        }
        BridgeEvent::EvalStarted {
            scenario_ids,
            provider,
        } => Some(HarnessEvent::EvalStarted {
            scenario_ids,
            provider,
        }),
        BridgeEvent::EvalProgress { message } => Some(HarnessEvent::EvalProgress { message }),
        BridgeEvent::EvalFinished {
            success,
            report,
            markdown_path,
            error,
            ..
        } => {
            let pass_rate = report
                .as_ref()
                .and_then(|r| r.get("passRate").or_else(|| r.get("pass_rate")))
                .and_then(|v| v.as_f64());
            let total_cases = report
                .as_ref()
                .and_then(|r| r.get("totalCases").or_else(|| r.get("total")))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            let passed_cases = report
                .as_ref()
                .and_then(|r| r.get("passedCases").or_else(|| r.get("passed")))
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            Some(HarnessEvent::EvalFinished {
                success,
                pass_rate,
                total_cases,
                passed_cases,
                markdown_path,
                error,
            })
        }
        BridgeEvent::FactoryUpdated { jobs, worker } => {
            Some(HarnessEvent::FactoryUpdated { jobs, worker })
        }
        BridgeEvent::Context {
            available_providers,
            available_models,
            model_override,
            quality_config,
            role_policies,
            ..
        } => Some(HarnessEvent::ConfigLoaded {
            available_providers: extract_string_list(available_providers.as_ref()),
            available_models: extract_string_list(available_models.as_ref()),
            model_override,
            quality_config,
            role_policies,
        }),
        BridgeEvent::ApiResponse { body, .. } => {
            if let (Some(jobs_val), Some(worker_val)) = (body.get("jobs"), body.get("worker"))
                && let (Ok(jobs), Ok(worker)) = (
                    serde_json::from_value::<Vec<FactoryJob>>(jobs_val.clone()),
                    serde_json::from_value::<FactoryWorkerStatus>(worker_val.clone()),
                )
            {
                return Some(HarnessEvent::FactoryUpdated { jobs, worker });
            }
            if body.get("qualityConfig").is_some() || body.get("modelOverride").is_some() {
                return Some(HarnessEvent::ConfigLoaded {
                    available_providers: extract_string_list(body.get("availableProviders")),
                    available_models: extract_string_list(body.get("availableModels")),
                    model_override: body
                        .get("modelOverride")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                    quality_config: body.get("qualityConfig").cloned(),
                    role_policies: body.get("rolePolicies").cloned(),
                });
            }
            None
        }
        _ => None,
    }
}

fn extract_string_list(val: Option<&serde_json::Value>) -> Vec<String> {
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            item.as_str()
                .map(str::to_string)
                .or_else(|| item.get("id").and_then(|v| v.as_str()).map(str::to_string))
                .or_else(|| item.get("name").and_then(|v| v.as_str()).map(str::to_string))
        })
        .collect()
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
