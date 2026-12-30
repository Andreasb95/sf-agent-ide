use super::events::BridgeEvent;
use super::sf_cli::sf_command;
use crate::test_suite::{
    ApexTestLevel, ClassLineCoverage, CoverageEntry, OrgSyncStatus, TestCaseNode, TestFramework,
    TestStatus,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone)]
pub struct TestRunOptions {
    pub test_level: ApexTestLevel,
    pub code_coverage: bool,
    pub synchronous: bool,
    pub cancel_flag: Arc<AtomicBool>,
}

impl Default for TestRunOptions {
    fn default() -> Self {
        Self {
            test_level: ApexTestLevel::RunLocalTests,
            code_coverage: true,
            synchronous: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn wait_child_cancellable(
    mut child: Child,
    cancel_flag: &AtomicBool,
) -> Result<Option<std::process::Output>, String> {
    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().map(Some).map_err(|e| e.to_string()),
            Ok(None) => thread::sleep(Duration::from_millis(120)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub fn spawn_run_unit_tests(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    framework: TestFramework,
    target_filter: Option<String>,
) {
    spawn_run_unit_tests_with_options(
        tx,
        root,
        org,
        framework,
        target_filter,
        TestRunOptions::default(),
    );
}

pub fn spawn_run_unit_tests_with_options(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    framework: TestFramework,
    target_filter: Option<String>,
    opts: TestRunOptions,
) {
    thread::spawn(move || {
        let target_label = target_filter
            .clone()
            .unwrap_or_else(|| format!("All ({})", framework.label()));
        let _ = tx.send(BridgeEvent::TestRunProgress {
            phase: "Queued".to_string(),
            target: target_label.clone(),
            active: true,
        });

        match framework {
            TestFramework::Apex => {
                let mut args = vec![
                    "apex".to_string(),
                    "run".to_string(),
                    "test".to_string(),
                    "--result-format".to_string(),
                    "json".to_string(),
                ];
                if opts.code_coverage {
                    args.push("--code-coverage".to_string());
                }
                if opts.synchronous && target_filter.is_some() {
                    args.push("--synchronous".to_string());
                } else {
                    args.push("--wait".to_string());
                    args.push("10".to_string());
                }
                if let Some(ref target) = target_filter {
                    let targets: Vec<&str> = target.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    if targets.len() > 1 {
                        args.push("--tests".to_string());
                        args.push(targets.join(","));
                    } else {
                        args.push("--tests".to_string());
                        args.push(target.clone());
                    }
                } else {
                    args.push("--test-level".to_string());
                    args.push(opts.test_level.cli_value().to_string());
                }
                if !org.is_empty() && org != "No Org" {
                    args.push("--target-org".to_string());
                    args.push(org);
                }
                let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] sf {}", args.join(" "))));
                let _ = tx.send(BridgeEvent::TestRunProgress {
                    phase: "Running".to_string(),
                    target: target_label.clone(),
                    active: true,
                });

                let spawn_res = sf_command()
                    .args(&args)
                    .current_dir(&root)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn();

                match spawn_res {
                    Ok(child) => match wait_child_cancellable(child, &opts.cancel_flag) {
                        Ok(None) => {
                            let _ = tx.send(BridgeEvent::LogLine("[test-suite] Test run cancelled by user.".to_string()));
                            let _ = tx.send(BridgeEvent::TestRunProgress {
                                phase: "Cancelled".to_string(),
                                target: target_label,
                                active: false,
                            });
                            return;
                        }
                        Ok(Some(out)) => {
                            let stdout = String::from_utf8_lossy(&out.stdout);
                            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                                let results = json
                                    .pointer("/result/tests")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| {
                                        arr.iter()
                                            .map(|t| {
                                                let full_name = t
                                                    .get("FullName")
                                                    .or_else(|| t.get("fullName"))
                                                    .and_then(|v| v.as_str())
                                                    .unwrap_or("");
                                                let (suite_name, method_name) = if let Some((c, m)) = full_name.rsplit_once('.') {
                                                    (c.rsplit('.').next().unwrap_or(c).to_string(), m.to_string())
                                                } else {
                                                    let cls = t
                                                        .pointer("/ApexClass/Name")
                                                        .or_else(|| t.pointer("/apexClass/name"))
                                                        .and_then(|v| v.as_str())
                                                        .unwrap_or("ApexTest")
                                                        .to_string();
                                                    let mth = t
                                                        .get("MethodName")
                                                        .or_else(|| t.get("methodName"))
                                                        .and_then(|v| v.as_str())
                                                        .unwrap_or(if full_name.is_empty() { "Test" } else { full_name })
                                                        .to_string();
                                                    (cls, mth)
                                                };
                                                let id = if full_name.is_empty() {
                                                    format!("{suite_name}.{method_name}")
                                                } else {
                                                    full_name.to_string()
                                                };
                                                let outcome = t
                                                    .get("Outcome")
                                                    .or_else(|| t.get("outcome"))
                                                    .and_then(|v| v.as_str())
                                                    .unwrap_or("Fail");
                                                TestCaseNode {
                                                    id,
                                                    name: method_name,
                                                    suite_name,
                                                    rel_path: String::new(),
                                                    line: 1,
                                                    framework: TestFramework::Apex,
                                                    status: if outcome.eq_ignore_ascii_case("Pass")
                                                        || outcome.eq_ignore_ascii_case("Passed")
                                                    {
                                                        TestStatus::Passed
                                                    } else if outcome.eq_ignore_ascii_case("Skip")
                                                        || outcome.eq_ignore_ascii_case("Skipped")
                                                    {
                                                        TestStatus::Skipped
                                                    } else {
                                                        TestStatus::Failed
                                                    },
                                                    duration_ms: t
                                                        .get("RunTime")
                                                        .or_else(|| t.get("runTime"))
                                                        .and_then(|v| v.as_u64())
                                                        .unwrap_or(0),
                                                    message: t
                                                        .get("Message")
                                                        .or_else(|| t.get("message"))
                                                        .and_then(|v| v.as_str())
                                                        .unwrap_or("")
                                                        .to_string(),
                                                    stack_trace: t
                                                        .get("StackTrace")
                                                        .or_else(|| t.get("stackTrace"))
                                                        .and_then(|v| v.as_str())
                                                        .unwrap_or("")
                                                        .to_string(),
                                                }
                                            })
                                            .collect::<Vec<_>>()
                                    })
                                    .unwrap_or_default();

                                if results.is_empty() && !out.status.success() {
                                    let err_msg = json
                                        .get("message")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("Apex test run failed (see Output/Logs)")
                                        .to_string();
                                    let _ = tx.send(BridgeEvent::SfError {
                                        title: format!("Test Run Failed — {target_label}"),
                                        message: err_msg,
                                    });
                                }

                                let mut line_cov_map: HashMap<String, ClassLineCoverage> = HashMap::new();
                                let coverage = json
                                    .pointer("/result/coverage/coverage")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| {
                                        arr.iter()
                                            .filter_map(|c| {
                                                let name = c.get("name").and_then(|v| v.as_str())?.to_string();
                                                let covered = c.get("numLinesCovered").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                                let uncovered = c.get("numLinesUncovered").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                                if let Some(lines_obj) = c.get("lines").and_then(|v| v.as_object()) {
                                                    let mut clc = ClassLineCoverage::default();
                                                    for (ln_str, hits) in lines_obj {
                                                        if let Ok(ln) = ln_str.parse::<usize>() {
                                                            if hits.as_u64().unwrap_or(0) > 0 {
                                                                clc.covered.insert(ln);
                                                            } else {
                                                                clc.uncovered.insert(ln);
                                                            }
                                                        }
                                                    }
                                                    line_cov_map.insert(name.clone(), clc);
                                                }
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

                                if !line_cov_map.is_empty() {
                                    let _ = tx.send(BridgeEvent::ApexLineCoverageLoaded(line_cov_map));
                                }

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
                                let msg = format!("{stdout} {stderr}").trim().to_string();
                                let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] Apex output: {msg}")));
                                let _ = tx.send(BridgeEvent::SfError {
                                    title: format!("Test Run Failed — {target_label}"),
                                    message: if msg.is_empty() {
                                        format!("sf exited with status {:?}", out.status.code())
                                    } else {
                                        msg.chars().take(400).collect()
                                    },
                                });
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] sf error: {err}")));
                        }
                    },
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] sf spawn error: {err}")));
                    }
                }
                let _ = tx.send(BridgeEvent::TestRunProgress {
                    phase: "Done".to_string(),
                    target: target_label.clone(),
                    active: false,
                });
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
                let extra_env = match crate::secrets::resolve_script_env(&root, &cmd_str) {
                    Ok(env) => env,
                    Err(err) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!(
                            "[test-suite] 1Password secret warning: {err}"
                        )));
                        std::collections::HashMap::new()
                    }
                };
                let output = if cfg!(windows) {
                    Command::new("cmd")
                        .args(["/C", &cmd_str])
                        .current_dir(&root)
                        .envs(&extra_env)
                        .output()
                } else {
                    Command::new("sh")
                        .args(["-c", &cmd_str])
                        .current_dir(&root)
                        .envs(&extra_env)
                        .output()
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
                            if let Some(rest) = trimmed.strip_prefix("test ")
                                && let Some((name, status_str)) = rest.rsplit_once(" ... ") {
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
        let _ = tx.send(BridgeEvent::TestRunProgress {
            phase: "Done".to_string(),
            target: target_label,
            active: false,
        });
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

pub fn spawn_check_org_test_sync(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    org: String,
    class_names: Vec<String>,
) {
    thread::spawn(move || {
        if org.is_empty() || org == "No Org" || class_names.is_empty() {
            return;
        }
        let in_list = class_names
            .iter()
            .take(100)
            .map(|c| format!("'{}'", c.replace('\'', "")))
            .collect::<Vec<_>>()
            .join(",");
        let soql = format!("SELECT Name FROM ApexClass WHERE Name IN ({in_list})");
        let args = vec![
            "data".to_string(),
            "query".to_string(),
            "--use-tooling-api".to_string(),
            "--query".to_string(),
            soql,
            "--target-org".to_string(),
            org,
            "--json".to_string(),
        ];
        match sf_command().args(&args).current_dir(&root).output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let mut org_names = HashSet::new();
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout)
                    && let Some(recs) = json.pointer("/result/records").and_then(|v| v.as_array())
                {
                    for r in recs {
                        if let Some(n) = r.get("Name").and_then(|v| v.as_str()) {
                            org_names.insert(n.to_ascii_lowercase());
                        }
                    }
                }
                let mut status_map = HashMap::new();
                for cls in class_names {
                    let status = if org_names.contains(&cls.to_ascii_lowercase()) {
                        OrgSyncStatus::Synced
                    } else {
                        OrgSyncStatus::LocalOnly
                    };
                    status_map.insert(cls, status);
                }
                let _ = tx.send(BridgeEvent::OrgTestSyncChecked(status_map));
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[test-suite] Org sync check failed: {err}")));
            }
        }
    });
}

