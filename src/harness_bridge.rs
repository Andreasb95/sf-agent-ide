use crate::search::ProjectSearchMatch;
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
pub enum BridgeEvent {
    LogLine(String),
    OrgsLoaded(Vec<String>),
    WorkspacePicked(PathBuf),
    GitRefreshed,
    FilesChanged,
    DiffLoaded { path: String, diff: String },
    SearchResults(Vec<ProjectSearchMatch>),
    ApexTestsLoaded(Vec<ApexTestResult>),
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
                    for key in ["nonScratchOrgs", "scratchOrgs", "sandboxes"] {
                        if let Some(arr) = json.pointer(&format!("/result/{key}")).and_then(|v| v.as_array()) {
                            for item in arr {
                                if let Some(alias) = item
                                    .get("alias")
                                    .and_then(|v| v.as_str())
                                    .or_else(|| item.get("username").and_then(|v| v.as_str()))
                                {
                                    orgs.push(alias.to_string());
                                }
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

pub fn spawn_sf_deploy(tx: Sender<BridgeEvent>, root: PathBuf, org: String, dry_run: bool) {
    thread::spawn(move || {
        let mut args = vec![
            "project".to_string(),
            "deploy".to_string(),
            "start".to_string(),
            "--source-dir".to_string(),
            "force-app".to_string(),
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
                let stderr = String::from_utf8_lossy(&out.stderr);
                for line in stdout.lines().chain(stderr.lines()).take(30) {
                    if !line.trim().is_empty() {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[sf] {line}")));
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
