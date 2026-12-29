use crate::agent::client::{AiProvider, ChatMessage, LlmClient, LlmConfig};
use crate::agent::session::{AgentMode, AgentTimelineEntry, FilePatchProposal};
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
                reply: if outcome.started && outcome.success {
                    Some(if outcome.aborted {
                        "Bille's Agent Harness run cancelled.".to_string()
                    } else {
                        "Bille's Agent Harness run completed.".to_string()
                    })
                } else {
                    None
                },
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
                usage_tokens: 0,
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
                        reply: outcome.success.then(|| {
                            if outcome.aborted {
                                "Bille's Agent Harness run cancelled.".to_string()
                            } else {
                                "Bille's Agent Harness run completed.".to_string()
                            }
                        }),
                        error: (!outcome.success).then(|| {
                            outcome.error.unwrap_or_else(|| "Bille's Agent Harness run failed.".to_string())
                        }),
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

struct HarnessRunOutcome {
    started: bool,
    success: bool,
    aborted: bool,
    error: Option<String>,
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
                error: Some(err.to_string()),
            };
        }
    };

    let Some(rx) = bridge.take_event_receiver() else {
        let _ = bridge.shutdown();
        return HarnessRunOutcome {
            started: false,
            success: false,
            aborted: false,
            error: Some("Failed to acquire harness event receiver.".to_string()),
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

    if let Err(err) = bridge.start_run(StartRunParams {
        feature_request: (!req.prompt.trim().is_empty()).then(|| req.prompt.trim().to_string()),
        flow_mode: Some(flow_arg.to_string()),
        agent_role: req.harness_role.clone().filter(|r| !r.is_empty() && r != "auto"),
        resume_spec_id: req.resume_spec_id.clone().filter(|s| !s.is_empty()),
        resume_from: req.resume_from.clone().filter(|s| !s.is_empty()),
        attached_files,
        dev_org: req.dev_org.clone().filter(|o| !o.is_empty()),
        base_branch: req.base_branch.clone().filter(|b| !b.is_empty()),
        skip_tests: req.skip_tests.then_some(true),
        workspace_root: Some(req.workspace_root.to_string_lossy().into_owned()),
        model_override: model_override.map(str::to_string),
        provider_override: provider_override.map(str::to_string),
    }) {
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[harness] Failed to send start_run: {err}"
        )));
        let _ = bridge.shutdown();
        return HarnessRunOutcome {
            started: false,
            success: false,
            aborted: false,
            error: Some(err.to_string()),
        };
    }

    let mut run_success = true;
    let mut run_aborted = false;
    let mut run_error: Option<String> = None;

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            let _ = bridge.cancel_run();
            let _ = tx.send(BridgeEvent::LogLine("[harness] Cancellation requested.".to_string()));
            run_aborted = true;
            break;
        }

        match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(ev) => match ev {
                AdapterBridgeEvent::BridgeReady {
                    protocol_version,
                    workspace_root,
                } => {
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[harness] Bridge v{protocol_version} ready at {workspace_root}"
                    )));
                }
                AdapterBridgeEvent::Status { message, stage_index } => {
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[harness] [stage {stage_index}] {message}"
                    )));
                    let _ = tx.send(BridgeEvent::HarnessStatusUpdate {
                        session_id: req.session_id.clone(),
                        stage_index,
                        message: message.clone(),
                    });
                    let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                        session_id: req.session_id.clone(),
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
                        model: req.config.model.clone(),
                        rule: "harness_bridge".to_string(),
                        status: message,
                        tokens: 0,
                    }));
                }
                AdapterBridgeEvent::Markdown { chunk } => {
                    let _ = tx.send(BridgeEvent::AgentStreamDelta {
                        session_id: req.session_id.clone(),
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
                    let status_str = match status {
                        ToolActivityStatus::Running => "running",
                        ToolActivityStatus::Done => "done",
                        ToolActivityStatus::Error => "error",
                    };
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[harness:{role}] {tool_name} ({status_str}): {summary}"
                    )));
                    let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                        session_id: req.session_id.clone(),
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
                            session_id: req.session_id.clone(),
                            call_id: id,
                            tool_name: format!("{role}:{tool_name}"),
                            args_summary: summary.clone(),
                            requires_approval: false,
                        });
                    } else {
                        let _ = tx.send(BridgeEvent::AgentToolResult {
                            session_id: req.session_id.clone(),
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
                        session_id: req.session_id.clone(),
                        cycle,
                        max_cycles,
                    });
                }
                AdapterBridgeEvent::ModelUsed {
                    role, tier, model, timestamp, ..
                } => {
                    let _ = tx.send(BridgeEvent::HarnessModelUsed {
                        session_id: req.session_id.clone(),
                        role: role.clone(),
                        tier: tier.clone(),
                        model: model.clone(),
                    });
                    let _ = tx.send(BridgeEvent::HarnessTimelineEvent {
                        session_id: req.session_id.clone(),
                        entry: AgentTimelineEntry {
                            timestamp,
                            role: role.clone(),
                            package_id: None,
                            kind: "model".to_string(),
                            title: format!("Model: {model}"),
                            detail: format!("tier={tier}"),
                            status: "info".to_string(),
                            duration_ms: None,
                        },
                    });
                    let _ = tx.send(BridgeEvent::AgentStep(AgentStepTelemetry {
                        role,
                        model,
                        rule: tier,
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
                    let _ = tx.send(BridgeEvent::HarnessUsageUpdate {
                        session_id: req.session_id.clone(),
                        total_tokens,
                        cost_usd,
                    });
                }
                AdapterBridgeEvent::ContextWindow { breakdown } => {
                    let used_tokens = breakdown
                        .get("usedTokens")
                        .or_else(|| breakdown.get("totalTokens"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let max_tokens = breakdown
                        .get("maxTokens")
                        .or_else(|| breakdown.get("limitTokens"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let _ = tx.send(BridgeEvent::HarnessContextUpdate {
                        session_id: req.session_id.clone(),
                        used_tokens,
                        max_tokens,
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
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[harness] Package `{title}` (cycle {cycle}): {st} {detail}"
                    )));
                    let _ = tx.send(BridgeEvent::HarnessPackageUpdate {
                        session_id: req.session_id.clone(),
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
                    let _ = tx.send(BridgeEvent::HarnessGateRequest(HarnessGateRequestData {
                        bridge: Arc::clone(&bridge),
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
                AdapterBridgeEvent::BridgeError { message, .. } => {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[harness:error] {message}")));
                    run_error.get_or_insert(message);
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
                    run_success = success;
                    run_aborted = is_aborted;
                    if error.is_some() {
                        run_error = error;
                    }
                    break;
                }
                _ => {}
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let _ = bridge.shutdown();
    let _ = tx.send(BridgeEvent::GitRefreshed);
    HarnessRunOutcome {
        started: true,
        success: run_success,
        aborted: run_aborted,
        error: run_error,
    }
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

pub fn spawn_test_connection(tx: Sender<BridgeEvent>, config: LlmConfig) {
    thread::spawn(move || {
        let res = LlmClient::test_connection(&config);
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

#[cfg(test)]
mod tests {
    use super::parse_harness_spec_summary;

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
}
