use crate::agent::client::{AiProvider, ChatMessage, LlmClient, LlmConfig};
use crate::agent::session::{
    AgentMode, AgentTimelineEntry, ContextWindowBreakdownSummary, FilePatchProposal,
    ModelRoutingDecisionSummary,
};
use crate::agent::tools::{
    AgentToolRegistry, DiagnosticSnapshot, ToolExecutionContext, execute_propose_edit,
    execute_propose_patch, execute_read_only_tool, execute_run_command,
};
use crate::harness_bridge::{
    AgentStepTelemetry, BridgeEvent, HarnessGateRequestData, RoutingProfileSummary,
    build_harness_bridge_config,
};
use billes_harness_adapter::{
    AttachedFile as HarnessAttachedFile, BridgeEvent as AdapterBridgeEvent, HarnessBridge,
    PackageKind, PackageStatus, StartRunParams, ToolActivityStatus,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

pub struct AgentTurnHandle {
    #[allow(dead_code)]
    pub session_id: String,
    pub cancel_flag: Arc<AtomicBool>,
    pub pause_flag: Arc<AtomicBool>,
    pub tool_approval_tx: Sender<(String, bool)>,
}

impl AgentTurnHandle {
    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause_flag.store(paused, Ordering::Relaxed);
    }

    pub fn resolve_tool_approval(&self, call_id: String, approved: bool) {
        let _ = self.tool_approval_tx.send((call_id, approved));
    }
}

#[allow(dead_code)]
pub struct AgentTurnRequest {
    pub session_id: String,
    pub mode: AgentMode,
    pub prompt: String,
    pub context_packet: String,
    pub workspace_root: PathBuf,
    pub diagnostics: Vec<DiagnosticSnapshot>,
    pub config: LlmConfig,
    pub require_approval: bool,
    pub flow: String,
    pub profile_name: String,
    pub profile: Option<RoutingProfileSummary>,
    pub live_cli: bool,
    pub harness_role: Option<String>,
    pub resume_spec_id: Option<String>,
    pub resume_from: Option<String>,
    pub dev_org: Option<String>,
    pub base_branch: Option<String>,
    pub skip_tests: bool,
    pub attached_files: Vec<(String, String)>,
}

fn wait_if_paused(pause_flag: &AtomicBool, cancel_flag: &AtomicBool) -> bool {
    while pause_flag.load(Ordering::Relaxed) {
        if cancel_flag.load(Ordering::Relaxed) {
            return true;
        }
        thread::sleep(Duration::from_millis(80));
    }
    cancel_flag.load(Ordering::Relaxed)
}

fn wait_for_tool_approval(
    rx: &Receiver<(String, bool)>,
    call_id: &str,
    cancel_flag: &AtomicBool,
) -> bool {
    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            return false;
        }
        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok((id, approved)) if id == call_id => return approved,
            Ok(_) => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return false,
        }
    }
}

