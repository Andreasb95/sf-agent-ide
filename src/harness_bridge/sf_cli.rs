use super::events::{BridgeEvent, SObjectFieldInfo};
use super::test_runner::spawn_run_unit_tests;
use crate::deploy_workflow::{DeployComponentError, DeploymentRecord, SfDebugLogEntry};
use crate::sf_devtools::{SfCliDeployOptions, SfOrgEntry};
use crate::test_suite::TestFramework;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;
pub fn resolve_sf_program() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for name in ["sf.exe", "sf.cmd"] {
                    let cand = dir.join(name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        let mut fallbacks = vec![
            PathBuf::from(r"C:\Program Files\sf\bin\sf.cmd"),
            PathBuf::from(r"C:\Program Files\sf\bin\sf.exe"),
            PathBuf::from(r"C:\Program Files (x86)\sf\bin\sf.cmd"),
        ];
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            fallbacks.push(PathBuf::from(local).join("sf").join("bin").join("sf.cmd"));
        }
        if let Some(appdata) = std::env::var_os("APPDATA") {
            fallbacks.push(PathBuf::from(appdata).join("npm").join("sf.cmd"));
        }
        for cand in fallbacks {
            if cand.is_file() {
                return Some(cand);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let cand = dir.join("sf");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        None
    }
}

pub fn sf_command() -> Command {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Some(prog) = resolve_sf_program() {
            let mut cmd = Command::new(prog);
            cmd.creation_flags(CREATE_NO_WINDOW);
            return cmd;
        }
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "sf"]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(prog) = resolve_sf_program() {
            Command::new(prog)
        } else {
            Command::new("sf")
        }
    }
}

fn emit_sf_error(tx: &Sender<BridgeEvent>, title: &str, message: String) {
    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] {title}: {message}")));
    let _ = tx.send(BridgeEvent::SfError {
        title: title.to_string(),
        message,
    });
}

/// Parses `sf org list --json` output into a deduplicated list of `SfOrgEntry` items.
pub fn parse_sf_org_list_json(raw: &str) -> Result<Vec<SfOrgEntry>, String> {
    let json: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid JSON from `sf org list`: {e}"))?;
    let mut orgs: Vec<SfOrgEntry> = Vec::new();
    let mut seen_keys: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    for (key, default_type) in [
        ("nonScratchOrgs", "Production"),
        ("scratchOrgs", "Scratch"),
        ("sandboxes", "Sandbox"),
        ("other", "Production"),
    ] {
        if let Some(arr) = json.pointer(&format!("/result/{key}")).and_then(|v| v.as_array()) {
            for item in arr {
                let alias = item.get("alias").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let username = item.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if alias.is_empty() && username.is_empty() {
                    continue;
                }
                let is_dev_hub = item.get("isDevHub").and_then(|v| v.as_bool()).unwrap_or(false);
                let is_sandbox = item.get("isSandbox").and_then(|v| v.as_bool()).unwrap_or(false);
                let is_scratch = item.get("isScratch").and_then(|v| v.as_bool()).unwrap_or(false);
                let is_default_username = item
                    .get("isDefaultUsername")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let edition = item.get("orgEdition").and_then(|v| v.as_str()).unwrap_or("");
                let instance_url = item
                    .get("instanceUrl")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let connected_status = item
                    .get("connectedStatus")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();

                let org_type = if is_scratch || key == "scratchOrgs" {
                    "Scratch".to_string()
                } else if is_sandbox || key == "sandboxes" {
                    "Sandbox".to_string()
                } else if is_dev_hub {
                    "Production".to_string()
                } else if edition.to_ascii_lowercase().contains("developer") {
                    "Developer".to_string()
                } else {
                    default_type.to_string()
                };

                let dedup_key = if !username.is_empty() {
                    username.to_ascii_lowercase()
                } else {
                    alias.to_ascii_lowercase()
                };

                if let Some(&idx) = seen_keys.get(&dedup_key) {
                    let existing = &mut orgs[idx];
                    if existing.alias.is_empty() && !alias.is_empty() {
                        existing.alias = alias;
                    }
                    existing.is_dev_hub |= is_dev_hub;
                    existing.is_default_username |= is_default_username;
                    if existing.instance_url.is_empty() && !instance_url.is_empty() {
                        existing.instance_url = instance_url;
                    }
                    if existing.connected_status.is_empty() && !connected_status.is_empty() {
                        existing.connected_status = connected_status;
                    }
                } else {
                    seen_keys.insert(dedup_key, orgs.len());
                    orgs.push(SfOrgEntry {
                        alias,
                        username,
                        org_type,
                        is_dev_hub,
                        is_default_username,
                        instance_url,
                        connected_status,
                    });
                }
            }
        }
    }
    Ok(orgs)
}

pub fn spawn_sf_org_list(tx: Sender<BridgeEvent>) {
    spawn_sf_org_list_internal(tx, false);
}

pub fn spawn_sf_org_list_silent(tx: Sender<BridgeEvent>) {
    spawn_sf_org_list_internal(tx, true);
}

