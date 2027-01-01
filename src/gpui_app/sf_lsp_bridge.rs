use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::lsp_dap::{DiagnosticItem, LspClient, LspEvent, path_to_file_uri};

/// Manages the lifecycle of `sf-lsp` for the GPUI workspace and caches published diagnostics.
pub struct SfLspBridge {
    workspace_root: PathBuf,
    client: Mutex<Option<LspClient>>,
    diagnostics_by_uri: Mutex<HashMap<String, Vec<DiagnosticItem>>>,
    spawn_attempted: Mutex<bool>,
}

impl SfLspBridge {
    pub fn new(workspace_root: PathBuf) -> Self {
        Self {
            workspace_root,
            client: Mutex::new(None),
            diagnostics_by_uri: Mutex::new(HashMap::new()),
            spawn_attempted: Mutex::new(false),
        }
    }

    pub fn normalize_uri(uri: &str) -> String {
        let mut s = uri.replace('\\', "/").to_ascii_lowercase();
        if let Some(rest) = s.strip_prefix("file:///") {
            s = format!("file:///{}", rest.trim_start_matches('/'));
        }
        s
    }

    /// Returns the LSP `languageId` if `sf-lsp` supports this file path.
    pub fn language_id_for_path(rel_path: &str) -> Option<&'static str> {
        let lower = rel_path.replace('\\', "/").to_ascii_lowercase();
        if lower.ends_with(".cls") || lower.ends_with(".trigger") || lower.ends_with(".apex") {
            Some("apex")
        } else if lower.ends_with(".soql") {
            Some("soql")
        } else if lower.contains("/lwc/") || lower.starts_with("lwc/") {
            if lower.ends_with(".html") {
                Some("html")
            } else if lower.ends_with(".js") {
                Some("javascript")
            } else if lower.ends_with(".ts") {
                Some("typescript")
            } else {
                None
            }
        } else {
            None
        }
    }

    fn find_sf_lsp_bin() -> Option<PathBuf> {
        if let Ok(env_bin) = std::env::var("SF_LSP_BIN") {
            let p = PathBuf::from(env_bin);
            if p.is_file() {
                return Some(p);
            }
        }
        let exe_name = if cfg!(windows) { "sf-lsp.exe" } else { "sf-lsp" };
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let sibling = dir.join(exe_name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for candidate in [
            manifest_dir.join("sf-lsp").join("target").join("release").join(exe_name),
            manifest_dir.join("sf-lsp").join("target").join("debug").join(exe_name),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    fn ensure_started(&self) {
        if let Ok(mut attempted) = self.spawn_attempted.lock() {
            if *attempted {
                return;
            }
            *attempted = true;
        }
        let bin = Self::find_sf_lsp_bin()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "sf-lsp".to_string());
        if let Ok(client) = LspClient::spawn(&bin, &[], &self.workspace_root)
            && let Ok(mut guard) = self.client.lock()
        {
            *guard = Some(client);
        }
    }

    /// Sends `textDocument/didOpen` or `textDocument/didChange` to `sf-lsp`.
    pub fn notify_open_or_change(&self, abs_path: &Path, rel_path: &str, text: &str) {
        let Some(lang_id) = Self::language_id_for_path(rel_path) else {
            return;
        };
        self.ensure_started();
        let uri = path_to_file_uri(abs_path);
        if let Ok(mut guard) = self.client.lock()
            && let Some(client) = guard.as_mut()
        {
            if client.is_open(&uri) {
                client.did_change(&uri, text);
            } else {
                client.did_open(&uri, lang_id, text);
            }
        }
    }

    /// Polls pending `publishDiagnostics` events from `sf-lsp`.
    pub fn poll_diagnostics(&self) -> Vec<(String, Vec<DiagnosticItem>)> {
        let events = {
            let Ok(guard) = self.client.lock() else {
                return Vec::new();
            };
            let Some(client) = guard.as_ref() else {
                return Vec::new();
            };
            client.poll_events()
        };

        let mut updated = Vec::new();
        if let Ok(mut map) = self.diagnostics_by_uri.lock() {
            for ev in events {
                if let LspEvent::Diagnostics(uri, diags) = ev {
                    let norm = Self::normalize_uri(&uri);
                    map.insert(norm.clone(), diags.clone());
                    updated.push((norm, diags));
                }
            }
        }
        updated
    }

    pub fn diagnostics_for_path(&self, abs_path: &Path) -> Vec<DiagnosticItem> {
        let norm = Self::normalize_uri(&path_to_file_uri(abs_path));
        self.diagnostics_by_uri
            .lock()
            .ok()
            .and_then(|m| m.get(&norm).cloned())
            .unwrap_or_default()
    }
}
