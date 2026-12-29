use crate::agent::client::ToolDefinition;
use crate::agent::session::FilePatchProposal;
use ignore::WalkBuilder;
use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct DiagnosticSnapshot {
    pub rel_path: String,
    pub line: usize,
    pub severity: String,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct ToolExecutionContext {
    pub workspace_root: PathBuf,
    pub diagnostics: Vec<DiagnosticSnapshot>,
}

pub struct AgentToolRegistry;

impl AgentToolRegistry {
    pub fn definitions(read_only: bool) -> Vec<ToolDefinition> {
        let mut defs = vec![
            ToolDefinition {
                name: "read_file".to_string(),
                description: "Read a workspace file by relative path, optionally bounded by start_line and end_line (1-indexed).".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Relative path from workspace root" },
                        "start_line": { "type": "integer", "description": "1-indexed start line" },
                        "end_line": { "type": "integer", "description": "1-indexed inclusive end line" }
                    },
                    "required": ["path"]
                }),
            },
            ToolDefinition {
                name: "list_files".to_string(),
                description: "List files in the workspace, optionally filtered by a relative directory prefix.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "dir_prefix": { "type": "string", "description": "Optional relative folder prefix" },
                        "max_results": { "type": "integer", "description": "Max files to return (default 80)" }
                    }
                }),
            },
            ToolDefinition {
                name: "search_codebase".to_string(),
                description: "Search workspace files for a text substring or regex pattern, optionally scoped to a path prefix.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query or regex" },
                        "is_regex": { "type": "boolean", "description": "Treat query as regex" },
                        "path_prefix": { "type": "string", "description": "Optional relative folder or file prefix to scope search" }
                    },
                    "required": ["query"]
                }),
            },
            ToolDefinition {
                name: "find_symbols".to_string(),
                description: "Find code symbols (classes, methods, functions, structs, triggers) across the workspace or in a specific file.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Optional substring filter on symbol name" },
                        "path_prefix": { "type": "string", "description": "Optional relative file or directory prefix" }
                    }
                }),
            },
            ToolDefinition {
                name: "get_diagnostics".to_string(),
                description: "Get current IDE diagnostics, LSP errors, and Salesforce metadata preflight warnings.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Optional relative file path filter" }
                    }
                }),
            },
        ];

        if !read_only {
            defs.push(ToolDefinition {
                name: "propose_patch".to_string(),
                description: "Propose a targeted search-and-replace edit to an existing workspace file for user diff review. Prefer this over propose_edit for modifying existing files.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Relative path of existing file to patch" },
                        "old_text": { "type": "string", "description": "Exact existing text to replace (must match uniquely)" },
                        "new_text": { "type": "string", "description": "Replacement text" },
                        "rationale": { "type": "string", "description": "Short title describing the change" }
                    },
                    "required": ["path", "old_text", "new_text", "rationale"]
                }),
            });
            defs.push(ToolDefinition {
                name: "propose_edit".to_string(),
                description: "Propose a full-file edit or new file creation in the workspace for user diff review and approval.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Relative path of file to create or update" },
                        "new_content": { "type": "string", "description": "Complete proposed file contents" },
                        "rationale": { "type": "string", "description": "Short title describing the change" }
                    },
                    "required": ["path", "new_content", "rationale"]
                }),
            });
            defs.push(ToolDefinition {
                name: "run_command".to_string(),
                description: "Run a shell command in the workspace (e.g. cargo test, sf apex run test). Subject to user approval.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": {
                        "command": { "type": "string", "description": "Command line to execute" },
                        "reason": { "type": "string", "description": "Why this command is needed" }
                    },
                    "required": ["command"]
                }),
            });
        }

        defs
    }
}

pub fn resolve_workspace_path(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let clean = rel.trim().replace('\\', "/");
    if clean.is_empty() {
        return Err("Empty path".to_string());
    }
    let p = Path::new(&clean);
    if p.is_absolute() {
        return Err("Absolute paths are not allowed; use a workspace-relative path".to_string());
    }
    for comp in p.components() {
        if matches!(comp, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return Err(format!("Path traversal rejected: {rel}"));
        }
    }
    Ok(root.join(p))
}

