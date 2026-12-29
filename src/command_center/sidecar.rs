use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_channel::{Receiver, Sender};
use async_process::{Child, Command, Stdio};
use futures_lite::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use gpui_kit::{AppContext as _, AsyncApp, Entity, Task};

use super::protocol::{EventLevel, HarnessCommand, HarnessEvent, from_bridge_event};
use super::store::HarnessStore;
use crate::harness_bridge::find_sibling_harness_dir;

#[derive(Debug, Clone)]
pub struct SidecarConfig {
    pub program: String,
    pub args: Vec<String>,
    pub workspace_root: PathBuf,
    /// When true, serialize outbound commands in `billes-harness-adapter` `BridgeCommand` format
    /// when a compatible mapping exists (used with `node dist/cli.js bridge`).
    pub bridge_compat: bool,
}

impl SidecarConfig {
    /// Auto-detects the local TypeScript agent-harness (`dist/cli.js` or global `billes-harness`).
    pub fn discover(workspace_root: PathBuf) -> Self {
        if let Some(harness_dir) = find_sibling_harness_dir(&workspace_root) {
            let cli_js = harness_dir.join("dist").join("cli.js");
            return Self {
                program: "node".to_string(),
                args: vec![
                    cli_js.to_string_lossy().into_owned(),
                    "bridge".to_string(),
                    "--project".to_string(),
                    workspace_root.to_string_lossy().into_owned(),
                ],
                workspace_root,
                bridge_compat: true,
            };
        }

        Self {
            program: "billes-harness".to_string(),
            args: vec![
                "--mode=rpc".to_string(),
                "--project".to_string(),
                workspace_root.to_string_lossy().into_owned(),
            ],
            workspace_root,
            bridge_compat: false,
        }
    }
}

/// Manages the TypeScript agent-harness child process asynchronously using `async-process`
/// and `async-channel`, keeping GPUI's render thread completely unblocked.
pub struct SidecarManager {
    config: SidecarConfig,
    child: Arc<Mutex<Option<Child>>>,
    cmd_tx: Sender<HarnessCommand>,
    event_rx: Receiver<HarnessEvent>,
    _tasks: Vec<Task<()>>,
}

impl SidecarManager {
    pub fn spawn(config: SidecarConfig, cx: &mut AsyncApp) -> Result<Self, String> {
        let mut command = Command::new(&config.program);
        command
            .args(&config.args)
            .current_dir(&config.workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use async_process::windows::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = command
            .spawn()
            .map_err(|err| format!("Failed to spawn sidecar ({}): {err}", config.program))?;

        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (event_tx, event_rx) = async_channel::unbounded::<HarnessEvent>();
        let (cmd_tx, cmd_rx) = async_channel::unbounded::<HarnessCommand>();

        let _ = event_tx.try_send(HarnessEvent::SidecarStatus {
            connected: true,
            message: format!("Spawned {} {}", config.program, config.args.join(" ")),
        });

        let mut tasks = Vec::new();

        // 1. Reader task: stdout NDJSON -> HarnessEvent
        if let Some(stdout) = stdout {
            let tx = event_tx.clone();
            tasks.push(cx.background_spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Some(line_res) = futures_lite::StreamExt::next(&mut lines).await {
                    let Ok(line) = line_res else { break };
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Some(ev) = parse_ndjson_line(trimmed) {
                        if tx.send(ev).await.is_err() {
                            break;
                        }
                    }
                }
                let _ = tx
                    .send(HarnessEvent::SidecarStatus {
                        connected: false,
                        message: "Sidecar stdout closed".to_string(),
                    })
                    .await;
            }));
        }