fn spawn_sf_org_list_internal(tx: Sender<BridgeEvent>, silent: bool) {
    thread::spawn(move || {
        let _ = tx.send(BridgeEvent::LogLine("[sf] Running: sf org list --json".to_string()));
        let output = sf_command().args(["org", "list", "--json"]).output();
        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                match parse_sf_org_list_json(&stdout) {
                    Ok(orgs) => {
                        let count = orgs.len();
                        let _ = tx.send(BridgeEvent::OrgsLoaded(orgs));
                        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Discovered {count} authenticated org(s).")));
                    }
                    Err(_) => {
                        let stderr = String::from_utf8_lossy(&out.stderr);
                        let detail = if stdout.trim().is_empty() { stderr.trim().to_string() } else { stdout.trim().to_string() };
                        if silent {
                            let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Startup org list note: {detail}")));
                        } else {
                            emit_sf_error(&tx, "SF Org List", detail);
                        }
                    }
                }
            }
            Err(err) => {
                if silent {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Could not run `sf` on startup: {err}")));
                } else {
                    emit_sf_error(&tx, "SF CLI Launch Failed", format!("Could not run `sf`: {err}"));
                }
            }
        }
        if !silent {
            let _ = tx.send(BridgeEvent::CommandFinished);
        }
    });
}

/// Validates that a Salesforce deploy/retrieve target refers to a specific file,
/// blocking folder-level operations (such as `force-app` or any directory).
pub fn validate_sf_file_target(root: &Path, source_path: &str) -> Result<String, String> {
    let trimmed = source_path.trim();
    if trimmed.is_empty() {
        return Err("Folder-level deploy/retrieve is disabled. Select a specific file.".to_string());
    }
    let norm = trimmed.replace('\\', "/");
    if norm == "." || norm == ".." || norm == "force-app" || norm.ends_with('/') {
        return Err(format!(
            "Folder-level Salesforce operations are disabled (`{trimmed}`). Select a specific file instead."
        ));
    }
    if root.join(trimmed).is_dir() {
        return Err(format!(
            "Folder-level Salesforce operations are disabled (`{trimmed}` is a directory). Select a specific file instead."
        ));
    }
    Ok(trimmed.to_string())
}

