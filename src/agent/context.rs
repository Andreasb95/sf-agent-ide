use crate::agent::tools::DiagnosticSnapshot;
use crate::editor::CodeSymbol;
use crate::sf_schema_cache::OrgSchemaCache;
use crate::workspace::WorkspaceFile;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectRule {
    pub source: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionKind {
    File(String),
    Symbol(String),
    SObject(String),
    Field(String),
    Spec,
    LogLatest,
    Problems,
    Terminal,
    Diff,
    Org,
}

#[derive(Clone, Debug)]
pub struct MentionCandidate {
    pub insert_text: String,
    pub label: String,
    pub category: &'static str,
}

#[derive(Clone, Debug, Default)]
pub struct ContextBudget {
    pub rules_tokens: usize,
    pub files_tokens: usize,
    pub schema_tokens: usize,
    pub diagnostics_tokens: usize,
    pub git_tokens: usize,
    pub history_tokens: usize,
    pub max_tokens: usize,
}

impl ContextBudget {
    pub fn total_tokens(&self) -> usize {
        self.rules_tokens
            + self.files_tokens
            + self.schema_tokens
            + self.diagnostics_tokens
            + self.git_tokens
            + self.history_tokens
    }
}

pub fn load_workspace_rules(workspace_root: &Path) -> Vec<ProjectRule> {
    let candidates = [
        "AGENTS.md",
        "CLAUDE.md",
        ".forge/rules.md",
        ".cursorrules",
    ];
    let mut rules = Vec::new();
    for rel in candidates {
        let path = workspace_root.join(rel);
        if let Ok(content) = fs::read_to_string(&path) {
            let trimmed = content.trim();
            if !trimmed.is_empty() {
                let capped: String = trimmed.chars().take(4000).collect();
                rules.push(ProjectRule {
                    source: rel.to_string(),
                    content: capped,
                });
            }
        }
    }
    rules
}

/// If the prompt ends with an active `@query` token, returns `(start_byte_idx, query)`.
pub fn extract_active_mention_query(prompt: &str) -> Option<(usize, String)> {
    let at_pos = prompt.rfind('@')?;
    if at_pos > 0 {
        let prev = prompt[..at_pos].chars().last()?;
        if !prev.is_whitespace() {
            return None;
        }
    }
    let after = &prompt[at_pos + 1..];
    if after.contains(char::is_whitespace) {
        return None;
    }
    Some((at_pos, after.to_string()))
}

#[cfg(test)]
pub fn suggest_mentions(
    query: &str,
    files: &[WorkspaceFile],
    symbols: &[CodeSymbol],
) -> Vec<MentionCandidate> {
    suggest_mentions_with_schema(query, files, symbols, None)
}

pub fn suggest_mentions_with_schema(
    query: &str,
    files: &[WorkspaceFile],
    symbols: &[CodeSymbol],
    schema_cache: Option<&OrgSchemaCache>,
) -> Vec<MentionCandidate> {
    let q = query.trim().to_lowercase();
    let mut out = Vec::new();

    for (tag, label) in [
        ("@diagnostics", "Active workspace diagnostics"),
        ("@git-diff", "Git working tree changes"),
        ("@problems", "All workspace diagnostics"),
        ("@diff", "Git working tree changes"),
        ("@terminal", "Recent terminal output"),
        ("@org", "Active Salesforce Org"),
    ] {
        let bare = tag.trim_start_matches('@');
        if q.is_empty() || bare.contains(&q) {
            out.push(MentionCandidate {
                insert_text: tag.to_string(),
                label: label.to_string(),
                category: "Context",
            });
        }
    }

    for (tag, label) in [
        ("@Spec", "Active Harness spec"),
        ("@Log:latest", "Latest Apex debug log"),
    ] {
        let bare = tag.trim_start_matches('@').to_ascii_lowercase();
        if q.is_empty() || bare.contains(&q) {
            out.push(MentionCandidate {
                insert_text: tag.to_string(),
                label: label.to_string(),
                category: "Context",
            });
        }
    }

    if let Some(cache) = schema_cache {
        let sobj_q = q.strip_prefix("sobject:").unwrap_or(&q);
        if q.is_empty() || q.starts_with("sobject") || !cache.sobjects.is_empty() {
            for s in cache.suggest_sobjects(sobj_q, 6) {
                out.push(MentionCandidate {
                    insert_text: format!("@SObject:{}", s.name),
                    label: format!("{} fields", s.fields.len()),
                    category: "Schema",
                });
            }
        }
        if let Some(field_q) = q.strip_prefix("field:") {
            for (obj, f) in cache.suggest_fields(field_q, 8) {
                out.push(MentionCandidate {
                    insert_text: format!("@Field:{obj}.{name}", name = f.name),
                    label: f.field_type.clone(),
                    category: "Field",
                });
            }
        }
    }

    for f in files {
        let file_q = q.strip_prefix("file:").unwrap_or(&q);
        if file_q.is_empty() || f.rel_path.to_lowercase().contains(file_q) {
            out.push(MentionCandidate {
                insert_text: format!("@file:{}", f.rel_path),
                label: f.name.clone(),
                category: "File",
            });
            if out.len() >= 12 {
                break;
            }
        }
    }

    for s in symbols {
        let sym_q = q.strip_prefix("symbol:").unwrap_or(&q);
        if sym_q.is_empty() || s.label.to_lowercase().contains(sym_q) {
            out.push(MentionCandidate {
                insert_text: format!("@symbol:{}", s.label),
                label: format!("Ln {}", s.line),
                category: "Symbol",
            });
            if out.len() >= 16 {
                break;
            }
        }
    }

    out
}

pub fn parse_mentions(prompt: &str) -> Vec<MentionKind> {
    let mut mentions = Vec::new();
    for token in prompt.split_whitespace() {
        let clean = token.trim_end_matches([',', '.', ';', ':']);
        if let Some(rest) = clean.strip_prefix("@file:") {
            if !rest.is_empty() {
                mentions.push(MentionKind::File(rest.to_string()));
            }
        } else if let Some(rest) = clean.strip_prefix("@symbol:") {
            if !rest.is_empty() {
                mentions.push(MentionKind::Symbol(rest.to_string()));
            }
        } else if clean.to_ascii_lowercase().starts_with("@sobject:") {
            let rest = &clean["@sobject:".len()..];
            if !rest.is_empty() {
                mentions.push(MentionKind::SObject(rest.to_string()));
            }
        } else if clean.to_ascii_lowercase().starts_with("@field:") {
            let rest = &clean["@field:".len()..];
            if !rest.is_empty() {
                mentions.push(MentionKind::Field(rest.to_string()));
            }
        } else if clean.eq_ignore_ascii_case("@spec") {
            mentions.push(MentionKind::Spec);
        } else if clean.eq_ignore_ascii_case("@log:latest") {
            mentions.push(MentionKind::LogLatest);
        } else if clean == "@problems" || clean == "@diagnostics" {
            mentions.push(MentionKind::Problems);
        } else if clean == "@terminal" {
            mentions.push(MentionKind::Terminal);
        } else if clean == "@diff" || clean == "@git-diff" {
            mentions.push(MentionKind::Diff);
        } else if clean == "@org" {
            mentions.push(MentionKind::Org);
        }
    }
    mentions
}

fn mention_aliases(mention: &str) -> &'static [&'static str] {
    match mention {
        "@diagnostics" | "@problems" => &["@diagnostics", "@problems"],
        "@git-diff" | "@diff" => &["@git-diff", "@diff"],
        "@terminal" => &["@terminal"],
        "@org" => &["@org"],
        "@Spec" | "@spec" => &["@Spec", "@spec"],
        "@Log:latest" | "@log:latest" => &["@Log:latest", "@log:latest"],
        _ => &[],
    }
}