pub fn compute_unified_diff(rel_path: &str, old_text: &str, new_text: &str) -> String {
    let input = imara_diff::intern::InternedInput::new(old_text, new_text);
    let diff = imara_diff::diff(
        imara_diff::Algorithm::Histogram,
        &input,
        imara_diff::UnifiedDiffBuilder::new(&input),
    );
    if diff.trim().is_empty() {
        format!("--- a/{rel_path}\n+++ b/{rel_path}\n(no changes)")
    } else {
        format!("--- a/{rel_path}\n+++ b/{rel_path}\n{diff}")
    }
}

pub fn execute_read_only_tool(
    ctx: &ToolExecutionContext,
    name: &str,
    args: &Value,
) -> Result<String, String> {
    match name {
        "read_file" => {
            let rel = args["path"].as_str().ok_or("Missing 'path'")?;
            let path = resolve_workspace_path(&ctx.workspace_root, rel)?;
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read {rel}: {e}"))?;
            let lines: Vec<&str> = content.lines().collect();
            let start = args["start_line"].as_u64().unwrap_or(1).max(1) as usize;
            let end = args["end_line"]
                .as_u64()
                .map(|v| v as usize)
                .unwrap_or_else(|| (start + 199).min(lines.len()))
                .min(lines.len());
            if start > lines.len() && !lines.is_empty() {
                return Ok(format!("File {rel} has only {} lines.", lines.len()));
            }
            let slice = if lines.is_empty() {
                String::new()
            } else {
                lines[start - 1..end]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| format!("{}: {}", start + i, l))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(format!("File `{rel}` (lines {start}-{end} of {}):\n{slice}", lines.len()))
        }
        "list_files" => {
            let prefix = args["dir_prefix"].as_str().unwrap_or("").replace('\\', "/");
            let max_results = args["max_results"].as_u64().unwrap_or(80).min(200) as usize;
            let mut files = Vec::new();
            let walker = WalkBuilder::new(&ctx.workspace_root).hidden(false).build();
            for entry in walker.flatten() {
                if entry.file_type().is_some_and(|ft| ft.is_file())
                    && let Ok(rel) = entry.path().strip_prefix(&ctx.workspace_root) {
                        let rel_s = rel.to_string_lossy().replace('\\', "/");
                        if rel_s.starts_with(".git/") || rel_s.starts_with("target/") {
                            continue;
                        }
                        if prefix.is_empty() || rel_s.starts_with(&prefix) {
                            files.push(rel_s);
                            if files.len() >= max_results {
                                break;
                            }
                        }
                    }
            }
            Ok(files.join("\n"))
        }
        "search_codebase" => {
            let query = args["query"].as_str().ok_or("Missing 'query'")?;
            let is_regex = args["is_regex"].as_bool().unwrap_or(false);
            let path_prefix = args["path_prefix"]
                .as_str()
                .unwrap_or("")
                .trim()
                .replace('\\', "/");
            let re = if is_regex {
                Some(Regex::new(query).map_err(|e| format!("Invalid regex: {e}"))?)
            } else {
                None
            };
            let q_lower = query.to_lowercase();
            let mut matches = Vec::new();
            let walker = WalkBuilder::new(&ctx.workspace_root).hidden(false).build();
            for entry in walker.flatten() {
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let Ok(rel) = entry.path().strip_prefix(&ctx.workspace_root) else {
                    continue;
                };
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                if rel_s.starts_with(".git/") || rel_s.starts_with("target/") {
                    continue;
                }
                if !path_prefix.is_empty() && !rel_s.starts_with(&path_prefix) {
                    continue;
                }
                let Ok(text) = fs::read_to_string(entry.path()) else {
                    continue;
                };
                for (idx, line) in text.lines().enumerate() {
                    let hit = match &re {
                        Some(r) => r.is_match(line),
                        None => line.to_lowercase().contains(&q_lower),
                    };
                    if hit {
                        matches.push(format!("{rel_s}:{}: {}", idx + 1, line.trim()));
                        if matches.len() >= 40 {
                            return Ok(matches.join("\n"));
                        }
                    }
                }
            }
            if matches.is_empty() {
                Ok("No matches found.".to_string())
            } else {
                Ok(matches.join("\n"))
            }
        }
        "find_symbols" => {
            let query = args["query"].as_str().unwrap_or("").trim().to_lowercase();
            let path_prefix = args["path_prefix"]
                .as_str()
                .unwrap_or("")
                .trim()
                .replace('\\', "/");
            let mut results = Vec::new();
            let walker = WalkBuilder::new(&ctx.workspace_root).hidden(false).build();
            for entry in walker.flatten() {
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                let Ok(rel) = entry.path().strip_prefix(&ctx.workspace_root) else {
                    continue;
                };
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                if rel_s.starts_with(".git/") || rel_s.starts_with("target/") {
                    continue;
                }
                if !path_prefix.is_empty() && !rel_s.starts_with(&path_prefix) {
                    continue;
                }
                let Ok(text) = fs::read_to_string(entry.path()) else {
                    continue;
                };
                let kind = crate::workspace::SfFileKind::from_path(entry.path());
                for sym in crate::editor::extract_symbols(&text, &kind) {
                    if query.is_empty() || sym.label.to_lowercase().contains(&query) {
                        results.push(format!("{rel_s}:{}: [{}] {}", sym.line, sym.kind, sym.label));
                        if results.len() >= 60 {
                            return Ok(results.join("\n"));
                        }
                    }
                }
            }
            if results.is_empty() {
                Ok("No symbols found.".to_string())
            } else {
                Ok(results.join("\n"))
            }
        }
        "get_diagnostics" => {
            let filter = args["path"].as_str().unwrap_or("");
            let items: Vec<String> = ctx
                .diagnostics
                .iter()
                .filter(|d| filter.is_empty() || d.rel_path == filter)
                .take(40)
                .map(|d| format!("{}:{} [{}] {}", d.rel_path, d.line, d.severity, d.message))
                .collect();
            if items.is_empty() {
                Ok("No diagnostics reported.".to_string())
            } else {
                Ok(items.join("\n"))
            }
        }
        _ => Err(format!("Unknown read-only tool: {name}")),
    }
}