pub fn spawn_agent_turn(tx: Sender<BridgeEvent>, req: AgentTurnRequest) -> AgentTurnHandle {
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let pause_flag = Arc::new(AtomicBool::new(false));
    let (approval_tx, approval_rx) = mpsc::channel::<(String, bool)>();

    let handle = AgentTurnHandle {
        session_id: req.session_id.clone(),
        cancel_flag: Arc::clone(&cancel_flag),
        pause_flag: Arc::clone(&pause_flag),
        tool_approval_tx: approval_tx,
    };

    thread::spawn(move || {
        let sid = req.session_id.clone();

        if req.mode == AgentMode::Harness {
            let outcome = try_run_cli_harness(&tx, &req, &cancel_flag);
            let _ = tx.send(BridgeEvent::AgentTurnFinished {
                session_id: sid,
                ok: outcome.started && outcome.success,
                reply: finalize_harness_reply(&outcome),
                error: if !outcome.started {
                    Some(outcome.error.unwrap_or_else(|| {
                        "Could not start Bille's Agent Harness. Ensure `SF agent harness` is built (`dist/cli.js`) or `billes-harness` is on PATH.".to_string()
                    }))
                } else if !outcome.success {
                    Some(outcome.error.unwrap_or_else(|| {
                        "Bille's Agent Harness run failed.".to_string()
                    }))
                } else {
                    None
                },
                usage_tokens: outcome.usage_tokens,
            });
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }

        if !req.config.is_http_configured() {
            if req.mode == AgentMode::Agent && (req.live_cli || req.config.provider == AiProvider::CliHarness) {
                let outcome = try_run_cli_harness(&tx, &req, &cancel_flag);
                if outcome.started {
                    let _ = tx.send(BridgeEvent::AgentTurnFinished {
                        session_id: sid,
                        ok: outcome.success,
                        reply: finalize_harness_reply(&outcome),
                        error: (!outcome.success).then(|| {
                            outcome.error.unwrap_or_else(|| "Bille's Agent Harness run failed.".to_string())
                        }),
                        usage_tokens: outcome.usage_tokens,
                    });
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }
                if req.config.provider == AiProvider::CliHarness {
                    let _ = tx.send(BridgeEvent::AgentTurnFinished {
                        session_id: sid,
                        ok: false,
                        reply: None,
                        error: Some(outcome.error.unwrap_or_else(|| {
                            "Could not start Bille's Agent Harness. Ensure `SF agent harness` is built (`dist/cli.js`) or `billes-harness` is on PATH.".to_string()
                        })),
                        usage_tokens: 0,
                    });
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }
            }

            // Offline / unconfigured fallback so Ask & Agent remain responsive
            let fallback_reply = build_offline_fallback_reply(&req);
            let _ = tx.send(BridgeEvent::AgentTurnFinished {
                session_id: sid,
                ok: true,
                reply: Some(fallback_reply),
                error: None,
                usage_tokens: 0,
            });
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }

        let read_only = req.mode == AgentMode::Ask;
        let tools = AgentToolRegistry::definitions(read_only);
        let tool_ctx = ToolExecutionContext {
            workspace_root: req.workspace_root.clone(),
            diagnostics: req.diagnostics.clone(),
        };

        let sys_prompt = if read_only {
            "You are Agent Chat inside Bille's IDE (Salesforce & polyglot Rust/TS IDE). Answer concisely using the provided workspace context and read-only tools."
        } else {
            "You are Agent Chat inside Bille's IDE. Inspect files with read_file/search_codebase/find_symbols/get_diagnostics, propose targeted edits via propose_patch (or full-file edits/new files via propose_edit — never assume edits are applied until approved), and run verification commands with run_command when helpful. Be concise and accurate."
        };

        let user_content = if req.context_packet.is_empty() {
            req.prompt.clone()
        } else {
            format!("{}\n\n---\nUser Request:\n{}", req.context_packet, req.prompt)
        };

        let mut messages = vec![
            ChatMessage::system(sys_prompt),
            ChatMessage::user(user_content),
        ];

        let mut total_tokens = 0u64;
        let mut staged_patches: Vec<FilePatchProposal> = Vec::new();
        let mut verify_command: Option<String> = None;
        let max_iters = if read_only { 6 } else { 10 };

        for iter in 0..max_iters {
            if wait_if_paused(&pause_flag, &cancel_flag) {
                let _ = tx.send(BridgeEvent::AgentTurnFinished {
                    session_id: sid,
                    ok: false,
                    reply: None,
                    error: Some("Stopped by user".to_string()),
                    usage_tokens: total_tokens,
                });
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }

            let resp = match LlmClient::complete(&req.config, &messages, &tools) {
                Ok(r) => r,
                Err(err) => {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[agent] LLM error: {err}")));
                    let _ = tx.send(BridgeEvent::AgentTurnFinished {
                        session_id: sid,
                        ok: false,
                        reply: None,
                        error: Some(err),
                        usage_tokens: total_tokens,
                    });
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }
            };

            total_tokens += resp.usage_tokens;

            if !resp.text.trim().is_empty() && !resp.tool_calls.is_empty() {
                let _ = tx.send(BridgeEvent::AgentStreamDelta {
                    session_id: sid.clone(),
                    delta: format!("{}\n", resp.text.trim()),
                });
            }

            if resp.tool_calls.is_empty() {
                if !staged_patches.is_empty() {
                    let _ = tx.send(BridgeEvent::AgentProposedChanges {
                        session_id: sid.clone(),
                        title: req.prompt.chars().take(52).collect(),
                        patches: staged_patches,
                        verify_command,
                    });
                }
                let _ = tx.send(BridgeEvent::AgentTurnFinished {
                    session_id: sid,
                    ok: true,
                    reply: Some(resp.text),
                    error: None,
                    usage_tokens: total_tokens,
                });
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }

            messages.push(ChatMessage::assistant_with_tools(
                resp.text.clone(),
                resp.tool_calls.clone(),
            ));

            for tc in resp.tool_calls {
                if wait_if_paused(&pause_flag, &cancel_flag) {
                    let _ = tx.send(BridgeEvent::AgentTurnFinished {
                        session_id: sid,
                        ok: false,
                        reply: None,
                        error: Some("Stopped by user".to_string()),
                        usage_tokens: total_tokens,
                    });
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }

                let args_summary: String = tc.arguments.to_string().chars().take(120).collect();
                let is_gated_cmd = tc.name == "run_command" && req.require_approval;
                let _ = tx.send(BridgeEvent::AgentToolCall {
                    session_id: sid.clone(),
                    call_id: tc.id.clone(),
                    tool_name: tc.name.clone(),
                    args_summary: args_summary.clone(),
                    requires_approval: is_gated_cmd,
                });

                let (ok, result_text) = if tc.name == "propose_patch" && !read_only {
                    let rel_norm = tc.arguments["path"].as_str().unwrap_or("").replace('\\', "/");
                    let existing_override = staged_patches
                        .iter()
                        .rev()
                        .find(|p| p.file_path == rel_norm)
                        .map(|p| p.proposed_text.clone());
                    match execute_propose_patch(
                        &req.workspace_root,
                        &tc.arguments,
                        existing_override.as_deref(),
                    ) {
                        Ok((patch, summary)) => {
                            if patch.file_path.ends_with(".cls") || patch.file_path.ends_with(".trigger") {
                                verify_command.get_or_insert_with(|| "sf apex run test".to_string());
                            } else if patch.file_path.ends_with(".rs") {
                                verify_command.get_or_insert_with(|| "cargo test".to_string());
                            }
                            if let Some(prev) = staged_patches.iter_mut().find(|p| p.file_path == patch.file_path) {
                                let disk_old = std::fs::read_to_string(
                                    req.workspace_root.join(&patch.file_path),
                                )
                                .unwrap_or_default();
                                prev.proposed_text = patch.proposed_text;
                                prev.unified_diff = crate::agent::tools::compute_unified_diff(
                                    &patch.file_path,
                                    &disk_old,
                                    &prev.proposed_text,
                                );
                                prev.title = format!("{} + {}", prev.title, patch.title);
                            } else {
                                staged_patches.push(patch);
                            }
                            (true, summary)
                        }
                        Err(e) => (false, e),
                    }
                } else if tc.name == "propose_edit" && !read_only {
                    match execute_propose_edit(&req.workspace_root, &tc.arguments) {
                        Ok((patch, summary)) => {
                            if patch.file_path.ends_with(".cls") || patch.file_path.ends_with(".trigger") {
                                verify_command.get_or_insert_with(|| "sf apex run test".to_string());
                            } else if patch.file_path.ends_with(".rs") {
                                verify_command.get_or_insert_with(|| "cargo test".to_string());
                            }
                            staged_patches.push(patch);
                            (true, summary)
                        }
                        Err(e) => (false, e),
                    }
                } else if tc.name == "run_command" && !read_only {
                    if is_gated_cmd && !wait_for_tool_approval(&approval_rx, &tc.id, &cancel_flag) {
                        (false, "Command execution denied by user.".to_string())
                    } else {
                        match execute_run_command(&req.workspace_root, &tc.arguments) {
                            Ok(out) => (true, out),
                            Err(e) => (false, e),
                        }
                    }
                } else {
                    match execute_read_only_tool(&tool_ctx, &tc.name, &tc.arguments) {
                        Ok(out) => (true, out),
                        Err(e) => (false, e),
                    }
                };

                let _ = tx.send(BridgeEvent::AgentToolResult {
                    session_id: sid.clone(),
                    call_id: tc.id.clone(),
                    tool_name: tc.name.clone(),
                    ok,
                    summary: result_text.chars().take(160).collect(),
                });
                messages.push(ChatMessage::tool_result(tc.id, tc.name, result_text));
            }

            if iter + 1 == max_iters && !staged_patches.is_empty() {
                let _ = tx.send(BridgeEvent::AgentProposedChanges {
                    session_id: sid.clone(),
                    title: req.prompt.chars().take(52).collect(),
                    patches: staged_patches.clone(),
                    verify_command: verify_command.clone(),
                });
            }
        }

        let _ = tx.send(BridgeEvent::AgentTurnFinished {
            session_id: sid,
            ok: true,
            reply: Some("Reached max tool iterations; review staged patches or continue.".to_string()),
            error: None,
            usage_tokens: total_tokens,
        });
        let _ = tx.send(BridgeEvent::CommandFinished);
    });

    handle
}

#[derive(Debug, Clone)]
struct HarnessRunOutcome {
    started: bool,
    success: bool,
    aborted: bool,
    streamed_markdown: bool,
    error: Option<String>,
    usage_tokens: u64,
}

fn finalize_harness_reply(outcome: &HarnessRunOutcome) -> Option<String> {
    if !(outcome.started && outcome.success) {
        return None;
    }
    if outcome.streamed_markdown {
        return None;
    }
    Some(if outcome.aborted {
        "Bille's Agent Harness run cancelled.".to_string()
    } else {
        "Bille's Agent Harness run completed.".to_string()
    })
}

struct HarnessBridgeSessionState {
    session_id: String,
    start_request_id: String,
    default_model: String,
    bridge_ready: bool,
    run_started: bool,
    finished: bool,
    active_gate_id: Option<String>,
    unknown_event_warned: bool,
    last_package_error: Option<String>,
    outcome: HarnessRunOutcome,
}

impl HarnessBridgeSessionState {
    fn new(session_id: String, start_request_id: String, default_model: String) -> Self {
        Self {
            session_id,
            start_request_id,
            default_model,
            bridge_ready: false,
            run_started: false,
            finished: false,
            active_gate_id: None,
            unknown_event_warned: false,
            last_package_error: None,
            outcome: HarnessRunOutcome {
                started: true,
                success: true,
                aborted: false,
                streamed_markdown: false,
                error: None,
                usage_tokens: 0,
            },
        }
    }

    fn clear_active_gate(&mut self, tx: &Sender<BridgeEvent>) {
        if let Some(gate_id) = self.active_gate_id.take() {
            let _ = tx.send(BridgeEvent::HarnessGateResolved { gate_id });
        }
    }

    fn mark_disconnected(&mut self, tx: &Sender<BridgeEvent>) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.outcome.success = false;
        if !self.run_started {
            self.outcome.started = false;
        }
        self.clear_active_gate(tx);
        let default_msg = if !self.bridge_ready {
            "Harness bridge exited before BridgeReady (verify Node.js / billes-harness CLI)."
        } else if !self.run_started {
            "Harness bridge disconnected before RunStarted."
        } else {
            "Harness bridge disconnected unexpectedly before RunFinished."
        };
        let msg = self
            .outcome
            .error
            .get_or_insert_with(|| default_msg.to_string())
            .clone();
        let _ = tx.send(BridgeEvent::LogLine(format!("[harness:error] {msg}")));
        let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
            session_id: self.session_id.clone(),
            entry: AgentTimelineEntry {
                timestamp: "bridge".to_string(),
                role: "harness".to_string(),
                package_id: None,
                kind: "error".to_string(),
                title: "Bridge Disconnected".to_string(),
                detail: msg,
                status: "error".to_string(),
                duration_ms: None,
            },
        });
    }
}

