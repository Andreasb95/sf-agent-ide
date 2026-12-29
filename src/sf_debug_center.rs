use crate::sf_api::{sf_api, url_encode};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugLevelPreset {
    ReplayDebuggerFinest,
    ClassTracingFocused,
    Profiling,
    WorkflowFinest,
}

impl DebugLevelPreset {
    pub const ALL: &'static [Self] = &[
        Self::ReplayDebuggerFinest,
        Self::ClassTracingFocused,
        Self::Profiling,
        Self::WorkflowFinest,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ReplayDebuggerFinest => "Replay Debugger (FINEST)",
            Self::ClassTracingFocused => "Class Tracing Focused",
            Self::Profiling => "PROFILING",
            Self::WorkflowFinest => "WORKFLOW_FINEST",
        }
    }

    pub fn developer_name(self) -> &'static str {
        match self {
            Self::ReplayDebuggerFinest => "BILLE_REPLAY_FINEST",
            Self::ClassTracingFocused => "BILLE_CLASS_FOCUSED",
            Self::Profiling => "BILLE_PROFILING",
            Self::WorkflowFinest => "BILLE_WORKFLOW_FINEST",
        }
    }

    pub fn levels_json(self) -> serde_json::Value {
        match self {
            Self::ReplayDebuggerFinest => serde_json::json!({
                "DeveloperName": self.developer_name(),
                "MasterLabel": self.developer_name(),
                "ApexCode": "FINEST",
                "ApexProfiling": "INFO",
                "Callout": "INFO",
                "Database": "INFO",
                "System": "DEBUG",
                "Validation": "INFO",
                "Visualforce": "FINER",
                "Workflow": "INFO"
            }),
            Self::ClassTracingFocused => serde_json::json!({
                "DeveloperName": self.developer_name(),
                "MasterLabel": self.developer_name(),
                "ApexCode": "FINEST",
                "ApexProfiling": "NONE",
                "Callout": "NONE",
                "Database": "INFO",
                "System": "NONE",
                "Validation": "NONE",
                "Visualforce": "NONE",
                "Workflow": "NONE"
            }),
            Self::Profiling => serde_json::json!({
                "DeveloperName": self.developer_name(),
                "MasterLabel": self.developer_name(),
                "ApexCode": "INFO",
                "ApexProfiling": "FINEST",
                "Callout": "INFO",
                "Database": "FINEST",
                "System": "NONE",
                "Validation": "NONE",
                "Visualforce": "NONE",
                "Workflow": "NONE"
            }),
            Self::WorkflowFinest => serde_json::json!({
                "DeveloperName": self.developer_name(),
                "MasterLabel": self.developer_name(),
                "ApexCode": "DEBUG",
                "ApexProfiling": "NONE",
                "Callout": "NONE",
                "Database": "INFO",
                "System": "NONE",
                "Validation": "FINEST",
                "Visualforce": "NONE",
                "Workflow": "FINEST"
            }),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraceFlagRecord {
    pub id: String,
    pub traced_entity_id: String,
    pub traced_entity_name: String,
    pub log_type: String,
    pub debug_level_name: String,
    pub expiration_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GovernorLimitBar {
    pub name: String,
    pub used: u64,
    pub max: u64,
}

impl GovernorLimitBar {
    pub fn ratio(&self) -> f32 {
        if self.max == 0 {
            0.0
        } else {
            (self.used as f32 / self.max as f32).clamp(0.0, 1.0)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutionTreeNode {
    pub kind: String,
    pub label: String,
    pub depth: usize,
    pub line_number: usize,
    pub duration_ns: u64,
    pub is_bottleneck: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedApexExecutionLog {
    pub user_debugs: Vec<String>,
    pub governor_limits: Vec<String>,
    pub limit_bars: Vec<GovernorLimitBar>,
    pub execution_tree: Vec<ExecutionTreeNode>,
    pub top_bottleneck: Option<String>,
    pub exceptions: Vec<String>,
    pub raw_lines: usize,
}

/// Extracts `// @targetOrg: <alias>` from an Anonymous Apex buffer.
pub fn extract_anon_apex_target_org(apex_code: &str) -> Option<String> {
    for line in apex_code.lines().take(12) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("// @targetOrg:")
            .or_else(|| trimmed.strip_prefix("//@targetOrg:"))
        {
            let org = rest.trim();
            if !org.is_empty() {
                return Some(org.to_string());
            }
        }
    }
    None
}

/// Finds the `@isTest` method name around `cursor_line` (1-indexed) in an Apex test class.
pub fn find_test_method_at_line(source: &str, cursor_line: usize) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let idx = cursor_line.saturating_sub(1).min(lines.len().saturating_sub(1));
    let mut saw_test_attr = false;
    for i in (0..=idx).rev() {
        let l = lines[i].trim();
        let lower = l.to_ascii_lowercase();
        if lower.contains("@istest") || lower.contains("testmethod") {
            saw_test_attr = true;
        }
        if l.contains('(') && !l.starts_with("//") && !l.starts_with('@')
            && let Some(name) = extract_method_name_from_sig(l)
                && (saw_test_attr || i + 1 >= idx) {
                    return Some(name);
                }
        if l.starts_with("class ") || l.contains(" class ") {
            break;
        }
    }
    None
}

fn extract_method_name_from_sig(line: &str) -> Option<String> {
    let before_paren = line.split('(').next()?.trim();
    let name = before_paren.split_whitespace().last()?;
    if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some(name.to_string())
    } else {
        None
    }
}

fn parse_log_timestamp_ns(line: &str) -> Option<u64> {
    let open = line.find('(')?;
    let close = line[open + 1..].find(')')?;
    line[open + 1..open + 1 + close].trim().parse::<u64>().ok()
}

fn parse_governor_limit_bar(trimmed: &str) -> Option<GovernorLimitBar> {
    let (name_part, rest) = trimmed.split_once(':')?;
    let (used_str, max_str) = rest.split_once("out of")?;
    let used = used_str.trim().parse::<u64>().ok()?;
    let max_tok = max_str.split_whitespace().next()?;
    let max = max_tok.trim().parse::<u64>().ok()?;
    Some(GovernorLimitBar {
        name: name_part.trim().to_string(),
        used,
        max,
    })
}

pub fn parse_apex_execution_log(raw_log: &str) -> ParsedApexExecutionLog {
    let mut out = ParsedApexExecutionLog::default();
    let mut in_limits = false;
    let mut stack: Vec<(usize, u64)> = Vec::new();
    let mut best_dur: u64 = 0;
    let mut best_label: Option<String> = None;

    for (idx, line) in raw_log.lines().enumerate() {
        out.raw_lines += 1;
        let line_no = idx + 1;
        if line.contains("|USER_DEBUG|") {
            let msg = line
                .split("|USER_DEBUG|")
                .nth(1)
                .unwrap_or(line)
                .to_string();
            out.user_debugs.push(msg);
        }
        if line.contains("|EXCEPTION_THROWN|") || line.contains("|FATAL_ERROR|") {
            out.exceptions.push(line.to_string());
        }
        if line.contains("|LIMIT_USAGE_FOR_NS|") {
            in_limits = true;
            continue;
        }
        if in_limits {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.contains('|') {
                in_limits = false;
            } else {
                out.governor_limits.push(trimmed.to_string());
                if let Some(bar) = parse_governor_limit_bar(trimmed) {
                    out.limit_bars.push(bar);
                }
            }
        }

        let ts = parse_log_timestamp_ns(line).unwrap_or(0);
        if let Some((kind, label)) = if line.contains("|CODE_UNIT_STARTED|") {
            Some((
                "CODE_UNIT",
                line.split('|').next_back().unwrap_or(line).trim().to_string(),
            ))
        } else if line.contains("|METHOD_ENTRY|") || line.contains("|CONSTRUCTOR_ENTRY|") {
            Some((
                "METHOD",
                line.split('|').next_back().unwrap_or(line).trim().to_string(),
            ))
        } else if line.contains("|SOQL_EXECUTE_BEGIN|") {
            Some((
                "SOQL",
                line.split('|').next_back().unwrap_or(line).trim().to_string(),
            ))
        } else if line.contains("|DML_BEGIN|") {
            Some((
                "DML",
                line.split('|').next_back().unwrap_or(line).trim().to_string(),
            ))
        } else if line.contains("|FLOW_START_INTERVIEW_BEGIN|") {
            Some((
                "FLOW",
                line.split('|').next_back().unwrap_or(line).trim().to_string(),
            ))
        } else {
            None
        } {
            let depth = stack.len();
            let node_idx = out.execution_tree.len();
            let is_bottleneck = kind == "SOQL" || kind == "DML";
            out.execution_tree.push(ExecutionTreeNode {
                kind: kind.to_string(),
                label,
                depth,
                line_number: line_no,
                duration_ns: 0,
                is_bottleneck,
            });
            stack.push((node_idx, ts));
        } else if (line.contains("|CODE_UNIT_FINISHED|")
            || line.contains("|METHOD_EXIT|")
            || line.contains("|CONSTRUCTOR_EXIT|")
            || line.contains("|SOQL_EXECUTE_END|")
            || line.contains("|DML_END|")
            || line.contains("|FLOW_START_INTERVIEW_END|"))
            && let Some((node_idx, start_ts)) = stack.pop()
        {
            let dur = ts.saturating_sub(start_ts);
            if let Some(node) = out.execution_tree.get_mut(node_idx) {
                node.duration_ns = dur;
                if dur >= 25_000_000 {
                    node.is_bottleneck = true;
                }
                if dur > best_dur {
                    best_dur = dur;
                    best_label = Some(format!(
                        "[{}] {} ({:.1} ms, line {})",
                        node.kind,
                        node.label,
                        dur as f64 / 1_000_000.0,
                        node.line_number
                    ));
                }
            }
        }
    }
    out.top_bottleneck = best_label;
    out
}

pub fn save_anon_apex_script(root: &Path, name: &str, content: &str) -> Result<PathBuf, String> {
    let dir = root.join(".billes-ide").join("apex-scripts");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let clean = name.trim().trim_end_matches(".apex");
    if clean.is_empty() {
        return Err("Script name cannot be empty.".to_string());
    }
    let path = dir.join(format!("{clean}.apex"));
    fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn list_anon_apex_scripts(root: &Path) -> Vec<String> {
    let dir = root.join(".billes-ide").join("apex-scripts");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".apex"))
        .collect();
    names.sort();
    names
}

pub fn ensure_debug_level_id(org: &str, preset: DebugLevelPreset) -> Result<String, String> {
    let dev_name = preset.developer_name();
    let q = format!("SELECT Id FROM DebugLevel WHERE DeveloperName = '{dev_name}' LIMIT 1");
    let existing = sf_api().rest_json(
        org,
        "GET",
        &format!("tooling/query/?q={}", url_encode(&q)),
        None,
    )?;
    if let Some(id) = existing.pointer("/records/0/Id").and_then(|v| v.as_str()) {
        return Ok(id.to_string());
    }
    let created = sf_api().rest_json(
        org,
        "POST",
        "tooling/sobjects/DebugLevel/",
        Some(&preset.levels_json()),
    )?;
    created
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("Failed to create DebugLevel {dev_name}: {created}"))
}

pub fn list_active_trace_flags(org: &str) -> Result<Vec<TraceFlagRecord>, String> {
    let q = "SELECT Id, TracedEntityId, LogType, DebugLevel.DeveloperName, ExpirationDate FROM TraceFlag ORDER BY ExpirationDate DESC LIMIT 50";
    let json = sf_api().rest_json(
        org,
        "GET",
        &format!("tooling/query/?q={}", url_encode(q)),
        None,
    )?;
    let records = json
        .get("records")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut flags = Vec::new();
    for r in records {
        let id = r.get("Id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        flags.push(TraceFlagRecord {
            id,
            traced_entity_id: r
                .get("TracedEntityId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            traced_entity_name: r
                .get("TracedEntityId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            log_type: r
                .get("LogType")
                .and_then(|v| v.as_str())
                .unwrap_or("USER_DEBUG")
                .to_string(),
            debug_level_name: r
                .pointer("/DebugLevel/DeveloperName")
                .and_then(|v| v.as_str())
                .unwrap_or("-")
                .to_string(),
            expiration_date: r
                .get("ExpirationDate")
                .and_then(|v| v.as_str())
                .unwrap_or("-")
                .to_string(),
        });
    }
    Ok(flags)
}

pub fn create_trace_flag_for_entity(
    org: &str,
    traced_entity_id: &str,
    log_type: &str,
    preset: DebugLevelPreset,
    duration_minutes: u64,
) -> Result<String, String> {
    let debug_level_id = ensure_debug_level_id(org, preset)?;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let start_iso = unix_secs_to_iso8601(now_secs);
    let exp_iso = unix_secs_to_iso8601(now_secs + duration_minutes.clamp(15, 24 * 60) * 60);
    let body = serde_json::json!({
        "TracedEntityId": traced_entity_id,
        "LogType": log_type,
        "DebugLevelId": debug_level_id,
        "StartDate": start_iso,
        "ExpirationDate": exp_iso
    });
    let res = sf_api().rest_json(org, "POST", "tooling/sobjects/TraceFlag/", Some(&body))?;
    res.get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| format!("Failed to create TraceFlag: {res}"))
}

pub fn delete_trace_flag(org: &str, trace_flag_id: &str) -> Result<(), String> {
    sf_api().rest_json(
        org,
        "DELETE",
        &format!("tooling/sobjects/TraceFlag/{trace_flag_id}"),
        None,
    )?;
    Ok(())
}

pub fn bulk_delete_apex_logs(org: &str, log_ids: &[String]) -> Result<usize, String> {
    let mut deleted = 0usize;
    for id in log_ids {
        if sf_api()
            .rest_json(org, "DELETE", &format!("tooling/sobjects/ApexLog/{id}"), None)
            .is_ok()
        {
            deleted += 1;
        }
    }
    Ok(deleted)
}

pub fn sync_breakpoints_to_checkpoints(
    org: &str,
    rel_path: &str,
    lines: &[usize],
) -> Result<usize, String> {
    let class_name = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid Apex file".to_string())?;
    let sobject = if rel_path.to_ascii_lowercase().ends_with(".trigger") {
        "ApexTrigger"
    } else {
        "ApexClass"
    };
    let q = format!("SELECT Id FROM {sobject} WHERE Name = '{class_name}' LIMIT 1");
    let res = sf_api().rest_json(org, "GET", &format!("tooling/query/?q={}", url_encode(&q)), None)?;
    let entity_id = res
        .pointer("/records/0/Id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| format!("{sobject} `{class_name}` not found in org."))?;
    let session = sf_api().get_session(org)?;
    let mut synced = 0usize;
    for &line in lines.iter().take(5) {
        let body = serde_json::json!({
            "ExecutableEntityId": entity_id,
            "Line": line,
            "Iteration": 1,
            "IsDumpingHeap": true,
            "ScopeId": session.user_id,
            "ActionScriptType": "None"
        });
        if sf_api()
            .rest_json(
                org,
                "POST",
                "tooling/sobjects/ApexExecutionOverlayAction/",
                Some(&body),
            )
            .is_ok()
        {
            synced += 1;
        }
    }
    Ok(synced)
}

pub fn unix_secs_to_iso8601(secs: u64) -> String {
    // Civil-from-days algorithm (Howard Hinnant) for UTC ISO-8601 without extra crate
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}.000+0000")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_target_org_header_and_parses_apex_log() {
        let code = "// @targetOrg: my-sandbox\nSystem.debug('hello');";
        assert_eq!(extract_anon_apex_target_org(code).as_deref(), Some("my-sandbox"));

        let log = "10:00:00.1 (100)|USER_DEBUG|[2]|DEBUG|hello\n10:00:00.2|LIMIT_USAGE_FOR_NS|(default)|\n  Number of SOQL queries: 1 out of 100\n  Number of DML statements: 0 out of 150\n\n10:00:00.3|FATAL_ERROR|System.NullPointerException\n";
        let parsed = parse_apex_execution_log(log);
        assert_eq!(parsed.user_debugs.len(), 1);
        assert_eq!(parsed.governor_limits.len(), 2);
        assert_eq!(parsed.limit_bars.len(), 2);
        assert_eq!(parsed.limit_bars[0].used, 1);
        assert_eq!(parsed.limit_bars[0].max, 100);
        assert_eq!(parsed.exceptions.len(), 1);
    }

    #[test]
    fn builds_execution_tree_and_identifies_bottleneck() {
        let log = "\
10:00:00.0 (1000000)|CODE_UNIT_STARTED|[EXTERNAL]|AccountTrigger
10:00:00.0 (2000000)|METHOD_ENTRY|[10]|AccountService.recalc
10:00:00.0 (3000000)|SOQL_EXECUTE_BEGIN|[12]|SELECT Id FROM Account
10:00:00.0 (45000000)|SOQL_EXECUTE_END|[12]|Rows:10
10:00:00.0 (50000000)|METHOD_EXIT|[10]|AccountService.recalc
10:00:00.0 (55000000)|CODE_UNIT_FINISHED|AccountTrigger
";
        let parsed = parse_apex_execution_log(log);
        assert_eq!(parsed.execution_tree.len(), 3);
        assert_eq!(parsed.execution_tree[0].depth, 0);
        assert_eq!(parsed.execution_tree[1].depth, 1);
        assert_eq!(parsed.execution_tree[2].depth, 2);
        assert_eq!(parsed.execution_tree[2].kind, "SOQL");
        assert_eq!(parsed.execution_tree[2].duration_ns, 42_000_000);
        assert!(parsed.execution_tree[2].is_bottleneck);
        assert!(parsed.top_bottleneck.as_deref().unwrap_or("").contains("AccountTrigger"));
    }

    #[test]
    fn finds_test_method_at_cursor_line() {
        let cls = "@isTest\nprivate class MyTest {\n    @isTest\n    static void testOne() {\n        Assert.isTrue(true);\n    }\n}\n";
        assert_eq!(find_test_method_at_line(cls, 5).as_deref(), Some("testOne"));
    }
}