pub fn spawn_sf_deploy(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    source_path: String,
    test_level: String,
    dry_run: bool,
    cli_opts: SfCliDeployOptions,
) {
    thread::spawn(move || {
        let validated_path = match validate_sf_file_target(&root, &source_path) {
            Ok(p) => p,
            Err(msg) => {
                emit_sf_error(
                    &tx,
                    if dry_run { "Folder Validate Blocked" } else { "Folder Deploy Blocked" },
                    msg,
                );
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }
        };
        let mut args = vec![
            "project".to_string(),
            "deploy".to_string(),
            "start".to_string(),
            "--source-dir".to_string(),
            validated_path,
            "--test-level".to_string(),
            test_level,
            "--json".to_string(),
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        if dry_run {
            args.push("--dry-run".to_string());
        }
        cli_opts.append_deploy_flags(&mut args);
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    let status = json.get("status").and_then(|v| v.as_i64()).unwrap_or(1);
                    let job_id = json
                        .pointer("/result/id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[sf] Deploy {} (status={status}, jobId={job_id})",
                        if dry_run { "validate" } else { "complete" }
                    )));
                    if dry_run && status == 0 && job_id.starts_with("0Af") {
                        let _ = tx.send(BridgeEvent::DeployValidated(job_id));
                    }
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    for line in stdout.lines().chain(stderr.lines()).take(20) {
                        if !line.trim().is_empty() {
                            let _ = tx.send(BridgeEvent::LogLine(format!("[sf] {line}")));
                        }
                    }
                }
            }
            Err(err) => {
                emit_sf_error(&tx, "SF Deploy Failed", err.to_string());
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_quick_deploy(tx: Sender<BridgeEvent>, root: PathBuf, org: String, job_id: String) {
    thread::spawn(move || {
        let mut args = vec![
            "project".to_string(),
            "deploy".to_string(),
            "quick".to_string(),
            "--job-id".to_string(),
            job_id,
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                for line in stdout.lines().chain(stderr.lines()).take(20) {
                    if !line.trim().is_empty() {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] {line}")));
                    }
                }
            }
            Err(err) => {
                emit_sf_error(&tx, "SF Quick Deploy Failed", err.to_string());
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_retrieve(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    source_path: String,
    cli_opts: SfCliDeployOptions,
) {
    thread::spawn(move || {
        let validated_path = match validate_sf_file_target(&root, &source_path) {
            Ok(p) => p,
            Err(msg) => {
                emit_sf_error(&tx, "Folder Retrieve Blocked", msg);
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }
        };
        let mut args = vec![
            "project".to_string(),
            "retrieve".to_string(),
            "start".to_string(),
            "--source-dir".to_string(),
            validated_path,
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        cli_opts.append_retrieve_flags(&mut args);
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                for line in stdout.lines().chain(stderr.lines()).take(20) {
                    if !line.trim().is_empty() {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] {line}")));
                    }
                }
                let _ = tx.send(BridgeEvent::FilesChanged);
            }
            Err(err) => {
                emit_sf_error(&tx, "SF Retrieve Failed", err.to_string());
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}


pub fn spawn_sf_soql_query_with_api(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    query: String,
    use_tooling: bool,
) {
    thread::spawn(move || {
        let cancel = crate::sf_api::global_sf_cancel();
        cancel.start(if use_tooling { "Tooling SOQL" } else { "SOQL Query" });
        let clean = crate::sf_api::normalize_soql(&query);
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[sf] {} SOQL: {clean}",
            if use_tooling { "Tooling" } else { "REST" }
        )));

        // Direct API Engine first (keep-alive HTTPS), fallback to sf CLI
        if !org.trim().is_empty() && org != "No Org"
            && let Ok(data) = crate::sf_api::sf_api().soql_query(&org, &clean, use_tooling) {
                let _ = tx.send(BridgeEvent::SoqlLoaded(data));
                cancel.finish();
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }

        let mut args = vec![
            "data".to_string(),
            "query".to_string(),
            "--query".to_string(),
            clean,
            "--result-format".to_string(),
            "json".to_string(),
        ];
        if use_tooling {
            args.push("--use-tooling-api".to_string());
        }
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let mut cmd = sf_command();
        cmd.args(&args).current_dir(&root);
        match cancel.run_cancellable(cmd) {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    if let Some(res) = json.get("result") {
                        let data = crate::sf_api::parse_soql_records_json(res);
                        let _ = tx.send(BridgeEvent::SoqlLoaded(data));
                    } else {
                        emit_sf_error(&tx, "SF SOQL Error", stdout.trim().to_string());
                    }
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let detail = if stdout.trim().is_empty() {
                        stderr.trim().to_string()
                    } else {
                        stdout.trim().to_string()
                    };
                    emit_sf_error(&tx, "SF SOQL Error", detail);
                }
            }
            Err(err) => {
                emit_sf_error(&tx, "SF SOQL Launch Failed", err);
            }
        }
        cancel.finish();
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_describe_sobject(tx: Sender<BridgeEvent>, root: PathBuf, org: String, sobject: String) {
    thread::spawn(move || {
        let mut args = vec![
            "sobject".to_string(),
            "describe".to_string(),
            "--sobject".to_string(),
            sobject.clone(),
            "--json".to_string(),
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Describing SObject: {sobject}")));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    let fields = json
                        .pointer("/result/fields")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .map(|f| SObjectFieldInfo {
                                    name: f.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                    label: f.get("label").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                    field_type: f.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                    custom: f.get("custom").and_then(|v| v.as_bool()).unwrap_or(false),
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let _ = tx.send(BridgeEvent::SObjectDescribed { sobject, fields });
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let detail = if stdout.trim().is_empty() { stderr.trim().to_string() } else { stdout.trim().to_string() };
                    emit_sf_error(&tx, "SF Describe Error", detail);
                }
            }
            Err(err) => {
                emit_sf_error(&tx, "SF Describe Launch Failed", err.to_string());
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_anon_apex(tx: Sender<BridgeEvent>, root: PathBuf, org: String, apex_code: String) {
    thread::spawn(move || {
        let cancel = crate::sf_api::global_sf_cancel();
        cancel.start("Anonymous Apex");
        let effective_org = crate::sf_debug_center::extract_anon_apex_target_org(&apex_code)
            .unwrap_or_else(|| org.clone());
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[sf] Executing Anonymous Apex (org: {effective_org})..."
        )));

        if !effective_org.trim().is_empty() && effective_org != "No Org"
            && let Ok(res) = crate::sf_api::sf_api().execute_anonymous(&effective_org, &apex_code) {
                let mut summary = String::new();
                if !res.compiled {
                    summary.push_str(&format!(
                        "Compile Error (line {}, col {}): {}\n",
                        res.line.unwrap_or(0),
                        res.column.unwrap_or(0),
                        res.compile_problem.unwrap_or_default()
                    ));
                } else if !res.success {
                    summary.push_str(&format!(
                        "Runtime Exception: {}\n{}\n",
                        res.exception_message.unwrap_or_default(),
                        res.exception_stack_trace.unwrap_or_default()
                    ));
                } else {
                    summary.push_str("Executed successfully via Direct Tooling API.\n");
                }
                if !res.raw_log.is_empty() {
                    summary.push('\n');
                    summary.push_str(&res.raw_log);
                }
                let parsed = crate::sf_debug_center::parse_apex_execution_log(&summary);
                let _ = tx.send(BridgeEvent::AnonApexOutput(summary.clone()));
                let _ = tx.send(BridgeEvent::AnonApexParsed {
                    raw_output: summary,
                    parsed,
                });
                cancel.finish();
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }

        let tmp_dir = root.join(".billes-ide");
        let _ = fs::create_dir_all(&tmp_dir);
        let tmp_file = tmp_dir.join("anon_exec.apex");
        if let Err(err) = fs::write(&tmp_file, &apex_code) {
            let _ = tx.send(BridgeEvent::AnonApexOutput(format!("Failed to write temp apex: {err}")));
            cancel.finish();
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }
        let mut args = vec![
            "apex".to_string(),
            "run".to_string(),
            "--file".to_string(),
            tmp_file.to_string_lossy().to_string(),
        ];
        if !effective_org.is_empty() && effective_org != "No Org" {
            args.push("--target-org".to_string());
            args.push(effective_org);
        }
        let mut cmd = sf_command();
        cmd.args(&args).current_dir(&root);
        match cancel.run_cancellable(cmd) {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let combined = format!("{stdout}\n{stderr}").trim().to_string();
                let parsed = crate::sf_debug_center::parse_apex_execution_log(&combined);
                let _ = tx.send(BridgeEvent::AnonApexOutput(combined.clone()));
                let _ = tx.send(BridgeEvent::AnonApexParsed {
                    raw_output: combined,
                    parsed,
                });
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::AnonApexOutput(format!("Failed to run `sf apex run`: {err}")));
            }
        }
        cancel.finish();
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_apex_tests(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    spawn_run_unit_tests(tx, root, org, TestFramework::Apex, None);
}



#[allow(clippy::too_many_arguments)]
pub fn spawn_sf_deploy_workflow(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    selected_paths: Vec<String>,
    test_level: String,
    specific_tests: String,
    dry_run: bool,
    cli_opts: SfCliDeployOptions,
) {
    thread::spawn(move || {
        let mut args = vec![
            "project".to_string(),
            "deploy".to_string(),
            "start".to_string(),
        ];
        let make_blocked_record = |msg: String, paths: Vec<String>| DeploymentRecord {
            id: "blocked-folder-op".to_string(),
            timestamp_label: if dry_run { "Validation".to_string() } else { "Deploy".to_string() },
            target_org: if org.is_empty() { "default".to_string() } else { org.clone() },
            dry_run,
            test_level: test_level.clone(),
            specific_tests: specific_tests.clone(),
            selected_paths: paths,
            succeeded: false,
            component_count: 0,
            errors: vec![DeployComponentError {
                component: "folder-guard".to_string(),
                file_path: String::new(),
                line: 1,
                problem: msg.clone(),
            }],
            output_log: msg,
        };
        if selected_paths.is_empty() {
            let msg = "Folder-level deploy is disabled. Select at least one specific file.".to_string();
            emit_sf_error(&tx, "Folder Deploy Blocked", msg.clone());
            let _ = tx.send(BridgeEvent::DeployWorkflowFinished(make_blocked_record(msg, Vec::new())));
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }
        let mut paths_used = Vec::with_capacity(selected_paths.len());
        for p in &selected_paths {
            match validate_sf_file_target(&root, p) {
                Ok(valid) => paths_used.push(valid),
                Err(msg) => {
                    emit_sf_error(&tx, "Folder Deploy Blocked", msg.clone());
                    let _ = tx.send(BridgeEvent::DeployWorkflowFinished(make_blocked_record(
                        msg,
                        selected_paths,
                    )));
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }
            }
        }
        for p in &paths_used {
            args.push("--source-dir".to_string());
            args.push(p.clone());
        }
        args.push("--test-level".to_string());
        args.push(test_level.clone());
        if test_level == "RunSpecifiedTests" && !specific_tests.trim().is_empty() {
            for t in specific_tests.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                args.push("--tests".to_string());
                args.push(t.to_string());
            }
        }
        if dry_run {
            args.push("--dry-run".to_string());
        }
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org.clone());
        }
        cli_opts.append_deploy_flags(&mut args);
        args.push("--json".to_string());
        let _ = tx.send(BridgeEvent::LogLine(format!("[deploy] sf {}", args.join(" "))));

        let record = match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    let status_num = json.get("status").and_then(|v| v.as_i64()).unwrap_or(1);
                    let id = json
                        .pointer("/result/id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("local-run")
                        .to_string();
                    let succeeded = status_num == 0;
                    if dry_run && succeeded && id.starts_with("0Af") {
                        let _ = tx.send(BridgeEvent::DeployValidated(id.clone()));
                    }
                    let mut errors = Vec::new();
                    if let Some(arr) = json.pointer("/result/details/componentFailures").and_then(|v| v.as_array()) {
                        for item in arr {
                            errors.push(DeployComponentError {
                                component: item.get("fullName").and_then(|v| v.as_str()).unwrap_or("component").to_string(),
                                file_path: item.get("fileName").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                line: item.get("lineNumber").and_then(|v| v.as_u64()).unwrap_or(1) as usize,
                                problem: item.get("problem").and_then(|v| v.as_str()).unwrap_or("Deployment error").to_string(),
                            });
                        }
                    }
                    let component_count = json
                        .pointer("/result/numberComponentsTotal")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(paths_used.len() as u64) as usize;
                    let summary = format!(
                        "Status: {} | Job: {} | Components: {} | Errors: {}",
                        if succeeded { "Succeeded" } else { "Failed" },
                        id,
                        component_count,
                        errors.len()
                    );
                    DeploymentRecord {
                        id,
                        timestamp_label: if dry_run { "Validation".to_string() } else { "Deploy".to_string() },
                        target_org: if org.is_empty() { "default".to_string() } else { org },
                        dry_run,
                        test_level,
                        specific_tests,
                        selected_paths: paths_used,
                        succeeded,
                        component_count,
                        errors,
                        output_log: if stderr.trim().is_empty() { summary } else { format!("{summary}\n{stderr}") },
                    }
                } else {
                    let combined = format!("{stdout}\n{stderr}").trim().to_string();
                    DeploymentRecord {
                        id: "cli-output".to_string(),
                        timestamp_label: if dry_run { "Validation".to_string() } else { "Deploy".to_string() },
                        target_org: if org.is_empty() { "default".to_string() } else { org },
                        dry_run,
                        test_level,
                        specific_tests,
                        selected_paths: paths_used,
                        succeeded: out.status.success(),
                        component_count: selected_paths.len(),
                        errors: if out.status.success() {
                            Vec::new()
                        } else {
                            vec![DeployComponentError {
                                component: "sf-cli".to_string(),
                                file_path: String::new(),
                                line: 1,
                                problem: combined.lines().next().unwrap_or("Deploy command failed").to_string(),
                            }]
                        },
                        output_log: combined,
                    }
                }
            }
            Err(err) => DeploymentRecord {
                id: "launch-err".to_string(),
                timestamp_label: if dry_run { "Validation".to_string() } else { "Deploy".to_string() },
                target_org: if org.is_empty() { "default".to_string() } else { org },
                dry_run,
                test_level,
                specific_tests,
                selected_paths: paths_used,
                succeeded: false,
                component_count: 0,
                errors: vec![DeployComponentError {
                    component: "sf".to_string(),
                    file_path: String::new(),
                    line: 1,
                    problem: format!("Failed to launch `sf`: {err}"),
                }],
                output_log: format!("Failed to launch `sf`: {err}"),
            },
        };
        let _ = tx.send(BridgeEvent::DeployWorkflowFinished(record));
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_debug_logs(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    thread::spawn(move || {
        let mut args = vec!["apex".to_string(), "list".to_string(), "log".to_string(), "--json".to_string()];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let mut logs = Vec::new();
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout)
                    && let Some(arr) = json.get("result").and_then(|v| v.as_array()) {
                        for item in arr.iter().take(25) {
                            logs.push(SfDebugLogEntry {
                                id: item.get("Id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                operation: item.get("Operation").and_then(|v| v.as_str()).unwrap_or("Apex").to_string(),
                                status: item.get("Status").and_then(|v| v.as_str()).unwrap_or("Success").to_string(),
                                duration_ms: item.get("DurationMilliseconds").and_then(|v| v.as_u64()).unwrap_or(0),
                                start_time: item.get("StartTime").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                log_length: item.get("LogLength").and_then(|v| v.as_u64()).unwrap_or(0),
                            });
                        }
                    }
                let _ = tx.send(BridgeEvent::DebugLogsLoaded(logs));
            }
            Err(err) => {
                emit_sf_error(&tx, "SF Debug Logs Failed", err.to_string());
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}


pub fn spawn_sf_org_login(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    alias: String,
    instance_url: String,
) {
    thread::spawn(move || {
        let mut args = vec!["org".to_string(), "login".to_string(), "web".to_string()];
        if !alias.trim().is_empty() {
            args.push("--alias".to_string());
            args.push(alias.trim().to_string());
        }
        if !instance_url.trim().is_empty() {
            args.push("--instance-url".to_string());
            args.push(instance_url.trim().to_string());
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Opening browser login: sf {}", args.join(" "))));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) if out.status.success() => {
                let _ = tx.send(BridgeEvent::LogLine("[sf] Org login succeeded. Refreshing org list...".to_string()));
                spawn_sf_org_list(tx.clone());
            }
            Ok(out) => {
                emit_sf_error(&tx, "SF Org Login", String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
            Err(e) => emit_sf_error(&tx, "SF Org Login Failed", e.to_string()),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_set_default_org(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    thread::spawn(move || {
        let args = ["config", "set", &format!("target-org={org}")];
        match sf_command().args(args).current_dir(&root).output() {
            Ok(out) if out.status.success() => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Default target-org set to `{org}`.")));
            }
            Ok(out) => emit_sf_error(&tx, "Set Default Org", String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(e) => emit_sf_error(&tx, "Set Default Org", e.to_string()),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_org_logout(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    thread::spawn(move || {
        let args = ["org", "logout", "--target-org", &org, "--no-prompt"];
        match sf_command().args(args).current_dir(&root).output() {
            Ok(out) if out.status.success() => {
                crate::sf_api::sf_api().invalidate_session(&org);
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Logged out of `{org}`.")));
                spawn_sf_org_list(tx.clone());
            }
            Ok(out) => emit_sf_error(&tx, "Org Logout", String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(e) => emit_sf_error(&tx, "Org Logout", e.to_string()),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_org_open(tx: Sender<BridgeEvent>, root: PathBuf, org: String, path: Option<String>) {
    thread::spawn(move || {
        let mut args = vec!["org".to_string(), "open".to_string()];
        if !org.trim().is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        if let Some(p) = path {
            args.push("--path".to_string());
            args.push(p);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        if let Err(e) = sf_command().args(&args).current_dir(&root).spawn() {
            emit_sf_error(&tx, "Open Org Failed", e.to_string());
        }
    });
}

pub fn spawn_sf_delete_file_from_org(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    rel_path: String,
) {
    thread::spawn(move || {
        let valid = match validate_sf_file_target(&root, &rel_path) {
            Ok(v) => v,
            Err(msg) => {
                emit_sf_error(&tx, "Delete Blocked", msg);
                let _ = tx.send(BridgeEvent::CommandFinished);
                return;
            }
        };
        let mut args = vec![
            "project".to_string(),
            "delete".to_string(),
            "source".to_string(),
            "--source-dir".to_string(),
            valid.clone(),
            "--no-prompt".to_string(),
        ];
        if !org.trim().is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Deleting `{valid}` from org...")));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                if out.status.success() {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Deleted `{valid}` from org.")));
                } else {
                    emit_sf_error(&tx, "Delete From Org Failed", format!("{stdout}\n{stderr}").trim().to_string());
                }
            }
            Err(e) => emit_sf_error(&tx, "Delete From Org Failed", e.to_string()),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_diff_against_org(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    rel_path: String,
) {
    thread::spawn(move || {
        let local_content = fs::read_to_string(root.join(&rel_path)).unwrap_or_default();
        match crate::sf_deploy_list::fetch_org_source_for_file(&org, &rel_path) {
            Ok((org_content, org_modified_by, org_modified_date)) => {
                let _ = tx.send(BridgeEvent::OrgDiffLoaded {
                    rel_path,
                    local_content,
                    org_content,
                    org_modified_by,
                    org_modified_date,
                });
            }
            Err(e) => emit_sf_error(&tx, "Diff Against Org", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_deploy_file_list(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    rel_paths: Vec<String>,
    dry_run: bool,
    test_level: String,
    cli_opts: SfCliDeployOptions,
) {
    thread::spawn(move || {
        let cancel = crate::sf_api::global_sf_cancel();
        cancel.start(if dry_run { "Validate List" } else { "Deploy List" });
        let mut valid_paths = Vec::new();
        for p in rel_paths {
            match validate_sf_file_target(&root, &p) {
                Ok(v) => valid_paths.push(v),
                Err(msg) => {
                    emit_sf_error(&tx, "Deploy List Blocked", msg);
                    cancel.finish();
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }
            }
        }
        if valid_paths.is_empty() {
            emit_sf_error(&tx, "Deploy List", "No files selected to deploy.".to_string());
            cancel.finish();
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }
        let mut args = vec!["project".to_string(), "deploy".to_string(), "start".to_string()];
        for p in &valid_paths {
            args.push("--source-dir".to_string());
            args.push(p.clone());
        }
        if !test_level.trim().is_empty() {
            args.push("--test-level".to_string());
            args.push(test_level);
        }
        if dry_run {
            args.push("--dry-run".to_string());
        }
        if !org.trim().is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        cli_opts.append_deploy_flags(&mut args);
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[sf] {} {} file(s)...",
            if dry_run { "Validating" } else { "Deploying" },
            valid_paths.len()
        )));
        let mut cmd = sf_command();
        cmd.args(&args).current_dir(&root);
        match cancel.run_cancellable(cmd) {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                if out.status.success() {
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[sf] {} succeeded for {} file(s).",
                        if dry_run { "Validation" } else { "Deploy" },
                        valid_paths.len()
                    )));
                } else {
                    emit_sf_error(&tx, "Deploy List Failed", format!("{stdout}\n{stderr}").trim().to_string());
                }
            }
            Err(e) => emit_sf_error(&tx, "Deploy List", e),
        }
        cancel.finish();
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_list_org_metadata(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    metadata_type: String,
) {
    thread::spawn(move || {
        match crate::sf_deploy_list::list_org_metadata_grid(&root, &org, &metadata_type) {
            Ok(rows) => {
                let _ = tx.send(BridgeEvent::OrgMetadataListed { rows });
            }
            Err(e) => emit_sf_error(&tx, "Retrieve Org Metadata", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_retrieve_metadata_batch(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    metadata_specs: Vec<String>,
    cli_opts: SfCliDeployOptions,
) {
    thread::spawn(move || {
        if metadata_specs.is_empty() {
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }
        let mut args = vec!["project".to_string(), "retrieve".to_string(), "start".to_string()];
        for spec in &metadata_specs {
            args.push("--metadata".to_string());
            args.push(spec.clone());
        }
        if !org.trim().is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        cli_opts.append_retrieve_flags(&mut args);
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[sf] Retrieving {} component(s) from org...",
            metadata_specs.len()
        )));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) if out.status.success() => {
                let _ = tx.send(BridgeEvent::LogLine("[sf] Retrieve completed.".to_string()));
                let _ = tx.send(BridgeEvent::FilesChanged);
            }
            Ok(out) => emit_sf_error(
                &tx,
                "Retrieve Metadata",
                format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                )
                .trim()
                .to_string(),
            ),
            Err(e) => emit_sf_error(&tx, "Retrieve Metadata", e.to_string()),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_apex_test_target(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    test_target: String,
) {
    spawn_run_unit_tests(tx, root, org, TestFramework::Apex, Some(test_target));
}

pub fn spawn_sf_trace_flags_list(tx: Sender<BridgeEvent>, org: String) {
    thread::spawn(move || {
        match crate::sf_debug_center::list_active_trace_flags(&org) {
            Ok(flags) => {
                let _ = tx.send(BridgeEvent::TraceFlagsLoaded(flags));
            }
            Err(e) => emit_sf_error(&tx, "TraceFlags", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_create_trace_flag(
    tx: Sender<BridgeEvent>,
    org: String,
    entity_id: String,
    log_type: String,
    preset: crate::sf_debug_center::DebugLevelPreset,
    duration_minutes: u64,
) {
    thread::spawn(move || {
        match crate::sf_debug_center::create_trace_flag_for_entity(
            &org,
            &entity_id,
            &log_type,
            preset,
            duration_minutes,
        ) {
            Ok(id) => {
                let _ = tx.send(BridgeEvent::LogLine(format!(
                    "[sf] Created TraceFlag {id} ({log_type}, {duration_minutes}m)"
                )));
                if let Ok(flags) = crate::sf_debug_center::list_active_trace_flags(&org) {
                    let _ = tx.send(BridgeEvent::TraceFlagsLoaded(flags));
                }
            }
            Err(e) => emit_sf_error(&tx, "Create TraceFlag", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_delete_trace_flag(tx: Sender<BridgeEvent>, org: String, id: String) {
    thread::spawn(move || {
        match crate::sf_debug_center::delete_trace_flag(&org, &id) {
            Ok(()) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Stopped TraceFlag {id}")));
                if let Ok(flags) = crate::sf_debug_center::list_active_trace_flags(&org) {
                    let _ = tx.send(BridgeEvent::TraceFlagsLoaded(flags));
                }
            }
            Err(e) => emit_sf_error(&tx, "Delete TraceFlag", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_bulk_delete_logs(tx: Sender<BridgeEvent>, root: PathBuf, org: String, ids: Vec<String>) {
    thread::spawn(move || {
        match crate::sf_debug_center::bulk_delete_apex_logs(&org, &ids) {
            Ok(count) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Deleted {count} ApexLog record(s).")));
                spawn_sf_debug_logs(tx.clone(), root, org);
            }
            Err(e) => emit_sf_error(&tx, "Bulk Delete Logs", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_query_users(tx: Sender<BridgeEvent>, org: String, filter: String) {
    thread::spawn(move || {
        let safe = filter.trim().replace('\'', "");
        let q = if safe.is_empty() {
            "SELECT Id, Name FROM User WHERE IsActive = true ORDER BY Name LIMIT 25".to_string()
        } else {
            format!("SELECT Id, Name FROM User WHERE IsActive = true AND Name LIKE '%{safe}%' ORDER BY Name LIMIT 25")
        };
        match crate::sf_api::sf_api().soql_query(&org, &q, false) {
            Ok(res) => {
                let users = res
                    .rows
                    .into_iter()
                    .filter_map(|r| Some((r.first()?.clone(), r.get(1)?.clone())))
                    .collect();
                let _ = tx.send(BridgeEvent::OrgUsersLoaded(users));
            }
            Err(e) => emit_sf_error(&tx, "Query Org Users", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_rest_request(
    tx: Sender<BridgeEvent>,
    org: String,
    method: String,
    path: String,
    body_text: String,
) {
    thread::spawn(move || {
        let body_val = if body_text.trim().is_empty() {
            None
        } else {
            match serde_json::from_str::<serde_json::Value>(&body_text) {
                Ok(v) => Some(v),
                Err(e) => {
                    let _ = tx.send(BridgeEvent::RestExplorerResult {
                        status_label: "Invalid JSON Body".to_string(),
                        body: e.to_string(),
                    });
                    let _ = tx.send(BridgeEvent::CommandFinished);
                    return;
                }
            }
        };
        match crate::sf_api::sf_api().rest_json(&org, &method, &path, body_val.as_ref()) {
            Ok(val) => {
                let pretty = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
                let _ = tx.send(BridgeEvent::RestExplorerResult {
                    status_label: format!("{method} {path} -> 200 OK"),
                    body: pretty,
                });
            }
            Err(e) => {
                let _ = tx.send(BridgeEvent::RestExplorerResult {
                    status_label: format!("{method} {path} -> Error"),
                    body: e,
                });
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_refresh_sobjects(tx: Sender<BridgeEvent>, org: String) {
    thread::spawn(move || {
        match crate::sf_explorers::fetch_org_sobject_names(&org) {
            Ok(names) => {
                let count = names.len();
                let _ = tx.send(BridgeEvent::SObjectNamesLoaded(names));
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Refreshed {count} SObject names from `{org}`.")));
            }
            Err(e) => emit_sf_error(&tx, "Refresh SObjects", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_prettier_format(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    rel_path: String,
    source: String,
) {
    thread::spawn(move || {
        match crate::sf_lwc_apex::format_apex_with_prettier(&root, &rel_path, &source) {
            Ok(formatted) => {
                let _ = tx.send(BridgeEvent::PrettierFormatted { rel_path, formatted });
            }
            Err(e) => emit_sf_error(&tx, "Prettier Apex", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_cli_template(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    args_list: Vec<String>,
) {
    thread::spawn(move || {
        let mut args = args_list;
        if !org.trim().is_empty() && org != "No Org" && !args.iter().any(|a| a == "--target-org") {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                for line in format!("{stdout}\n{stderr}").lines() {
                    if !line.trim().is_empty() {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] {line}")));
                    }
                }
            }
            Err(e) => emit_sf_error(&tx, "SF CLI Launcher", e.to_string()),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_discover_rest_explorer(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    thread::spawn(move || {
        let sobjects = if org.trim().is_empty() || org == "No Org" {
            Vec::new()
        } else {
            crate::sf_explorers::fetch_org_sobject_summaries(&org).unwrap_or_default()
        };
        let root_resources = if org.trim().is_empty() || org == "No Org" {
            Vec::new()
        } else {
            crate::sf_explorers::fetch_org_root_resources(&org).unwrap_or_default()
        };
        let custom_endpoints =
            crate::sf_explorers::discover_custom_rest_endpoints_full(&root, &org);
        let _ = tx.send(BridgeEvent::RestExplorerDiscovered {
            sobjects,
            root_resources,
            custom_endpoints,
        });
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_load_sobject_sample(tx: Sender<BridgeEvent>, org: String, sobject: String) {
    thread::spawn(move || {
        match crate::sf_explorers::generate_sobject_sample_body(&org, &sobject) {
            Ok(body) => {
                let _ = tx.send(BridgeEvent::RestSampleBodyLoaded { sobject, body });
            }
            Err(e) => emit_sf_error(&tx, "SObject Describe", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_fetch_apex_coverage(tx: Sender<BridgeEvent>, org: String) {
    thread::spawn(move || {
        if org.trim().is_empty() || org == "No Org" {
            return;
        }
        let q = crate::sf_api::url_encode(
            "SELECT ApexClassOrTrigger.Name, Coverage FROM ApexCodeCoverageAggregate",
        );
        match crate::sf_api::sf_api().rest_json(&org, "GET", &format!("tooling/query/?q={q}"), None) {
            Ok(json) => {
                let mut map = std::collections::HashMap::new();
                if let Some(records) = json.get("records").and_then(|v| v.as_array()) {
                    for rec in records {
                        let Some(name) = rec
                            .pointer("/ApexClassOrTrigger/Name")
                            .and_then(|v| v.as_str())
                        else {
                            continue;
                        };
                        let mut entry = crate::test_suite::ClassLineCoverage::default();
                        if let Some(cov_arr) = rec
                            .pointer("/Coverage/coveredLines")
                            .and_then(|v| v.as_array())
                        {
                            for ln in cov_arr.iter().filter_map(|v| v.as_u64()) {
                                entry.covered.insert(ln as usize);
                            }
                        }
                        if let Some(uncov_arr) = rec
                            .pointer("/Coverage/uncoveredLines")
                            .and_then(|v| v.as_array())
                        {
                            for ln in uncov_arr.iter().filter_map(|v| v.as_u64()) {
                                entry.uncovered.insert(ln as usize);
                            }
                        }
                        map.insert(name.to_string(), entry);
                    }
                }
                let _ = tx.send(BridgeEvent::ApexLineCoverageLoaded(map));
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!(
                    "[coverage] Failed to fetch ApexCodeCoverageAggregate: {err}"
                )));
            }
        }
    });
}

pub fn spawn_sf_fetch_async_jobs(tx: Sender<BridgeEvent>, org: String) {
    thread::spawn(move || {
        if org.trim().is_empty() || org == "No Org" {
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }
        match crate::sf_async_monitor::fetch_async_apex_jobs(&org) {
            Ok(rows) => {
                let _ = tx.send(BridgeEvent::AsyncJobsLoaded(rows));
            }
            Err(err) => {
                emit_sf_error(&tx, "AsyncApexJob Query Error", err);
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_abort_async_job(tx: Sender<BridgeEvent>, org: String, job_id: String) {
    thread::spawn(move || {
        match crate::sf_async_monitor::abort_async_apex_job(&org, &job_id) {
            Ok(msg) => {
                let _ = tx.send(BridgeEvent::AsyncJobAborted {
                    job_id,
                    message: msg,
                });
            }
            Err(err) => {
                emit_sf_error(&tx, "Abort Async Job Error", err);
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_discover_platform_events(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    thread::spawn(move || {
        let events = crate::sf_explorers::discover_platform_events_full(&root, &org);
        let _ = tx.send(BridgeEvent::PlatformEventsDiscovered(events));
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_describe_platform_event(tx: Sender<BridgeEvent>, org: String, event_name: String) {
    thread::spawn(move || {
        match crate::sf_explorers::describe_platform_event_full(&org, &event_name) {
            Ok((fields, json_template, apex_template)) => {
                let _ = tx.send(BridgeEvent::PlatformEventDescribed {
                    event_name,
                    fields,
                    json_template,
                    apex_template,
                });
            }
            Err(e) => emit_sf_error(&tx, "Platform Event Describe", e),
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sf_command_constructs_cleanly() {
        let cmd = sf_command();
        let prog = cmd.get_program().to_string_lossy().to_lowercase();
        #[cfg(target_os = "windows")]
        assert!(prog.contains("cmd") || prog.contains("sf"));
        #[cfg(not(target_os = "windows"))]
        assert!(prog.contains("sf"));
    }

    #[test]
    fn validate_sf_file_target_blocks_folders_and_allows_files() {
        let temp = std::env::temp_dir().join("sf_ide_validate_target_test");
        let dir = temp.join("force-app").join("main").join("default").join("classes");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("Sample.cls");
        let _ = fs::write(&file, "public class Sample {}");

        assert!(validate_sf_file_target(&temp, "").is_err());
        assert!(validate_sf_file_target(&temp, "force-app").is_err());
        assert!(validate_sf_file_target(&temp, "force-app/main/default/classes").is_err());
        assert!(validate_sf_file_target(&temp, "force-app/main/default/classes/").is_err());
        assert_eq!(
            validate_sf_file_target(&temp, "force-app/main/default/classes/Sample.cls").unwrap(),
            "force-app/main/default/classes/Sample.cls"
        );

        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn parse_sf_org_list_deduplicates_and_classifies_orgs() {
        let json = r#"{
            "status": 0,
            "result": {
                "other": [
                    {
                        "alias": "Dev",
                        "username": "dev@agentforce.com",
                        "orgEdition": "Developer Edition",
                        "isSandbox": false,
                        "isScratch": false,
                        "isDevHub": false,
                        "isDefaultUsername": true,
                        "connectedStatus": "Connected",
                        "instanceUrl": "https://example.my.salesforce.com"
                    }
                ],
                "nonScratchOrgs": [
                    {
                        "alias": "Dev",
                        "username": "dev@agentforce.com",
                        "orgEdition": "Developer Edition",
                        "isSandbox": false,
                        "isScratch": false,
                        "isDevHub": false,
                        "isDefaultUsername": true,
                        "connectedStatus": "Connected",
                        "instanceUrl": "https://example.my.salesforce.com"
                    },
                    {
                        "alias": "UAT",
                        "username": "uat@example.com",
                        "orgEdition": "Enterprise Edition",
                        "isSandbox": true,
                        "isScratch": false,
                        "isDevHub": false,
                        "isDefaultUsername": false,
                        "connectedStatus": "Connected"
                    }
                ],
                "scratchOrgs": [
                    {
                        "alias": "Scratch1",
                        "username": "test-123@example.com",
                        "isScratch": true
                    }
                ]
            }
        }"#;
        let orgs = parse_sf_org_list_json(json).unwrap();
        assert_eq!(orgs.len(), 3);
        assert_eq!(orgs[0].alias, "Dev");
        assert_eq!(orgs[0].org_type, "Developer");
        assert!(orgs[0].is_default_username);
        assert_eq!(orgs[1].org_type, "Sandbox");
        assert_eq!(orgs[2].org_type, "Scratch");
    }
}