fn handle_harness_adapter_event(
    state: &mut HarnessBridgeSessionState,
    ev: AdapterBridgeEvent,
    tx: &Sender<BridgeEvent>,
    bridge: &Arc<HarnessBridge>,
) {
    let sid = &state.session_id;
    match ev {
        AdapterBridgeEvent::BridgeReady {
            protocol_version,
            workspace_root,
        } => {
            state.bridge_ready = true;
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] Bridge v{protocol_version} ready at {workspace_root}"
            )));
            let major = protocol_version.split('.').next().unwrap_or("");
            if !major.is_empty() && major != "1" {
                let msg = format!(
                    "Harness bridge protocol v{protocol_version} may be incompatible with IDE adapter (expected v1.x)."
                );
                let _ = tx.send(BridgeEvent::LogLine(format!("[harness:protocol] {msg}")));
                let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                    session_id: sid.clone(),
                    entry: AgentTimelineEntry {
                        timestamp: "protocol".to_string(),
                        role: "harness".to_string(),
                        package_id: None,
                        kind: "warning".to_string(),
                        title: "Protocol Version Mismatch".to_string(),
                        detail: msg,
                        status: "warning".to_string(),
                        duration_ms: None,
                    },
                });
            }
        }
        AdapterBridgeEvent::RunStarted {
            feature_request,
            flow_mode,
            agent_role,
            resume_spec_id,
            ..
        } => {
            state.run_started = true;
            state.outcome.started = true;
            let flow = flow_mode.as_deref().unwrap_or("sdd");
            let role = agent_role.as_deref().unwrap_or("auto");
            let target = resume_spec_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(feature_request.as_str());
            let detail = format!("flow={flow}, role={role}: {target}");
            let _ = tx.send(BridgeEvent::LogLine(format!("[harness] RunStarted ({detail})")));
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp: "start".to_string(),
                    role: role.to_string(),
                    package_id: None,
                    kind: "status".to_string(),
                    title: "Run Started".to_string(),
                    detail,
                    status: "info".to_string(),
                    duration_ms: None,
                },
            });
        }
        AdapterBridgeEvent::Ack {
            request_id,
            ok,
            detail,
        } => {
            if !ok {
                let msg = detail.unwrap_or_else(|| "Harness command rejected.".to_string());
                let _ = tx.send(BridgeEvent::LogLine(format!("[harness:ack:rejected] {msg}")));
                let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                    session_id: sid.clone(),
                    entry: AgentTimelineEntry {
                        timestamp: "ack".to_string(),
                        role: "harness".to_string(),
                        package_id: None,
                        kind: "error".to_string(),
                        title: "Command Rejected".to_string(),
                        detail: msg.clone(),
                        status: "error".to_string(),
                        duration_ms: None,
                    },
                });
                if request_id.as_deref() == Some(state.start_request_id.as_str()) {
                    state.outcome.started = false;
                    state.outcome.success = false;
                    state.outcome.error = Some(msg);
                    state.finished = true;
                }
            }
        }
        AdapterBridgeEvent::Status { message, stage_index } => {
            state.run_started = true;
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] [stage {stage_index}] {message}"
            )));
            let _ = tx.send(BridgeEvent::HarnessStatusUpdate {
                session_id: sid.clone(),
                stage_index,
                message: message.clone(),
            });
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp: "stage".to_string(),
                    role: format!("stage-{stage_index}"),
                    package_id: None,
                    kind: "status".to_string(),
                    title: format!("Stage {stage_index}"),
                    detail: message.clone(),
                    status: "info".to_string(),
                    duration_ms: None,
                },
            });
            let _ = tx.send(BridgeEvent::AgentStep(AgentStepTelemetry {
                role: format!("stage-{stage_index}"),
                model: state.default_model.clone(),
                rule: "harness_bridge".to_string(),
                status: message,
                tokens: 0,
            }));
        }
        AdapterBridgeEvent::Markdown { chunk } => {
            state.run_started = true;
            if !chunk.is_empty() {
                state.outcome.streamed_markdown = true;
            }
            let _ = tx.send(BridgeEvent::AgentStreamDelta {
                session_id: sid.clone(),
                delta: chunk,
            });
        }
        AdapterBridgeEvent::ToolActivity {
            id,
            role,
            package_id,
            tool_name,
            summary,
            status,
            duration_ms,
            timestamp,
        } => {
            state.run_started = true;
            let status_str = match status {
                ToolActivityStatus::Running => "running",
                ToolActivityStatus::Done => "done",
                ToolActivityStatus::Error => "error",
            };
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness:{role}] {tool_name} ({status_str}): {summary}"
            )));
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp,
                    role: role.clone(),
                    package_id,
                    kind: "tool".to_string(),
                    title: tool_name.clone(),
                    detail: summary.clone(),
                    status: status_str.to_string(),
                    duration_ms,
                },
            });
            if status == ToolActivityStatus::Running {
                let _ = tx.send(BridgeEvent::AgentToolCall {
                    session_id: sid.clone(),
                    call_id: id,
                    tool_name: format!("{role}:{tool_name}"),
                    args_summary: summary.clone(),
                    requires_approval: false,
                });
            } else {
                let _ = tx.send(BridgeEvent::AgentToolResult {
                    session_id: sid.clone(),
                    call_id: id,
                    tool_name: format!("{role}:{tool_name}"),
                    ok: status == ToolActivityStatus::Done,
                    summary: format!(
                        "{summary}{}",
                        duration_ms.map(|d| format!(" ({d}ms)")).unwrap_or_default()
                    ),
                });
            }
            let _ = tx.send(BridgeEvent::AgentStep(AgentStepTelemetry {
                role,
                model: tool_name,
                rule: "tool".to_string(),
                status: format!(
                    "{status_str}: {summary}{}",
                    duration_ms.map(|d| format!(" ({d}ms)")).unwrap_or_default()
                ),
                tokens: 0,
            }));
        }
        AdapterBridgeEvent::CycleUpdate { cycle, max_cycles } => {
            let _ = tx.send(BridgeEvent::HarnessCycleUpdate {
                session_id: sid.clone(),
                cycle,
                max_cycles,
            });
        }
        AdapterBridgeEvent::ModelUsed {
            role,
            tier,
            model,
            timestamp,
            routing_decision,
            ..
        } => {
            let decision = parse_routing_decision(&model, &tier, routing_decision.as_ref());
            let detail = format_routing_decision_detail(&decision);
            let rule_name = decision
                .matched_rule
                .clone()
                .unwrap_or_else(|| tier.clone());
            let _ = tx.send(BridgeEvent::HarnessModelUsed {
                session_id: sid.clone(),
                role: role.clone(),
                tier: tier.clone(),
                model: model.clone(),
                decision: Some(decision),
            });
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp,
                    role: role.clone(),
                    package_id: None,
                    kind: "model".to_string(),
                    title: format!("Model: {model}"),
                    detail,
                    status: "info".to_string(),
                    duration_ms: None,
                },
            });
            let _ = tx.send(BridgeEvent::AgentStep(AgentStepTelemetry {
                role,
                model,
                rule: rule_name,
                status: "model_selected".to_string(),
                tokens: 0,
            }));
        }
        AdapterBridgeEvent::WorkflowUsage { usage } => {
            let total_tokens = usage
                .get("totalTokens")
                .or_else(|| usage.get("total_tokens"))
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let cost_usd = usage
                .get("estimatedCostUsd")
                .or_else(|| usage.get("costUsd"))
                .or_else(|| usage.get("totalCostUsd"))
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            if total_tokens > 0 {
                state.outcome.usage_tokens = state.outcome.usage_tokens.max(total_tokens);
            }
            let _ = tx.send(BridgeEvent::HarnessUsageUpdate {
                session_id: sid.clone(),
                total_tokens,
                cost_usd,
            });
        }
        AdapterBridgeEvent::ContextWindow { breakdown } => {
            let parsed = parse_context_window_breakdown(&breakdown);
            let _ = tx.send(BridgeEvent::HarnessContextUpdate {
                session_id: sid.clone(),
                used_tokens: parsed.used_tokens,
                max_tokens: parsed.max_tokens,
                breakdown: Some(parsed),
            });
        }
        AdapterBridgeEvent::PackageStatus {
            package_id,
            kind,
            title,
            specialty,
            status,
            cycle,
            error_summary,
        } => {
            state.run_started = true;
            let kind_str = match kind {
                PackageKind::Developer => "developer",
                PackageKind::Tester => "tester",
            };
            let st = match status {
                PackageStatus::Pending => "pending",
                PackageStatus::Running => "running",
                PackageStatus::Passed => "passed",
                PackageStatus::Failed => "failed",
            };
            let detail = error_summary.clone().unwrap_or_default();
            if status == PackageStatus::Failed && !detail.trim().is_empty() {
                state.last_package_error = Some(format!("{title}: {detail}"));
            }
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] Package `{title}` (cycle {cycle}): {st} {detail}"
            )));
            let _ = tx.send(BridgeEvent::HarnessPackageUpdate {
                session_id: sid.clone(),
                package_id,
                kind: kind_str.to_string(),
                title,
                specialty,
                status: st.to_string(),
                cycle,
                error_summary,
            });
        }
        AdapterBridgeEvent::GateRequest {
            gate_id,
            kind,
            title,
            description,
            choices,
            default_value,
            allow_custom,
            is_deploy_gate,
            is_org_selection_gate,
            is_interactive_chat,
            pr_url,
        } => {
            state.run_started = true;
            state.active_gate_id = Some(gate_id.clone());
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp: "gate".to_string(),
                    role: "harness".to_string(),
                    package_id: None,
                    kind: "gate".to_string(),
                    title: format!("Gate: {title}"),
                    detail: description.clone(),
                    status: "running".to_string(),
                    duration_ms: None,
                },
            });
            let _ = tx.send(BridgeEvent::HarnessGateRequest(HarnessGateRequestData {
                bridge: Arc::clone(bridge),
                gate_id,
                kind,
                title,
                description,
                choices,
                default_value,
                allow_custom: allow_custom.unwrap_or(false),
                is_deploy_gate: is_deploy_gate.unwrap_or(false),
                is_org_selection_gate: is_org_selection_gate.unwrap_or(false),
                is_interactive_chat: is_interactive_chat.unwrap_or(false),
                pr_url,
            }));
        }
        AdapterBridgeEvent::GateResolved { gate_id } => {
            if state.active_gate_id.as_deref() == Some(gate_id.as_str()) {
                state.active_gate_id = None;
            }
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp: "gate".to_string(),
                    role: "harness".to_string(),
                    package_id: None,
                    kind: "gate".to_string(),
                    title: "Gate Resolved".to_string(),
                    detail: gate_id.clone(),
                    status: "done".to_string(),
                    duration_ms: None,
                },
            });
            let _ = tx.send(BridgeEvent::HarnessGateResolved { gate_id });
        }
        AdapterBridgeEvent::SpecUpdated { spec } => {
            if let Some(summary) = parse_harness_spec_summary(&spec) {
                let _ = tx.send(BridgeEvent::HarnessSpecUpserted(summary));
            }
        }
        AdapterBridgeEvent::SpecsUpdated { specs } => {
            if let Some(arr) = specs.as_array() {
                let parsed: Vec<_> = arr.iter().filter_map(parse_harness_spec_summary).collect();
                let _ = tx.send(BridgeEvent::HarnessSpecsLoaded(parsed));
            }
        }
        AdapterBridgeEvent::BridgeError { request_id, message } => {
            let _ = tx.send(BridgeEvent::LogLine(format!("[harness:error] {message}")));
            let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                session_id: sid.clone(),
                entry: AgentTimelineEntry {
                    timestamp: "error".to_string(),
                    role: "harness".to_string(),
                    package_id: None,
                    kind: "error".to_string(),
                    title: "Bridge Error".to_string(),
                    detail: message.clone(),
                    status: "error".to_string(),
                    duration_ms: None,
                },
            });
            state.outcome.error.get_or_insert_with(|| message.clone());
            // If the start_run request itself was rejected (or failed before RunStarted),
            // the harness will never emit RunFinished, so exit immediately instead of hanging.
            if request_id.as_deref() == Some(state.start_request_id.as_str())
                || (!state.run_started && request_id.is_none())
            {
                state.outcome.started = false;
                state.outcome.success = false;
                state.finished = true;
                state.clear_active_gate(tx);
            }
        }
        AdapterBridgeEvent::RunFinished {
            success,
            error,
            aborted,
        } => {
            let is_aborted = aborted.unwrap_or(false);
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] RunFinished success={success} aborted={is_aborted} err={}",
                error.as_deref().unwrap_or("")
            )));
            state.outcome.success = success;
            state.outcome.aborted = is_aborted;
            if error.is_some() {
                state.outcome.error = error;
            } else if !success && state.outcome.error.is_none() {
                state.outcome.error = state.last_package_error.take();
            }
            state.finished = true;
            state.clear_active_gate(tx);
        }
        AdapterBridgeEvent::Pong {
            request_id,
            timestamp,
        } => {
            let req = request_id.as_deref().unwrap_or("-");
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] Pong ({req}) at {timestamp}"
            )));
        }
        AdapterBridgeEvent::ApiResponse {
            request_id, status, ..
        } => {
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] ApiResponse ({request_id}) HTTP {status}"
            )));
        }
        AdapterBridgeEvent::Unknown => {
            if !state.unknown_event_warned {
                state.unknown_event_warned = true;
                let msg = "Received unrecognized BridgeEvent (protocol drift between IDE and billes-harness).";
                let _ = tx.send(BridgeEvent::LogLine(format!("[harness:protocol] {msg}")));
                let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                    session_id: sid.clone(),
                    entry: AgentTimelineEntry {
                        timestamp: "protocol".to_string(),
                        role: "harness".to_string(),
                        package_id: None,
                        kind: "warning".to_string(),
                        title: "Protocol Drift".to_string(),
                        detail: msg.to_string(),
                        status: "warning".to_string(),
                        duration_ms: None,
                    },
                });
            }
        }
        _ => {}
    }
}

