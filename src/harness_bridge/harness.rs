use super::events::{BridgeEvent, HarnessCheckpointSummary, HarnessSpecSummary, RoutingConfigSummary};
use billes_harness_adapter::{
    BridgeCommand, BridgeConfig as AdapterBridgeConfig, BridgeEvent as AdapterBridgeEvent,
    HarnessBridge,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
pub fn list_harness_checkpoints_local(workspace: &Path) -> Vec<HarnessCheckpointSummary> {
    let mut out = Vec::new();
    let cp_root = workspace.join(".harness").join("checkpoints");
    let Ok(spec_dirs) = fs::read_dir(&cp_root) else {
        return out;
    };
    for spec_entry in spec_dirs.flatten() {
        let spec_path = spec_entry.path();
        if !spec_path.is_dir() {
            continue;
        }
        let spec_id = spec_entry.file_name().to_string_lossy().to_string();
        if let Ok(cp_entries) = fs::read_dir(&spec_path) {
            for cp in cp_entries.flatten() {
                let name = cp.file_name().to_string_lossy().to_string();
                let cp_id = name.trim_end_matches(".json").to_string();
                out.push(HarnessCheckpointSummary {
                    spec_id: spec_id.clone(),
                    checkpoint_id: cp_id.clone(),
                    label: format!("{spec_id} / {cp_id}"),
                });
            }
        }
    }
    out.sort_by(|a, b| b.label.cmp(&a.label));
    out
}

pub fn find_sibling_harness_dir(workspace: &Path) -> Option<PathBuf> {
    if workspace.join("model-routing.config.json").exists() && workspace.join("dist").join("cli.js").exists() {
        return Some(workspace.to_path_buf());
    }
    let parent = workspace.parent()?;
    let sibling = parent.join("SF agent harness");
    if sibling.join("dist").join("cli.js").exists() {
        return Some(sibling);
    }
    None
}

pub fn load_routing_config(workspace: &Path) -> Option<RoutingConfigSummary> {
    let candidates = [
        workspace.join(".harness").join("model-routing.config.json"),
        workspace.join("model-routing.config.json"),
    ];
    for path in candidates {
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<RoutingConfigSummary>(&raw)
        {
            return Some(parsed);
        }
    }
    if let Some(harness_dir) = find_sibling_harness_dir(workspace) {
        let p = harness_dir.join("model-routing.config.json");
        if let Ok(raw) = fs::read_to_string(p)
            && let Ok(parsed) = serde_json::from_str::<RoutingConfigSummary>(&raw)
        {
            return Some(parsed);
        }
    }
    None
}

/// Parses a harness spec JSON object into a `HarnessSpecSummary`, applying caller-provided
/// defaults for `flow_mode` and `status` when omitted.
pub(crate) fn parse_harness_spec_summary_with_defaults(
    val: &serde_json::Value,
    default_flow: &str,
    default_status: &str,
) -> Option<HarnessSpecSummary> {
    let id = val
        .get("id")
        .or_else(|| val.get("specId"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let title = val
        .get("title")
        .or_else(|| val.get("featureRequest"))
        .or_else(|| val.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or(&id)
        .chars()
        .take(64)
        .collect();
    let flow_mode = val
        .get("flowMode")
        .or_else(|| val.get("flow_mode"))
        .and_then(|v| v.as_str())
        .unwrap_or(default_flow)
        .to_string();
    let status = val
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or(default_status)
        .to_string();
    Some(HarnessSpecSummary {
        id,
        title,
        flow_mode,
        status,
    })
}

/// Parses a live harness spec event payload using SDD/active defaults.
#[allow(dead_code)]
pub(crate) fn parse_harness_spec_summary(val: &serde_json::Value) -> Option<HarnessSpecSummary> {
    parse_harness_spec_summary_with_defaults(val, "SDD", "active")
}

pub fn spawn_harness_list_specs(tx: Sender<BridgeEvent>, workspace: PathBuf) {
    thread::spawn(move || {
        let mut specs: Vec<HarnessSpecSummary> = Vec::new();
        let cfg = build_harness_bridge_config(&workspace, None, None);
        match HarnessBridge::spawn(cfg) {
            Ok(bridge) => {
                match bridge.api_request("GET", "/api/specs", None, Duration::from_secs(6)) {
                    Ok((status, body)) if (200..300).contains(&status) => {
                        if let Some(arr) = body.get("specs").and_then(|v| v.as_array()) {
                            for item in arr {
                                let id = item
                                    .get("id")
                                    .or_else(|| item.get("specId"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or_default()
                                    .to_string();
                                if id.is_empty() {
                                    continue;
                                }
                                let title = item
                                    .get("title")
                                    .or_else(|| item.get("featureRequest"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(&id)
                                    .chars()
                                    .take(64)
                                    .collect();
                                let flow_mode = item
                                    .get("flowMode")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("sdd")
                                    .to_string();
                                let status = item
                                    .get("status")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("unknown")
                                    .to_string();
                                specs.push(HarnessSpecSummary {
                                    id,
                                    title,
                                    flow_mode,
                                    status,
                                });
                            }
                        }
                    }
                    Ok((status, _)) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!(
                            "[harness] GET /api/specs returned HTTP {status}; falling back to local specs."
                        )));
                    }
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!(
                            "[harness] GET /api/specs failed: {err}; falling back to local specs."
                        )));
                    }
                }
                let _ = bridge.shutdown();
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!(
                    "[harness] Could not spawn bridge to list specs: {err}; falling back to local specs."
                )));
            }
        }
        if specs.is_empty() {
            let specs_dir = workspace.join(".harness").join("specs");
            if let Ok(entries) = fs::read_dir(specs_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    if let Ok(raw) = fs::read_to_string(&path)
                        && let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&raw)
                    {
                        if val.get("id").and_then(|v| v.as_str()).is_none()
                            && val.get("specId").and_then(|v| v.as_str()).is_none()
                            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                            && let Some(obj) = val.as_object_mut()
                        {
                            obj.insert(
                                "id".to_string(),
                                serde_json::Value::String(stem.to_string()),
                            );
                        }
                        if let Some(summary) =
                            parse_harness_spec_summary_with_defaults(&val, "sdd", "saved")
                        {
                            specs.push(summary);
                        }
                    }
                }
            }
        }
        let _ = tx.send(BridgeEvent::HarnessSpecsLoaded(specs));
    });
}

