use crate::lsp_dap::DiagnosticItem;
use crate::sf_schema_cache::OrgSchemaCache;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

fn find_apex_class_file(workspace_root: &Path, class_name: &str) -> Option<(String, PathBuf)> {
    let target = format!("{class_name}.cls").to_ascii_lowercase();
    let default_path = workspace_root
        .join("force-app")
        .join("main")
        .join("default")
        .join("classes")
        .join(format!("{class_name}.cls"));
    if default_path.is_file() {
        return Some((
            format!("force-app/main/default/classes/{class_name}.cls"),
            default_path,
        ));
    }
    for entry in WalkDir::new(workspace_root)
        .max_depth(7)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_file()
            && entry.file_name().to_string_lossy().to_ascii_lowercase() == target
        {
            let rel = entry
                .path()
                .strip_prefix(workspace_root)
                .unwrap_or(entry.path())
                .to_string_lossy()
                .replace('\\', "/");
            return Some((rel, entry.path().to_path_buf()));
        }
    }
    None
}

fn find_aura_enabled_method(apex_src: &str, method_name: &str) -> Option<(usize, bool)> {
    let lines: Vec<&str> = apex_src.lines().collect();
    let target = format!("{method_name}(").to_ascii_lowercase();
    for (idx, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        if lower.contains(&target) && !lower.trim_start().starts_with("//") {
            let mut has_aura = lower.contains("@auraenabled");
            for i in (idx.saturating_sub(3)..idx).rev() {
                let prev = lines[i].to_ascii_lowercase();
                if prev.contains("@auraenabled") {
                    has_aura = true;
                    break;
                }
                if prev.contains(';') || prev.contains('}') || prev.contains('{') {
                    break;
                }
            }
            return Some((idx + 1, has_aura));
        }
    }
    None
}

fn extract_quoted_import(line: &str) -> Option<&str> {
    let quote = if line.contains('\'') { '\'' } else { '"' };
    let start = line.find(quote)? + 1;
    let end = line[start..].find(quote)? + start;
    Some(&line[start..end])
}

/// Validates LWC `@salesforce/schema/...` and `@salesforce/apex/...` imports against
/// the active org's cached schema and local Apex `@AuraEnabled` methods.
pub fn validate_lwc_contracts(
    workspace_root: &Path,
    rel_path: &str,
    content: &str,
    schema_cache: &OrgSchemaCache,
) -> Vec<DiagnosticItem> {
    let lower_path = rel_path.to_ascii_lowercase();
    if !lower_path.ends_with(".js") && !lower_path.ends_with(".ts") {
        return Vec::new();
    }
    let mut diags = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let Some(spec) = extract_quoted_import(line) else {
            continue;
        };
        if let Some(schema_ref) = spec.strip_prefix("@salesforce/schema/") {
            if let Some((obj, field)) = schema_ref.split_once('.')
                && let Some(cached) = schema_cache.get_case_insensitive(obj)
            {
                let exists = cached
                    .fields
                    .iter()
                    .any(|f| f.name.eq_ignore_ascii_case(field));
                if !exists {
                    diags.push(DiagnosticItem {
                        file: rel_path.to_string(),
                        line: line_no,
                        severity: "error",
                        message: format!(
                            "LWC Schema Contract: `{obj}.{field}` not found in cached org schema for `{}`.",
                            cached.name
                        ),
                    });
                }
            }
        } else if let Some(apex_ref) = spec.strip_prefix("@salesforce/apex/")
            && let Some((cls, method)) = apex_ref.split_once('.')
        {
            match find_apex_class_file(workspace_root, cls) {
                None => {
                    diags.push(DiagnosticItem {
                        file: rel_path.to_string(),
                        line: line_no,
                        severity: "warning",
                        message: format!(
                            "LWC Apex Contract: Apex class `{cls}` not found in workspace."
                        ),
                    });
                }
                Some((_, abs_path)) => {
                    if let Ok(apex_src) = fs::read_to_string(&abs_path) {
                        match find_aura_enabled_method(&apex_src, method) {
                            None => diags.push(DiagnosticItem {
                                file: rel_path.to_string(),
                                line: line_no,
                                severity: "error",
                                message: format!(
                                    "LWC Apex Contract: method `{method}` not found in `{cls}.cls`."
                                ),
                            }),
                            Some((_, false)) => diags.push(DiagnosticItem {
                                file: rel_path.to_string(),
                                line: line_no,
                                severity: "error",
                                message: format!(
                                    "LWC Apex Contract: `{cls}.{method}` is missing `@AuraEnabled`."
                                ),
                            }),
                            Some((_, true)) => {}
                        }
                    }
                }
            }
        }
    }
    diags
}

/// Resolves an `@salesforce/apex/ClassName.methodName` import on `cursor_line_1` to `(rel_path, line)`.
pub fn find_lwc_apex_definition(
    workspace_root: &Path,
    content: &str,
    cursor_line_1: usize,
) -> Option<(String, usize)> {
    let line = content.lines().nth(cursor_line_1.saturating_sub(1))?;
    let spec = extract_quoted_import(line)?;
    let apex_ref = spec.strip_prefix("@salesforce/apex/")?;
    let (cls, method) = apex_ref.split_once('.')?;
    let (rel_path, abs_path) = find_apex_class_file(workspace_root, cls)?;
    let src = fs::read_to_string(abs_path).ok()?;
    let (ln, _) = find_aura_enabled_method(&src, method)?;
    Some((rel_path, ln))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness_bridge::SObjectFieldInfo;

    #[test]
    fn validates_lwc_schema_and_apex_contracts_and_resolves_definition() {
        let temp = std::env::temp_dir().join("sf_agent_ide_lwc_contract_test");
        let _ = fs::remove_dir_all(&temp);
        let cls_dir = temp.join("force-app").join("main").join("default").join("classes");
        fs::create_dir_all(&cls_dir).unwrap();
        fs::write(
            cls_dir.join("LeadController.cls"),
            "public with sharing class LeadController {\n    @AuraEnabled(cacheable=true)\n    public static List<Account> getTop() { return null; }\n    public static void helperOnly() {}\n}\n",
        )
        .unwrap();

        let mut cache = OrgSchemaCache {
            org: "dev".to_string(),
            ..Default::default()
        };
        cache.upsert_from_field_info(
            "Account",
            &[SObjectFieldInfo {
                name: "Name".to_string(),
                label: "Name".to_string(),
                field_type: "string".to_string(),
                custom: false,
            }],
        );

        let lwc_js = "\
import NAME_FIELD from '@salesforce/schema/Account.Name';
import BAD_FIELD from '@salesforce/schema/Account.NonExistent__c';
import getTop from '@salesforce/apex/LeadController.getTop';
import helperOnly from '@salesforce/apex/LeadController.helperOnly';
";
        let diags = validate_lwc_contracts(
            &temp,
            "force-app/main/default/lwc/leadCard/leadCard.js",
            lwc_js,
            &cache,
        );
        assert_eq!(diags.len(), 2);
        assert!(diags[0].message.contains("Account.NonExistent__c"));
        assert!(diags[1].message.contains("missing `@AuraEnabled`"));

        let def = find_lwc_apex_definition(&temp, lwc_js, 3).unwrap();
        assert_eq!(def.0, "force-app/main/default/classes/LeadController.cls");
        assert_eq!(def.1, 3);

        let _ = fs::remove_dir_all(&temp);
    }
}