fn parse_harness_spec_summary(val: &serde_json::Value) -> Option<crate::harness_bridge::HarnessSpecSummary> {
    let id = val
        .get("id")
        .or_else(|| val.get("specId"))
        .and_then(|v| v.as_str())?
        .to_string();
    let title = val
        .get("title")
        .or_else(|| val.get("featureRequest"))
        .or_else(|| val.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or(&id)
        .to_string();
    let flow_mode = val
        .get("flowMode")
        .or_else(|| val.get("flow_mode"))
        .and_then(|v| v.as_str())
        .unwrap_or("SDD")
        .to_string();
    let status = val
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("active")
        .to_string();
    Some(crate::harness_bridge::HarnessSpecSummary {
        id,
        title,
        flow_mode,
        status,
    })
}

fn try_run_cli_harness(
    tx: &Sender<BridgeEvent>,
    req: &AgentTurnRequest,
    cancel_flag: &AtomicBool,
) -> HarnessRunOutcome {
    let flow_arg = match req.flow.as_str() {
        "System Design" => "system-design",
        "Build on the Go" => "build-on-the-go",
        _ => "sdd",
    };
    let provider_override = match req.config.provider {
        AiProvider::CliHarness => None,
        other => Some(other.as_str()),
    };
    let model_override = (!req.config.model.trim().is_empty()).then_some(req.config.model.as_str());
    let cfg = build_harness_bridge_config(&req.workspace_root, provider_override, model_override);
    let _ = tx.send(BridgeEvent::LogLine(format!(
        "[harness] Spawning billes-harness-adapter bridge: {} {:?} --flow {flow_arg}",
        cfg.program, cfg.base_args
    )));

    let bridge = match HarnessBridge::spawn(cfg) {
        Ok(b) => Arc::new(b),
        Err(err) => {
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] Failed to start billes-harness-adapter: {err}"
            )));
            return HarnessRunOutcome {
                started: false,
                success: false,
                aborted: false,
                streamed_markdown: false,
                error: Some(err.to_string()),
                usage_tokens: 0,
            };
        }
    };

    let Some(rx) = bridge.take_event_receiver() else {
        let _ = bridge.shutdown();
        return HarnessRunOutcome {
            started: false,
            success: false,
            aborted: false,
            streamed_markdown: false,
            error: Some("Failed to acquire harness event receiver.".to_string()),
            usage_tokens: 0,
        };
    };

    let attached_files = (!req.attached_files.is_empty()).then(|| {
        req.attached_files
            .iter()
            .map(|(name, content)| HarnessAttachedFile {
                name: name.clone(),
                content: content.clone(),
            })
            .collect()
    });

    let start_request_id = match bridge.start_run(StartRunParams {
        feature_request: (!req.prompt.trim().is_empty()).then(|| req.prompt.trim().to_string()),
        flow_mode: Some(flow_arg.to_string()),
        agent_role: req.harness_role.clone().filter(|r| !r.is_empty() && r != "auto"),
        resume_spec_id: req.resume_spec_id.clone().filter(|s| !s.is_empty()),
        resume_from: req.resume_from.clone().filter(|s| !s.is_empty()),
        attached_files,
        dev_org: req.dev_org.clone().filter(|o| !o.is_empty()),
        base_branch: req.base_branch.clone().filter(|b| !b.is_empty()),
        skip_tests: req.skip_tests.then_some(true),
        routing_profile: None,
        use_worktrees: None,
        auto_approve_spec: None,
        force_spec_to_pr: None,
        workspace_root: Some(req.workspace_root.to_string_lossy().into_owned()),
        model_override: model_override.map(str::to_string),
        provider_override: provider_override.map(str::to_string),
    }) {
        Ok(req_id) => req_id,
        Err(err) => {
            let _ = tx.send(BridgeEvent::LogLine(format!(
                "[harness] Failed to send start_run: {err}"
            )));
            let _ = bridge.shutdown();
            return HarnessRunOutcome {
                started: false,
                success: false,
                aborted: false,
                streamed_markdown: false,
                error: Some(err.to_string()),
                usage_tokens: 0,
            };
        }
    };

    let mut state = HarnessBridgeSessionState::new(
        req.session_id.clone(),
        start_request_id,
        req.config.model.clone(),
    );

    let mut cancel_deadline: Option<std::time::Instant> = None;

    loop {
        if cancel_deadline.is_none() && cancel_flag.load(Ordering::Relaxed) {
            if let Err(err) = bridge.cancel_run() {
                let _ = tx.send(BridgeEvent::LogLine(format!(
                    "[harness] Failed to send cancel_run: {err}"
                )));
            } else {
                let _ = tx.send(BridgeEvent::LogLine(
                    "[harness] Cancellation requested; draining trailing events.".to_string(),
                ));
            }
            state.outcome.aborted = true;
            cancel_deadline = Some(std::time::Instant::now() + Duration::from_millis(1500));
        }

        if let Some(deadline) = cancel_deadline
            && std::time::Instant::now() >= deadline
        {
            state.finished = true;
            state.clear_active_gate(tx);
            break;
        }

        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(ev) => {
                handle_harness_adapter_event(&mut state, ev, tx, &bridge);
                if state.finished {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                if cancel_deadline.is_some() {
                    state.finished = true;
                    state.clear_active_gate(tx);
                } else {
                    state.mark_disconnected(tx);
                }
                break;
            }
        }
    }

    let _ = bridge.shutdown();
    let _ = tx.send(BridgeEvent::GitRefreshed);
    state.outcome
}

