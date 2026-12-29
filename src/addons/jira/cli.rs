use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JiraCliStatus {
    pub installed: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JiraStory {
    pub key: String,
    pub summary: String,
    pub status: String,
    pub priority: String,
    pub assignee: String,
    pub issue_type: String,
    pub description: String,
    pub acceptance_criteria: Option<String>,
    pub labels: Vec<String>,
}

fn configure_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

pub fn resolve_jira_program() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for name in ["jira.exe", "jira.cmd", "jira.bat"] {
                    let cand = dir.join(name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        let mut fallbacks = vec![
            PathBuf::from(r"C:\Program Files\jira\jira.exe"),
            PathBuf::from(r"C:\ProgramData\chocolatey\bin\jira.exe"),
        ];
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let p = PathBuf::from(profile);
            fallbacks.push(p.join("scoop").join("shims").join("jira.exe"));
            fallbacks.push(p.join("go").join("bin").join("jira.exe"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            fallbacks.push(
                PathBuf::from(local)
                    .join("Programs")
                    .join("jira")
                    .join("jira.exe"),
            );
        }
        fallbacks.into_iter().find(|p| p.is_file())
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let cand = dir.join("jira");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        for cand in [
            "/usr/local/bin/jira",
            "/opt/homebrew/bin/jira",
            "/usr/bin/jira",
        ] {
            let p = PathBuf::from(cand);
            if p.is_file() {
                return Some(p);
            }
        }
        None
    }
}

pub fn detect_jira_cli() -> JiraCliStatus {
    let Some(program) = resolve_jira_program() else {
        return JiraCliStatus {
            installed: false,
            binary_path: None,
            version: None,
            detail: "jira CLI not found in PATH. Install jira-cli (ankitpokhrel/jira-cli) and run `jira init`.".to_string(),
        };
    };

    let path_str = program.to_string_lossy().to_string();
    let mut cmd = Command::new(&program);
    cmd.arg("version");
    configure_command(&mut cmd);

    match cmd.output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if out.status.success() {
                let first_line = stdout
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim().to_string())
                    .unwrap_or_else(|| "detected".to_string());
                JiraCliStatus {
                    installed: true,
                    binary_path: Some(path_str),
                    version: Some(first_line.clone()),
                    detail: format!("jira CLI ready ({first_line})"),
                }
            } else {
                // Fallback: try `--version`
                let mut cmd2 = Command::new(&program);
                cmd2.arg("--version");
                configure_command(&mut cmd2);
                if let Ok(out2) = cmd2.output() {
                    if out2.status.success() {
                        let v = String::from_utf8_lossy(&out2.stdout)
                            .lines()
                            .next()
                            .unwrap_or("detected")
                            .trim()
                            .to_string();
                        return JiraCliStatus {
                            installed: true,
                            binary_path: Some(path_str),
                            version: Some(v.clone()),
                            detail: format!("jira CLI ready ({v})"),
                        };
                    }
                }
                let msg = if !stderr.is_empty() { stderr } else { stdout };
                JiraCliStatus {
                    installed: true,
                    binary_path: Some(path_str),
                    version: None,
                    detail: if msg.is_empty() {
                        "jira CLI found".to_string()
                    } else {
                        msg
                    },
                }
            }
        }
        Err(err) => JiraCliStatus {
            installed: false,
            binary_path: Some(path_str),
            version: None,
            detail: format!("Failed to execute jira CLI: {err}"),
        },
    }
}

pub fn fetch_jira_stories(project: Option<&str>, jql: Option<&str>) -> Result<Vec<JiraStory>, String> {
    fetch_jira_stories_with_workspace(None, project, jql)
}

