use crate::harness_bridge::sf_command;
use crate::sf_api::{sf_api, url_encode};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeployListMode {
    WorkingTree,
    WorkspaceFiles,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct DeployListItem {
    pub rel_path: String,
    pub metadata_type: String,
    pub git_status: String,
    pub untracked: bool,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum OrgBranchStatus {
    InBranch,
    NotInBranch,
    OrgNewer,
}

impl OrgBranchStatus {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::InBranch => "[In Branch]",
            Self::NotInBranch => "[Not in Branch]",
            Self::OrgNewer => "[Org Newer]",
        }
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct OrgMetadataRow {
    pub full_name: String,
    pub metadata_type: String,
    pub file_name: String,
    pub last_modified_by: String,
    pub last_modified_date: String,
    pub branch_status: OrgBranchStatus,
    pub selected: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MergeConflictState {
    pub rel_path: String,
    pub org_modified_by: String,
    pub org_modified_date: String,
    pub local_content: String,
    pub org_content: String,
    pub target_org: String,
}

pub fn is_deployable_metadata_file(rel_path: &str) -> bool {
    let lower = rel_path.to_ascii_lowercase();
    lower.ends_with(".cls")
        || lower.ends_with(".trigger")
        || lower.ends_with(".page")
        || lower.ends_with(".component")
        || lower.ends_with("-meta.xml")
        || (lower.contains("/lwc/")
            && (lower.ends_with(".html") || lower.ends_with(".js") || lower.ends_with(".ts") || lower.ends_with(".css")))
}

pub fn infer_metadata_type(rel_path: &str) -> &'static str {
    let lower = rel_path.to_ascii_lowercase();
    if lower.ends_with(".cls") || lower.ends_with(".cls-meta.xml") {
        "ApexClass"
    } else if lower.ends_with(".trigger") || lower.ends_with(".trigger-meta.xml") {
        "ApexTrigger"
    } else if lower.contains("/lwc/") {
        "LightningComponentBundle"
    } else if lower.ends_with(".flow-meta.xml") {
        "Flow"
    } else if lower.ends_with(".permissionset-meta.xml") {
        "PermissionSet"
    } else if lower.ends_with(".profile-meta.xml") {
        "Profile"
    } else if lower.ends_with(".field-meta.xml") {
        "CustomField"
    } else if lower.ends_with(".object-meta.xml") {
        "CustomObject"
    } else if lower.ends_with(".tab-meta.xml") {
        "CustomTab"
    } else if lower.ends_with(".page") || lower.ends_with(".page-meta.xml") {
        "ApexPage"
    } else {
        "Metadata"
    }
}

pub fn read_package_directories(root: &Path) -> Vec<String> {
    let sfdx_project = root.join("sfdx-project.json");
    if let Ok(raw) = fs::read_to_string(&sfdx_project)
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(arr) = json.get("packageDirectories").and_then(|v| v.as_array()) {
                let dirs: Vec<String> = arr
                    .iter()
                    .filter_map(|item| item.get("path").and_then(|v| v.as_str()))
                    .map(|s| s.trim_matches('/').trim_matches('\\').to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if !dirs.is_empty() {
                    return dirs;
                }
            }
    vec!["force-app".to_string()]
}

pub fn scan_working_tree_deploy_list(root: &Path, pre_select_untracked: bool) -> Vec<DeployListItem> {
    let mut items = Vec::new();
    let mut cmd = std::process::Command::new("git");
    cmd.args(["status", "--porcelain=v1", "-uall"]).current_dir(root);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd.output() else {
        return items;
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines() {
        if line.len() < 4 {
            continue;
        }
        let code = &line[0..2];
        let raw_path = line[3..].trim().trim_matches('"');
        let rel_path = raw_path
            .rsplit(" -> ")
            .next()
            .unwrap_or(raw_path)
            .replace('\\', "/");
        if root.join(&rel_path).is_dir() || !is_deployable_metadata_file(&rel_path) {
            continue;
        }
        let untracked = code == "??";
        items.push(DeployListItem {
            metadata_type: infer_metadata_type(&rel_path).to_string(),
            rel_path,
            git_status: code.trim().to_string(),
            untracked,
            selected: if untracked { pre_select_untracked } else { true },
        });
    }
    items.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    items
}

pub fn scan_workspace_deploy_list(root: &Path) -> Vec<DeployListItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for pkg_dir in read_package_directories(root) {
        let base = root.join(&pkg_dir);
        if !base.exists() {
            continue;
        }
        for entry in WalkDir::new(&base).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(root) else {
                continue;
            };
            let rel_path = rel.to_string_lossy().replace('\\', "/");
            if !is_deployable_metadata_file(&rel_path) || !seen.insert(rel_path.clone()) {
                continue;
            }
            items.push(DeployListItem {
                metadata_type: infer_metadata_type(&rel_path).to_string(),
                rel_path,
                git_status: "WS".to_string(),
                untracked: false,
                selected: false, // 0 pre-selected in Workspace Files Mode
            });
        }
    }
    items.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    items
}

pub fn list_org_metadata_grid(
    root: &Path,
    org: &str,
    metadata_type: &str,
) -> Result<Vec<OrgMetadataRow>, String> {
    let mut args = vec![
        "org".to_string(),
        "list".to_string(),
        "metadata".to_string(),
        "--metadata-type".to_string(),
        metadata_type.to_string(),
        "--json".to_string(),
    ];
    if !org.trim().is_empty() && org != "No Org" {
        args.push("--target-org".to_string());
        args.push(org.trim().to_string());
    }
    let out = sf_command()
        .args(&args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("Failed to list metadata: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json: serde_json::Value = serde_json::from_str(&stdout)
        .map_err(|_| format!("Invalid JSON from `sf org list metadata`: {}", stdout.trim()))?;

    let local_files: HashSet<String> = scan_workspace_deploy_list(root)
        .into_iter()
        .filter_map(|i| {
            Path::new(&i.rel_path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
        })
        .collect();

    let mut rows = Vec::new();
    let arr = match json.get("result") {
        Some(serde_json::Value::Array(a)) => a.clone(),
        Some(obj @ serde_json::Value::Object(_)) => vec![obj.clone()],
        _ => Vec::new(),
    };
    for item in arr {
        let full_name = item.get("fullName").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if full_name.is_empty() {
            continue;
        }
        let file_name = item.get("fileName").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let last_modified_by = item
            .get("lastModifiedByName")
            .and_then(|v| v.as_str())
            .unwrap_or("-")
            .to_string();
        let last_modified_date = item
            .get("lastModifiedDate")
            .and_then(|v| v.as_str())
            .unwrap_or("-")
            .to_string();
        let in_branch = local_files.contains(&full_name.to_ascii_lowercase());
        rows.push(OrgMetadataRow {
            full_name,
            metadata_type: metadata_type.to_string(),
            file_name,
            last_modified_by,
            last_modified_date,
            branch_status: if in_branch {
                OrgBranchStatus::InBranch
            } else {
                OrgBranchStatus::NotInBranch
            },
            selected: false,
        });
    }
    rows.sort_by(|a, b| a.full_name.cmp(&b.full_name));
    Ok(rows)
}

/// Fetches server source code for ApexClass / ApexTrigger to power Diff Against Org & Conflict Detection.
pub fn fetch_org_source_for_file(
    org: &str,
    rel_path: &str,
) -> Result<(String, String, String), String> {
    let file_name = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Invalid file name: {rel_path}"))?;
    let lower = rel_path.to_ascii_lowercase();
    let (sobject, body_field) = if lower.ends_with(".cls") {
        ("ApexClass", "Body")
    } else if lower.ends_with(".trigger") {
        ("ApexTrigger", "Body")
    } else {
        return Err("Direct org source diff currently supports .cls and .trigger files.".to_string());
    };
    let q = format!(
        "SELECT Name, {body_field}, LastModifiedDate, LastModifiedBy.Name FROM {sobject} WHERE Name = '{file_name}' LIMIT 1"
    );
    let json = sf_api().rest_json(
        org,
        "GET",
        &format!("tooling/query/?q={}", url_encode(&q)),
        None,
    )?;
    let rec = json
        .pointer("/records/0")
        .ok_or_else(|| format!("{sobject} `{file_name}` not found in org `{org}`."))?;
    let body = rec
        .get(body_field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let modified_date = rec
        .get("LastModifiedDate")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let modified_by = rec
        .pointer("/LastModifiedBy/Name")
        .and_then(|v| v.as_str())
        .unwrap_or("Org User")
        .to_string();
    Ok((body, modified_by, modified_date))
}

pub fn format_conflict_markers(local_text: &str, org_text: &str, org_label: &str) -> String {
    format!(
        "<<<<<<< LOCAL (Current)\n{}\n=======\n{}\n>>>>>>> ORG ({org_label})\n",
        local_text.trim_end_matches('\n'),
        org_text.trim_end_matches('\n')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_deployable_metadata_files() {
        assert!(is_deployable_metadata_file("force-app/main/default/classes/AccountService.cls"));
        assert!(is_deployable_metadata_file("force-app/main/default/lwc/card/card.html"));
        assert!(is_deployable_metadata_file("force-app/main/default/permissionsets/Admin.permissionset-meta.xml"));
        assert!(!is_deployable_metadata_file("README.md"));
        assert_eq!(infer_metadata_type("force-app/main/default/classes/Foo.cls"), "ApexClass");
        assert_eq!(infer_metadata_type("force-app/main/default/lwc/myCmp/myCmp.js"), "LightningComponentBundle");
    }

    #[test]
    fn formats_git_style_conflict_markers() {
        let merged = format_conflict_markers("local line", "org line", "sandbox1");
        assert!(merged.contains("<<<<<<< LOCAL (Current)"));
        assert!(merged.contains("======="));
        assert!(merged.contains(">>>>>>> ORG (sandbox1)"));
    }
}