fn build_offline_fallback_reply(req: &AgentTurnRequest) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "No API key configured for **{}** (`{}`). Showing local workspace analysis:\n",
        req.config.provider.label(),
        req.config.api_key_env
    ));
    if !req.diagnostics.is_empty() {
        out.push_str(&format!("• {} active diagnostic(s):\n", req.diagnostics.len()));
        for d in req.diagnostics.iter().take(5) {
            out.push_str(&format!("  - `{}:{}` {}\n", d.rel_path, d.line, d.message));
        }
    } else {
        out.push_str("• 0 diagnostics in open buffers.\n");
    }
    out.push_str("• Open **Settings → AI** to set your provider, model, or Ollama endpoint.");
    out
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_inline_ai(
    tx: Sender<BridgeEvent>,
    config: LlmConfig,
    target_file: String,
    anchor_line: usize,
    prompt: String,
    full_text: String,
    original_slice: String,
    selection_range: (usize, usize),
    fallback_slice: String,
    fallback_full: String,
) {
    thread::spawn(move || {
        if !config.is_http_configured() {
            let _ = tx.send(BridgeEvent::InlineAiReady {
                target_file,
                anchor_line,
                proposed_slice: fallback_slice,
                proposed_full: fallback_full,
            });
            return;
        }

        let sys = "You are an inline code editor. Return ONLY the replacement code for the selected snippet, with no markdown fences and no explanation.";
        let user = format!(
            "File: {target_file}\nInstruction: {prompt}\n\nSelected code:\n{original_slice}"
        );
        match LlmClient::complete(&config, &[ChatMessage::system(sys), ChatMessage::user(user)], &[]) {
            Ok(resp) => {
                let cleaned = strip_code_fences(resp.text.trim());
                if cleaned.is_empty() {
                    let _ = tx.send(BridgeEvent::InlineAiReady {
                        target_file,
                        anchor_line,
                        proposed_slice: fallback_slice,
                        proposed_full: fallback_full,
                    });
                    return;
                }
                let chars: Vec<char> = full_text.chars().collect();
                let s_c = selection_range.0.min(selection_range.1).min(chars.len());
                let e_c = selection_range.0.max(selection_range.1).min(chars.len());
                let s_b: usize = chars[..s_c].iter().map(|c| c.len_utf8()).sum();
                let e_b: usize = chars[..e_c].iter().map(|c| c.len_utf8()).sum();
                let mut next_full = full_text;
                next_full.replace_range(s_b..e_b, &cleaned);
                let _ = tx.send(BridgeEvent::InlineAiReady {
                    target_file,
                    anchor_line,
                    proposed_slice: cleaned,
                    proposed_full: next_full,
                });
            }
            Err(_) => {
                let _ = tx.send(BridgeEvent::InlineAiReady {
                    target_file,
                    anchor_line,
                    proposed_slice: fallback_slice,
                    proposed_full: fallback_full,
                });
            }
        }
    });
}

pub fn spawn_ghost_suggestion(
    tx: Sender<BridgeEvent>,
    config: LlmConfig,
    target_file: String,
    char_idx: usize,
    prefix: String,
    suffix: String,
) {
    thread::spawn(move || {
        let suggestion = if config.is_http_configured() {
            let sys = "Complete the code at <CURSOR>. Return ONLY the short completion text (1-2 lines max) with no markdown fences.";
            let pre_tail: String = prefix.chars().rev().take(1200).collect::<String>().chars().rev().collect();
            let suf_head: String = suffix.chars().take(400).collect();
            let user = format!("File: {target_file}\n{pre_tail}<CURSOR>{suf_head}");
            match LlmClient::complete(&config, &[ChatMessage::system(sys), ChatMessage::user(user)], &[]) {
                Ok(resp) => strip_code_fences(resp.text.trim()),
                Err(_) => String::new(),
            }
        } else {
            local_ghost_completion(&target_file, &prefix)
        };

        if !suggestion.is_empty() {
            let _ = tx.send(BridgeEvent::GhostSuggestionReady {
                target_file,
                char_idx,
                text: suggestion,
            });
        }
    });
}