fn token_matches_mention(token: &str, mention: &str) -> bool {
    let clean = token.trim_end_matches([',', '.', ';', ':']);
    let aliases = mention_aliases(mention);
    if aliases.is_empty() {
        clean == mention
    } else {
        aliases.contains(&clean)
    }
}

/// Returns `true` if `prompt` already contains `mention` (or a canonical alias).
pub fn has_context_mention(prompt: &str, mention: &str) -> bool {
    prompt
        .split_whitespace()
        .any(|tok| token_matches_mention(tok, mention))
}

/// Toggles a quick `@mention` token in `prompt`. Returns `true` if inserted, `false` if removed.
pub fn toggle_context_mention(prompt: &mut String, mention: &str) -> bool {
    if has_context_mention(prompt, mention) {
        let kept: Vec<&str> = prompt
            .split_whitespace()
            .filter(|tok| !token_matches_mention(tok, mention))
            .collect();
        *prompt = kept.join(" ");
        if !prompt.is_empty() {
            prompt.push(' ');
        }
        false
    } else {
        if !prompt.is_empty() && !prompt.ends_with(char::is_whitespace) {
            prompt.push(' ');
        }
        prompt.push_str(mention);
        prompt.push(' ');
        true
    }
}

pub struct ContextAssemblyInput<'a> {
    pub workspace_root: &'a Path,
    pub prompt: &'a str,
    pub active_file: Option<(&'a str, &'a str)>,
    pub attach_active_file: bool,
    pub attach_diagnostics: bool,
    pub attach_git_diff: bool,
    pub attach_org: bool,
    pub diagnostics: &'a [DiagnosticSnapshot],
    pub git_branch: &'a str,
    pub git_changed_paths: &'a [String],
    pub selected_org: &'a str,
    pub terminal_tail: &'a str,
    pub history_chars: usize,
    pub pinned_sobjects: &'a [String],
    pub schema_cache: Option<&'a OrgSchemaCache>,
    pub active_spec_summary: Option<&'a str>,
    pub latest_log_summary: Option<&'a str>,
}

