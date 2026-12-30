use super::events::{BridgeEvent, FolderPickPurpose};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn start_file_watcher(workspace: PathBuf, tx: Sender<BridgeEvent>) -> Option<RecommendedWatcher> {
    let last_emit_ms = Arc::new(AtomicU64::new(0));
    let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        if let Ok(ev) = res {
            if matches!(ev.kind, notify::EventKind::Access(_) | notify::EventKind::Other) {
                return;
            }
            if ev.paths.is_empty() {
                return;
            }
            let ignore = ev.paths.iter().any(|p| {
                let s = p.to_string_lossy();
                s.contains("\\.git")
                    || s.contains("/.git")
                    || s.contains("\\.billes-ide")
                    || s.contains("\\target\\")
                    || s.contains("\\node_modules\\")
            });
            if !ignore {
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64);
                let prev = last_emit_ms.load(Ordering::Relaxed);
                if now_ms.saturating_sub(prev) >= 400
                    && last_emit_ms
                        .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                        .is_ok()
                {
                    let _ = tx.send(BridgeEvent::FilesChanged);
                }
            }
        }
    })
    .ok()?;
    watcher.watch(&workspace, RecursiveMode::Recursive).ok()?;
    Some(watcher)
}


pub fn spawn_pick_workspace_folder(tx: Sender<BridgeEvent>, initial_dir: PathBuf) {
    spawn_pick_folder_inner(
        tx,
        initial_dir,
        "Select Workspace Folder for Bille's IDE",
        None,
    );
}

pub fn spawn_pick_folder_for(
    tx: Sender<BridgeEvent>,
    initial_dir: PathBuf,
    description: &'static str,
    purpose: FolderPickPurpose,
) {
    spawn_pick_folder_inner(tx, initial_dir, description, Some(purpose));
}

fn spawn_pick_folder_inner(
    tx: Sender<BridgeEvent>,
    initial_dir: PathBuf,
    description: &'static str,
    purpose: Option<FolderPickPurpose>,
) {
    thread::spawn(move || {
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $top = New-Object System.Windows.Forms.Form; $top.TopMost = $true; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = '{}'; $d.UseDescriptionForTitle = $true; $d.SelectedPath = '{}'; if ($d.ShowDialog($top) -eq 'OK') {{ Write-Output $d.SelectedPath }}",
            description.replace('\'', "''"),
            initial_dir.to_string_lossy().replace('\'', "''")
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-STA", "-Command", &script])
            .output();
        match out {
            Ok(res) => {
                let picked = String::from_utf8_lossy(&res.stdout).trim().to_string();
                if !picked.is_empty() {
                    let path = PathBuf::from(picked);
                    match purpose {
                        Some(p) => {
                            let _ = tx.send(BridgeEvent::FolderPicked { purpose: p, path });
                        }
                        None => {
                            let _ = tx.send(BridgeEvent::WorkspacePicked(path));
                        }
                    }
                }
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[ide] Folder picker error: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_create_project(tx: Sender<BridgeEvent>, opts: crate::project_templates::NewProjectOptions) {
    thread::spawn(move || {
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[project] Creating {} project '{}' in {}...",
            opts.kind.label(),
            opts.name.trim(),
            opts.parent_dir.display()
        )));
        match crate::project_templates::create_project(&opts) {
            Ok(created) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[project] {}", created.summary_note)));
                let _ = tx.send(BridgeEvent::ProjectCreated {
                    project_dir: created.project_dir,
                    entry_file: created.entry_file,
                    note: created.summary_note,
                });
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[project] Error: {err}")));
                let _ = tx.send(BridgeEvent::ProjectCreateFailed(err));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