pub fn spawn_test_connection(tx: Sender<BridgeEvent>, config: LlmConfig, workspace_root: PathBuf) {
    thread::spawn(move || {
        let res = if config.provider == AiProvider::CliHarness {
            let model_override = (!config.model.trim().is_empty()).then_some(config.model.as_str());
            crate::harness_bridge::probe_harness_bridge(&workspace_root, None, model_override)
        } else {
            LlmClient::test_connection(&config)
        };
        match res {
            Ok(msg) => {
                let _ = tx.send(BridgeEvent::AiConnectionTestResult { ok: true, message: msg });
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::AiConnectionTestResult { ok: false, message: err });
            }
        }
    });
}

fn strip_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let without_lang = rest.split_once('\n').map(|(_, body)| body).unwrap_or(rest);
        return without_lang.trim_end_matches("```").trim().to_string();
    }
    trimmed.to_string()
}

fn local_ghost_completion(target_file: &str, prefix: &str) -> String {
    let last_line = prefix.lines().last().unwrap_or("").trim_end();
    if last_line.ends_with("for (")
        && (target_file.ends_with(".cls") || target_file.ends_with(".trigger")) {
            return "SObject rec : Trigger.new) {\n    \n}".to_string();
        }
    if last_line.ends_with("try {")
        && (target_file.ends_with(".cls") || target_file.ends_with(".trigger")) {
            return "\n} catch (Exception ex) {\n    System.debug(LoggingLevel.ERROR, ex.getMessage());\n}".to_string();
        }
    if last_line.ends_with("@IsTest") || last_line.ends_with("@isTest") {
        return "\nstatic void testScenario() {\n    Test.startTest();\n    Test.stopTest();\n}".to_string();
    }
    String::new()
}