pub fn execute_propose_patch(
    workspace_root: &Path,
    args: &Value,
    existing_override: Option<&str>,
) -> Result<(FilePatchProposal, String), String> {
    let rel = args["path"].as_str().ok_or("Missing 'path'")?;
    let old_text = args["old_text"].as_str().ok_or("Missing 'old_text'")?;
    let new_text = args["new_text"].as_str().ok_or("Missing 'new_text'")?;
    let rationale = args["rationale"]
        .as_str()
        .unwrap_or("Proposed patch")
        .to_string();
    if old_text.is_empty() {
        return Err("`old_text` must not be empty; use `propose_edit` for new files.".to_string());
    }
    let abs = resolve_workspace_path(workspace_root, rel)?;
    let base_content = match existing_override {
        Some(s) => s.to_string(),
        None => fs::read_to_string(&abs)
            .map_err(|e| format!("Failed to read `{rel}` for patching: {e}"))?,
    };
    let match_count = base_content.matches(old_text).count();
    if match_count == 0 {
        return Err(format!(
            "`old_text` not found in `{rel}`. Read the file again and provide exact matching lines."
        ));
    }
    if match_count > 1 {
        return Err(format!(
            "`old_text` matched {match_count} locations in `{rel}`. Include more surrounding context so it matches uniquely."
        ));
    }
    let new_content = base_content.replacen(old_text, new_text, 1);
    let unified_diff = compute_unified_diff(rel, &base_content, &new_content);
    let proposal = FilePatchProposal {
        file_path: rel.replace('\\', "/"),
        title: rationale.clone(),
        unified_diff,
        proposed_text: new_content,
        accepted: None,
    };
    Ok((proposal, format!("Staged targeted patch for `{rel}`: {rationale}")))
}

pub fn execute_propose_edit(
    workspace_root: &Path,
    args: &Value,
) -> Result<(FilePatchProposal, String), String> {
    let rel = args["path"].as_str().ok_or("Missing 'path'")?;
    let new_content = args["new_content"].as_str().ok_or("Missing 'new_content'")?;
    let rationale = args["rationale"]
        .as_str()
        .unwrap_or("Proposed edit")
        .to_string();
    let abs = resolve_workspace_path(workspace_root, rel)?;
    let old_content = fs::read_to_string(&abs).unwrap_or_default();
    let unified_diff = compute_unified_diff(rel, &old_content, new_content);
    let proposal = FilePatchProposal {
        file_path: rel.replace('\\', "/"),
        title: rationale.clone(),
        unified_diff,
        proposed_text: new_content.to_string(),
        accepted: None,
    };
    Ok((proposal, format!("Staged patch for `{rel}`: {rationale}")))
}

