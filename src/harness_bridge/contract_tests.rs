use super::harness::{
    build_harness_bridge_config, find_sibling_harness_dir, list_harness_checkpoints_local,
    load_routing_config, parse_harness_spec_summary, parse_harness_spec_summary_with_defaults,
};
use billes_harness_adapter::{
    AttachedFile, BridgeCommand, BridgeConfig, BridgeError, BridgeEvent as AdapterBridgeEvent,
    GateKind, GateResponse, HarnessBridge, PackageKind, PackageStatus, StartRunParams,
    ToolActivityStatus,
};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sf_agent_ide_{prefix}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn bridge_command_roundtrips_all_variants() {
    let commands = vec![
        BridgeCommand::Ping {
            request_id: Some("req-ping".to_string()),
        },
        BridgeCommand::Ping { request_id: None },
        BridgeCommand::StartRun {
            request_id: Some("req-start".to_string()),
            params: StartRunParams {
                feature_request: Some("Add Apex trigger handler".to_string()),
                flow_mode: Some("sdd".to_string()),
                agent_role: Some("developer".to_string()),
                resume_spec_id: Some("spec-9".to_string()),
                resume_from: Some("cp-2".to_string()),
                attached_files: Some(vec![AttachedFile {
                    name: "Account.cls".to_string(),
                    content: "public class Account {}".to_string(),
                }]),
                dev_org: Some("dev-sandbox".to_string()),
                base_branch: Some("main".to_string()),
                skip_tests: Some(true),
                routing_profile: None,
                use_worktrees: None,
                auto_approve_spec: None,
                force_spec_to_pr: None,
                workspace_root: Some("C:/repo".to_string()),
                model_override: Some("claude-sonnet".to_string()),
                provider_override: Some("anthropic".to_string()),
            },
        },
        BridgeCommand::CancelRun {
            request_id: Some("req-cancel".to_string()),
        },
        BridgeCommand::RespondGate {
            request_id: Some("req-gate-1".to_string()),
            gate_id: "gate-1".to_string(),
            value: GateResponse::approve(),
        },
        BridgeCommand::RespondGate {
            request_id: Some("req-gate-2".to_string()),
            gate_id: "gate-2".to_string(),
            value: GateResponse::review_revise("Add null check"),
        },
        BridgeCommand::RespondGate {
            request_id: Some("req-gate-3".to_string()),
            gate_id: "gate-3".to_string(),
            value: GateResponse::input("dev-org-1"),
        },
        BridgeCommand::SetWorkspace {
            request_id: Some("req-ws".to_string()),
            workspace_root: "C:/workspace".to_string(),
        },
        BridgeCommand::ApiRequest {
            request_id: "req-api".to_string(),
            method: "POST".to_string(),
            endpoint: "/api/specs".to_string(),
            body: Some(json!({ "title": "Spec A" })),
        },
        BridgeCommand::Shutdown {
            request_id: Some("req-stop".to_string()),
        },
    ];

    for cmd in commands {
        let json_line = serde_json::to_string(&cmd).expect("serialize BridgeCommand");
        let parsed: BridgeCommand =
            serde_json::from_str(&json_line).expect("deserialize BridgeCommand");
        let re_encoded = serde_json::to_value(&parsed).expect("re-encode BridgeCommand");
        let original = serde_json::to_value(&cmd).expect("encode original BridgeCommand");
        assert_eq!(re_encoded, original, "roundtrip mismatch for {json_line}");
    }

    // Verify wire field names and skip_serializing_if behavior on StartRun.
    let minimal_start = BridgeCommand::StartRun {
        request_id: None,
        params: StartRunParams::default(),
    };
    let val = serde_json::to_value(&minimal_start).expect("serialize minimal StartRun");
    assert_eq!(val.get("type").and_then(|v| v.as_str()), Some("start_run"));
    assert!(val.get("requestId").is_none());
    assert!(val.get("featureRequest").is_none());
}

