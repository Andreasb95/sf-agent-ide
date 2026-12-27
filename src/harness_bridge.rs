use crate::search::ProjectSearchMatch;
use crate::sf_devtools::SfOrgEntry;
use crate::test_suite::{CoverageEntry, TestCaseNode, TestFramework, TestStatus};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingProfileSummary {
    pub global_default: String,
    #[serde(default)]
    pub role_defaults: HashMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingConfigSummary {
    pub default_profile: String,
    pub profiles: HashMap<String, RoutingProfileSummary>,
}

#[derive(Clone, Debug)]
pub struct AgentStepTelemetry {
    pub role: String,
    pub status: String,
    pub model: String,
    pub rule: String,
    pub tokens: u64,
}

#[derive(Clone, Debug)]
pub struct ApexTestResult {
    pub name: String,
    pub outcome: String,
    pub duration_ms: u64,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct IdePersistedState {
    pub last_workspace: Option<String>,
    pub dark_mode: Option<bool>,
    pub trusted_workspaces: Vec<String>,
    pub selected_profile: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SoqlResultData {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_size: usize,
}

#[derive(Clone, Debug)]
pub struct SObjectFieldInfo {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub custom: bool,
}

#[derive(Clone, Debug)]
pub enum BridgeEvent {
    LogLine(String),
    OrgsLoaded(Vec<SfOrgEntry>),
    WorkspacePicked(PathBuf),
    GitRefreshed,
    FilesChanged,
    DiffLoaded { path: String, diff: String },
    SearchResults(Vec<ProjectSearchMatch>),
    ApexTestsLoaded(Vec<ApexTestResult>),
    TestSuiteUpdated {
        framework: TestFramework,
        results: Vec<TestCaseNode>,
        coverage: Vec<CoverageEntry>,
    },
    DeployValidated(String),
    SoqlLoaded(SoqlResultData),
    SObjectDescribed { sobject: String, fields: Vec<SObjectFieldInfo> },
    AnonApexOutput(String),
    AgentStep(AgentStepTelemetry),
    CommandFinished,
}

fn ide_state_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("state.json"))
}

pub fn load_ide_state() -> IdePersistedState {
    let Some(path) = ide_state_path() else {
        return IdePersistedState::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_ide_state(state: &IdePersistedState) {
    let Some(path) = ide_state_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = fs::write(path, json);
    }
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
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<RoutingConfigSummary>(&raw) {
                return Some(parsed);
            }
        }
    }
    if let Some(harness_dir) = find_sibling_harness_dir(workspace) {
        let p = harness_dir.join("model-routing.config.json");
        if let Ok(raw) = fs::read_to_string(p) {
            if let Ok(parsed) = serde_json::from_str::<RoutingConfigSummary>(&raw) {
                return Some(parsed);
            }
        }
    }
    None
}

pub fn start_file_watcher(workspace: PathBuf, tx: Sender<BridgeEvent>) -> Option<RecommendedWatcher> {
    let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        if let Ok(ev) = res {
            let ignore = ev.paths.iter().any(|p| {
                let s = p.to_string_lossy();
                s.contains("\\.git\\") || s.contains("\\.billes-ide\\") || s.contains("\\target\\") || s.contains("\\node_modules\\")
            });
            if !ignore {
                let _ = tx.send(BridgeEvent::FilesChanged);
            }
        }
    })
    .ok()?;
    watcher.watch(&workspace, RecursiveMode::Recursive).ok()?;
    Some(watcher)
}