pub fn assemble_context_packet(input: ContextAssemblyInput<'_>) -> (String, ContextBudget) {
    let mentions = parse_mentions(input.prompt);
    let mut sections = Vec::new();
    let mut budget = ContextBudget {
        history_tokens: input.history_chars / 4,
        max_tokens: 128_000,
        ..Default::default()
    };

    // 1. Project Rules
    let rules = load_workspace_rules(input.workspace_root);
    if !rules.is_empty() {
        let mut r_buf = String::from("## Project Rules\n");
        for r in rules {
            r_buf.push_str(&format!("### {}\n{}\n\n", r.source, r.content));
        }
        budget.rules_tokens = r_buf.len() / 4;
        sections.push(r_buf);
    }

    // 2. Active & @file: mentions
    let mut file_buf = String::new();
    if input.attach_active_file
        && let Some((path, text)) = input.active_file {
            let capped: String = text.chars().take(6000).collect();
            file_buf.push_str(&format!("### Active File: `{path}`\n```\n{capped}\n```\n\n"));
        }
    for m in &mentions {
        if let MentionKind::File(rel) = m {
            if input.active_file.is_some_and(|(p, _)| p == rel) {
                continue;
            }
            if let Ok(resolved) = crate::agent::tools::resolve_workspace_path(input.workspace_root, rel)
                && let Ok(content) = fs::read_to_string(resolved) {
                    let capped: String = content.chars().take(4000).collect();
                    file_buf.push_str(&format!("### Mentioned File: `{rel}`\n```\n{capped}\n```\n\n"));
                }
        } else if let MentionKind::Symbol(sym) = m {
            file_buf.push_str(&format!("### Focus Symbol: `{sym}`\n\n"));
        }
    }
    if !file_buf.is_empty() {
        budget.files_tokens = file_buf.len() / 4;
        sections.push(file_buf);
    }

    // 2b. Salesforce Org Schema Contracts (pinned SObjects + @SObject: + @Field:)
    if let Some(cache) = input.schema_cache {
        let mut s_buf = String::new();
        let mut seen_objs: HashSet<String> = HashSet::new();
        for sobj in input.pinned_sobjects.iter().chain(mentions.iter().filter_map(|m| {
            if let MentionKind::SObject(s) = m {
                Some(s)
            } else {
                None
            }
        })) {
            let key = sobj.trim().to_ascii_lowercase();
            if key.is_empty() || !seen_objs.insert(key) {
                continue;
            }
            if let Some(contract) = cache.format_compact_contract(sobj, 45) {
                s_buf.push_str(&contract);
            } else {
                s_buf.push_str(&format!(
                    "### SObject `{sobj}` (not yet cached — run Describe to fetch fields)\n\n"
                ));
            }
        }
        let mut field_lines = String::new();
        for m in &mentions {
            if let MentionKind::Field(spec) = m
                && let Some(line) = cache.format_field_contract(spec)
            {
                field_lines.push_str(&line);
            }
        }
        if !field_lines.is_empty() {
            s_buf.push_str("### Referenced Fields\n");
            s_buf.push_str(&field_lines);
            s_buf.push('\n');
        }
        if !s_buf.is_empty() {
            let wrapped = format!("## Salesforce Org Schema Contracts\n{s_buf}");
            budget.schema_tokens = wrapped.len() / 4;
            sections.push(wrapped);
        }
    }

    // 3. Diagnostics
    let want_diags = input.attach_diagnostics || mentions.contains(&MentionKind::Problems);
    if want_diags && !input.diagnostics.is_empty() {
        let mut d_buf = String::from("## Active Diagnostics\n");
        for d in input.diagnostics.iter().take(25) {
            d_buf.push_str(&format!(
                "- `{}:{}` [{}] {}\n",
                d.rel_path, d.line, d.severity, d.message
            ));
        }
        budget.diagnostics_tokens = d_buf.len() / 4;
        sections.push(d_buf);
    }

    // 4. Git / Org / Terminal
    let mut env_buf = String::new();
    let want_git = input.attach_git_diff || mentions.contains(&MentionKind::Diff);
    if want_git {
        env_buf.push_str(&format!("## Git Branch: `{}`\n", input.git_branch));
        for p in input.git_changed_paths.iter().take(20) {
            env_buf.push_str(&format!("- modified: `{p}`\n"));
        }
        env_buf.push('\n');
    }
    if (input.attach_org || mentions.contains(&MentionKind::Org)) && !input.selected_org.is_empty() {
        env_buf.push_str(&format!("## Target Salesforce Org: `{}`\n\n", input.selected_org));
    }
    if mentions.contains(&MentionKind::Terminal) && !input.terminal_tail.trim().is_empty() {
        let tail: String = input.terminal_tail.chars().rev().take(1500).collect::<String>().chars().rev().collect();
        env_buf.push_str(&format!("## Recent Terminal Output\n```\n{tail}\n```\n\n"));
    }
    if mentions.contains(&MentionKind::Spec)
        && let Some(spec) = input.active_spec_summary
        && !spec.trim().is_empty()
    {
        env_buf.push_str(&format!("## Active Harness Spec\n{spec}\n\n"));
    }
    if mentions.contains(&MentionKind::LogLatest)
        && let Some(log) = input.latest_log_summary
        && !log.trim().is_empty()
    {
        let tail: String = log
            .chars()
            .rev()
            .take(2500)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        env_buf.push_str(&format!("## Latest Apex Debug Log\n```\n{tail}\n```\n\n"));
    }
    if !env_buf.is_empty() {
        budget.git_tokens = env_buf.len() / 4;
        sections.push(env_buf);
    }

    (sections.join("\n"), budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mentions_cleanly() {
        let mentions = parse_mentions("Fix @problems in @file:src/main.rs around @symbol:main and check @diff");
        assert_eq!(
            mentions,
            vec![
                MentionKind::Problems,
                MentionKind::File("src/main.rs".to_string()),
                MentionKind::Symbol("main".to_string()),
                MentionKind::Diff,
            ]
        );
    }

    #[test]
    fn extracts_active_mention_at_end() {
        assert_eq!(
            extract_active_mention_query("check @src/app"),
            Some((6, "src/app".to_string()))
        );
        assert_eq!(extract_active_mention_query("email@example.com"), None);
        assert_eq!(extract_active_mention_query("@problems done"), None);
    }

    #[test]
    fn parses_diagnostics_and_git_diff_aliases() {
        let mentions = parse_mentions("Inspect @diagnostics and summarize @git-diff.");
        assert_eq!(mentions, vec![MentionKind::Problems, MentionKind::Diff]);
    }

    #[test]
    fn suggests_diagnostics_and_git_diff_chips() {
        let diag_cands = suggest_mentions("diag", &[], &[]);
        assert!(diag_cands.iter().any(|c| c.insert_text == "@diagnostics"));

        let git_cands = suggest_mentions("git", &[], &[]);
        assert!(git_cands.iter().any(|c| c.insert_text == "@git-diff"));
    }

    #[test]
    fn toggles_context_mentions_cleanly() {
        let mut prompt = String::new();
        assert!(toggle_context_mention(&mut prompt, "@diagnostics"));
        assert_eq!(prompt, "@diagnostics ");
        assert!(has_context_mention(&prompt, "@diagnostics"));

        assert!(toggle_context_mention(&mut prompt, "@git-diff"));
        assert_eq!(prompt, "@diagnostics @git-diff ");

        // Removing via alias or canonical name removes cleanly
        assert!(!toggle_context_mention(&mut prompt, "@diagnostics"));
        assert_eq!(prompt, "@git-diff ");
        assert!(!has_context_mention(&prompt, "@diagnostics"));

        assert!(!toggle_context_mention(&mut prompt, "@git-diff"));
        assert_eq!(prompt, "");
    }

    #[test]
    fn loads_agents_md_rule_from_workspace() {
        let temp = std::env::temp_dir().join("sf_agent_ide_ctx_test");
        let _ = fs::create_dir_all(&temp);
        fs::write(temp.join("AGENTS.md"), "Always bulkify Apex triggers.").unwrap();
        let rules = load_workspace_rules(&temp);
        assert!(rules.iter().any(|r| r.source == "AGENTS.md" && r.content.contains("bulkify")));
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn parses_and_assembles_schema_spec_and_log_mentions() {
        use crate::harness_bridge::SObjectFieldInfo;
        let mut cache = OrgSchemaCache {
            org: "dev-org".to_string(),
            ..Default::default()
        };
        cache.upsert_from_field_info(
            "Account",
            &[SObjectFieldInfo {
                name: "Industry".to_string(),
                label: "Industry".to_string(),
                field_type: "picklist".to_string(),
                custom: false,
            }],
        );
        let mentions = parse_mentions("Use @SObject:Account and @Field:Account.Industry with @Spec and @Log:latest");
        assert_eq!(
            mentions,
            vec![
                MentionKind::SObject("Account".to_string()),
                MentionKind::Field("Account.Industry".to_string()),
                MentionKind::Spec,
                MentionKind::LogLatest,
            ]
        );

        let temp = std::env::temp_dir().join("sf_agent_ide_schema_ctx_test");
        let _ = fs::create_dir_all(&temp);
        let pinned = vec!["Account".to_string()];
        let (packet, budget) = assemble_context_packet(ContextAssemblyInput {
            workspace_root: &temp,
            prompt: "Check @Field:Account.Industry and @Spec",
            active_file: None,
            attach_active_file: false,
            attach_diagnostics: false,
            attach_git_diff: false,
            attach_org: true,
            diagnostics: &[],
            git_branch: "main",
            git_changed_paths: &[],
            selected_org: "dev-org",
            terminal_tail: "",
            history_chars: 0,
            pinned_sobjects: &pinned,
            schema_cache: Some(&cache),
            active_spec_summary: Some("Spec: Build Account trigger"),
            latest_log_summary: None,
        });
        assert!(packet.contains("Salesforce Org Schema Contracts"));
        assert!(packet.contains("`Industry` (picklist)"));
        assert!(packet.contains("Spec: Build Account trigger"));
        assert!(budget.schema_tokens > 0);
        assert_eq!(
            budget.total_tokens(),
            budget.rules_tokens
                + budget.files_tokens
                + budget.schema_tokens
                + budget.diagnostics_tokens
                + budget.git_tokens
                + budget.history_tokens
        );
        let _ = fs::remove_dir_all(&temp);
    }
}