#[test]
fn bridge_event_deserializes_all_protocol_variants_and_unknown() {
    let cases = vec![
        (
            r#"{"type":"bridge_ready","protocolVersion":"1.2.0","workspaceRoot":"C:/proj"}"#,
            "bridge_ready",
        ),
        (
            r#"{"type":"pong","requestId":"rust-1","timestamp":"2026-01-01T00:00:00Z"}"#,
            "pong",
        ),
        (
            r#"{"type":"ack","requestId":"rust-2","ok":true,"detail":"accepted"}"#,
            "ack",
        ),
        (
            r#"{"type":"api_response","requestId":"rust-3","status":200,"body":{"specs":[]}}"#,
            "api_response",
        ),
        (
            r#"{"type":"bridge_error","requestId":"rust-4","message":"bad request"}"#,
            "bridge_error",
        ),
        (
            r#"{"type":"run_started","featureRequest":"Build LWC","flowMode":"sdd","agentRole":"developer","resumeSpecId":null,"skipTests":false}"#,
            "run_started",
        ),
        (
            r#"{"type":"status","message":"Planning","stageIndex":2}"#,
            "status",
        ),
        ("{\"type\":\"markdown\",\"chunk\":\"## Plan\\n\"}", "markdown"),
        (
            r#"{"type":"cycle_update","cycle":2,"maxCycles":5}"#,
            "cycle_update",
        ),
        (
            r#"{"type":"package_status","packageId":"pkg-1","kind":"tester","title":"Apex Tests","specialty":"apex","status":"passed","cycle":1,"errorSummary":null}"#,
            "package_status",
        ),
        (
            r#"{"type":"tool_activity","id":"tc-1","role":"developer","packageId":"pkg-1","toolName":"read_file","summary":"Read Account.cls","status":"done","durationMs":14,"timestamp":"12:00:00"}"#,
            "tool_activity",
        ),
        (
            r#"{"type":"model_used","role":"architect","packageId":null,"tier":"high","model":"claude-opus","timestamp":"12:00:01","routingDecision":{"reason":"complex"}}"#,
            "model_used",
        ),
        (
            r#"{"type":"workflow_usage","usage":{"totalTokens":1234,"estimatedCostUsd":0.02}}"#,
            "workflow_usage",
        ),
        (
            r#"{"type":"context_window","breakdown":{"usedTokens":4000,"maxTokens":128000}}"#,
            "context_window",
        ),
        (
            r#"{"type":"gate_request","gateId":"g-1","kind":"review","title":"Review Diff","description":"Check changes","choices":["approve","revise"],"defaultValue":"approve","allowCustom":true,"isDeployGate":false,"isOrgSelectionGate":false,"isInteractiveChat":false,"prUrl":"https://example.com/pr/1"}"#,
            "gate_request",
        ),
        (r#"{"type":"gate_resolved","gateId":"g-1"}"#, "gate_resolved"),
        (
            r#"{"type":"spec_updated","spec":{"id":"s-1","title":"Spec 1"}}"#,
            "spec_updated",
        ),
        (
            r#"{"type":"specs_updated","specs":[{"id":"s-1"}]}"#,
            "specs_updated",
        ),
        (
            r#"{"type":"run_finished","success":true,"error":null,"aborted":false}"#,
            "run_finished",
        ),
        (
            r#"{"type":"future_protocol_event_v99","payload":{"x":1}}"#,
            "unknown",
        ),
    ];

    for (raw, expected_kind) in cases {
        let ev: AdapterBridgeEvent = serde_json::from_str(raw)
            .unwrap_or_else(|e| panic!("failed to deserialize {expected_kind}: {e}"));
        match (&ev, expected_kind) {
            (AdapterBridgeEvent::BridgeReady { protocol_version, .. }, "bridge_ready") => {
                assert_eq!(protocol_version, "1.2.0");
            }
            (AdapterBridgeEvent::Pong { request_id, .. }, "pong") => {
                assert_eq!(request_id.as_deref(), Some("rust-1"));
            }
            (AdapterBridgeEvent::Ack { ok, .. }, "ack") => assert!(*ok),
            (AdapterBridgeEvent::ApiResponse { status, .. }, "api_response") => {
                assert_eq!(*status, 200);
            }
            (AdapterBridgeEvent::BridgeError { message, .. }, "bridge_error") => {
                assert_eq!(message, "bad request");
            }
            (AdapterBridgeEvent::RunStarted { feature_request, .. }, "run_started") => {
                assert_eq!(feature_request, "Build LWC");
            }
            (AdapterBridgeEvent::Status { stage_index, .. }, "status") => {
                assert_eq!(*stage_index, 2);
            }
            (AdapterBridgeEvent::Markdown { chunk }, "markdown") => assert_eq!(chunk, "## Plan\n"),
            (AdapterBridgeEvent::CycleUpdate { cycle, max_cycles }, "cycle_update") => {
                assert_eq!((*cycle, *max_cycles), (2, 5));
            }
            (AdapterBridgeEvent::PackageStatus { kind, status, .. }, "package_status") => {
                assert_eq!(*kind, PackageKind::Tester);
                assert_eq!(*status, PackageStatus::Passed);
            }
            (AdapterBridgeEvent::ToolActivity { status, duration_ms, .. }, "tool_activity") => {
                assert_eq!(*status, ToolActivityStatus::Done);
                assert_eq!(*duration_ms, Some(14));
            }
            (AdapterBridgeEvent::ModelUsed { routing_decision, .. }, "model_used") => {
                assert!(routing_decision.is_some());
            }
            (AdapterBridgeEvent::WorkflowUsage { usage }, "workflow_usage") => {
                assert_eq!(usage.get("totalTokens").and_then(|v| v.as_u64()), Some(1234));
            }
            (AdapterBridgeEvent::ContextWindow { breakdown }, "context_window") => {
                assert_eq!(
                    breakdown.get("usedTokens").and_then(|v| v.as_u64()),
                    Some(4000)
                );
            }
            (AdapterBridgeEvent::GateRequest { kind, allow_custom, .. }, "gate_request") => {
                assert_eq!(*kind, GateKind::Review);
                assert_eq!(*allow_custom, Some(true));
            }
            (AdapterBridgeEvent::GateResolved { gate_id }, "gate_resolved") => {
                assert_eq!(gate_id, "g-1");
            }
            (AdapterBridgeEvent::SpecUpdated { .. }, "spec_updated") => {}
            (AdapterBridgeEvent::SpecsUpdated { .. }, "specs_updated") => {}
            (AdapterBridgeEvent::RunFinished { success, .. }, "run_finished") => assert!(*success),
            (AdapterBridgeEvent::Unknown, "unknown") => {}
            _ => panic!("unexpected variant for {expected_kind}: {ev:?}"),
        }
    }
}

#[test]
fn harness_bridge_spawn_nonexistent_binary_returns_spawn_error() {
    let tmp = TempDirGuard::new("spawn_err");
    let cfg = BridgeConfig {
        program: "__nonexistent_billes_harness_binary_12345__".to_string(),
        base_args: Vec::new(),
        workspace_root: tmp.path().to_path_buf(),
        provider: None,
        model: None,
    };
    let err = match HarnessBridge::spawn(cfg) {
        Ok(_) => panic!("expected spawn error for nonexistent binary"),
        Err(err) => err,
    };
    assert!(
        matches!(err, BridgeError::Spawn(_)),
        "expected BridgeError::Spawn, got {err:?}"
    );
}

#[cfg(windows)]
fn silent_wait_bridge_config(workspace_root: PathBuf) -> BridgeConfig {
    BridgeConfig {
        program: "cmd".to_string(),
        base_args: vec![
            "/c".to_string(),
            "findstr .* >nul & rem".to_string(),
        ],
        workspace_root,
        provider: None,
        model: None,
    }
}

#[cfg(not(windows))]
fn silent_wait_bridge_config(workspace_root: PathBuf) -> BridgeConfig {
    BridgeConfig {
        program: "sh".to_string(),
        base_args: vec!["-c".to_string(), "cat >/dev/null".to_string()],
        workspace_root,
        provider: None,
        model: None,
    }
}

#[test]
fn harness_bridge_receiver_once_timeout_and_shutdown_stdin_closed() {
    let tmp = TempDirGuard::new("bridge_lifecycle");
    let bridge = HarnessBridge::spawn(silent_wait_bridge_config(tmp.path().to_path_buf()))
        .expect("spawn silent wait process");

    assert!(bridge.take_event_receiver().is_some());
    assert!(bridge.take_event_receiver().is_none());

    let timeout_err = bridge
        .api_request("GET", "/api/specs", None, Duration::from_millis(60))
        .expect_err("expected timeout when child emits no response");
    assert!(
        matches!(timeout_err, BridgeError::Timeout),
        "expected BridgeError::Timeout, got {timeout_err:?}"
    );

    bridge.shutdown().expect("shutdown cleanly");

    let closed_cmd = bridge
        .send_command(&BridgeCommand::Ping { request_id: None })
        .expect_err("expected StdinClosed after shutdown");
    assert!(
        matches!(closed_cmd, BridgeError::StdinClosed),
        "expected BridgeError::StdinClosed, got {closed_cmd:?}"
    );

    let closed_api = bridge
        .api_request("GET", "/api/specs", None, Duration::from_millis(50))
        .expect_err("expected StdinClosed on api_request after shutdown");
    assert!(
        matches!(closed_api, BridgeError::StdinClosed),
        "expected BridgeError::StdinClosed, got {closed_api:?}"
    );
}

#[cfg(windows)]
#[test]
fn harness_bridge_correlates_remote_error_and_ignores_invalid_ndjson_lines() {
    let tmp = TempDirGuard::new("bridge_ndjson");
    let script_path = tmp.path().join("mock_bridge.cmd");
    // Wait for the incoming NDJSON command on stdin so `api_request` registers its pending
    // waiter before stdout emits the response, avoiding a startup race.
    let script = concat!(
        "@echo off\r\n",
        "set /p _cmd=\r\n",
        "echo not-json-at-all\r\n",
        "echo {\"type\":\"bridge_ready\",\"protocolVersion\":\"1.0\",\"workspaceRoot\":\"C:/w\"}\r\n",
        "echo {\"type\":\"bridge_error\",\"requestId\":\"rust-1\",\"message\":\"boom\"}\r\n",
    );
    fs::write(&script_path, script).expect("write mock_bridge.cmd");

    let cfg = BridgeConfig {
        program: script_path.to_string_lossy().into_owned(),
        base_args: Vec::new(),
        workspace_root: tmp.path().to_path_buf(),
        provider: None,
        model: None,
    };
    let bridge = HarnessBridge::spawn(cfg).expect("spawn mock_bridge.cmd");
    let rx = bridge.take_event_receiver().expect("event receiver");

    let err = bridge
        .api_request("GET", "/api/specs", None, Duration::from_secs(2))
        .expect_err("expected BridgeError::Remote");
    match err {
        BridgeError::Remote(msg) => assert_eq!(msg, "boom"),
        other => panic!("expected BridgeError::Remote, got {other:?}"),
    }

    let first = rx
        .recv_timeout(Duration::from_secs(1))
        .expect("should receive BridgeReady after skipping malformed line");
    assert!(matches!(first, AdapterBridgeEvent::BridgeReady { .. }));
}

#[test]
fn harness_spec_summary_and_workspace_helpers_contract() {
    assert!(parse_harness_spec_summary(&json!({"id": ""})).is_none());
    assert!(parse_harness_spec_summary(&json!({"title": "No id"})).is_none());

    let long_title = "a".repeat(80);
    let parsed = parse_harness_spec_summary_with_defaults(
        &json!({
            "specId": "spec-7",
            "name": long_title,
            "flow_mode": "build-on-the-go",
        }),
        "sdd",
        "saved",
    )
    .expect("valid spec");
    assert_eq!(parsed.id, "spec-7");
    assert_eq!(parsed.title.chars().count(), 64);
    assert_eq!(parsed.flow_mode, "build-on-the-go");
    assert_eq!(parsed.status, "saved");

    let tmp = TempDirGuard::new("helpers");
    let ws = tmp.path().join("my-ide-repo");
    let sibling_harness = tmp.path().join("SF agent harness");
    fs::create_dir_all(ws.join(".harness").join("checkpoints").join("spec-1")).unwrap();
    fs::write(
        ws.join(".harness").join("checkpoints").join("spec-1").join("cp-1.json"),
        "{}",
    )
    .unwrap();
    fs::write(
        ws.join(".harness").join("checkpoints").join("spec-1").join("cp-2.json"),
        "{}",
    )
    .unwrap();
    fs::create_dir_all(sibling_harness.join("dist")).unwrap();
    fs::write(sibling_harness.join("dist").join("cli.js"), "// cli").unwrap();
    fs::write(
        ws.join(".harness").join("model-routing.config.json"),
        r#"{"defaultProfile":"balanced","profiles":{"balanced":{"globalDefault":"claude-sonnet","roleDefaults":{"architect":"claude-opus"}}}}"#,
    )
    .unwrap();

    assert_eq!(find_sibling_harness_dir(&ws), Some(sibling_harness.clone()));

    let cfg = build_harness_bridge_config(&ws, Some("anthropic"), Some("claude-sonnet"));
    assert_eq!(cfg.program, "node");
    assert_eq!(
        cfg.base_args,
        vec![sibling_harness.join("dist").join("cli.js").to_string_lossy().into_owned()]
    );
    assert_eq!(cfg.provider.as_deref(), Some("anthropic"));
    assert_eq!(cfg.model.as_deref(), Some("claude-sonnet"));

    let routing = load_routing_config(&ws).expect("routing config");
    assert_eq!(routing.default_profile, "balanced");
    assert_eq!(
        routing.profiles["balanced"].role_defaults.get("architect").map(String::as_str),
        Some("claude-opus")
    );

    let cps = list_harness_checkpoints_local(&ws);
    assert_eq!(cps.len(), 2);
    assert_eq!(cps[0].checkpoint_id, "cp-2");
    assert_eq!(cps[1].checkpoint_id, "cp-1");
}