pub fn fetch_jira_stories_with_workspace(
    workspace_root: Option<&Path>,
    project: Option<&str>,
    jql: Option<&str>,
) -> Result<Vec<JiraStory>, String> {
    let program = resolve_jira_program().ok_or_else(|| {
        "jira CLI is not installed or not in PATH. Install jira-cli or use 'Load Demo Stories'."
            .to_string()
    })?;

    let extra_env = match workspace_root {
        Some(ws) => crate::secrets::resolve_addon_env(
            ws,
            super::ADDON_JIRA_CLI,
            &HashMap::new(),
            &HashMap::new(),
        )?,
        None => HashMap::new(),
    };

    let mut base_args: Vec<String> = vec![
        "issue".to_string(),
        "list".to_string(),
        "--type".to_string(),
        "Story".to_string(),
    ];
    if let Some(proj) = project.map(str::trim).filter(|s| !s.is_empty()) {
        base_args.push("-p".to_string());
        base_args.push(proj.to_string());
    }
    if let Some(q) = jql.map(str::trim).filter(|s| !s.is_empty()) {
        base_args.push("-q".to_string());
        base_args.push(q.to_string());
    }

    // 1. Try `--raw` (JSON output in ankitpokhrel/jira-cli)
    let mut cmd_raw = Command::new(&program);
    cmd_raw.args(&base_args).arg("--raw");
    cmd_raw.envs(&extra_env);
    configure_command(&mut cmd_raw);

    if let Ok(out) = cmd_raw.output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Ok(stories) = parse_jira_issues_json(&text) {
                return Ok(stories);
            }
        }
    }

    // 2. Fallback to `--plain --columns ... --no-headers`
    let mut cmd_plain = Command::new(&program);
    cmd_plain.args(&base_args).args([
        "--plain",
        "--columns",
        "KEY,TYPE,STATUS,PRIORITY,ASSIGNEE,SUMMARY",
        "--no-headers",
    ]);
    cmd_plain.envs(&extra_env);
    configure_command(&mut cmd_plain);

    let out = cmd_plain
        .output()
        .map_err(|e| format!("Failed to run jira CLI: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Err(if !err.is_empty() {
            err
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("jira CLI exited with status {}", out.status)
        });
    }

    let text = String::from_utf8_lossy(&out.stdout);
    Ok(parse_jira_issues_plain(&text))
}

pub fn fetch_jira_story_detail(key: &str) -> Result<JiraStory, String> {
    fetch_jira_story_detail_with_workspace(None, key)
}

pub fn fetch_jira_story_detail_with_workspace(
    workspace_root: Option<&Path>,
    key: &str,
) -> Result<JiraStory, String> {
    let program = resolve_jira_program()
        .ok_or_else(|| "jira CLI is not installed or not in PATH.".to_string())?;

    let extra_env = match workspace_root {
        Some(ws) => crate::secrets::resolve_addon_env(
            ws,
            super::ADDON_JIRA_CLI,
            &HashMap::new(),
            &HashMap::new(),
        )?,
        None => HashMap::new(),
    };

    let mut cmd_raw = Command::new(&program);
    cmd_raw.args(["issue", "view", key, "--raw"]);
    cmd_raw.envs(&extra_env);
    configure_command(&mut cmd_raw);

    if let Ok(out) = cmd_raw.output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if let Some(story) = parse_single_issue_value(&val) {
                    return Ok(story);
                }
            }
        }
    }

    let mut cmd_plain = Command::new(&program);
    cmd_plain.args(["issue", "view", key, "--plain"]);
    cmd_plain.envs(&extra_env);
    configure_command(&mut cmd_plain);

    let out = cmd_plain
        .output()
        .map_err(|e| format!("Failed to run jira issue view: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("jira issue view {key} failed")
        } else {
            err
        });
    }

    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(JiraStory {
        key: key.to_string(),
        summary: text.lines().next().unwrap_or(key).trim().to_string(),
        status: String::new(),
        priority: String::new(),
        assignee: String::new(),
        issue_type: "Story".to_string(),
        description: text,
        acceptance_criteria: None,
        labels: Vec::new(),
    })
}

