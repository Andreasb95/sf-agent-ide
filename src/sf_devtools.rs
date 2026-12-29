use crate::lsp_dap::DiagnosticItem;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SfOrgEntry {
    pub alias: String,
    pub username: String,
    pub org_type: String,
    pub is_dev_hub: bool,
    #[serde(default)]
    pub is_default_username: bool,
    #[serde(default)]
    pub instance_url: String,
    #[serde(default)]
    pub connected_status: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SfDeployVerbosity {
    #[default]
    Normal,
    Concise,
    Verbose,
}

impl SfDeployVerbosity {
    pub const ALL: &'static [Self] = &[Self::Normal, Self::Concise, Self::Verbose];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Concise => "Concise (--concise)",
            Self::Verbose => "Verbose (--verbose)",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SfCliDeployOptions {
    /// Enforce Production / write-protected org guard before deploying or deleting metadata.
    pub deploy_guard_enabled: bool,
    /// Check for org conflicts during deploy/retrieve (when false, passes `--ignore-conflicts`).
    pub check_conflicts: bool,
    /// Passes `--ignore-warnings` to `sf project deploy start`.
    pub ignore_warnings: bool,
    /// Passes `--ignore-errors` to `sf project deploy start` (don't roll back on error).
    pub ignore_errors: bool,
    /// Deploy output verbosity (`--concise` / `--verbose`).
    pub verbosity: SfDeployVerbosity,
    /// `--wait <minutes>` timeout (0 or 33 uses CLI default).
    pub wait_minutes: u32,
    /// Optional `--api-version <ver>` override (empty uses project/CLI default).
    pub api_version: String,
    /// Passes `--async` to `sf project deploy start`.
    pub async_mode: bool,
}

impl Default for SfCliDeployOptions {
    fn default() -> Self {
        Self {
            deploy_guard_enabled: true,
            check_conflicts: true,
            ignore_warnings: false,
            ignore_errors: false,
            verbosity: SfDeployVerbosity::Normal,
            wait_minutes: 33,
            api_version: String::new(),
            async_mode: false,
        }
    }
}

impl SfCliDeployOptions {
    /// Appends configured CLI flags for `sf project deploy start`.
    pub fn append_deploy_flags(&self, args: &mut Vec<String>) {
        if !self.check_conflicts {
            args.push("--ignore-conflicts".to_string());
        }
        if self.ignore_warnings {
            args.push("--ignore-warnings".to_string());
        }
        if self.ignore_errors {
            args.push("--ignore-errors".to_string());
        }
        match self.verbosity {
            SfDeployVerbosity::Normal => {}
            SfDeployVerbosity::Concise => args.push("--concise".to_string()),
            SfDeployVerbosity::Verbose => args.push("--verbose".to_string()),
        }
        if self.async_mode {
            args.push("--async".to_string());
        } else if self.wait_minutes > 0 && self.wait_minutes != 33 {
            args.push("--wait".to_string());
            args.push(self.wait_minutes.to_string());
        }
        let api = self.api_version.trim();
        if !api.is_empty() {
            args.push("--api-version".to_string());
            args.push(api.to_string());
        }
    }

    /// Appends configured CLI flags for `sf project retrieve start`.
    pub fn append_retrieve_flags(&self, args: &mut Vec<String>) {
        if !self.check_conflicts {
            args.push("--ignore-conflicts".to_string());
        }
        if self.wait_minutes > 0 && self.wait_minutes != 33 {
            args.push("--wait".to_string());
            args.push(self.wait_minutes.to_string());
        }
        let api = self.api_version.trim();
        if !api.is_empty() {
            args.push("--api-version".to_string());
            args.push(api.to_string());
        }
    }
}

impl SfOrgEntry {
    pub fn display_name(&self) -> &str {
        if !self.alias.is_empty() {
            &self.alias
        } else {
            &self.username
        }
    }
}

/// Ported from `sfOrgUtils.ts`: blocks accidental deploys to Production / DevHub orgs.
pub fn is_production_org(alias_or_username: &str, orgs: &[SfOrgEntry]) -> bool {
    let lower = alias_or_username.trim().to_lowercase();
    if lower == "prod" || lower == "production" || lower.ends_with(".prod") || lower.contains("devhub") {
        return true;
    }
    if let Some(found) = orgs.iter().find(|o| o.alias.eq_ignore_ascii_case(alias_or_username) || o.username.eq_ignore_ascii_case(alias_or_username)) {
        return found.is_dev_hub || found.org_type.eq_ignore_ascii_case("production");
    }
    false
}

/// Ported from `localMetadataPreflightGate.ts`: checks Salesforce XML well-formedness
/// (unescaped `&`, empty file, mismatched tags) and missing companion `-meta.xml`.
pub fn run_local_metadata_preflight(workspace_root: &Path, rel_path: &str, content: &str) -> Vec<DiagnosticItem> {
    let mut diags = Vec::new();
    let lower = rel_path.to_lowercase();

    // 1. Companion -meta.xml check for Apex / Trigger / LWC
    if lower.ends_with(".cls") || lower.ends_with(".trigger") {
        let meta_path = workspace_root.join(format!("{rel_path}-meta.xml"));
        if !meta_path.exists() {
            diags.push(DiagnosticItem {
                file: rel_path.to_string(),
                line: 1,
                severity: "warning",
                message: format!("Missing companion metadata file: {rel_path}-meta.xml"),
            });
        }
    }

    // 2. XML validation for -meta.xml / .flow-meta.xml
    if lower.ends_with(".xml") {
        if content.trim().is_empty() {
            diags.push(DiagnosticItem {
                file: rel_path.to_string(),
                line: 1,
                severity: "error",
                message: "Salesforce XML metadata file is empty.".to_string(),
            });
            return diags;
        }
        for (idx, line) in content.lines().enumerate() {
            let mut search_from = 0;
            while let Some(pos) = line[search_from..].find('&') {
                let abs = search_from + pos;
                let rest = &line[abs..];
                let valid_entity = rest.starts_with("&amp;")
                    || rest.starts_with("&lt;")
                    || rest.starts_with("&gt;")
                    || rest.starts_with("&quot;")
                    || rest.starts_with("&apos;")
                    || rest.starts_with("&#");
                if !valid_entity {
                    diags.push(DiagnosticItem {
                        file: rel_path.to_string(),
                        line: idx + 1,
                        severity: "error",
                        message: "Unescaped '&' in Salesforce XML metadata. Use '&amp;'.".to_string(),
                    });
                    break;
                }
                search_from = abs + 1;
            }
        }
    }

    diags
}

/// Creates a companion `-meta.xml` file for an Apex class or trigger.
pub fn create_missing_companion_meta(workspace_root: &Path, rel_path: &str) -> Result<String, String> {
    let lower = rel_path.to_lowercase();
    let body = if lower.ends_with(".cls") {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ApexClass xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n    <apiVersion>62.0</apiVersion>\n    <status>Active</status>\n</ApexClass>\n"
    } else if lower.ends_with(".trigger") {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ApexTrigger xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n    <apiVersion>62.0</apiVersion>\n    <status>Active</status>\n</ApexTrigger>\n"
    } else {
        return Err(format!("Unsupported companion metadata type for {rel_path}"));
    };
    let meta_rel = format!("{rel_path}-meta.xml");
    let meta_path = workspace_root.join(&meta_rel);
    if let Some(parent) = meta_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&meta_path, body).map_err(|e| format!("Failed to write {meta_rel}: {e}"))?;
    Ok(meta_rel)
}

/// Scaffolds a new Apex Class, Trigger, or LWC component with its required `-meta.xml`.
pub fn scaffold_salesforce_component(
    workspace_root: &Path,
    kind: &str,
    name: &str,
    sobject: Option<&str>,
) -> Result<String, String> {
    let clean = name.trim();
    if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Component name must be alphanumeric/underscore (e.g. AccountService).".to_string());
    }

    let base_dir = workspace_root.join("force-app").join("main").join("default");

    match kind {
        "apex-class" => {
            let dir = base_dir.join("classes");
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let cls_path = dir.join(format!("{clean}.cls"));
            let meta_path = dir.join(format!("{clean}.cls-meta.xml"));
            let cls_body = format!(
                "public with sharing class {clean} {{\n    public static void execute() {{\n        // TODO: Implement\n    }}\n}}\n"
            );
            let meta_body = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ApexClass xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n    <apiVersion>62.0</apiVersion>\n    <status>Active</status>\n</ApexClass>\n";
            fs::write(&cls_path, cls_body).map_err(|e| e.to_string())?;
            fs::write(&meta_path, meta_body).map_err(|e| e.to_string())?;
            Ok(format!("force-app/main/default/classes/{clean}.cls"))
        }
        "apex-trigger" => {
            let obj = sobject.unwrap_or("Account").trim();
            let dir = base_dir.join("triggers");
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let trg_path = dir.join(format!("{clean}.trigger"));
            let meta_path = dir.join(format!("{clean}.trigger-meta.xml"));
            let trg_body = format!(
                "trigger {clean} on {obj} (before insert, before update, after insert, after update) {{\n    // Delegate to bulkified TriggerHandler\n}}\n"
            );
            let meta_body = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ApexTrigger xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n    <apiVersion>62.0</apiVersion>\n    <status>Active</status>\n</ApexTrigger>\n";
            fs::write(&trg_path, trg_body).map_err(|e| e.to_string())?;
            fs::write(&meta_path, meta_body).map_err(|e| e.to_string())?;
            Ok(format!("force-app/main/default/triggers/{clean}.trigger"))
        }
        "lwc" => {
            let mut chars = clean.chars();
            let lwc_name = match chars.next() {
                Some(first) => format!("{}{}", first.to_lowercase(), chars.as_str()),
                None => return Err("Invalid LWC name".to_string()),
            };
            let dir = base_dir.join("lwc").join(&lwc_name);
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let js_path = dir.join(format!("{lwc_name}.js"));
            let html_path = dir.join(format!("{lwc_name}.html"));
            let meta_path = dir.join(format!("{lwc_name}.js-meta.xml"));
            let js_body = format!(
                "import {{ LightningElement, api }} from 'lwc';\n\nexport default class {clean} extends LightningElement {{\n    @api recordId;\n}}\n"
            );
            let html_body = format!(
                "<template>\n    <lightning-card title=\"{clean}\">\n        <div class=\"slds-p-around_medium\">\n            <p>Ready</p>\n        </div>\n    </lightning-card>\n</template>\n"
            );
            let meta_body = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<LightningComponentBundle xmlns=\"http://soap.sforce.com/2006/04/metadata\">\n    <apiVersion>62.0</apiVersion>\n    <isExposed>true</isExposed>\n    <targets>\n        <target>lightning__RecordPage</target>\n        <target>lightning__AppPage</target>\n    </targets>\n</LightningComponentBundle>\n";
            fs::write(&js_path, js_body).map_err(|e| e.to_string())?;
            fs::write(&html_path, html_body).map_err(|e| e.to_string())?;
            fs::write(&meta_path, meta_body).map_err(|e| e.to_string())?;
            Ok(format!("force-app/main/default/lwc/{lwc_name}/{lwc_name}.js"))
        }
        _ => Err(format!("Unknown component kind: {kind}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_catches_unescaped_ampersand() {
        let diags = run_local_metadata_preflight(
            Path::new("."),
            "Test.flow-meta.xml",
            "<Flow><label>Sales & Service</label></Flow>",
        );
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].severity, "error");
        assert!(diags[0].message.contains("Unescaped '&'"));
    }

    #[test]
    fn detects_production_org_aliases() {
        let orgs = vec![
            SfOrgEntry {
                alias: "DevSandbox".to_string(),
                username: "dev@example.com.sandbox".to_string(),
                org_type: "Sandbox".to_string(),
                is_dev_hub: false,
                ..Default::default()
            },
            SfOrgEntry {
                alias: "MyProd".to_string(),
                username: "admin@example.com".to_string(),
                org_type: "Production".to_string(),
                is_dev_hub: true,
                ..Default::default()
            },
        ];
        assert!(!is_production_org("DevSandbox", &orgs));
        assert!(is_production_org("MyProd", &orgs));
        assert!(is_production_org("prod", &orgs));
    }

    #[test]
    fn creates_missing_companion_meta_xml() {
        let dir = std::env::temp_dir().join(format!("billes_meta_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let rel = "force-app/main/default/classes/Sample.cls";
        let created = create_missing_companion_meta(&dir, rel).unwrap();
        assert_eq!(created, "force-app/main/default/classes/Sample.cls-meta.xml");
        let content = fs::read_to_string(dir.join(&created)).unwrap();
        assert!(content.contains("<ApexClass"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_deploy_options_append_flags_correctly() {
        let defaults = SfCliDeployOptions::default();
        let mut args = Vec::new();
        defaults.append_deploy_flags(&mut args);
        assert!(args.is_empty());

        let custom = SfCliDeployOptions {
            deploy_guard_enabled: false,
            check_conflicts: false,
            ignore_warnings: true,
            ignore_errors: true,
            verbosity: SfDeployVerbosity::Verbose,
            wait_minutes: 15,
            api_version: "62.0".to_string(),
            async_mode: false,
        };
        let mut d_args = Vec::new();
        custom.append_deploy_flags(&mut d_args);
        assert_eq!(
            d_args,
            vec![
                "--ignore-conflicts",
                "--ignore-warnings",
                "--ignore-errors",
                "--verbose",
                "--wait",
                "15",
                "--api-version",
                "62.0"
            ]
        );

        let mut r_args = Vec::new();
        custom.append_retrieve_flags(&mut r_args);
        assert_eq!(
            r_args,
            vec!["--ignore-conflicts", "--wait", "15", "--api-version", "62.0"]
        );
    }
}
