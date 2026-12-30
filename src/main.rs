#![allow(dead_code)]

extern crate gpui_kit as gpui;

mod addons;
mod agent;
mod code_index;
mod command_center;
mod deploy_workflow;
mod editor;
mod env_doctor;
mod git_cockpit;
mod gpui_app;
mod harness_bridge;
mod lsp_dap;
mod lwc_validator;
mod platform;
mod project_templates;
mod search;
mod secrets;
mod security;
mod sf_api;
mod sf_async_monitor;
mod sf_bulk_api;
mod sf_debug_center;
mod sf_deploy_list;
mod sf_devtools;
mod sf_devtools_bus;
mod sf_explorers;
mod sf_generators;
mod sf_lwc_apex;
mod sf_org_compare;
mod sf_perm_builder;
mod sf_schema_cache;
mod sf_semantic_diff;
mod terminal;
mod test_suite;
mod tool_installer;
mod updater;
mod workspace;

use std::path::PathBuf;

fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let dir = PathBuf::from(home).join(".billes-ide").join("crashes");
            let _ = std::fs::create_dir_all(&dir);
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let path = dir.join(format!("crash-{ts}.log"));
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic payload".to_string());
            let report = format!(
                "Bille's IDE Crash Report\nTimestamp: {ts}\nLocation: {location}\nMessage: {msg}\n"
            );
            let _ = std::fs::write(path, report);
        }
        default_hook(info);
    }));
}

fn main() {
    install_panic_hook();
    tool_installer::inject_private_tools_into_path();
    let args: Vec<String> = std::env::args().collect();
    let demo_factory = args.iter().any(|a| a == "--demo-factory");
    let open_addons = args.iter().any(|a| a == "--open-addons");
    let open_jira = args.iter().any(|a| a == "--open-jira");
    let workspace_root = args
        .iter()
        .skip(1)
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .or_else(|| {
            let saved = harness_bridge::load_ide_state().last_workspace.map(PathBuf::from);
            saved.filter(|p| p.exists())
        })
        .unwrap_or_else(|| {
            let candidate = PathBuf::from(r"c:\Users\Andreas\OneDrive\Dokumenter\SF agent harness");
            if candidate.exists() {
                candidate
            } else {
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
            }
        });

    gpui_app::run_with_startup_options(workspace_root, demo_factory, open_addons, open_jira);
}