pub(crate) fn parse_context_window_breakdown(
    breakdown: &serde_json::Value,
) -> ContextWindowBreakdownSummary {
    let used_tokens = breakdown
        .get("totalTokens")
        .or_else(|| breakdown.get("usedTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let max_tokens = breakdown
        .get("maxPromptTokens")
        .or_else(|| breakdown.get("maxTokens"))
        .or_else(|| breakdown.get("limitTokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let segments = breakdown.get("segments");
    let seg_u64 = |camel: &str, snake: &str| -> u64 {
        segments
            .and_then(|s| s.get(camel).or_else(|| s.get(snake)))
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
    };
    ContextWindowBreakdownSummary {
        role: breakdown
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        model: breakdown
            .get("model")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        used_tokens,
        max_tokens,
        system_tokens: seg_u64("system", "system"),
        tools_tokens: seg_u64("tools", "tools"),
        user_tokens: seg_u64("user", "user"),
        assistant_tokens: seg_u64("assistant", "assistant"),
        tool_results_tokens: seg_u64("toolResults", "tool_results"),
        calibrated: breakdown
            .get("calibrated")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    }
}

pub(crate) fn parse_routing_decision(
    model: &str,
    tier: &str,
    routing_decision: Option<&serde_json::Value>,
) -> ModelRoutingDecisionSummary {
    let Some(dec) = routing_decision else {
        return ModelRoutingDecisionSummary {
            model: model.to_string(),
            tier: tier.to_string(),
            ..Default::default()
        };
    };
    let str_field = |camel: &str, snake: &str| -> Option<String> {
        dec.get(camel)
            .or_else(|| dec.get(snake))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    ModelRoutingDecisionSummary {
        model: str_field("selectedModel", "selected_model").unwrap_or_else(|| model.to_string()),
        tier: tier.to_string(),
        profile: str_field("profile", "profile"),
        matched_rule: str_field("matchedRule", "matched_rule"),
        attempt_number: dec
            .get("attemptNumber")
            .or_else(|| dec.get("attempt_number"))
            .and_then(|v| v.as_u64())
            .and_then(|n| u32::try_from(n).ok()),
        fallback_used: dec
            .get("fallbackUsed")
            .or_else(|| dec.get("fallback_used"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        fallback_from: str_field("fallbackFrom", "fallback_from"),
        escalation_reason: str_field("escalationReason", "escalation_reason"),
        reasoning_effort: str_field("reasoningEffort", "reasoning_effort"),
        thinking_budget_tokens: dec
            .get("thinkingBudgetTokens")
            .or_else(|| dec.get("thinking_budget_tokens"))
            .and_then(|v| v.as_u64()),
    }
}

pub(crate) fn format_routing_decision_detail(decision: &ModelRoutingDecisionSummary) -> String {
    let mut parts = vec![format!("tier={}", decision.tier)];
    if let Some(profile) = &decision.profile {
        parts.push(format!("profile={profile}"));
    }
    if let Some(rule) = &decision.matched_rule {
        parts.push(format!("rule={rule}"));
    }
    if let Some(effort) = &decision.reasoning_effort {
        parts.push(format!("effort={effort}"));
    }
    if let Some(budget) = decision.thinking_budget_tokens {
        parts.push(format!("thinking={budget}t"));
    }
    if decision.fallback_used {
        if let Some(from) = &decision.fallback_from {
            parts.push(format!("fallback from {from}"));
        } else {
            parts.push("fallback".to_string());
        }
    }
    if let Some(reason) = &decision.escalation_reason {
        parts.push(reason.clone());
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::{
        finalize_harness_reply, handle_harness_adapter_event, parse_harness_spec_summary,
        HarnessBridgeSessionState, HarnessRunOutcome,
    };
    use crate::harness_bridge::BridgeEvent;
    use billes_harness_adapter::{
        BridgeConfig, BridgeEvent as AdapterBridgeEvent, GateKind as AdapterGateKind, HarnessBridge,
    };
    use std::sync::{mpsc, Arc};

    fn dummy_bridge() -> Arc<HarnessBridge> {
        #[cfg(windows)]
        let cfg = BridgeConfig {
            program: "cmd".to_string(),
            base_args: vec!["/C".to_string(), "exit 0".to_string()],
            workspace_root: std::env::temp_dir(),
            provider: None,
            model: None,
        };
        #[cfg(not(windows))]
        let cfg = BridgeConfig {
            program: "true".to_string(),
            base_args: Vec::new(),
            workspace_root: std::env::temp_dir(),
            provider: None,
            model: None,
        };
        Arc::new(HarnessBridge::spawn(cfg).expect("spawn dummy bridge"))
    }
    use super::{
        format_routing_decision_detail, parse_context_window_breakdown, parse_routing_decision,
    };

    #[test]
    fn parses_harness_spec_summary_variants() {
        let val = serde_json::json!({
            "specId": "spec-42",
            "featureRequest": "Add Lead Scoring",
            "flowMode": "SDD",
            "status": "running"
        });
        let summary = parse_harness_spec_summary(&val).expect("valid spec");
        assert_eq!(summary.id, "spec-42");
        assert_eq!(summary.title, "Add Lead Scoring");
        assert_eq!(summary.flow_mode, "SDD");
        assert_eq!(summary.status, "running");
    }

    #[test]
    fn start_run_bridge_error_with_matching_request_id_terminates_immediately() {
        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-1".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::BridgeError {
                request_id: Some("rust-1".to_string()),
                message: "featureRequest or resumeSpecId is required".to_string(),
            },
            &tx,
            &bridge,
        );

        assert!(state.finished);
        assert!(!state.outcome.started);
        assert!(!state.outcome.success);
        assert_eq!(
            state.outcome.error.as_deref(),
            Some("featureRequest or resumeSpecId is required")
        );

        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. }
                if entry.kind == "error" && entry.title == "Bridge Error"
        )));
    }

    #[test]
    fn start_run_rejected_ack_with_matching_request_id_terminates_immediately() {
        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-1".to_string(),
            "rust-7".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::Ack {
                request_id: Some("rust-7".to_string()),
                ok: false,
                detail: Some("Workspace locked".to_string()),
            },
            &tx,
            &bridge,
        );

        assert!(state.finished);
        assert!(!state.outcome.started);
        assert!(!state.outcome.success);
        assert_eq!(state.outcome.error.as_deref(), Some("Workspace locked"));

        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. }
                if entry.kind == "error" && entry.title == "Command Rejected"
        )));
    }

    #[test]
    fn unrelated_request_id_bridge_error_does_not_abort_running_session() {
        let (tx, _rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-1".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::RunStarted {
                feature_request: "Add Apex trigger".to_string(),
                flow_mode: Some("sdd".to_string()),
                agent_role: Some("architect".to_string()),
                resume_spec_id: None,
                skip_tests: None,
            },
            &tx,
            &bridge,
        );
        assert!(state.run_started);
        assert!(!state.finished);

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::BridgeError {
                request_id: Some("rust-99".to_string()),
                message: "Transient API warning".to_string(),
            },
            &tx,
            &bridge,
        );

        assert!(!state.finished);
        assert!(state.outcome.started);
        assert_eq!(state.outcome.error.as_deref(), Some("Transient API warning"));
    }

    #[test]
    fn unexpected_disconnect_before_run_finished_marks_failure() {
        let (tx, rx) = mpsc::channel();
        let mut state = HarnessBridgeSessionState::new(
            "sess-1".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );
        state.bridge_ready = true;
        state.run_started = true;

        state.mark_disconnected(&tx);
        assert!(state.finished);
        assert!(!state.outcome.success);
        assert!(state
            .outcome
            .error
            .as_deref()
            .is_some_and(|e| e.contains("disconnected unexpectedly")));
        assert!(rx.try_iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. }
                if entry.kind == "error" && entry.title == "Bridge Disconnected"
        )));

        // Calling mark_disconnected after RunFinished preserves success=true.
        let (tx2, _rx2) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut completed = HarnessBridgeSessionState::new(
            "sess-2".to_string(),
            "rust-2".to_string(),
            "gpt-5".to_string(),
        );
        handle_harness_adapter_event(
            &mut completed,
            AdapterBridgeEvent::RunFinished {
                success: true,
                error: None,
                aborted: None,
            },
            &tx2,
            &bridge,
        );
        completed.mark_disconnected(&tx2);
        assert!(completed.outcome.success);
    }

    #[test]
    fn gate_request_and_resolved_track_active_gate_and_timeline() {
        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-gate".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::GateRequest {
                gate_id: "gate-42".to_string(),
                kind: AdapterGateKind::Approval,
                title: "Approve Spec".to_string(),
                description: "Ready to implement?".to_string(),
                choices: None,
                default_value: None,
                allow_custom: None,
                is_deploy_gate: None,
                is_org_selection_gate: None,
                is_interactive_chat: None,
                pr_url: None,
            },
            &tx,
            &bridge,
        );

        assert!(state.run_started);
        assert_eq!(state.active_gate_id.as_deref(), Some("gate-42"));

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::GateResolved {
                gate_id: "gate-42".to_string(),
            },
            &tx,
            &bridge,
        );
        assert_eq!(state.active_gate_id, None);

        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. }
                if entry.kind == "gate" && entry.title == "Gate: Approve Spec" && entry.status == "running"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. }
                if entry.kind == "gate" && entry.title == "Gate Resolved" && entry.status == "done"
        )));
    }

    #[test]
    fn disconnect_reports_phase_diagnostics_and_clears_pending_gate() {
        // Phase 1: disconnect before BridgeReady
        let (tx1, _rx1) = mpsc::channel();
        let mut pre_ready = HarnessBridgeSessionState::new(
            "sess-1".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );
        pre_ready.mark_disconnected(&tx1);
        assert!(!pre_ready.outcome.started);
        assert!(pre_ready
            .outcome
            .error
            .as_deref()
            .is_some_and(|e| e.contains("BridgeReady")));

        // Phase 2: disconnect after BridgeReady but before RunStarted
        let (tx2, _rx2) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut pre_run = HarnessBridgeSessionState::new(
            "sess-2".to_string(),
            "rust-2".to_string(),
            "gpt-5".to_string(),
        );
        handle_harness_adapter_event(
            &mut pre_run,
            AdapterBridgeEvent::BridgeReady {
                protocol_version: "1.0".to_string(),
                workspace_root: ".".to_string(),
            },
            &tx2,
            &bridge,
        );
        pre_run.mark_disconnected(&tx2);
        assert!(!pre_run.outcome.started);
        assert!(pre_run
            .outcome
            .error
            .as_deref()
            .is_some_and(|e| e.contains("RunStarted")));

        // Phase 3: disconnect while a gate is pending clears the gate
        let (tx3, rx3) = mpsc::channel();
        let mut with_gate = HarnessBridgeSessionState::new(
            "sess-3".to_string(),
            "rust-3".to_string(),
            "gpt-5".to_string(),
        );
        with_gate.bridge_ready = true;
        with_gate.run_started = true;
        with_gate.active_gate_id = Some("gate-stale".to_string());
        with_gate.mark_disconnected(&tx3);
        assert!(with_gate.active_gate_id.is_none());
        assert!(rx3.try_iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessGateResolved { gate_id } if gate_id == "gate-stale"
        )));
    }

    #[test]
    fn unknown_bridge_event_warns_once_and_pong_logs() {
        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-proto".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(&mut state, AdapterBridgeEvent::Unknown, &tx, &bridge);
        handle_harness_adapter_event(&mut state, AdapterBridgeEvent::Unknown, &tx, &bridge);
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::Pong {
                request_id: Some("ping-9".to_string()),
                timestamp: "2026-12-29T00:00:00Z".to_string(),
            },
            &tx,
            &bridge,
        );

        assert!(!state.finished);
        let events: Vec<_> = rx.try_iter().collect();
        let drift_warnings = events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    BridgeEvent::HarnessTimelineEvent { entry, .. }
                        if entry.kind == "warning" && entry.title == "Protocol Drift"
                )
            })
            .count();
        assert_eq!(drift_warnings, 1);
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::LogLine(line) if line.contains("Pong (ping-9)")
        )));
    }

    #[test]
    fn bridge_ready_warns_on_unsupported_major_protocol_version() {
        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-ver".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::BridgeReady {
                protocol_version: "1.2.0".to_string(),
                workspace_root: "/ws".to_string(),
            },
            &tx,
            &bridge,
        );
        let ok_events: Vec<_> = rx.try_iter().collect();
        assert!(!ok_events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. } if entry.title == "Protocol Version Mismatch"
        )));

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::BridgeReady {
                protocol_version: "2.0.0".to_string(),
                workspace_root: "/ws".to_string(),
            },
            &tx,
            &bridge,
        );
        let warn_events: Vec<_> = rx.try_iter().collect();
        assert!(warn_events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessTimelineEvent { entry, .. }
                if entry.kind == "warning"
                    && entry.title == "Protocol Version Mismatch"
                    && entry.detail.contains("2.0.0")
        )));
    }

    #[test]
    fn workflow_usage_and_package_failure_propagate_to_run_outcome() {
        use billes_harness_adapter::{PackageKind, PackageStatus};

        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-usage".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::WorkflowUsage {
                usage: serde_json::json!({
                    "totalTokens": 12450,
                    "estimatedCostUsd": 0.042
                }),
            },
            &tx,
            &bridge,
        );
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::PackageStatus {
                package_id: "pkg-1".to_string(),
                kind: PackageKind::Tester,
                title: "Apex Unit Tests".to_string(),
                specialty: Some("apex".to_string()),
                status: PackageStatus::Failed,
                cycle: 1,
                error_summary: Some("NullPointerException in LeadTriggerTest".to_string()),
            },
            &tx,
            &bridge,
        );
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::RunFinished {
                success: false,
                error: None,
                aborted: None,
            },
            &tx,
            &bridge,
        );

        assert!(state.finished);
        assert!(!state.outcome.success);
        assert_eq!(state.outcome.usage_tokens, 12450);
        assert_eq!(
            state.outcome.error.as_deref(),
            Some("Apex Unit Tests: NullPointerException in LeadTriggerTest")
        );

        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessUsageUpdate { total_tokens: 12450, .. }
        )));
    }

    #[test]
    fn tool_activity_and_streaming_events_map_to_bridge_events() {
        use billes_harness_adapter::ToolActivityStatus;

        let (tx, rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-stream".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::Markdown {
                chunk: "Analyzing Apex classes...".to_string(),
            },
            &tx,
            &bridge,
        );
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::ToolActivity {
                id: "tc-1".to_string(),
                role: "developer".to_string(),
                package_id: Some("pkg-1".to_string()),
                tool_name: "read_file".to_string(),
                summary: "force-app/main/default/classes/LeadService.cls".to_string(),
                status: ToolActivityStatus::Running,
                duration_ms: None,
                timestamp: "00:01".to_string(),
            },
            &tx,
            &bridge,
        );
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::ToolActivity {
                id: "tc-1".to_string(),
                role: "developer".to_string(),
                package_id: Some("pkg-1".to_string()),
                tool_name: "read_file".to_string(),
                summary: "Read 84 lines".to_string(),
                status: ToolActivityStatus::Done,
                duration_ms: Some(19),
                timestamp: "00:01".to_string(),
            },
            &tx,
            &bridge,
        );
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::CycleUpdate {
                cycle: 2,
                max_cycles: 5,
            },
            &tx,
            &bridge,
        );
        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::ContextWindow {
                breakdown: serde_json::json!({ "usedTokens": 4000, "maxTokens": 128000 }),
            },
            &tx,
            &bridge,
        );

        let events: Vec<_> = rx.try_iter().collect();
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::AgentStreamDelta { delta, .. } if delta == "Analyzing Apex classes..."
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::AgentToolCall { call_id, tool_name, .. }
                if call_id == "tc-1" && tool_name == "developer:read_file"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::AgentToolResult { call_id, ok: true, summary, .. }
                if call_id == "tc-1" && summary.contains("19ms")
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessCycleUpdate { cycle: 2, max_cycles: 5, .. }
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            BridgeEvent::HarnessContextUpdate { used_tokens: 4000, max_tokens: 128000, .. }
        )));
    }

    #[test]
    fn finalize_harness_reply_preserves_streamed_markdown() {
        let streamed_ok = HarnessRunOutcome {
            started: true,
            success: true,
            aborted: false,
            streamed_markdown: true,
            error: None,
            usage_tokens: 100,
        };
        assert_eq!(finalize_harness_reply(&streamed_ok), None);

        let silent_ok = HarnessRunOutcome {
            started: true,
            success: true,
            aborted: false,
            streamed_markdown: false,
            error: None,
            usage_tokens: 0,
        };
        assert_eq!(
            finalize_harness_reply(&silent_ok).as_deref(),
            Some("Bille's Agent Harness run completed.")
        );

        let silent_aborted = HarnessRunOutcome {
            aborted: true,
            ..silent_ok
        };
        assert_eq!(
            finalize_harness_reply(&silent_aborted).as_deref(),
            Some("Bille's Agent Harness run cancelled.")
        );

        let failed = HarnessRunOutcome {
            started: true,
            success: false,
            aborted: false,
            streamed_markdown: true,
            error: Some("boom".to_string()),
            usage_tokens: 0,
        };
        assert_eq!(finalize_harness_reply(&failed), None);
    }

    #[test]
    fn markdown_chunk_sets_streamed_markdown_flag() {
        let (tx, _rx) = mpsc::channel();
        let bridge = dummy_bridge();
        let mut state = HarnessBridgeSessionState::new(
            "sess-md".to_string(),
            "rust-1".to_string(),
            "gpt-5".to_string(),
        );

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::Markdown {
                chunk: String::new(),
            },
            &tx,
            &bridge,
        );
        assert!(!state.outcome.streamed_markdown);

        handle_harness_adapter_event(
            &mut state,
            AdapterBridgeEvent::Markdown {
                chunk: "Hello from harness".to_string(),
            },
            &tx,
            &bridge,
        );
        assert!(state.run_started);
        assert!(state.outcome.streamed_markdown);
        assert_eq!(finalize_harness_reply(&state.outcome), None);
    }

    #[test]
    fn parses_context_window_breakdown_with_segments_and_max_prompt_tokens() {
        let val = serde_json::json!({
            "role": "developer",
            "model": "claude-sonnet-4.5",
            "totalTokens": 24500,
            "maxPromptTokens": 128000,
            "calibrated": true,
            "segments": {
                "system": 4000,
                "tools": 6500,
                "user": 3000,
                "assistant": 5000,
                "toolResults": 6000
            }
        });
        let parsed = parse_context_window_breakdown(&val);
        assert_eq!(parsed.role, "developer");
        assert_eq!(parsed.model.as_deref(), Some("claude-sonnet-4.5"));
        assert_eq!(parsed.used_tokens, 24500);
        assert_eq!(parsed.max_tokens, 128000);
        assert!(parsed.calibrated);
        assert_eq!(parsed.system_tokens, 4000);
        assert_eq!(parsed.tools_tokens, 6500);
        assert_eq!(parsed.user_tokens, 3000);
        assert_eq!(parsed.assistant_tokens, 5000);
        assert_eq!(parsed.tool_results_tokens, 6000);
    }

    #[test]
    fn parses_context_window_breakdown_legacy_keys() {
        let val = serde_json::json!({
            "usedTokens": 1200,
            "limitTokens": 8000
        });
        let parsed = parse_context_window_breakdown(&val);
        assert_eq!(parsed.used_tokens, 1200);
        assert_eq!(parsed.max_tokens, 8000);
        assert!(!parsed.calibrated);
    }

    #[test]
    fn parses_routing_decision_and_formats_detail() {
        let raw = serde_json::json!({
            "selectedModel": "claude-opus-4.5",
            "profile": "quality",
            "matchedRule": "complex-architect",
            "attemptNumber": 2,
            "fallbackUsed": true,
            "fallbackFrom": "gpt-5",
            "escalationReason": "rate limit",
            "reasoningEffort": "high",
            "thinkingBudgetTokens": 4096
        });
        let dec = parse_routing_decision("claude-opus-4.5", "architect", Some(&raw));
        assert_eq!(dec.model, "claude-opus-4.5");
        assert_eq!(dec.tier, "architect");
        assert_eq!(dec.profile.as_deref(), Some("quality"));
        assert_eq!(dec.matched_rule.as_deref(), Some("complex-architect"));
        assert_eq!(dec.attempt_number, Some(2));
        assert!(dec.fallback_used);
        assert_eq!(dec.fallback_from.as_deref(), Some("gpt-5"));
        assert_eq!(dec.escalation_reason.as_deref(), Some("rate limit"));
        assert_eq!(dec.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(dec.thinking_budget_tokens, Some(4096));

        let detail = format_routing_decision_detail(&dec);
        assert!(detail.contains("tier=architect"));
        assert!(detail.contains("profile=quality"));
        assert!(detail.contains("rule=complex-architect"));
        assert!(detail.contains("effort=high"));
        assert!(detail.contains("thinking=4096t"));
        assert!(detail.contains("fallback from gpt-5"));
        assert!(detail.contains("rate limit"));
    }
}