/// Builds a `billes_harness_adapter::BridgeConfig` using the sibling `SF agent harness/dist/cli.js`
/// if present, otherwise falling back to the globally installed `billes-harness` CLI.
pub fn build_harness_bridge_config(
    workspace: &Path,
    provider: Option<&str>,
    model: Option<&str>,
) -> AdapterBridgeConfig {
    let mut cfg = if let Some(harness_dir) = find_sibling_harness_dir(workspace) {
        let cli_js = harness_dir.join("dist").join("cli.js");
        if cli_js.is_file() {
            AdapterBridgeConfig::for_node_cli(cli_js, workspace)
        } else {
            AdapterBridgeConfig::for_global_cli(workspace)
        }
    } else {
        AdapterBridgeConfig::for_global_cli(workspace)
    };
    cfg.provider = provider.map(str::to_string);
    cfg.model = model.map(str::to_string);
    cfg
}

/// Waits for a `Pong` response matching `request_id` (or an untagged `Pong`),
/// collecting any preceding `BridgeReady` metadata and surfacing matching `BridgeError`
/// or negative `Ack` failures.
pub fn await_bridge_pong(
    rx: &mpsc::Receiver<AdapterBridgeEvent>,
    request_id: &str,
    timeout: Duration,
) -> Result<String, String> {
    let deadline = Instant::now() + timeout;
    let mut ready_info: Option<String> = None;

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Timed out waiting for HarnessBridge Pong response.".to_string());
        }
        match rx.recv_timeout(remaining) {
            Ok(AdapterBridgeEvent::BridgeReady {
                protocol_version,
                workspace_root,
            }) => {
                ready_info = Some(format!("v{protocol_version} ({workspace_root})"));
            }
            Ok(AdapterBridgeEvent::Pong {
                request_id: resp_id,
                timestamp,
            }) => {
                if resp_id.as_deref().is_none_or(|id| id == request_id) {
                    let prefix = ready_info
                        .map(|info| format!("HarnessBridge {info}"))
                        .unwrap_or_else(|| "HarnessBridge".to_string());
                    return Ok(format!("{prefix} responded to Ping at {timestamp}."));
                }
            }
            Ok(AdapterBridgeEvent::Ack {
                request_id: resp_id,
                ok: false,
                detail,
            }) => {
                if resp_id.as_deref().is_none_or(|id| id == request_id) {
                    return Err(detail.unwrap_or_else(|| "HarnessBridge rejected Ping.".to_string()));
                }
            }
            Ok(AdapterBridgeEvent::BridgeError {
                request_id: resp_id,
                message,
            }) => {
                if resp_id.as_deref().is_none_or(|id| id == request_id) {
                    return Err(message);
                }
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {
                return Err("Timed out waiting for HarnessBridge Pong response.".to_string());
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err("HarnessBridge disconnected before responding to Ping.".to_string());
            }
        }
    }
}

