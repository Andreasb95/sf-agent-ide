use super::events::BridgeEvent;
use super::sf_cli::sf_command;
use crate::test_suite::{CoverageEntry, TestCaseNode, TestFramework, TestStatus};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;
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
                match sf_command().args(&args).current_dir(&root).output() {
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