pub fn parse_jira_issues_json(raw: &str) -> Result<Vec<JiraStory>, String> {
    let val: Value = serde_json::from_str(raw.trim()).map_err(|e| format!("Invalid JSON: {e}"))?;
    let arr = if let Some(items) = val.as_array() {
        items
    } else if let Some(items) = val.get("issues").and_then(|v| v.as_array()) {
        items
    } else {
        return Err("Expected JSON array or { issues: [...] }".to_string());
    };

    Ok(arr.iter().filter_map(parse_single_issue_value).collect())
}

fn parse_single_issue_value(val: &Value) -> Option<JiraStory> {
    let key = val
        .get("key")
        .and_then(|v| v.as_str())
        .map(str::to_string)?;
    let fields = val.get("fields").unwrap_or(val);

    let summary = fields
        .get("summary")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let status = fields
        .get("status")
        .and_then(|v| v.get("name").or(Some(v)))
        .and_then(|v| v.as_str())
        .unwrap_or("Unknown")
        .to_string();
    let priority = fields
        .get("priority")
        .and_then(|v| v.get("name").or(Some(v)))
        .and_then(|v| v.as_str())
        .unwrap_or("Medium")
        .to_string();
    let assignee = fields
        .get("assignee")
        .and_then(|v| {
            v.get("displayName")
                .or_else(|| v.get("name"))
                .or(Some(v))
        })
        .and_then(|v| v.as_str())
        .unwrap_or("Unassigned")
        .to_string();
    let issue_type = fields
        .get("issuetype")
        .or_else(|| fields.get("type"))
        .and_then(|v| v.get("name").or(Some(v)))
        .and_then(|v| v.as_str())
        .unwrap_or("Story")
        .to_string();
    let description = fields
        .get("description")
        .map(extract_text_from_jira_field)
        .unwrap_or_default();
    let labels = fields
        .get("labels")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    let (clean_desc, ac) = split_acceptance_criteria(&description);

    Some(JiraStory {
        key,
        summary,
        status,
        priority,
        assignee,
        issue_type,
        description: clean_desc,
        acceptance_criteria: ac,
        labels,
    })
}