/// Spawns a lightweight `HarnessBridge` session, sends `BridgeCommand::Ping`,
/// and verifies a live `Pong` health-check before shutting down.
pub fn probe_harness_bridge(
    workspace: &Path,
    provider: Option<&str>,
    model: Option<&str>,
) -> Result<String, String> {
    let cfg = build_harness_bridge_config(workspace, provider, model);
    let bridge = HarnessBridge::spawn(cfg)
        .map_err(|err| format!("Failed to spawn HarnessBridge: {err}"))?;
    let Some(rx) = bridge.take_event_receiver() else {
        let _ = bridge.shutdown();
        return Err("Failed to acquire HarnessBridge event receiver.".to_string());
    };
    let req_id = format!("ping-{}", std::process::id());
    if let Err(err) = bridge.send_command(&BridgeCommand::Ping {
        request_id: Some(req_id.clone()),
    }) {
        let _ = bridge.shutdown();
        return Err(format!("Failed to send Ping to HarnessBridge: {err}"));
    }
    let res = await_bridge_pong(&rx, &req_id, Duration::from_secs(5));
    let _ = bridge.shutdown();
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use billes_harness_adapter::{
        BridgeCommand, BridgeError, BridgeEvent as AdapterBridgeEvent, GateResponse,
        PackageKind, PackageStatus, StartRunParams, ToolActivityStatus,
    };

    #[test]
    fn build_harness_bridge_config_prefers_sibling_cli_and_falls_back_to_global() {
        let base = std::env::temp_dir().join(format!(
            "sf_ide_bridge_cfg_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let ws = base.join("workspace");
        let sibling_dist = base.join("SF agent harness").join("dist");
        fs::create_dir_all(&ws).expect("create ws");
        fs::create_dir_all(&sibling_dist).expect("create sibling dist");

        let global_cfg = build_harness_bridge_config(&ws, Some("openai"), Some("gpt-5"));
        assert_eq!(global_cfg.program, "billes-harness");
        assert!(global_cfg.base_args.is_empty());
        assert_eq!(global_cfg.provider.as_deref(), Some("openai"));
        assert_eq!(global_cfg.model.as_deref(), Some("gpt-5"));

        let cli_js = sibling_dist.join("cli.js");
        fs::write(&cli_js, "// mock cli").expect("write cli.js");
        let node_cfg = build_harness_bridge_config(&ws, None, None);
        assert_eq!(node_cfg.program, "node");
        assert_eq!(node_cfg.base_args, vec![cli_js.to_string_lossy().into_owned()]);
        assert_eq!(node_cfg.provider, None);
        assert_eq!(node_cfg.model, None);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn harness_bridge_spawn_missing_binary_returns_spawn_error() {
        let cfg = AdapterBridgeConfig {
            program: "definitely_nonexistent_billes_harness_binary_xyz".to_string(),
            base_args: Vec::new(),
            workspace_root: std::env::temp_dir(),
            provider: None,
            model: None,
        };
        let res = HarnessBridge::spawn(cfg);
        assert!(matches!(res, Err(BridgeError::Spawn(_))));
    }

    #[test]
    fn harness_bridge_shutdown_closes_stdin_and_rejects_subsequent_commands() {
        #[cfg(windows)]
        let cfg = AdapterBridgeConfig {
            program: "cmd".to_string(),
            base_args: vec!["/C".to_string(), "exit 0".to_string()],
            workspace_root: std::env::temp_dir(),
            provider: None,
            model: None,
        };
        #[cfg(not(windows))]
        let cfg = AdapterBridgeConfig {
            program: "true".to_string(),
            base_args: Vec::new(),
            workspace_root: std::env::temp_dir(),
            provider: None,
            model: None,
        };

        let bridge = HarnessBridge::spawn(cfg).expect("spawn dummy process");
        bridge.shutdown().expect("shutdown succeeds");

        assert!(matches!(
            bridge.start_run(StartRunParams::default()),
            Err(BridgeError::StdinClosed)
        ));
        assert!(matches!(
            bridge.cancel_run(),
            Err(BridgeError::StdinClosed)
        ));
        assert!(matches!(
            bridge.set_workspace("."),
            Err(BridgeError::StdinClosed)
        ));
        assert!(matches!(
            bridge.api_request("GET", "/api/specs", None, Duration::from_millis(50)),
            Err(BridgeError::StdinClosed)
        ));
    }

    #[test]
    fn bridge_command_and_event_ndjson_roundtrip_contract() {
        let commands = vec![
            BridgeCommand::Ping {
                request_id: Some("p-1".to_string()),
            },
            BridgeCommand::SetWorkspace {
                request_id: Some("w-1".to_string()),
                workspace_root: "/repo".to_string(),
            },
            BridgeCommand::ApiRequest {
                request_id: "a-1".to_string(),
                method: "GET".to_string(),
                endpoint: "/api/specs".to_string(),
                body: None,
            },
            BridgeCommand::RespondGate {
                request_id: Some("g-1".to_string()),
                gate_id: "gate-9".to_string(),
                value: GateResponse::review_revise("Add null check"),
            },
        ];

        for cmd in &commands {
            let line = serde_json::to_string(cmd).expect("serialize command");
            let decoded: BridgeCommand = serde_json::from_str(&line).expect("deserialize command");
            match (cmd, decoded) {
                (
                    BridgeCommand::Ping { request_id: a },
                    BridgeCommand::Ping { request_id: b },
                ) => assert_eq!(a, &b),
                (
                    BridgeCommand::SetWorkspace { workspace_root: a, .. },
                    BridgeCommand::SetWorkspace { workspace_root: b, .. },
                ) => assert_eq!(a, &b),
                (
                    BridgeCommand::ApiRequest { endpoint: a, .. },
                    BridgeCommand::ApiRequest { endpoint: b, .. },
                ) => assert_eq!(a, &b),
                (
                    BridgeCommand::RespondGate { gate_id: a, .. },
                    BridgeCommand::RespondGate { gate_id: b, .. },
                ) => assert_eq!(a, &b),
                other => panic!("mismatched roundtrip: {other:?}"),
            }
        }

        let raw_events = [
            r#"{"type":"bridge_ready","protocolVersion":"1.0.0","workspaceRoot":"/repo"}"#,
            r#"{"type":"api_response","requestId":"a-1","status":200,"body":{"specs":[]}}"#,
            r#"{"type":"tool_activity","id":"t-1","role":"developer","packageId":"p-1","toolName":"edit","summary":"Updated cls","status":"done","durationMs":42,"timestamp":"12:00"}"#,
            r#"{"type":"package_status","packageId":"p-1","kind":"developer","title":"Trigger","specialty":null,"status":"passed","cycle":1,"errorSummary":null}"#,
            r#"{"type":"run_finished","success":true,"error":null,"aborted":false}"#,
            r#"{"type":"future_unrecognized_event","foo":"bar"}"#,
        ];

        let parsed: Vec<AdapterBridgeEvent> = raw_events
            .iter()
            .map(|s| serde_json::from_str(s).expect("valid bridge event"))
            .collect();

        assert!(matches!(
            &parsed[0],
            AdapterBridgeEvent::BridgeReady { protocol_version, .. } if protocol_version == "1.0.0"
        ));
        assert!(matches!(
            &parsed[1],
            AdapterBridgeEvent::ApiResponse { request_id, status: 200, .. } if request_id == "a-1"
        ));
        assert!(matches!(
            &parsed[2],
            AdapterBridgeEvent::ToolActivity { status: ToolActivityStatus::Done, duration_ms: Some(42), .. }
        ));
        assert!(matches!(
            &parsed[3],
            AdapterBridgeEvent::PackageStatus { kind: PackageKind::Developer, status: PackageStatus::Passed, .. }
        ));
        assert!(matches!(&parsed[4], AdapterBridgeEvent::RunFinished { success: true, .. }));
        assert!(matches!(&parsed[5], AdapterBridgeEvent::Unknown));
    }

    #[test]
    fn await_bridge_pong_collects_bridge_ready_and_matching_pong() {
        let (tx, rx) = mpsc::channel();
        tx.send(AdapterBridgeEvent::BridgeReady {
            protocol_version: "1.2.0".to_string(),
            workspace_root: "/repo".to_string(),
        })
        .unwrap();
        tx.send(AdapterBridgeEvent::Pong {
            request_id: Some("other-req".to_string()),
            timestamp: "11:59".to_string(),
        })
        .unwrap();
        tx.send(AdapterBridgeEvent::Pong {
            request_id: Some("ping-42".to_string()),
            timestamp: "12:00".to_string(),
        })
        .unwrap();

        let msg = await_bridge_pong(&rx, "ping-42", Duration::from_secs(1))
            .expect("matching pong should succeed");
        assert!(msg.contains("v1.2.0 (/repo)"));
        assert!(msg.contains("12:00"));
    }

    #[test]
    fn await_bridge_pong_surfaces_matching_bridge_error_and_negative_ack() {
        let (tx, rx) = mpsc::channel();
        tx.send(AdapterBridgeEvent::BridgeError {
            request_id: Some("ping-1".to_string()),
            message: "CLI auth expired".to_string(),
        })
        .unwrap();
        let err = await_bridge_pong(&rx, "ping-1", Duration::from_secs(1)).unwrap_err();
        assert_eq!(err, "CLI auth expired");

        let (tx2, rx2) = mpsc::channel();
        tx2.send(AdapterBridgeEvent::Ack {
            request_id: Some("ping-2".to_string()),
            ok: false,
            detail: Some("Ping unsupported".to_string()),
        })
        .unwrap();
        let err2 = await_bridge_pong(&rx2, "ping-2", Duration::from_secs(1)).unwrap_err();
        assert_eq!(err2, "Ping unsupported");
    }

    #[test]
    fn await_bridge_pong_reports_disconnect_and_timeout() {
        let (tx, rx) = mpsc::channel::<AdapterBridgeEvent>();
        drop(tx);
        let err = await_bridge_pong(&rx, "ping-1", Duration::from_secs(1)).unwrap_err();
        assert!(err.contains("disconnected"));

        let (_tx2, rx2) = mpsc::channel::<AdapterBridgeEvent>();
        let err2 = await_bridge_pong(&rx2, "ping-1", Duration::from_millis(20)).unwrap_err();
        assert!(err2.contains("Timed out"));
    }
}

