pub mod cli;
pub mod panel;

pub use panel::JiraStoriesPanel;

use std::collections::HashMap;

use super::{AddonDescriptor, AddonSetting};

pub const ADDON_JIRA_CLI: &str = "jira-cli";
pub const SETTING_FACTORY_BRIDGE: &str = "sdd-factory-bridge";

pub fn descriptor() -> AddonDescriptor {
    AddonDescriptor {
        id: ADDON_JIRA_CLI.to_string(),
        name: "Jira CLI — User Stories & Spec".to_string(),
        category: "CLI Integration".to_string(),
        description: "Browse Jira User Stories via your local `jira` CLI, inspect acceptance criteria, and convert any story into an SDD Spec (.md).".to_string(),
        requires_cli: Some("jira".to_string()),
        source_dir: "src/addons/jira".to_string(),
        is_builtin: true,
        open_panel_label: Some("Open Jira Stories".to_string()),
        settings: vec![AddonSetting {
            key: SETTING_FACTORY_BRIDGE.to_string(),
            label: "Software Factory Spec Bridge (Start Spec Run)".to_string(),
            default_enabled: false,
        }],
        command: None,
        env: HashMap::new(),
        secrets: HashMap::new(),
    }
}