fn extract_text_from_jira_field(val: &Value) -> String {
    match val {
        Value::String(s) => s.trim().to_string(),
        Value::Object(map) => {
            // Atlassian Document Format (ADF)
            if let Some(content) = map.get("content").and_then(|v| v.as_array()) {
                let mut parts = Vec::new();
                for node in content {
                    let t = extract_text_from_jira_field(node);
                    if !t.is_empty() {
                        parts.push(t);
                    }
                }
                let node_type = map.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if node_type == "paragraph" || node_type == "heading" || node_type == "listItem" {
                    parts.join("")
                } else {
                    parts.join("\n")
                }
            } else if let Some(text) = map.get("text").and_then(|v| v.as_str()) {
                text.to_string()
            } else {
                String::new()
            }
        }
        Value::Array(arr) => arr
            .iter()
            .map(extract_text_from_jira_field)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn split_acceptance_criteria(desc: &str) -> (String, Option<String>) {
    let lower = desc.to_lowercase();
    for marker in ["acceptance criteria:", "acceptance criteria", "## acceptance criteria"] {
        if let Some(idx) = lower.find(marker) {
            let before = desc[..idx].trim().to_string();
            let after = desc[idx + marker.len()..].trim().to_string();
            if !after.is_empty() {
                return (before, Some(after));
            }
        }
    }
    (desc.trim().to_string(), None)
}

pub fn parse_jira_issues_plain(raw: &str) -> Vec<JiraStory> {
    let mut stories = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
        if cols.len() >= 6 {
            stories.push(JiraStory {
                key: cols[0].to_string(),
                issue_type: cols[1].to_string(),
                status: cols[2].to_string(),
                priority: cols[3].to_string(),
                assignee: if cols[4].is_empty() {
                    "Unassigned".to_string()
                } else {
                    cols[4].to_string()
                },
                summary: cols[5..].join(" "),
                description: String::new(),
                acceptance_criteria: None,
                labels: Vec::new(),
            });
        } else {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if let Some(first) = parts.first() {
                if first.contains('-') {
                    stories.push(JiraStory {
                        key: (*first).to_string(),
                        issue_type: "Story".to_string(),
                        status: "Open".to_string(),
                        priority: "Medium".to_string(),
                        assignee: "Unassigned".to_string(),
                        summary: parts[1..].join(" "),
                        description: String::new(),
                        acceptance_criteria: None,
                        labels: Vec::new(),
                    });
                }
            }
        }
    }
    stories
}

pub fn build_spec_markdown(story: &JiraStory) -> String {
    let labels = if story.labels.is_empty() {
        "none".to_string()
    } else {
        story.labels.join(", ")
    };
    let description = if story.description.trim().is_empty() {
        format!("Implement user story **{}**: {}", story.key, story.summary)
    } else {
        story.description.trim().to_string()
    };
    let ac = story
        .acceptance_criteria
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            format!(
                "- [ ] Core behavior for {} is implemented and verified\n- [ ] Unit tests cover happy path and edge cases\n- [ ] No regressions in existing suite",
                story.key
            )
        });

    format!(
        "# Spec: {key} — {summary}\n\n\
        | Field | Value |\n\
        | --- | --- |\n\
        | **Jira Key** | `{key}` |\n\
        | **Type** | {issue_type} |\n\
        | **Status** | {status} |\n\
        | **Priority** | {priority} |\n\
        | **Assignee** | {assignee} |\n\
        | **Labels** | {labels} |\n\n\
        ## User Story & Context\n\n\
        {description}\n\n\
        ## Acceptance Criteria\n\n\
        {ac}\n\n\
        ## Technical Design & Scope\n\n\
        - **Target Components**: _Identify Apex classes, triggers, LWC components, or Rust/TS modules_\n\
        - **Data / Schema Changes**: _Objects, fields, or permission sets required_\n\
        - **Integration & Edge Cases**: _Governor limits, null handling, error states_\n\n\
        ## Verification Plan\n\n\
        1. Run automated unit tests covering the new behavior.\n\
        2. Validate deployment / build cleanly.\n\
        3. Verify all acceptance criteria above are checked off.\n",
        key = story.key,
        summary = story.summary,
        issue_type = story.issue_type,
        status = story.status,
        priority = story.priority,
        assignee = story.assignee,
    )
}

pub fn build_ai_spec_prompt(story: &JiraStory) -> String {
    format!(
        "Convert the following Jira User Story into a concise, actionable technical specification in Markdown.\n\
        Include sections: Overview, Acceptance Criteria, Architecture & Affected Files, Edge Cases, and Test Plan.\n\n\
        Key: {key}\n\
        Summary: {summary}\n\
        Status: {status}\n\
        Priority: {priority}\n\
        Description:\n{desc}\n\
        Acceptance Criteria:\n{ac}",
        key = story.key,
        summary = story.summary,
        status = story.status,
        priority = story.priority,
        desc = story.description,
        ac = story.acceptance_criteria.as_deref().unwrap_or("(none provided)"),
    )
}

