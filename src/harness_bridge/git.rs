use super::events::BridgeEvent;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
pub fn spawn_git_init(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    branch: String,
    preset: crate::project_templates::GitignorePreset,
) {
    thread::spawn(move || {
        match crate::project_templates::init_git_repo(&root, &branch, preset) {
            Ok(msg) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[git] {msg}")));
                let _ = tx.send(BridgeEvent::GitRefreshed);
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[git] Init failed: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_set_identity(
    tx: Sender<BridgeEvent>,
    root: PathBuf,
    name: String,
    email: String,
    global: bool,
) {
    thread::spawn(move || {
        let scope = if global { "--global" } else { "--local" };
        if !name.trim().is_empty() {
            let _ = Command::new("git")
                .args(["config", scope, "user.name", name.trim()])
                .current_dir(&root)
                .output();
        }
        if !email.trim().is_empty() {
            let _ = Command::new("git")
                .args(["config", scope, "user.email", email.trim()])
                .current_dir(&root)
                .output();
        }
        let _ = tx.send(BridgeEvent::LogLine(format!(
            "[git] Updated {} git identity: {} <{}>",
            if global { "global" } else { "local" },
            name.trim(),
            email.trim()
        )));
        let _ = tx.send(BridgeEvent::GitRefreshed);
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_command(tx: Sender<BridgeEvent>, root: PathBuf, args: Vec<String>) {
    thread::spawn(move || {
        let _ = tx.send(BridgeEvent::LogLine(format!("[git] git {}", args.join(" "))));
        match Command::new("git").args(&args).current_dir(&root).output() {
            Ok(res) => {
                let out = String::from_utf8_lossy(&res.stdout).trim().to_string();
                let err = String::from_utf8_lossy(&res.stderr).trim().to_string();
                if !out.is_empty() {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[git] {out}")));
                }
                if !err.is_empty() {
                    let _ = tx.send(BridgeEvent::LogLine(format!("[git] {err}")));
                }
                let _ = tx.send(BridgeEvent::GitRefreshed);
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[git] Failed: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_diff(tx: Sender<BridgeEvent>, root: PathBuf, rel_path: String, staged: bool) {
    thread::spawn(move || {
        let mut args = vec!["diff"];
        if staged {
            args.push("--cached");
        }
        args.push("--");
        args.push(&rel_path);
        let diff = match Command::new("git").args(&args).current_dir(&root).output() {
            Ok(res) => {
                let txt = String::from_utf8_lossy(&res.stdout).to_string();
                if txt.trim().is_empty() {
                    format!("(No line diff for {rel_path} — file may be untracked/new)")
                } else {
                    txt
                }
            }
            Err(err) => format!("Failed to run git diff: {err}"),
        };
        let _ = tx.send(BridgeEvent::DiffLoaded { path: rel_path, diff });
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}


pub fn spawn_git_apply_patch(tx: Sender<BridgeEvent>, root: PathBuf, patch: String, reverse: bool) {
    thread::spawn(move || {
        let mut args = vec!["apply", "--cached", "--unidiff-zero"];
        if reverse {
            args.push("--reverse");
        }
        let _ = tx.send(BridgeEvent::LogLine(format!("[git] git {}", args.join(" "))));
        match Command::new("git")
            .args(&args)
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(patch.as_bytes());
                }
                match child.wait_with_output() {
                    Ok(out) => {
                        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        if !err.is_empty() {
                            let _ = tx.send(BridgeEvent::LogLine(format!("[git] {err}")));
                        } else {
                            let _ = tx.send(BridgeEvent::LogLine(format!(
                                "[git] Hunk {} successfully.",
                                if reverse { "unstaged" } else { "staged" }
                            )));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BridgeEvent::LogLine(format!("[git] Apply wait error: {e}")));
                    }
                }
                let _ = tx.send(BridgeEvent::GitRefreshed);
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::LogLine(format!("[git] Apply failed: {err}")));
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_blame(tx: Sender<BridgeEvent>, root: PathBuf, rel_path: String) {
    thread::spawn(move || {
        let output = Command::new("git")
            .args(["blame", "-w", "--date=short", "--", &rel_path])
            .current_dir(&root)
            .output();
        let mut lines = Vec::new();
        match output {
            Ok(out) if out.status.success() => {
                for raw in String::from_utf8_lossy(&out.stdout).lines().take(500) {
                    if let Some((meta, code)) = raw.split_once(") ") {
                        let hash = meta.split_whitespace().next().unwrap_or("").to_string();
                        let author_part = meta.split_once('(').map(|(_, r)| r.trim()).unwrap_or("").to_string();
                        lines.push((hash, author_part, code.to_string()));
                    } else {
                        lines.push((String::new(), String::new(), raw.to_string()));
                    }
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                lines.push(("!".to_string(), "git blame".to_string(), err));
            }
            Err(err) => {
                lines.push(("!".to_string(), "error".to_string(), err.to_string()));
            }
        }
        let _ = tx.send(BridgeEvent::BlameLoaded { path: rel_path, lines });
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

pub fn spawn_git_clone(tx: Sender<BridgeEvent>, parent_dir: PathBuf, repo_url: String) {
    thread::spawn(move || {
        let repo_name = repo_url
            .trim_end_matches('/')
            .trim_end_matches(".git")
            .rsplit(['/', ':'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("cloned-repo");
        let target_dir = parent_dir.join(repo_name);
        let _ = tx.send(BridgeEvent::LogLine(format!("[git] Cloning {repo_url} into {}", target_dir.display())));
        match Command::new("git")
            .args(["clone", repo_url.trim(), &target_dir.to_string_lossy()])
            .output()
        {
            Ok(out) if out.status.success() => {
                let _ = tx.send(BridgeEvent::CloneFinished {
                    target_dir,
                    ok: true,
                    message: format!("Cloned {repo_name}"),
                });
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let _ = tx.send(BridgeEvent::CloneFinished {
                    target_dir,
                    ok: false,
                    message: if err.is_empty() { "git clone failed".to_string() } else { err },
                });
            }
            Err(err) => {
                let _ = tx.send(BridgeEvent::CloneFinished {
                    target_dir,
                    ok: false,
                    message: format!("Failed to start git: {err}"),
                });
            }
        }
        let _ = tx.send(BridgeEvent::CommandFinished);
    });
}

