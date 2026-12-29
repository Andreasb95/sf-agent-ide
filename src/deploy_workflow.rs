use crate::workspace::WorkspaceFile;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SfMetadataCategory {
    ApexClasses,
    ApexTriggers,
    Lwc,
    Flows,
    Objects,
    PermissionSets,
}

impl SfMetadataCategory {
    pub const ALL: &'static [Self] = &[
        Self::ApexClasses,
        Self::ApexTriggers,
        Self::Lwc,
        Self::Flows,
        Self::Objects,
        Self::PermissionSets,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ApexClasses => "Apex Classes",
            Self::ApexTriggers => "Apex Triggers",
            Self::Lwc => "Lightning Web Components",
            Self::Flows => "Flows",
            Self::Objects => "Objects",
            Self::PermissionSets => "Permission Sets",
        }
    }
}

pub fn classify_salesforce_metadata(
    files: &[WorkspaceFile],
) -> Vec<(SfMetadataCategory, Vec<WorkspaceFile>)> {
    let mut groups: Vec<(SfMetadataCategory, Vec<WorkspaceFile>)> = SfMetadataCategory::ALL
        .iter()
        .map(|&cat| (cat, Vec::new()))
        .collect();

    for f in files {
        let lower = f.rel_path.to_lowercase();
        let cat = if lower.ends_with(".cls") {
            Some(SfMetadataCategory::ApexClasses)
        } else if lower.ends_with(".trigger") {
            Some(SfMetadataCategory::ApexTriggers)
        } else if lower.contains("/lwc/") && (lower.ends_with(".js") || lower.ends_with(".html") || lower.ends_with(".css")) {
            Some(SfMetadataCategory::Lwc)
        } else if lower.ends_with(".flow-meta.xml") {
            Some(SfMetadataCategory::Flows)
        } else if lower.contains("/objects/") && (lower.ends_with(".object-meta.xml") || lower.ends_with(".field-meta.xml")) {
            Some(SfMetadataCategory::Objects)
        } else if lower.ends_with(".permissionset-meta.xml") || lower.contains("/permissionsets/") {
            Some(SfMetadataCategory::PermissionSets)
        } else {
            None
        };
        if let Some(c) = cat
            && let Some((_, list)) = groups.iter_mut().find(|(g, _)| *g == c) {
                list.push(f.clone());
            }
    }
    groups
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeployStep {
    #[default]
    SelectMetadata = 0,
    Review = 1,
    Deploy = 2,
    Result = 3,
}

impl DeployStep {
    pub fn label(self) -> &'static str {
        match self {
            Self::SelectMetadata => "1. Select Metadata",
            Self::Review => "2. Review",
            Self::Deploy => "3. Deploy",
            Self::Result => "4. Result",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeployComponentError {
    pub component: String,
    pub file_path: String,
    pub line: usize,
    pub problem: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeploymentRecord {
    pub id: String,
    pub timestamp_label: String,
    pub target_org: String,
    pub dry_run: bool,
    pub test_level: String,
    pub specific_tests: String,
    pub selected_paths: Vec<String>,
    pub succeeded: bool,
    pub component_count: usize,
    pub errors: Vec<DeployComponentError>,
    pub output_log: String,
}

#[derive(Clone, Debug)]
pub struct SfDebugLogEntry {
    pub id: String,
    pub operation: String,
    pub status: String,
    pub duration_ms: u64,
    pub start_time: String,
    pub log_length: u64,
}

#[derive(Clone, Debug)]
pub struct DeployWorkflowState {
    pub open: bool,
    pub step: DeployStep,
    pub selected_paths: HashSet<String>,
    pub search_filter: String,
    pub dry_run: bool,
    pub test_level: String,
    pub specific_tests: String,
    pub in_progress: bool,
    pub live_output: Vec<String>,
    pub active_result: Option<DeploymentRecord>,
}

impl Default for DeployWorkflowState {
    fn default() -> Self {
        Self {
            open: false,
            step: DeployStep::SelectMetadata,
            selected_paths: HashSet::new(),
            search_filter: String::new(),
            dry_run: true,
            test_level: "RunLocalTests".to_string(),
            specific_tests: String::new(),
            in_progress: false,
            live_output: Vec::new(),
            active_result: None,
        }
    }
}

/// Inspects selected Salesforce metadata files for missing companion `-meta.xml` files
/// and referenced custom objects/fields (`__c`) or Apex class tokens not included in the selection.
pub fn detect_metadata_dependencies(
    workspace_root: &Path,
    selected_paths: &HashSet<String>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    let selected_lower: HashSet<String> = selected_paths.iter().map(|s| s.to_lowercase()).collect();

    for rel in selected_paths {
        let lower = rel.to_lowercase();
        if lower.ends_with(".cls") || lower.ends_with(".trigger") {
            let meta_rel = format!("{rel}-meta.xml");
            if !workspace_root.join(&meta_rel).exists() {
                warnings.push(format!("Missing companion metadata: {meta_rel}"));
            }
        }
        if let Ok(content) = fs::read_to_string(workspace_root.join(rel))
            && (lower.ends_with(".cls") || lower.ends_with(".trigger")) {
                for token in content.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                    if token.ends_with("__c") && token.len() > 4 {
                        let needle = token.to_lowercase();
                        let covered = selected_lower.iter().any(|s| s.contains(&needle));
                        if !covered {
                            let msg = format!("{rel} references custom metadata `{token}` not in selection");
                            if !warnings.contains(&msg) && warnings.len() < 20 {
                                warnings.push(msg);
                            }
                        }
                    }
                }
            }
    }
    warnings
}

/// Fast bounded reference count helper for Apex CodeLens (`Refs: N`).
pub fn compute_apex_references(
    files: &[WorkspaceFile],
    workspace_root: &Path,
    class_name: &str,
) -> usize {
    if class_name.trim().is_empty() {
        return 0;
    }
    let mut refs = 0usize;
    let target_file_suffix = format!("/{class_name}.cls").to_lowercase();
    let mut scanned = 0usize;

    for f in files {
        let lower = f.rel_path.to_lowercase();
        if !(lower.ends_with(".cls")
            || lower.ends_with(".trigger")
            || lower.ends_with(".js")
            || lower.ends_with(".ts")
            || lower.ends_with(".flow-meta.xml"))
        {
            continue;
        }
        if lower.ends_with(&target_file_suffix) || lower == format!("{class_name}.cls").to_lowercase() {
            continue;
        }
        if let Ok(content) = fs::read_to_string(workspace_root.join(&f.rel_path))
            && content.contains(class_name) {
                refs += 1;
            }
        scanned += 1;
        if scanned >= 200 {
            break;
        }
    }
    refs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::SfFileKind;
    use std::path::PathBuf;

    fn mk_file(rel: &str) -> WorkspaceFile {
        WorkspaceFile {
            name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
            rel_path: rel.to_string(),
            abs_path: PathBuf::from(rel),
            kind: SfFileKind::from_path(Path::new(rel)),
        }
    }

    #[test]
    fn classifies_salesforce_metadata_categories() {
        let files = vec![
            mk_file("force-app/main/default/classes/ClaimService.cls"),
            mk_file("force-app/main/default/triggers/ClaimTrigger.trigger"),
            mk_file("force-app/main/default/lwc/claimCard/claimCard.js"),
            mk_file("force-app/main/default/flows/ClaimFlow.flow-meta.xml"),
            mk_file("force-app/main/default/objects/Claim__c/Claim__c.object-meta.xml"),
            mk_file("force-app/main/default/permissionsets/Claims_Admin.permissionset-meta.xml"),
        ];
        let grouped = classify_salesforce_metadata(&files);
        for (_, items) in &grouped {
            assert_eq!(items.len(), 1);
        }
    }

    #[test]
    fn detects_dependencies_and_counts_apex_references() {
        let dir = std::env::temp_dir().join(format!("forge_deploy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cls_dir = dir.join("force-app/main/default/classes");
        fs::create_dir_all(&cls_dir).unwrap();
        let svc_rel = "force-app/main/default/classes/ClaimService.cls";
        let ctrl_rel = "force-app/main/default/classes/ClaimController.cls";
        fs::write(dir.join(svc_rel), "public with sharing class ClaimService { Claim__c c; }").unwrap();
        fs::write(dir.join(ctrl_rel), "public with sharing class ClaimController { ClaimService s; }").unwrap();

        let mut selected = HashSet::new();
        selected.insert(svc_rel.to_string());
        let deps = detect_metadata_dependencies(&dir, &selected);
        assert!(deps.iter().any(|w| w.contains("Missing companion metadata")));
        assert!(deps.iter().any(|w| w.contains("Claim__c")));

        let files = vec![mk_file(svc_rel), mk_file(ctrl_rel)];
        assert_eq!(compute_apex_references(&files, &dir, "ClaimService"), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
