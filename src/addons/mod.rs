pub mod jira;
pub mod panel;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::secrets::{SecretBinding, redact_resolved_secrets, resolve_addon_env};
use crate::security::{
    is_workspace_trusted, load_enterprise_policy, record_audit_event_if_enabled,
};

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
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub secrets: HashMap<String, SecretBinding>,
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
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub secrets: HashMap<String, SecretBinding>,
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

    let policy = load_enterprise_policy();
    let mut search_roots = Vec::new();
    if policy.allow_workspace_addons {
        search_roots.push(workspace_root.join("addons"));
    }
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
                    env: manifest.env,
                    secrets: manifest.secrets,
                });
            }
        }
    }

    addons
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonCommandResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub injected_vars: usize,
}

/// Runs a folder-dropped addon's configured `command` with resolved 1Password secrets
/// and environment variables injected into the child process.
pub fn run_addon_command(
    workspace_root: &Path,
    addon: &AddonDescriptor,
) -> Result<AddonCommandResult, String> {
    let policy = load_enterprise_policy();
    let is_user_global = user_addons_dir()
        .map(|g| Path::new(&addon.source_dir).starts_with(&g))
        .unwrap_or(false);
    if !addon.is_builtin && !is_user_global {
        if !policy.allow_workspace_addons {
            let msg = "Enterprise policy disables workspace-local add-ons.".to_string();
            record_audit_event_if_enabled(
                policy.audit_logging,
                "policy_block",
                &addon.id,
                "denied",
                &msg,
            );
            return Err(msg);
        }
        if policy.require_workspace_trust_for_addons && !is_workspace_trusted(workspace_root) {
            let msg = format!(
                "Workspace is untrusted. Trust this workspace before running add-on '{}'.",
                addon.id
            );
            record_audit_event_if_enabled(
                policy.audit_logging,
                "policy_block",
                &addon.id,
                "denied",
                &msg,
            );
            return Err(msg);
        }
    }

    let cmd_str = addon
        .command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Add-on '{}' has no `command` configured.", addon.id))?;

    let resolved_env =
        resolve_addon_env(workspace_root, &addon.id, &addon.env, &addon.secrets)?;

    let work_dir = {
        let src = Path::new(&addon.source_dir);
        if src.is_dir() {
            src
        } else {
            workspace_root
        }
    };

    #[cfg(target_os = "windows")]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", cmd_str]);
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };

    cmd.current_dir(work_dir);
    cmd.envs(&resolved_env);

    let out = cmd
        .output()
        .map_err(|e| format!("Failed to execute add-on '{}': {e}", addon.id))?;

    let raw_stdout = String::from_utf8_lossy(&out.stdout);
    let raw_stderr = String::from_utf8_lossy(&out.stderr);

    let exit_code = out.status.code().unwrap_or(-1);
    record_audit_event_if_enabled(
        policy.audit_logging,
        "addon_run",
        &addon.id,
        if exit_code == 0 { "allowed" } else { "error" },
        &format!("exit={exit_code}, injected_vars={}", resolved_env.len()),
    );

    Ok(AddonCommandResult {
        exit_code,
        stdout: redact_resolved_secrets(&raw_stdout, &resolved_env),
        stderr: redact_resolved_secrets(&raw_stderr, &resolved_env),
        injected_vars: resolved_env.len(),
    })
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

    #[test]
    fn parses_addon_manifest_with_1password_secrets() {
        let tmp = std::env::temp_dir().join(format!(
            "billes-addon-secrets-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let custom_dir = tmp.join("addons").join("sec-runner");
        fs::create_dir_all(&custom_dir).unwrap();
        fs::write(
            custom_dir.join("addon.json"),
            r#"{
                "id": "sec-runner",
                "name": "Secret Runner",
                "command": "echo ok",
                "env": { "MODE": "prod" },
                "secrets": {
                    "API_TOKEN": "op://Vault/Item/token",
                    "ALT_KEY": { "source": "1password", "reference": "op://Vault/Alt/key", "optional": true }
                }
            }"#,
        )
        .unwrap();

        let discovered = discover_addons(&tmp);
        let addon = discovered
            .iter()
            .find(|a| a.id == "sec-runner")
            .expect("sec-runner addon should be discovered");
        assert_eq!(addon.env.get("MODE").map(String::as_str), Some("prod"));
        assert_eq!(addon.secrets.len(), 2);
        assert_eq!(
            addon.secrets["API_TOKEN"].reference(),
            "op://Vault/Item/token"
        );
        assert!(addon.secrets["ALT_KEY"].is_optional());

        let _ = fs::remove_dir_all(&tmp);
    }
}
