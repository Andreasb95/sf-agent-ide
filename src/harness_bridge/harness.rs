use super::events::{BridgeEvent, HarnessCheckpointSummary, HarnessSpecSummary, RoutingConfigSummary};
use billes_harness_adapter::{BridgeConfig as AdapterBridgeConfig, HarnessBridge};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;
pub fn list_harness_checkpoints_local(workspace: &Path) -> Vec<HarnessCheckpointSummary> {
    let mut out = Vec::new();
    let cp_root = workspace.join(".harness").join("checkpoints");
    let Ok(spec_dirs) = fs::read_dir(&cp_root) else {
        return out;
    };
    for spec_entry in spec_dirs.flatten() {
        let spec_path = spec_entry.path();
        if !spec_path.is_dir() {
            continue;
        }
        let spec_id = spec_entry.file_name().to_string_lossy().to_string();
        if let Ok(cp_entries) = fs::read_dir(&spec_path) {
            for cp in cp_entries.flatten() {
                let name = cp.file_name().to_string_lossy().to_string();
                let cp_id = name.trim_end_matches(".json").to_string();
                out.push(HarnessCheckpointSummary {
                    spec_id: spec_id.clone(),
                    checkpoint_id: cp_id.clone(),
                    label: format!("{spec_id} / {cp_id}"),
                });
            }
        }
    }
    out.sort_by(|a, b| b.label.cmp(&a.label));
    out
}



pub fn find_sibling_harness_dir(workspace: &Path) -> Option<PathBuf> {
    if workspace.join("model-routing.config.json").exists() && workspace.join("dist").join("cli.js").exists() {
        return Some(workspace.to_path_buf());
    }
    let parent = workspace.parent()?;
    let sibling = parent.join("SF agent harness");
    if sibling.join("dist").join("cli.js").exists() {
        return Some(sibling);
    }
    None
}

pub fn load_routing_config(workspace: &Path) -> Option<RoutingConfigSummary> {
    let candidates = [
        workspace.join(".harness").join("model-routing.config.json"),
        workspace.join("model-routing.config.json"),
    ];
    for path in candidates {
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<RoutingConfigSummary>(&raw) {
                return Some(parsed);
            }
    }
    if let Some(harness_dir) = find_sibling_harness_dir(workspace) {
        let p = harness_dir.join("model-routing.config.json");
        if let Ok(raw) = fs::read_to_string(p)
            && let Ok(parsed) = serde_json::from_str::<RoutingConfigSummary>(&raw) {
                return Some(parsed);
            }
    }
    None
}


pub fn spawn_harness_list_specs(tx: Sender<BridgeEvent>, workspace: PathBuf) {
    thread::spawn(move || {
        let mut specs: Vec<HarnessSpecSummary> = Vec::new();
        let cfg = build_harness_bridge_config(&workspace, None, None);
        if let Ok(bridge) = HarnessBridge::spawn(cfg) {
            if let Ok(resp) = bridge.api_request("GET", "/api/specs", None, Duration::from_secs(6))
                && let Some(arr) = resp.1.get("specs").and_then(|v| v.as_array()) {
                    for item in arr {
                        let id = item
                            .get("id")
                            .or_else(|| item.get("specId"))
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        if id.is_empty() {
                            continue;
                        }
                        let title = item
                            .get("title")
                            .or_else(|| item.get("featureRequest"))
                            .and_then(|v| v.as_str())
                            .unwrap_or(&id)
                            .chars()
                            .take(64)
                            .collect();
                        let flow_mode = item
                            .get("flowMode")
                            .and_then(|v| v.as_str())
                            .unwrap_or("sdd")
                            .to_string();
                        let status = item
                            .get("status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string();
                        specs.push(HarnessSpecSummary {
                            id,
                            title,
                            flow_mode,
                            status,
                        });
                    }
                }
            let _ = bridge.shutdown();
        }
        if specs.is_empty() {
            let specs_dir = workspace.join(".harness").join("specs");
            if let Ok(entries) = fs::read_dir(specs_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) != Some("json") {
                        continue;
                    }
                    if let Ok(raw) = fs::read_to_string(&path)
                        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                            let id = val
                                .get("id")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                                .unwrap_or_else(|| {
                                    path.file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or_default()
                                        .to_string()
                                });
                            if id.is_empty() {
                                continue;
                            }
                            let title = val
                                .get("title")
                                .or_else(|| val.get("featureRequest"))
                                .and_then(|v| v.as_str())
                                .unwrap_or(&id)
                                .chars()
                                .take(64)
                                .collect();
                            let flow_mode = val
                                .get("flowMode")
                                .and_then(|v| v.as_str())
                                .unwrap_or("sdd")
                                .to_string();
                            let status = val
                                .get("status")
                                .and_then(|v| v.as_str())
                                .unwrap_or("saved")
                                .to_string();
                            specs.push(HarnessSpecSummary {
                                id,
                                title,
                                flow_mode,
                                status,
                            });
                        }
                }
            }
        }
        let _ = tx.send(BridgeEvent::HarnessSpecsLoaded(specs));
    });
}

/// Builds a `billes_harness_adapter::BridgeConfig` using the sibling `SF agent harness/dist/cli.js`
/// if present, otherwise falling back to the globally installed `billes-harness` CLI.
pub fn build_harness_bridge_config(
    workspace: &Path,
    provider: Option<&str>,
    model: Option<&str>,
) -> AdapterBridgeConfig {
    let mut cfg = if let Some(harness_dir) = find_sibling_harness_dir(workspace) {
        let cli_js = harness_dir.join("dist").join("cli.js");
        if cli_js.is_file() {
            AdapterBridgeConfig::for_node_cli(cli_js, workspace)
        } else {
            AdapterBridgeConfig::for_global_cli(workspace)
        }
    } else {
        AdapterBridgeConfig::for_global_cli(workspace)
    };
    cfg.provider = provider.map(str::to_string);
    cfg.model = model.map(str::to_string);
    cfg
}