pub fn execute_run_command(workspace_root: &Path, args: &Value) -> Result<String, String> {
    let cmd_str = args["command"].as_str().ok_or("Missing 'command'")?;
    let resolved_env = crate::secrets::resolve_script_env(workspace_root, cmd_str)?;

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", cmd_str]);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };

    cmd.current_dir(workspace_root);
    cmd.envs(&resolved_env);
    let output = cmd.output();

    match output {
        Ok(out) => {
            let stdout = crate::secrets::redact_resolved_secrets(
                &String::from_utf8_lossy(&out.stdout),
                &resolved_env,
            );
            let stderr = crate::secrets::redact_resolved_secrets(
                &String::from_utf8_lossy(&out.stderr),
                &resolved_env,
            );
            let combined = format!(
                "exit={}\nstdout:\n{}\nstderr:\n{}",
                out.status.code().unwrap_or(-1),
                stdout.chars().take(2500).collect::<String>(),
                stderr.chars().take(1500).collect::<String>()
            );
            Ok(combined)
        }
        Err(e) => Err(format!("Failed to execute command: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        let root = PathBuf::from(".");
        assert!(resolve_workspace_path(&root, "../secret.txt").is_err());
        assert!(resolve_workspace_path(&root, "src/main.rs").is_ok());
    }

    #[test]
    fn computes_unified_diff_for_change() {
        let d = compute_unified_diff("foo.cls", "public class Foo {}\n", "public with sharing class Foo {}\n");
        assert!(d.contains("-public class Foo"));
        assert!(d.contains("+public with sharing class Foo"));
    }

    #[test]
    fn search_and_read_work_in_temp_workspace() {
        let temp = std::env::temp_dir().join("sf_agent_ide_tools_test");
        let _ = fs::create_dir_all(&temp);
        fs::write(temp.join("Demo.cls"), "public class Demo {\n  // needle\n}\n").unwrap();
        let ctx = ToolExecutionContext {
            workspace_root: temp.clone(),
            diagnostics: Vec::new(),
        };
        let found = execute_read_only_tool(&ctx, "search_codebase", &json!({"query": "needle"})).unwrap();
        assert!(found.contains("Demo.cls:2"));
        let read = execute_read_only_tool(&ctx, "read_file", &json!({"path": "Demo.cls", "start_line": 1, "end_line": 2})).unwrap();
        assert!(read.contains("1: public class Demo"));
        let syms = execute_read_only_tool(&ctx, "find_symbols", &json!({"query": "Demo"})).unwrap();
        assert!(syms.contains("Demo.cls:1"));
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn propose_patch_validates_uniqueness_and_applies_cleanly() {
        let temp = std::env::temp_dir().join("sf_agent_ide_patch_test");
        let _ = fs::create_dir_all(&temp);
        fs::write(
            temp.join("Sample.cls"),
            "public class Sample {\n    public static void run() {\n        System.debug('a');\n    }\n}\n",
        )
        .unwrap();

        let (patch, _) = execute_propose_patch(
            &temp,
            &json!({
                "path": "Sample.cls",
                "old_text": "System.debug('a');",
                "new_text": "System.debug('b');",
                "rationale": "Update debug message"
            }),
            None,
        )
        .unwrap();
        assert!(patch.proposed_text.contains("System.debug('b');"));
        assert!(patch.unified_diff.contains("-        System.debug('a');"));
        assert!(patch.unified_diff.contains("+        System.debug('b');"));

        let missing = execute_propose_patch(
            &temp,
            &json!({
                "path": "Sample.cls",
                "old_text": "nonexistent_line",
                "new_text": "x",
                "rationale": "Should fail"
            }),
            None,
        );
        assert!(missing.is_err());

        let _ = fs::remove_dir_all(&temp);
    }
}