        // 2. Writer task: HarnessCommand -> JSON + '\n' -> stdin
        if let Some(mut stdin) = stdin {
            let tx = event_tx.clone();
            let bridge_compat = config.bridge_compat;
            tasks.push(cx.background_spawn(async move {
                while let Ok(cmd) = cmd_rx.recv().await {
                    let serialized = if bridge_compat {
                        if let Some(bridge_cmd) = cmd.to_bridge_command() {
                            serde_json::to_string(&bridge_cmd)
                        } else {
                            serde_json::to_string(&cmd)
                        }
                    } else {
                        serde_json::to_string(&cmd)
                    };

                    match serialized {
                        Ok(mut line) => {
                            line.push('\n');
                            if let Err(err) = stdin.write_all(line.as_bytes()).await {
                                let _ = tx
                                    .send(HarnessEvent::LogEvent {
                                        level: EventLevel::Error,
                                        source: "sidecar-stdin".to_string(),
                                        message: format!("Write failed: {err}"),
                                        timestamp: String::new(),
                                    })
                                    .await;
                                break;
                            }
                            let _ = stdin.flush().await;
                        }
                        Err(err) => {
                            let _ = tx
                                .send(HarnessEvent::LogEvent {
                                    level: EventLevel::Error,
                                    source: "sidecar-stdin".to_string(),
                                    message: format!("Serialize failed: {err}"),
                                    timestamp: String::new(),
                                })
                                .await;
                        }
                    }
                }
            }));
        }

        // 3. Stderr task: capture stderr as system error logs so crashes never vanish silently
        if let Some(stderr) = stderr {
            let tx = event_tx;
            tasks.push(cx.background_spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Some(line_res) = futures_lite::StreamExt::next(&mut lines).await {
                    let Ok(line) = line_res else { break };
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if tx
                        .send(HarnessEvent::LogEvent {
                            level: EventLevel::Error,
                            source: "sidecar-stderr".to_string(),
                            message: trimmed.to_string(),
                            timestamp: String::new(),
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }

        Ok(Self {
            config,
            child: Arc::new(Mutex::new(Some(child))),
            cmd_tx,
            event_rx,
            _tasks: tasks,
        })
    }

    pub fn command_sender(&self) -> Sender<HarnessCommand> {
        self.cmd_tx.clone()
    }

    pub fn event_receiver(&self) -> Receiver<HarnessEvent> {
        self.event_rx.clone()
    }

    pub fn config(&self) -> &SidecarConfig {
        &self.config
    }

    /// Pumps events from `event_rx` into `Entity<HarnessStore>` on the GPUI foreground executor.
    pub fn start_store_pump(&self, store: Entity<HarnessStore>, cx: &mut AsyncApp) -> Task<()> {
        let rx = self.event_rx.clone();
        let mut async_cx = cx.clone();
        cx.spawn(async move |_| {
            while let Ok(ev) = rx.recv().await {
                store.update(&mut async_cx, |s, cx| {
                    s.apply_event(ev, cx);
                });
            }
        })
    }
}

impl Drop for SidecarManager {
    fn drop(&mut self) {
        let _ = self.cmd_tx.try_send(HarnessCommand::AbortAll);
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
        }
    }
}

/// Parses a single NDJSON line from stdout into a `HarnessEvent`.
pub fn parse_ndjson_line(line: &str) -> Option<HarnessEvent> {
    if let Ok(ev) = serde_json::from_str::<HarnessEvent>(line) {
        return Some(ev);
    }
    if let Ok(bridge_ev) = serde_json::from_str::<billes_harness_adapter::BridgeEvent>(line) {
        if let Some(mapped) = from_bridge_event(bridge_ev) {
            return Some(mapped);
        }
        return None;
    }
    Some(HarnessEvent::LogEvent {
        level: EventLevel::Warn,
        source: "sidecar-stdout".to_string(),
        message: line.to_string(),
        timestamp: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_native_and_unrecognized_ndjson_lines() {
        let native = r#"{"type":"stage_changed","stage":"swarm","message":"Running 3 agents"}"#;
        let ev = parse_ndjson_line(native).expect("native event");
        assert!(matches!(ev, HarnessEvent::StageChanged { .. }));

        let plain = "non-json stdout line";
        let fallback = parse_ndjson_line(plain).expect("fallback log event");
        assert!(matches!(
            fallback,
            HarnessEvent::LogEvent {
                level: EventLevel::Warn,
                ..
            }
        ));
    }
}
