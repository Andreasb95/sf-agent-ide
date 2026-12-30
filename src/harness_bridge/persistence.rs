use crate::deploy_workflow::DeploymentRecord;
use crate::sf_devtools::{SfCliDeployOptions, SfOrgEntry};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct IdePersistedState {
    pub last_workspace: Option<String>,
    pub dark_mode: Option<bool>,
    pub trusted_workspaces: Vec<String>,
    pub selected_profile: Option<String>,
    #[serde(default)]
    pub theme_preset: Option<String>,
    #[serde(default)]
    pub recent_files: Vec<String>,
    #[serde(default)]
    pub editor_font_size: Option<f32>,
    #[serde(default)]
    pub show_minimap: Option<bool>,
    #[serde(default)]
    pub word_wrap: Option<bool>,
    #[serde(default)]
    pub auto_save: Option<bool>,
    #[serde(default)]
    pub show_flow_panel: Option<bool>,
    #[serde(default)]
    pub deploy_test_level: Option<String>,
    #[serde(default)]
    pub reduced_motion: Option<bool>,
    #[serde(default)]
    pub show_codelens: Option<bool>,
    #[serde(default)]
    pub show_ai_suggestions: Option<bool>,
    #[serde(default)]
    pub ai_require_approval: Option<bool>,
    #[serde(default)]
    pub ai_provider: Option<String>,
    #[serde(default)]
    pub ai_model: Option<String>,
    #[serde(default)]
    pub ai_base_url: Option<String>,
    #[serde(default)]
    pub ai_api_key_env: Option<String>,
    #[serde(default)]
    pub ai_auto_verify: Option<bool>,
    #[serde(default)]
    pub recent_workspaces: Vec<String>,
    #[serde(default)]
    pub pinned_workspaces: Vec<String>,
    #[serde(default)]
    pub deployment_history: Vec<DeploymentRecord>,
    #[serde(default)]
    pub write_protected_orgs: Vec<String>,
    #[serde(default)]
    pub custom_org_urls: HashMap<String, String>,
    #[serde(default)]
    pub pre_select_untracked_deploy: Option<bool>,
    #[serde(default)]
    pub prettier_format_on_save: Option<bool>,
    #[serde(default)]
    pub update_github_repo: Option<String>,
    #[serde(default)]
    pub auto_check_updates: Option<bool>,
    #[serde(default)]
    pub cached_orgs: Vec<SfOrgEntry>,
    #[serde(default)]
    pub selected_org: Option<String>,
    #[serde(default)]
    pub sf_cli_options: Option<SfCliDeployOptions>,
    #[serde(default)]
    pub enabled_addons: HashMap<String, bool>,
    #[serde(default)]
    pub jira_project_key: Option<String>,
    #[serde(default)]
    pub jira_jql_filter: Option<String>,
    #[serde(default)]
    pub setup_wizard_completed: bool,
}



fn ide_state_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("state.json"))
}

pub fn load_ide_state() -> IdePersistedState {
    let Some(path) = ide_state_path() else {
        return IdePersistedState::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_ide_state(state: &IdePersistedState) {
    let Some(path) = ide_state_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let _ = fs::write(path, json);
    }
}

