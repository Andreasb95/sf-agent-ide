pub mod jira;
pub mod panel;

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub use jira::{ADDON_JIRA_CLI, JiraStoriesPanel, SETTING_FACTORY_BRIDGE};
pub use panel::AddonsPanel;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonSetting {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub default_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonDescriptor {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub requires_cli: Option<String>,
    pub source_dir: String,
    pub is_builtin: bool,
    pub open_panel_label: Option<String>,
    #[serde(default)]
    pub settings: Vec<AddonSetting>,
    /// Optional shell/CLI command for folder-dropped manifest addons.
    #[serde(default)]
    pub command: Option<String>,
}

/// Manifest schema for external/user-dropped addons in `addons/<name>/addon.json`
/// (either inside the workspace `addons/` folder or `~/.billes-ide/addons/`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AddonManifest {
    pub id: String,
    pub name: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub requires_cli: Option<String>,
    #[serde(default)]
    pub settings: Vec<AddonSetting>,
    #[serde(default)]
    pub command: Option<String>,
}

fn default_category() -> String {
    "Custom Add-on".to_string()
}

pub fn builtin_addons() -> Vec<AddonDescriptor> {
    vec![jira::descriptor()]
}

pub fn user_addons_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("addons"))
}

/// Discovers all built-in addons (from `src/addons/*`) plus any folder-based
/// `addon.json` manifests inside `<workspace>/addons/` and `~/.billes-ide/addons/`.
pub fn discover_addons(workspace_root: &Path) -> Vec<AddonDescriptor> {
    let mut addons = builtin_addons();
    let mut seen_ids: std::collections::HashSet<String> =
        addons.iter().map(|a| a.id.clone()).collect();

    let mut search_roots = vec![workspace_root.join("addons")];
    if let Some(global_dir) = user_addons_dir() {
        search_roots.push(global_dir);
    }

    for root in search_roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let manifest_path = dir.join("addon.json");
            if !manifest_path.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&manifest_path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_str::<AddonManifest>(&raw) else {
                continue;
            };
            if seen_ids.insert(manifest.id.clone()) {
                addons.push(AddonDescriptor {
                    id: manifest.id,
                    name: manifest.name,
                    category: manifest.category,
                    description: manifest.description,
                    requires_cli: manifest.requires_cli,
                    source_dir: dir.to_string_lossy().to_string(),
                    is_builtin: false,
                    open_panel_label: None,
                    settings: manifest.settings,
                    command: manifest.command,
                });
            }
        }
    }

    addons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_builtin_jira_and_external_manifest_addon() {
        let tmp = std::env::temp_dir().join(format!(
            "billes-addon-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let custom_dir = tmp.join("addons").join("my-linter");
        fs::create_dir_all(&custom_dir).unwrap();
        fs::write(
            custom_dir.join("addon.json"),
            r#"{
                "id": "my-linter",
                "name": "Custom Apex Linter",
                "category": "Linter",
                "description": "Runs custom Apex rules",
                "requires_cli": "pmd",
                "settings": [
                    { "key": "strict-mode", "label": "Strict Mode", "default_enabled": true }
                ]
            }"#,
        )
        .unwrap();

        let discovered = discover_addons(&tmp);
        assert!(discovered.iter().any(|a| a.id == ADDON_JIRA_CLI));
        let custom = discovered
            .iter()
            .find(|a| a.id == "my-linter")
            .expect("custom addon should be discovered");
        assert_eq!(custom.name, "Custom Apex Linter");
        assert_eq!(custom.settings.len(), 1);
        assert!(!custom.is_builtin);

        let _ = fs::remove_dir_all(&tmp);
    }
}