pub fn sample_jira_stories() -> Vec<JiraStory> {
    vec![
        JiraStory {
            key: "SF-101".to_string(),
            summary: "Validate VAT number format on Account before upsert".to_string(),
            status: "To Do".to_string(),
            priority: "High".to_string(),
            assignee: "Andreas Bille".to_string(),
            issue_type: "Story".to_string(),
            description: "As a Sales Ops user, I want Account VAT numbers to be validated against EU country prefix rules before saving so that billing integrations never receive malformed tax IDs.\n\nAcceptance Criteria:\n- Support DK (8 digits), DE (9 digits), and SE (12 digits) formats\n- Return a clear field-level validation error on Account.VAT_Number__c\n- Bypass validation when Bypass_Validation__c is enabled on the user".to_string(),
            acceptance_criteria: Some("- Support DK (8 digits), DE (9 digits), and SE (12 digits) formats\n- Return a clear field-level validation error on Account.VAT_Number__c\n- Bypass validation when Bypass_Validation__c is enabled on the user".to_string()),
            labels: vec!["apex".to_string(), "validation".to_string()],
        },
        JiraStory {
            key: "SF-104".to_string(),
            summary: "Add LWC quick-action modal to sync Opportunity lines to ERP".to_string(),
            status: "In Progress".to_string(),
            priority: "Medium".to_string(),
            assignee: "Andreas Bille".to_string(),
            issue_type: "Story".to_string(),
            description: "As an Account Executive, I want a Quick Action on Opportunity that previews line items and triggers an async ERP sync with status feedback.".to_string(),
            acceptance_criteria: Some("- Show line item summary table in modal\n- Handle callout errors gracefully with toast notification\n- Log sync timestamp on Opportunity.Last_ERP_Sync__c".to_string()),
            labels: vec!["lwc".to_string(), "integration".to_string()],
        },
        JiraStory {
            key: "SF-112".to_string(),
            summary: "Create Permission Set for Read-Only Audit Users".to_string(),
            status: "Ready for Dev".to_string(),
            priority: "Low".to_string(),
            assignee: "Unassigned".to_string(),
            issue_type: "Story".to_string(),
            description: "As a Compliance Officer, I need a dedicated Permission Set granting read-only access to Account, Opportunity, and Audit_Log__c without edit or delete permissions.".to_string(),
            acceptance_criteria: None,
            labels: vec!["security".to_string(), "permissions".to_string()],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_jira_rest_json_and_adf_description() {
        let json = r#"[
            {
                "key": "PROJ-42",
                "fields": {
                    "summary": "Sync contacts to billing",
                    "status": { "name": "In Progress" },
                    "priority": { "name": "High" },
                    "assignee": { "displayName": "Ada Lovelace" },
                    "issuetype": { "name": "Story" },
                    "labels": ["billing", "apex"],
                    "description": {
                        "type": "doc",
                        "content": [
                            { "type": "paragraph", "content": [{ "type": "text", "text": "As a user I want sync." }] },
                            { "type": "paragraph", "content": [{ "type": "text", "text": "Acceptance Criteria: Must retry 3 times." }] }
                        ]
                    }
                }
            }
        ]"#;

        let stories = parse_jira_issues_json(json).expect("json should parse");
        assert_eq!(stories.len(), 1);
        assert_eq!(stories[0].key, "PROJ-42");
        assert_eq!(stories[0].summary, "Sync contacts to billing");
        assert_eq!(stories[0].status, "In Progress");
        assert_eq!(stories[0].assignee, "Ada Lovelace");
        assert_eq!(stories[0].description, "As a user I want sync.");
        assert_eq!(
            stories[0].acceptance_criteria.as_deref(),
            Some("Must retry 3 times.")
        );
    }

    #[test]
    fn parses_plain_tsv_fallback() {
        let raw = "PROJ-10\tStory\tTo Do\tMedium\tJane Doe\tAdd dark mode toggle\n";
        let stories = parse_jira_issues_plain(raw);
        assert_eq!(stories.len(), 1);
        assert_eq!(stories[0].key, "PROJ-10");
        assert_eq!(stories[0].assignee, "Jane Doe");
        assert_eq!(stories[0].summary, "Add dark mode toggle");
    }

    #[test]
    fn builds_structured_spec_markdown() {
        let story = &sample_jira_stories()[0];
        let md = build_spec_markdown(story);
        assert!(md.contains("# Spec: SF-101"));
        assert!(md.contains("## User Story & Context"));
        assert!(md.contains("## Acceptance Criteria"));
        assert!(md.contains("## Verification Plan"));
    }
}