pub fn spawn_sf_org_list(tx: Sender<BridgeEvent>) {
    thread::spawn(move || {
        let _ = tx.send(BridgeEvent::LogLine("[sf] Running: sf org list --json".to_string()));
        let output = Command::new("sf").args(["org", "list", "--json"]).output();
        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    let mut orgs = Vec::new();
                    for (key, default_type) in [
                        ("nonScratchOrgs", "Sandbox"),
                        ("scratchOrgs", "Scratch"),
                        ("sandboxes", "Sandbox"),
                    ] {
                        if let Some(arr) = json.pointer(&format!("/result/{key}")).and_then(|v| v.as_array()) {
                            for item in arr {
                                let alias = item.get("alias").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                let username = item.get("username").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                if alias.is_empty() && username.is_empty() {
                                    continue;
                                }
                                let is_dev_hub = item.get("isDevHub").and_then(|v| v.as_bool()).unwrap_or(false);
                                let org_type = if is_dev_hub {
                                    "Production".to_string()
                                } else {
                                    default_type.to_string()
                                };
                                orgs.push(SfOrgEntry {
                                    alias,
                                    username,
                                    org_type,
                                    is_dev_hub,
                                });
                            }
                        }
                    }
                    let count = orgs.len();
                    let _ = tx.send(BridgeEvent::OrgsLoaded(orgs));
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Discovered {count} authenticated org(s).")));
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Output: {stdout} {stderr}")));
                }
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Failed to launch `sf`: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_deploy(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    source_path: String,
    test_level: String,
    dry_run: bool,
) {
    thread::spawn(move || {
        let mut args = vec![
            "project".to_string(),
            "deploy".to_string(),
            "start".to_string(),
            "--source-dir".to_string(),
            if source_path.is_empty() { "force-app".to_string() } else { source_path },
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
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match Command::new("sf").args(&args).current_dir(&root).output() {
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
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Deploy error: {err}")));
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
        match Command::new("sf").args(&args).current_dir(&root).output() {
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
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Quick deploy error: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_retrieve(tx: Sender<BridgeEvent>, root: PathBuf, org: String, source_path: String) {
    thread::spawn(move || {
        let mut args = vec![
            "project".to_string(),
            "retrieve".to_string(),
            "start".to_string(),
            "--source-dir".to_string(),
            if source_path.is_empty() { "force-app".to_string() } else { source_path },
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match Command::new("sf").args(&args).current_dir(&root).output() {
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
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Retrieve error: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_soql_query(tx: Sender<BridgeEvent>, root: PathBuf, org: String, query: String) {
    thread::spawn(move || {
        let mut args = vec![
            "data".to_string(),
            "query".to_string(),
            "--query".to_string(),
            query.clone(),
            "--result-format".to_string(),
            "json".to_string(),
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] SOQL: {query}")));
        match Command::new("sf").args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    let total_size = json.pointer("/result/totalSize").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let records = json.pointer("/result/records").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                    let mut columns = Vec::new();
                    if let Some(first) = records.first().and_then(|r| r.as_object()) {
                        for k in first.keys() {
                            if k != "attributes" {
                                columns.push(k.clone());
                            }
                        }
                    }
                    let rows = records
                        .iter()
                        .take(100)
                        .map(|r| {
                            columns
                                .iter()
                                .map(|c| {
                                    r.get(c)
                                        .map(|v| match v {
                                            serde_json::Value::String(s) => s.clone(),
                                            serde_json::Value::Null => "null".to_string(),
                                            other => other.to_string(),
                                        })
                                        .unwrap_or_default()
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>();
                    let _ = tx.send(BridgeEvent::SoqlLoaded(SoqlResultData {
                        columns,
                        rows,
                        total_size,
                    }));
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] SOQL error: {stdout} {stderr}")));
                }
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] SOQL launch error: {err}")));
            }
        }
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
        match Command::new("sf").args(&args).current_dir(&root).output() {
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
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Describe error: {stdout} {stderr}")));
                }
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Describe launch error: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_anon_apex(tx: Sender<BridgeEvent>, root: PathBuf, org: String, apex_code: String) {
    thread::spawn(move || {
        let tmp_dir = root.join(".billes-ide");
        let _ = fs::create_dir_all(&tmp_dir);
        let tmp_file = tmp_dir.join("anon_exec.apex");
        if let Err(err) = fs::write(&tmp_file, &apex_code) {
            let _ = tx.send(BridgeEvent::AnonApexOutput(format!("Failed to write temp apex: {err}")));
            let _ = tx.send(BridgeEvent::CommandFinished);
            return;
        }
        let mut args = vec![
            "apex".to_string(),
            "run".to_string(),
            "--file".to_string(),
            tmp_file.to_string_lossy().to_string(),
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine("[sf] Executing Anonymous Apex...".to_string()));
        match Command::new("sf").args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let combined = format!("{stdout}\n{stderr}").trim().to_string();
                let _ = tx.send(BridgeEvent::AnonApexOutput(combined));
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::AnonApexOutput(format!("Failed to run `sf apex run`: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_sf_apex_tests(tx: Sender<BridgeEvent>, root: PathBuf, org: String) {
    thread::spawn(move || {
        let mut args = vec![
            "apex".to_string(),
            "run".to_string(),
            "test".to_string(),
            "--test-level".to_string(),
            "RunLocalTests".to_string(),
            "--code-coverage".to_string(),
            "--result-format".to_string(),
            "json".to_string(),
        ];
        if !org.is_empty() && org != "No Org" {
            args.push("--target-org".to_string());
            args.push(org);
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] sf {}", args.join(" "))));
        match Command::new("sf").args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    let tests = json
                        .pointer("/result/tests")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .map(|t| ApexTestResult {
                                    name: t.get("FullName").and_then(|v| v.as_str()).unwrap_or("Test").to_string(),
                                    outcome: t.get("Outcome").and_then(|v| v.as_str()).unwrap_or("Unknown").to_string(),
                                    duration_ms: t.get("RunTime").and_then(|v| v.as_u64()).unwrap_or(0),
                                    message: t.get("Message").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Loaded {} Apex test result(s).", tests.len())));
                    let _ = tx.send(BridgeEvent::ApexTestsLoaded(tests));
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Test output: {stdout} {stderr}")));
                }
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[sf] Test error: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

/// Runs native unit tests for Apex, Vitest/Jest, LWC Jest, or Cargo and emits structured results + coverage.
pub fn spawn_run_unit_tests(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    framework: TestFramework,
    target_filter: Option<String>,
) {
    thread::spawn(move || {
        match framework {
            TestFramework::Apex => {
                let mut args = vec![
                    "apex".to_string(),
                    "run".to_string(),
                    "test".to_string(),
                    "--code-coverage".to_string(),
                    "--result-format".to_string(),
                    "json".to_string(),
                ];
                if let Some(ref target) = target_filter {
                    args.push("--tests".to_string());
                    args.push(target.clone());
                } else {
                    args.push("--test-level".to_string());
                    args.push("RunLocalTests".to_string());
                }
                if !org.is_empty() && org != "No Org" {
                    args.push("--target-org".to_string());
                    args.push(org);
                }
                let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] sf {}", args.join(" "))));
                match Command::new("sf").args(&args).current_dir(&root).output() {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                            let results = json
                                .pointer("/result/tests")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .map(|t| {
                                            let full_name = t.get("FullName").and_then(|v| v.as_str()).unwrap_or("Test");
                                            let (suite_name, method_name) = full_name
                                                .split_once('.')
                                                .map(|(c, m)| (c.to_string(), m.to_string()))
                                                .unwrap_or_else(|| ("ApexTest".to_string(), full_name.to_string()));
                                            let outcome = t.get("Outcome").and_then(|v| v.as_str()).unwrap_or("Fail");
                                            TestCaseNode {
                                                id: full_name.to_string(),
                                                name: method_name,
                                                suite_name,
                                                rel_path: String::new(),
                                                line: 1,
                                                framework: TestFramework::Apex,
                                                status: if outcome.eq_ignore_ascii_case("Pass") {
                                                    TestStatus::Passed
                                                } else if outcome.eq_ignore_ascii_case("Skip") {
                                                    TestStatus::Skipped
                                                } else {
                                                    TestStatus::Failed
                                                },
                                                duration_ms: t.get("RunTime").and_then(|v| v.as_u64()).unwrap_or(0),
                                                message: t.get("Message").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                                stack_trace: t.get("StackTrace").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                            }
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();

                            let coverage = json
                                .pointer("/result/coverage/coverage")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|c| {
                                            let name = c.get("name").and_then(|v| v.as_str())?.to_string();
                                            let covered = c.get("numLinesCovered").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                            let uncovered = c.get("numLinesUncovered").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                            let total = covered + uncovered;
                                            let percent = if total > 0 { (covered as f32 / total as f32) * 100.0 } else { 100.0 };
                                            Some(CoverageEntry {
                                                name,
                                                covered_lines: covered,
                                                uncovered_lines: uncovered,
                                                percent,
                                            })
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();

                            let _ = tx.send(BridgeEvent::LogLine(format!(
                                "[test-suite] Apex: {} test(s), {} coverage entries.",
                                results.len(),
                                coverage.len()
                            )));
                            let _ = tx.send(BridgeEvent::TestSuiteUpdated {
                                framework: TestFramework::Apex,
                                results,
                                coverage,
                            });
                        } else {
                            let stderr = String::from_utf8_lossy(&out.stderr);
                            let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] Apex output: {stdout} {stderr}")));
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] sf error: {err}")));
                    }
                }
            }
            TestFramework::VitestJest | TestFramework::LwcJest => {
                let is_lwc = framework == TestFramework::LwcJest;
                let cmd_str = if is_lwc {
                    match &target_filter {
                        Some(f) => format!("npx sfdx-lwc-jest --json -- \"{f}\""),
                        None => "npx sfdx-lwc-jest --json".to_string(),
                    }
                } else {
                    match &target_filter {
                        Some(f) => format!("npx vitest run --reporter=json \"{f}\""),
                        None => "npx vitest run --reporter=json".to_string(),
                    }
                };
                let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] {cmd_str}")));
                let output = if cfg!(windows) {
                    Command::new("cmd").args(["/C", &cmd_str]).current_dir(&root).output()
                } else {
                    Command::new("sh").args(["-c", &cmd_str]).current_dir(&root).output()
                };
                match output {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        let stderr = String::from_utf8_lossy(&out.stderr);
                        let results = parse_vitest_jest_json(&stdout, framework);
                        if results.is_empty() {
                            let _ = tx.send(BridgeEvent::LogLine(format!(
                                "[test-suite] Runner finished (exit {:?}): {}",
                                out.status.code(),
                                if stderr.trim().is_empty() { stdout.chars().take(400).collect::<String>() } else { stderr.chars().take(400).collect::<String>() }
                            )));
                        } else {
                            let _ = tx.send(BridgeEvent::LogLine(format!(
                                "[test-suite] Parsed {} JS/TS test result(s).",
                                results.len()
                            )));
                            let _ = tx.send(BridgeEvent::TestSuiteUpdated {
                                framework,
                                results,
                                coverage: Vec::new(),
                            });
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] JS test error: {err}")));
                    }
                }
            }
            TestFramework::Cargo => {
                let mut args = vec!["test".to_string()];
                if let Some(ref filter) = target_filter {
                    args.push(filter.clone());
                }
                let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] cargo {}", args.join(" "))));
                match Command::new("cargo").args(&args).current_dir(&root).output() {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        let mut results = Vec::new();
                        for line in stdout.lines() {
                            let trimmed = line.trim();
                            if let Some(rest) = trimmed.strip_prefix("test ") {
                                if let Some((name, status_str)) = rest.rsplit_once(" ... ") {
                                    let status = if status_str.trim() == "ok" {
                                        TestStatus::Passed
                                    } else if status_str.trim() == "ignored" {
                                        TestStatus::Skipped
                                    } else {
                                        TestStatus::Failed
                                    };
                                    let short_name = name.rsplit("::").next().unwrap_or(name).to_string();
                                    results.push(TestCaseNode {
                                        id: name.to_string(),
                                        name: short_name,
                                        suite_name: name.split("::").next().unwrap_or("rust").to_string(),
                                        rel_path: String::new(),
                                        line: 1,
                                        framework: TestFramework::Cargo,
                                        status,
                                        duration_ms: 0,
                                        message: if status == TestStatus::Failed {
                                            "Cargo test failed (see Terminal output)".to_string()
                                        } else {
                                            String::new()
                                        },
                                        stack_trace: String::new(),
                                    });
                                }
                            }
                        }
                        let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] Cargo: {} test(s).", results.len())));
                        let _ = tx.send(BridgeEvent::TestSuiteUpdated {
                            framework: TestFramework::Cargo,
                            results,
                            coverage: Vec::new(),
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] cargo error: {err}")));
                    }
                }
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

fn parse_vitest_jest_json(stdout: &str, framework: TestFramework) -> Vec<TestCaseNode> {
    let json_start = match stdout.find('{') {
        Some(idx) => &stdout[idx..],
        None => return Vec::new(),
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_start) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    if let Some(suite_arr) = val.get("testResults").and_then(|v| v.as_array()) {
        for suite in suite_arr {
            let file_name = suite.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(assertions) = suite.get("assertionResults").and_then(|v| v.as_array()) {
                for a in assertions {
                    let title = a.get("title").and_then(|v| v.as_str()).unwrap_or("test");
                    let status_s = a.get("status").and_then(|v| v.as_str()).unwrap_or("pending");
                    let status = match status_s {
                        "passed" => TestStatus::Passed,
                        "failed" => TestStatus::Failed,
                        "pending" | "skipped" | "todo" => TestStatus::Skipped,
                        _ => TestStatus::Pending,
                    };
                    let duration_ms = a.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
                    let msgs = a
                        .get("failureMessages")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|m| m.as_str())
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default();
                    results.push(TestCaseNode {
                        id: format!("{file_name}::{title}"),
                        name: title.to_string(),
                        suite_name: Path::new(file_name)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(file_name)
                            .to_string(),
                        rel_path: file_name.to_string(),
                        line: 1,
                        framework,
                        status,
                        duration_ms,
                        message: msgs.lines().next().unwrap_or("").to_string(),
                        stack_trace: msgs,
                    });
                }
            }
        }
    }
    results
}

pub fn spawn_harness_run(
    tx: Sender<BridgeEvent>,
    workspace: PathBuf,
    prompt: String,
    flow: String,
    profile_name: String,
    profile: Option<RoutingProfileSummary>,
    live_mode: bool,
) {
    thread::spawn(move || {
        if live_mode {
            if let Some(harness_dir) = find_sibling_harness_dir(&workspace) {
                let cli_js = harness_dir.join("dist").join("cli.js");
                let flow_arg = match flow.as_str() {
                    "System Design" => "system-design",
                    "Build on the Go" => "build-on-the-go",
                    _ => "sdd",
                };
                let _ = tx.send(BridgeEvent::LogLine(format!(
                    "[harness] Launching live CLI: node {} --flow {flow_arg} (profile={profile_name})",
                    cli_js.display()
                )));
                match Command::new("node")
                    .arg(&cli_js)
                    .args(["--flow", flow_arg, "--prompt", prompt.trim()])
                    .env("BILLES_ROUTING_PROFILE", &profile_name)
                    .current_dir(&workspace)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                {
                    Ok(mut child) => {
                        if let Some(stdout) = child.stdout.take() {
                            let reader = BufReader::new(stdout);
                            for line in reader.lines().map_while(Result::ok) {
                                let _ = tx.send(BridgeEvent::LogLine(format!("[harness] {line}")));
                            }
                        }
                        let _ = child.wait();
                        let _ = tx.send(BridgeEvent::GitRefreshed);
                        let _ = tx.send(BridgeEvent::CommandFinished);
                        return;
                    }
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[harness] Failed to start node CLI: {err}")));
                    }
                }
            }
        }

        // Deterministic dry-run / routing preview
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[agent] Dry-run {flow} pipeline (profile: {profile_name}) for: {}",
            prompt.trim()
        )));

        let roles = ["planner", "architect", "developer", "tester", "reviewer"];
        for (idx, role) in roles.iter().enumerate() {
            let model = profile
                .as_ref()
                .and_then(|p| p.role_defaults.get(*role).cloned())
                .or_else(|| profile.as_ref().map(|p| p.global_default.clone()))
                .unwrap_or_else(|| "fusion".to_string());
            let rule = if profile
                .as_ref()
                .is_some_and(|p| p.role_defaults.contains_key(*role))
            {
                format!("role_default:{role}")
            } else {
                "global_default".to_string()
            };

            let _ = tx.send(BridgeEvent::AgentStep(AgentStepTelemetry {
                role: (*role).to_string(),
                status: "running".to_string(),
                model: model.clone(),
                rule: rule.clone(),
                tokens: 0,
            }));
            thread::sleep(std::time::Duration::from_millis(180));
            let tokens = 1_200 + (idx as u64) * 850;
            let _ = tx.send(BridgeEvent::AgentStep(AgentStepTelemetry {
                role: (*role).to_string(),
                status: "done".to_string(),
                model,
                rule,
                tokens,
            }));
        }

        let _ = tx.send(BridgeEvent::LogLine(
            "[agent] Routing dry-run complete. Enable 'Live CLI' toggle to execute against `SF agent harness`.".to_string(),
        ));
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_pick_workspace_folder(tx: Sender<BridgeEvent>, initial_dir: PathBuf) {
    thread::spawn(move || {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select Workspace Folder for Bille''s IDE'; $d.SelectedPath = '{}'; if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.SelectedPath }}",
            initial_dir.to_string_lossy().replace('\'', "''")
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .output();
        match out {
            Ok(res) => {
                let picked = String::from_utf8_lossy(&res.stdout).trim().to_string();
                if !picked.is_empty() {
                    let _ = tx.send(BridgeEvent::WorkspacePicked(PathBuf::from(picked)));
                }
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[ide] Folder picker error: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_command(tx: Sender<BridgeEvent>, root: PathBuf, args: Vec<String>) {
    thread::spawn(move || {
        let _ = tx.send(BridgeEvent::LogLine(format!("[git] git {}", args.join(" "))));
        match Command::new("git").args(&args).current_dir(&root).output() {
            Ok(res) => {
                let out = String::from_utf8_lossy(&res.stdout).trim().to_string();
                let err = String::from_utf8_lossy(&res.stderr).trim().to_string();
                if !out.is_empty() {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[git] {out}")));
                }
                if !err.is_empty() {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[git] {err}")));
                }
                let _ = tx.send(BridgeEvent::GitRefreshed);
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[git] Failed: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_diff(tx: Sender<BridgeEvent>, root: PathBuf, rel_path: String, staged: bool) {
    thread::spawn(move || {
        let mut args = vec!["diff"];
        if staged {
            args.push("--cached");
        }
        args.push("--");
        args.push(&rel_path);
        let diff = match Command::new("git").args(&args).current_dir(&root).output() {
            Ok(res) => {
                let txt = String::from_utf8_lossy(&res.stdout).to_string();
                if txt.trim().is_empty() {
                    format!("(No line diff for {rel_path} — file may be untracked/new)")
                } else {
                    txt
                }
            }
            Err(err) => format!("Failed to run git diff: {err}"),
        };
        let _ = tx.send(BridgeEvent::DiffLoaded { path: rel_path, diff });
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}
