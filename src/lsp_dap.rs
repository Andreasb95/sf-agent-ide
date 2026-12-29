use crate::editor::CodeSymbol;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Debug)]
pub struct DiagnosticItem {
    pub file: String,
    pub line: usize,
    pub severity: &'static str,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspLocation {
    pub uri: String,
    pub line: usize,
    pub character: usize,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct LspTextEdit {
    pub uri: String,
    pub start_line: usize,
    pub start_char: usize,
    pub end_line: usize,
    pub end_char: usize,
    pub new_text: String,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct LspCodeAction {
    pub title: String,
    pub kind: String,
    pub edit: Option<LspTextEdit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DapAdapterKind {
    Auto,
    Rust,
    TypeScript,
    ApexReplay,
}

impl DapAdapterKind {
    pub const ALL: &'static [Self] = &[Self::Auto, Self::Rust, Self::TypeScript, Self::ApexReplay];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Rust => "Rust (lldb-dap / codelldb)",
            Self::TypeScript => "TypeScript / LWC (Node/Jest)",
            Self::ApexReplay => "Apex Replay Debugger",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DapStackFrame {
    pub id: i64,
    pub name: String,
    pub file: String,
    pub line: usize,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct DapVariable {
    pub name: String,
    pub value: String,
    pub type_name: String,
    pub variables_reference: i64,
}

#[derive(Clone, Debug)]
pub struct DapConsoleEntry {
    pub category: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct ApexReplayStep {
    pub file: String,
    pub line: usize,
    pub frame_name: String,
    pub detail: String,
    pub variables: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct ApexReplaySession {
    pub steps: Vec<ApexReplayStep>,
    pub cursor: usize,
}

impl ApexReplaySession {
    pub fn from_log_or_source(
        file: &str,
        source: &str,
        log_lines: &[String],
        symbols: &[CodeSymbol],
    ) -> Self {
        let mut steps = Vec::new();
        let mut vars: HashMap<String, String> = HashMap::new();
        let mut frame_stack: Vec<String> = vec![format!("{file}::<entry>")];

        if !log_lines.is_empty() {
            for raw in log_lines {
                let parts: Vec<&str> = raw.split('|').collect();
                if parts.len() >= 2 {
                    let event = parts[1].trim();
                    match event {
                        "METHOD_ENTRY" | "CONSTRUCTOR_ENTRY" => {
                            let name = parts.last().copied().unwrap_or("").trim().to_string();
                            if !name.is_empty() {
                                frame_stack.push(name);
                            }
                        }
                        "METHOD_EXIT" | "CONSTRUCTOR_EXIT" => {
                            if frame_stack.len() > 1 {
                                frame_stack.pop();
                            }
                        }
                        "VARIABLE_ASSIGNMENT" if parts.len() >= 5 => {
                            vars.insert(parts[3].trim().to_string(), parts[4].trim().to_string());
                        }
                        _ => {}
                    }
                    // Extract `[line]` from e.g. `12:34:56.0 (123)|STATEMENT_EXECUTE|[42]`
                    let line_num = parts
                        .get(2)
                        .and_then(|s| s.trim().strip_prefix('['))
                        .and_then(|s| s.split(']').next())
                        .and_then(|s| s.parse::<usize>().ok());
                    if let Some(ln) = line_num {
                        let var_snapshot: Vec<(String, String)> =
                            vars.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                        steps.push(ApexReplayStep {
                            file: file.to_string(),
                            line: ln,
                            frame_name: frame_stack.last().cloned().unwrap_or_else(|| file.to_string()),
                            detail: raw.trim().to_string(),
                            variables: var_snapshot,
                        });
                    }
                }
            }
        }

        // Fallback: synthesize executable line steps from source lines when no Apex log is loaded
        if steps.is_empty() {
            let mut active_sym = symbols.first().map(|s| s.label.clone()).unwrap_or_else(|| "<top-level>".to_string());
            for (idx, raw) in source.lines().enumerate() {
                let ln = idx + 1;
                if let Some(sym) = symbols.iter().find(|s| s.line == ln) {
                    active_sym = sym.label.clone();
                }
                let trimmed = raw.trim();
                if trimmed.is_empty()
                    || trimmed.starts_with("//")
                    || trimmed.starts_with("/*")
                    || trimmed.starts_with('*')
                    || trimmed == "{"
                    || trimmed == "}"
                {
                    continue;
                }
                steps.push(ApexReplayStep {
                    file: file.to_string(),
                    line: ln,
                    frame_name: active_sym.clone(),
                    detail: trimmed.to_string(),
                    variables: vec![
                        ("activeFile".to_string(), file.to_string()),
                        ("line".to_string(), ln.to_string()),
                    ],
                });
            }
        }

        Self { steps, cursor: 0 }
    }

    pub fn current(&self) -> Option<&ApexReplayStep> {
        self.steps.get(self.cursor)
    }

    /// Advances until a line in `breakpoints` is hit, or stops at the end.
    pub fn continue_to_breakpoint(&mut self, breakpoints: &HashSet<usize>) -> bool {
        if self.cursor + 1 >= self.steps.len() {
            return false;
        }
        for i in (self.cursor + 1)..self.steps.len() {
            if breakpoints.contains(&self.steps[i].line) {
                self.cursor = i;
                return true;
            }
        }
        false
    }

    pub fn step_next(&mut self) -> bool {
        if self.cursor + 1 < self.steps.len() {
            self.cursor += 1;
            true
        } else {
            false
        }
    }
}

pub struct DapState {
    pub adapter_kind: DapAdapterKind,
    pub active: bool,
    pub paused: bool,
    pub status: String,
    pub active_file: Option<String>,
    pub current_line: Option<usize>,
    pub thread_id: i64,
    pub stack_frames: Vec<DapStackFrame>,
    pub variables: Vec<DapVariable>,
    pub watch_expressions: Vec<(String, String)>,
    pub watch_input: String,
    pub console_output: Vec<DapConsoleEntry>,
    pub console_input: String,
    pub client: Option<DapClient>,
    pub replay: Option<ApexReplaySession>,
}

impl Default for DapState {
    fn default() -> Self {
        Self {
            adapter_kind: DapAdapterKind::Auto,
            active: false,
            paused: false,
            status: "Idle (click gutter line or press F9 to set checkpoint)".to_string(),
            active_file: None,
            current_line: None,
            thread_id: 1,
            stack_frames: Vec::new(),
            variables: Vec::new(),
            watch_expressions: Vec::new(),
            watch_input: String::new(),
            console_output: Vec::new(),
            console_input: String::new(),
            client: None,
            replay: None,
        }
    }
}

impl DapState {
    pub fn start_replay(
        &mut self,
        file: &str,
        source: &str,
        breakpoints: &HashSet<usize>,
        symbols: &[CodeSymbol],
        log_lines: &[String],
    ) {
        self.client = None;
        let mut replay = ApexReplaySession::from_log_or_source(file, source, log_lines, symbols);
        if !breakpoints.is_empty() {
            // Jump directly to the first matching checkpoint/breakpoint if present
            if let Some(idx) = replay.steps.iter().position(|s| breakpoints.contains(&s.line)) {
                replay.cursor = idx;
            }
        }
        self.active = true;
        self.paused = true;
        self.active_file = Some(file.to_string());
        self.console_output.clear();
        self.console_output.push(DapConsoleEntry {
            category: "console".to_string(),
            text: format!("Apex Replay started for {file} ({} step(s), {} checkpoint(s))", replay.steps.len(), breakpoints.len()),
        });
        self.replay = Some(replay);
        self.sync_from_replay();
    }

    fn sync_from_replay(&mut self) {
        let Some(replay) = &self.replay else {
            return;
        };
        if let Some(step) = replay.current().cloned() {
            self.current_line = Some(step.line);
            self.active_file = Some(step.file.clone());
            self.status = format!("Paused at {}:{} — {}", step.file, step.line, step.frame_name);
            self.stack_frames = vec![DapStackFrame {
                id: 1,
                name: step.frame_name.clone(),
                file: step.file.clone(),
                line: step.line,
            }];
            self.variables = step
                .variables
                .into_iter()
                .map(|(name, value)| DapVariable {
                    name,
                    value,
                    type_name: "Apex".to_string(),
                    variables_reference: 0,
                })
                .collect();
            self.console_output.push(DapConsoleEntry {
                category: "stdout".to_string(),
                text: format!("L{}: {}", step.line, step.detail),
            });
            if self.console_output.len() > 200 {
                let drain = self.console_output.len() - 200;
                self.console_output.drain(..drain);
            }
        } else {
            self.status = "Replay finished (no executable steps)".to_string();
        }
    }

    pub fn continue_exec(&mut self, breakpoints: &HashSet<usize>) {
        if !self.active {
            return;
        }
        if let Some(client) = &mut self.client {
            self.paused = false;
            self.status = "Running...".to_string();
            client.continue_exec(self.thread_id);
            return;
        }
        if let Some(replay) = &mut self.replay {
            if replay.continue_to_breakpoint(breakpoints) {
                self.sync_from_replay();
            } else {
                self.console_output.push(DapConsoleEntry {
                    category: "console".to_string(),
                    text: "Reached end of execution without hitting another checkpoint.".to_string(),
                });
                self.stop();
            }
        }
    }

    pub fn step_next(&mut self) {
        if !self.active {
            return;
        }
        if let Some(client) = &mut self.client {
            self.paused = false;
            self.status = "Stepping over...".to_string();
            client.next(self.thread_id);
            return;
        }
        if let Some(replay) = &mut self.replay {
            if replay.step_next() {
                self.sync_from_replay();
            } else {
                self.stop();
            }
        }
    }

    pub fn step_in(&mut self) {
        if !self.active {
            return;
        }
        if let Some(client) = &mut self.client {
            self.paused = false;
            self.status = "Stepping into...".to_string();
            client.step_in(self.thread_id);
            return;
        }
        self.step_next();
    }

    pub fn step_out(&mut self) {
        if !self.active {
            return;
        }
        if let Some(client) = &mut self.client {
            self.paused = false;
            self.status = "Stepping out...".to_string();
            client.step_out(self.thread_id);
            return;
        }
        self.step_next();
    }

    pub fn pause_exec(&mut self) {
        if let Some(client) = &mut self.client {
            client.pause(self.thread_id);
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut client) = self.client.take() {
            client.disconnect();
        }
        self.replay = None;
        self.active = false;
        self.paused = false;
        self.current_line = None;
        self.status = "Stopped (ready to inspect checkpoints)".to_string();
        self.stack_frames.clear();
        self.variables.clear();
    }
}

#[derive(Clone, Debug)]
pub enum DapEvent {
    Initialized,
    Stopped {
        reason: String,
        thread_id: i64,
        description: String,
    },
    Continued,
    Terminated,
    Output {
        category: String,
        text: String,
    },
    StackFrames(Vec<DapStackFrame>),
    Scopes(Vec<(String, i64)>),
    Variables(Vec<DapVariable>),
    EvaluateResult(String, String),
}

#[derive(Clone, Copy, Debug)]
enum DapRequestKind {
    Initialize,
    StackTrace,
    Scopes,
    Variables,
    Evaluate,
    Other,
}

pub struct DapClient {
    stdin: Arc<Mutex<ChildStdin>>,
    child: Child,
    next_seq: i64,
    events: Receiver<DapEvent>,
    pending: Arc<Mutex<HashMap<i64, (DapRequestKind, String)>>>,
}

impl Drop for DapClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

impl DapClient {
    pub fn spawn(program: &str, args: &[&str], workspace_root: &Path, adapter_id: &str) -> Result<Self, String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start DAP adapter `{program}`: {e}"))?;

        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("Missing DAP stdin")?));
        let stdout = child.stdout.take().ok_or("Missing DAP stdout")?;
        let (ev_tx, ev_rx) = mpsc::channel::<DapEvent>();
        let pending: Arc<Mutex<HashMap<i64, (DapRequestKind, String)>>> = Arc::new(Mutex::new(HashMap::new()));
        let reader_pending = Arc::clone(&pending);

        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Some(msg) = read_lsp_frame(&mut reader) {
                let msg_type = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match msg_type {
                    "event" => {
                        let event = msg.get("event").and_then(|v| v.as_str()).unwrap_or("");
                        let body = msg.get("body").cloned().unwrap_or(Value::Null);
                        match event {
                            "initialized" => {
                                let _ = ev_tx.send(DapEvent::Initialized);
                            }
                            "stopped" => {
                                let reason = body.get("reason").and_then(|v| v.as_str()).unwrap_or("breakpoint").to_string();
                                let thread_id = body.get("threadId").and_then(|v| v.as_i64()).unwrap_or(1);
                                let description = body.get("description").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                let _ = ev_tx.send(DapEvent::Stopped { reason, thread_id, description });
                            }
                            "continued" => {
                                let _ = ev_tx.send(DapEvent::Continued);
                            }
                            "terminated" | "exited" => {
                                let _ = ev_tx.send(DapEvent::Terminated);
                            }
                            "output" => {
                                let category = body.get("category").and_then(|v| v.as_str()).unwrap_or("console").to_string();
                                let text = body.get("output").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                if !text.is_empty() {
                                    let _ = ev_tx.send(DapEvent::Output { category, text });
                                }
                            }
                            _ => {}
                        }
                    }
                    "response" => {
                        let req_seq = msg.get("request_seq").and_then(|v| v.as_i64()).unwrap_or(-1);
                        let req_meta = reader_pending.lock().ok().and_then(|mut m| m.remove(&req_seq));
                        let body = msg.get("body").cloned().unwrap_or(Value::Null);
                        if let Some((kind, extra)) = req_meta {
                            match kind {
                                DapRequestKind::StackTrace => {
                                    let frames = body
                                        .get("stackFrames")
                                        .and_then(|v| v.as_array())
                                        .map(|arr| {
                                            arr.iter()
                                                .filter_map(|f| {
                                                    let id = f.get("id")?.as_i64()?;
                                                    let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("<frame>").to_string();
                                                    let file = f.pointer("/source/path").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                                    let line = f.get("line").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                                                    Some(DapStackFrame { id, name, file, line })
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    let _ = ev_tx.send(DapEvent::StackFrames(frames));
                                }
                                DapRequestKind::Scopes => {
                                    let scopes = body
                                        .get("scopes")
                                        .and_then(|v| v.as_array())
                                        .map(|arr| {
                                            arr.iter()
                                                .filter_map(|s| {
                                                    let name = s.get("name")?.as_str()?.to_string();
                                                    let vref = s.get("variablesReference")?.as_i64()?;
                                                    Some((name, vref))
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    let _ = ev_tx.send(DapEvent::Scopes(scopes));
                                }
                                DapRequestKind::Variables => {
                                    let vars = body
                                        .get("variables")
                                        .and_then(|v| v.as_array())
                                        .map(|arr| {
                                            arr.iter()
                                                .filter_map(|v| {
                                                    let name = v.get("name")?.as_str()?.to_string();
                                                    let value = v.get("value").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                                    let type_name = v.get("type").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                                    let variables_reference = v.get("variablesReference").and_then(|x| x.as_i64()).unwrap_or(0);
                                                    Some(DapVariable { name, value, type_name, variables_reference })
                                                })
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    let _ = ev_tx.send(DapEvent::Variables(vars));
                                }
                                DapRequestKind::Evaluate => {
                                    let res = body.get("result").and_then(|v| v.as_str()).unwrap_or("<unavailable>").to_string();
                                    let _ = ev_tx.send(DapEvent::EvaluateResult(extra, res));
                                }
                                DapRequestKind::Initialize | DapRequestKind::Other => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        });

        let mut client = Self {
            stdin,
            child,
            next_seq: 1,
            events: ev_rx,
            pending,
        };
        client.send_request(
            "initialize",
            json!({
                "clientID": "billes-ide",
                "clientName": "Bille's IDE",
                "adapterID": adapter_id,
                "linesStartAt1": true,
                "columnsStartAt1": true,
                "pathFormat": "path",
                "supportsVariableType": true
            }),
            DapRequestKind::Initialize,
            String::new(),
        );
        Ok(client)
    }

    fn send_request(&mut self, command: &str, arguments: Value, kind: DapRequestKind, extra: String) -> i64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        if let Ok(mut m) = self.pending.lock() {
            m.insert(seq, (kind, extra));
        }
        send_frame(
            &self.stdin,
            &json!({
                "seq": seq,
                "type": "request",
                "command": command,
                "arguments": arguments
            }),
        );
        seq
    }

    pub fn poll_events(&self) -> Vec<DapEvent> {
        self.events.try_iter().collect()
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn launch(&mut self, program: &str, args: &[String], cwd: &Path, stop_on_entry: bool) {
        self.send_request(
            "launch",
            json!({
                "program": program,
                "args": args,
                "cwd": cwd.to_string_lossy(),
                "stopOnEntry": stop_on_entry,
                "console": "internalConsole"
            }),
            DapRequestKind::Other,
            String::new(),
        );
    }

    pub fn set_breakpoints(&mut self, file_path: &Path, lines: &[usize]) {
        let bps: Vec<Value> = lines.iter().map(|&l| json!({ "line": l })).collect();
        self.send_request(
            "setBreakpoints",
            json!({
                "source": { "path": file_path.to_string_lossy() },
                "breakpoints": bps
            }),
            DapRequestKind::Other,
            String::new(),
        );
    }

    pub fn configuration_done(&mut self) {
        self.send_request("configurationDone", json!({}), DapRequestKind::Other, String::new());
    }

    pub fn continue_exec(&mut self, thread_id: i64) {
        self.send_request("continue", json!({ "threadId": thread_id }), DapRequestKind::Other, String::new());
    }

    pub fn next(&mut self, thread_id: i64) {
        self.send_request("next", json!({ "threadId": thread_id }), DapRequestKind::Other, String::new());
    }

    pub fn step_in(&mut self, thread_id: i64) {
        self.send_request("stepIn", json!({ "threadId": thread_id }), DapRequestKind::Other, String::new());
    }

    pub fn step_out(&mut self, thread_id: i64) {
        self.send_request("stepOut", json!({ "threadId": thread_id }), DapRequestKind::Other, String::new());
    }

    pub fn pause(&mut self, thread_id: i64) {
        self.send_request("pause", json!({ "threadId": thread_id }), DapRequestKind::Other, String::new());
    }

    pub fn stack_trace(&mut self, thread_id: i64) {
        self.send_request(
            "stackTrace",
            json!({ "threadId": thread_id, "startFrame": 0, "levels": 20 }),
            DapRequestKind::StackTrace,
            String::new(),
        );
    }

    pub fn scopes(&mut self, frame_id: i64) {
        self.send_request("scopes", json!({ "frameId": frame_id }), DapRequestKind::Scopes, String::new());
    }

    pub fn variables(&mut self, variables_reference: i64) {
        self.send_request(
            "variables",
            json!({ "variablesReference": variables_reference }),
            DapRequestKind::Variables,
            String::new(),
        );
    }

    pub fn evaluate(&mut self, expression: &str, frame_id: Option<i64>) {
        self.send_request(
            "evaluate",
            json!({
                "expression": expression,
                "frameId": frame_id,
                "context": "watch"
            }),
            DapRequestKind::Evaluate,
            expression.to_string(),
        );
    }

    pub fn disconnect(&mut self) {
        self.send_request("disconnect", json!({ "terminateDebuggee": true }), DapRequestKind::Other, String::new());
    }
}

/// A single completion entry returned by an external language server.
#[derive(Clone, Debug)]
pub struct LspCompletionItem {
    pub label: String,
    pub kind: &'static str,
    pub insert: String,
    #[allow(dead_code)]
    pub filter: String,
}

/// Events emitted by the LSP reader thread and polled by the UI each frame.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum LspEvent {
    Diagnostics(String, Vec<DiagnosticItem>),
    Completion(i64, Vec<LspCompletionItem>),
    Hover(i64, Option<String>),
    Definition(i64, Vec<LspLocation>),
    References(i64, Vec<LspLocation>),
    SignatureHelp(i64, Option<String>),
    CodeActions(i64, Vec<LspCodeAction>),
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
enum LspRequestKind {
    Initialize,
    Completion,
    Hover,
    Definition,
    References,
    SignatureHelp,
    CodeAction,
}

pub struct LspClient {
    stdin: Arc<Mutex<ChildStdin>>,
    child: Child,
    next_id: i64,
    ready: Arc<AtomicBool>,
    events: Receiver<LspEvent>,
    /// Open document URIs -> last sent version.
    doc_versions: HashMap<String, i32>,
    pending_requests: Arc<Mutex<HashMap<i64, LspRequestKind>>>,
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn completion_kind_label(kind: u64) -> &'static str {
    match kind {
        2 | 3 => "method",
        4 => "ctor",
        5 => "field",
        6 => "var",
        7 | 22 => "class",
        8 => "interface",
        9 => "namespace",
        10 => "property",
        13 => "enum",
        14 => "keyword",
        15 => "snippet",
        20 => "enum member",
        21 => "constant",
        _ => "lsp",
    }
}

fn parse_completion_items(result: &Value) -> Vec<LspCompletionItem> {
    let arr = result
        .as_array()
        .cloned()
        .or_else(|| result.get("items").and_then(|v| v.as_array()).cloned())
        .unwrap_or_default();
    arr.iter()
        .filter_map(|it| {
            let label = it.get("label")?.as_str()?.to_string();
            let kind = completion_kind_label(it.get("kind").and_then(|v| v.as_u64()).unwrap_or(0));
            let insert = it
                .pointer("/textEdit/newText")
                .and_then(|v| v.as_str())
                .or_else(|| it.get("insertText").and_then(|v| v.as_str()))
                .unwrap_or(&label)
                .to_string();
            // Strip snippet placeholders like `${1:arg}` / `$0` to plain text
            let insert = strip_snippet_placeholders(&insert);
            let filter = it
                .get("filterText")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| label.split('(').next().unwrap_or(&label).trim().to_string());
            Some(LspCompletionItem { label, kind, insert, filter })
        })
        .collect()
}

fn strip_snippet_placeholders(s: &str) -> String {
    if !s.contains('$') {
        return s.to_string();
    }
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"\$\{\d+:([^}]*)\}|\$\{\d+\}|\$\d+").expect("valid snippet regex")
    });
    re.replace_all(s, "$1").to_string()
}

pub fn path_to_file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let encoded = raw.replace('%', "%25").replace(' ', "%20").replace('#', "%23");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

fn parse_hover_text(result: &Value) -> Option<String> {
    let contents = result.get("contents")?;
    if let Some(s) = contents.as_str() {
        let t = s.trim();
        return (!t.is_empty()).then(|| t.to_string());
    }
    if let Some(obj) = contents.as_object()
        && let Some(val) = obj.get("value").and_then(|v| v.as_str()) {
            let t = val.trim();
            return (!t.is_empty()).then(|| t.to_string());
        }
    if let Some(arr) = contents.as_array() {
        let joined: Vec<String> = arr
            .iter()
            .filter_map(|item| {
                item.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| item.get("value").and_then(|v| v.as_str()).map(|s| s.to_string()))
            })
            .filter(|s| !s.trim().is_empty())
            .collect();
        if !joined.is_empty() {
            return Some(joined.join("\n---\n"));
        }
    }
    None
}

fn parse_lsp_locations(result: &Value) -> Vec<LspLocation> {
    let mut out = Vec::new();
    let push_loc = |v: &Value, dst: &mut Vec<LspLocation>| {
        // Location or LocationLink
        let uri = v
            .get("uri")
            .and_then(|x| x.as_str())
            .or_else(|| v.get("targetUri").and_then(|x| x.as_str()));
        let range = v
            .get("range")
            .or_else(|| v.get("targetSelectionRange"))
            .or_else(|| v.get("targetRange"));
        if let (Some(u), Some(r)) = (uri, range) {
            let line = r.pointer("/start/line").and_then(|x| x.as_u64()).unwrap_or(0) as usize + 1;
            let character = r.pointer("/start/character").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            dst.push(LspLocation { uri: u.to_string(), line, character });
        }
    };
    if let Some(arr) = result.as_array() {
        for item in arr {
            push_loc(item, &mut out);
        }
    } else if result.is_object() {
        push_loc(result, &mut out);
    }
    out
}

fn parse_signature_help(result: &Value) -> Option<String> {
    let sigs = result.get("signatures")?.as_array()?;
    let active_idx = result.get("activeSignature").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let sig = sigs.get(active_idx).or_else(|| sigs.first())?;
    let label = sig.get("label")?.as_str()?.trim();
    if label.is_empty() { None } else { Some(label.to_string()) }
}

fn parse_code_actions(result: &Value) -> Vec<LspCodeAction> {
    let Some(arr) = result.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let title = item.get("title")?.as_str()?.to_string();
            let kind = item.get("kind").and_then(|v| v.as_str()).unwrap_or("quickfix").to_string();
            let mut first_edit: Option<LspTextEdit> = None;
            if let Some(changes) = item.pointer("/edit/changes").and_then(|v| v.as_object()) {
                for (uri, edits) in changes {
                    if let Some(ed) = edits.as_array().and_then(|a| a.first()) {
                        let start_line = ed.pointer("/range/start/line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        let start_char = ed.pointer("/range/start/character").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        let end_line = ed.pointer("/range/end/line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        let end_char = ed.pointer("/range/end/character").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        let new_text = ed.get("newText").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        first_edit = Some(LspTextEdit {
                            uri: uri.clone(),
                            start_line,
                            start_char,
                            end_line,
                            end_char,
                            new_text,
                        });
                        break;
                    }
                }
            }
            Some(LspCodeAction { title, kind, edit: first_edit })
        })
        .collect()
}

fn send_frame(stdin: &Arc<Mutex<ChildStdin>>, body: &Value) {
    if let Ok(mut w) = stdin.lock() {
        let _ = write_lsp_frame(&mut *w, body);
    }
}

impl LspClient {
    pub fn spawn(program: &str, args: &[&str], workspace_root: &Path) -> Result<Self, String> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start LSP `{program}`: {e}"))?;

        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("Missing LSP stdin")?));
        let stdout = child.stdout.take().ok_or("Missing LSP stdout")?;
        let ready = Arc::new(AtomicBool::new(false));
        let (ev_tx, ev_rx) = mpsc::channel::<LspEvent>();
        let pending_requests: Arc<Mutex<HashMap<i64, LspRequestKind>>> = Arc::new(Mutex::new(HashMap::new()));

        let reader_stdin = Arc::clone(&stdin);
        let reader_ready = Arc::clone(&ready);
        let reader_pending = Arc::clone(&pending_requests);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Some(msg) = read_lsp_frame(&mut reader) {
                let method = msg.get("method").and_then(|v| v.as_str());
                let id = msg.get("id").cloned();
                match (method, id) {
                    // Server -> client request: always answer so the server never blocks
                    (Some(m), Some(req_id)) => {
                        let result = if m == "workspace/configuration" {
                            let n = msg
                                .pointer("/params/items")
                                .and_then(|v| v.as_array())
                                .map(|a| a.len())
                                .unwrap_or(1);
                            Value::Array(vec![Value::Null; n])
                        } else {
                            Value::Null
                        };
                        send_frame(&reader_stdin, &json!({"jsonrpc": "2.0", "id": req_id, "result": result}));
                    }
                    (Some("textDocument/publishDiagnostics"), None) => {
                        if let Some(params) = msg.get("params") {
                            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("").to_string();
                            let diags = params
                                .get("diagnostics")
                                .and_then(|v| v.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .map(|d| {
                                            let line = d.pointer("/range/start/line").and_then(|v| v.as_u64()).unwrap_or(0) as usize + 1;
                                            let severity = match d.get("severity").and_then(|v| v.as_u64()).unwrap_or(1) {
                                                1 => "error",
                                                2 => "warning",
                                                _ => "info",
                                            };
                                            let message = d.get("message").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                            DiagnosticItem { file: uri.clone(), line, severity, message }
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            let _ = ev_tx.send(LspEvent::Diagnostics(uri, diags));
                        }
                    }
                    // Response to one of our requests
                    (None, Some(resp_id)) => {
                        let rid = resp_id.as_i64().unwrap_or(-1);
                        let req_kind = reader_pending
                            .lock()
                            .ok()
                            .and_then(|mut m| m.remove(&rid))
                            .unwrap_or(if rid == 1 { LspRequestKind::Initialize } else { LspRequestKind::Completion });
                        let result = msg.get("result").cloned().unwrap_or(Value::Null);
                        match req_kind {
                            LspRequestKind::Initialize => {
                                send_frame(&reader_stdin, &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
                                reader_ready.store(true, Ordering::SeqCst);
                            }
                            LspRequestKind::Completion => {
                                let items = if result.is_null() { Vec::new() } else { parse_completion_items(&result) };
                                let _ = ev_tx.send(LspEvent::Completion(rid, items));
                            }
                            LspRequestKind::Hover => {
                                let text = parse_hover_text(&result);
                                let _ = ev_tx.send(LspEvent::Hover(rid, text));
                            }
                            LspRequestKind::Definition => {
                                let locs = parse_lsp_locations(&result);
                                let _ = ev_tx.send(LspEvent::Definition(rid, locs));
                            }
                            LspRequestKind::References => {
                                let locs = parse_lsp_locations(&result);
                                let _ = ev_tx.send(LspEvent::References(rid, locs));
                            }
                            LspRequestKind::SignatureHelp => {
                                let sig = parse_signature_help(&result);
                                let _ = ev_tx.send(LspEvent::SignatureHelp(rid, sig));
                            }
                            LspRequestKind::CodeAction => {
                                let actions = parse_code_actions(&result);
                                let _ = ev_tx.send(LspEvent::CodeActions(rid, actions));
                            }
                        }
                    }
                    _ => {}
                }
            }
        });

        let mut client = Self {
            stdin,
            child,
            next_id: 1,
            ready,
            events: ev_rx,
            doc_versions: HashMap::new(),
            pending_requests,
        };
        let root_uri = path_to_file_uri(workspace_root);
        client.send_tracked_request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "rootPath": workspace_root.to_string_lossy(),
                "workspaceFolders": [{ "uri": root_uri, "name": "workspace" }],
                "capabilities": {
                    "textDocument": {
                        "synchronization": { "didSave": true, "dynamicRegistration": false },
                        "completion": {
                            "completionItem": { "snippetSupport": false, "documentationFormat": ["plaintext"] },
                            "contextSupport": true
                        },
                        "hover": { "contentFormat": ["plaintext", "markdown"] },
                        "definition": { "linkSupport": true },
                        "references": {},
                        "signatureHelp": {},
                        "codeAction": {},
                        "publishDiagnostics": { "relatedInformation": false }
                    },
                    "workspace": { "configuration": true, "workspaceFolders": true }
                }
            }),
            LspRequestKind::Initialize,
        );
        Ok(client)
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    /// Returns `true` while the server process is still alive.
    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn poll_events(&self) -> Vec<LspEvent> {
        self.events.try_iter().collect()
    }

    fn send_tracked_request(&mut self, method: &str, params: Value, kind: LspRequestKind) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        if let Ok(mut m) = self.pending_requests.lock() {
            m.insert(id, kind);
        }
        send_frame(&self.stdin, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    #[allow(dead_code)]
    pub fn send_request(&mut self, method: &str, params: Value) -> i64 {
        self.send_tracked_request(method, params, LspRequestKind::Completion)
    }

    pub fn send_notification(&mut self, method: &str, params: Value) {
        send_frame(&self.stdin, &json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn is_open(&self, uri: &str) -> bool {
        self.doc_versions.contains_key(uri)
    }

    pub fn did_open(&mut self, uri: &str, language_id: &str, text: &str) {
        self.doc_versions.insert(uri.to_string(), 1);
        self.send_notification(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": language_id, "version": 1, "text": text } }),
        );
    }

    /// Full-document sync on every change.
    pub fn did_change(&mut self, uri: &str, text: &str) {
        let version = {
            let v = self.doc_versions.entry(uri.to_string()).or_insert(1);
            *v += 1;
            *v
        };
        self.send_notification(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
    }

    pub fn did_save(&mut self, uri: &str) {
        self.send_notification("textDocument/didSave", json!({ "textDocument": { "uri": uri } }));
    }

    #[allow(dead_code)]
    pub fn did_close(&mut self, uri: &str) {
        self.doc_versions.remove(uri);
        self.send_notification("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    }

    /// Requests completions at a 0-based `(line, utf16_character)` position. Returns the request id.
    pub fn request_completion(&mut self, uri: &str, line: usize, character: usize, trigger_char: Option<char>) -> i64 {
        let context = match trigger_char {
            Some(c) => json!({ "triggerKind": 2, "triggerCharacter": c.to_string() }),
            None => json!({ "triggerKind": 1 }),
        };
        self.send_tracked_request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
                "context": context
            }),
            LspRequestKind::Completion,
        )
    }

    #[allow(dead_code)]
    pub fn request_hover(&mut self, uri: &str, line: usize, character: usize) -> i64 {
        self.send_tracked_request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
            LspRequestKind::Hover,
        )
    }

    pub fn request_definition(&mut self, uri: &str, line: usize, character: usize) -> i64 {
        self.send_tracked_request(
            "textDocument/definition",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
            LspRequestKind::Definition,
        )
    }

    pub fn request_references(&mut self, uri: &str, line: usize, character: usize) -> i64 {
        self.send_tracked_request(
            "textDocument/references",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
                "context": { "includeDeclaration": true }
            }),
            LspRequestKind::References,
        )
    }

    #[allow(dead_code)]
    pub fn request_signature_help(&mut self, uri: &str, line: usize, character: usize) -> i64 {
        self.send_tracked_request(
            "textDocument/signatureHelp",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
            LspRequestKind::SignatureHelp,
        )
    }

    #[allow(dead_code)]
    pub fn request_code_action(&mut self, uri: &str, line: usize, character: usize) -> i64 {
        self.send_tracked_request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": uri },
                "range": {
                    "start": { "line": line, "character": character },
                    "end": { "line": line, "character": character }
                },
                "context": { "diagnostics": [] }
            }),
            LspRequestKind::CodeAction,
        )
    }
}

pub fn write_lsp_frame<W: Write>(writer: &mut W, payload: &Value) -> std::io::Result<()> {
    let json_bytes = serde_json::to_vec(payload)?;
    write!(writer, "Content-Length: {}\r\n\r\n", json_bytes.len())?;
    writer.write_all(&json_bytes)?;
    writer.flush()
}

/// Reads one LSP frame. Skips stray non-header output (e.g. server log lines) instead of aborting;
/// returns `None` only on EOF / IO error.
pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> Option<Value> {
    loop {
        let mut content_length: usize = 0;
        loop {
            let mut line = String::new();
            let bytes = reader.read_line(&mut line).ok()?;
            if bytes == 0 {
                return None;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                if content_length > 0 {
                    break;
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                content_length = rest.trim().parse().unwrap_or(0);
            }
        }
        let mut buf = vec![0u8; content_length];
        reader.read_exact(&mut buf).ok()?;
        if let Ok(v) = serde_json::from_slice(&buf) {
            return Some(v);
        }
    }
}

/// Fast built-in static checks (JSON syntax, unescaped XML `&`, missing `with/without sharing` in Apex)
/// so the Problems panel works immediately even before an external LSP server is attached.
pub fn run_local_diagnostics(rel_path: &str, content: &str) -> Vec<DiagnosticItem> {
    let mut out = Vec::new();
    let lower = rel_path.to_lowercase();
    if lower.ends_with(".json") {
        if let Err(err) = serde_json::from_str::<Value>(content) {
            out.push(DiagnosticItem {
                file: rel_path.to_string(),
                line: err.line(),
                severity: "error",
                message: format!("JSON syntax error: {err}"),
            });
        }
    } else if lower.ends_with(".cls") {
        let mut brace_depth: usize = 0;
        let mut loop_depths: Vec<usize> = Vec::new();
        let mut pending_loop = false;
        for (idx, line) in content.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("public class ") && !trimmed.contains("sharing") {
                out.push(DiagnosticItem {
                    file: rel_path.to_string(),
                    line: idx + 1,
                    severity: "warning",
                    message: "Apex class missing explicit `with sharing` / `without sharing` / `inherited sharing`.".to_string(),
                });
            }
            if trimmed.starts_with("for ") || trimmed.starts_with("for(") || trimmed.starts_with("while ") || trimmed.starts_with("while(") {
                pending_loop = true;
            }
            if !loop_depths.is_empty() && trimmed.contains("SELECT ") {
                out.push(DiagnosticItem {
                    file: rel_path.to_string(),
                    line: idx + 1,
                    severity: "warning",
                    message: "Possible SOQL inside loop â€” verify bulkification.".to_string(),
                });
            }
            for ch in trimmed.chars() {
                if ch == '{' {
                    brace_depth += 1;
                    if pending_loop {
                        loop_depths.push(brace_depth);
                        pending_loop = false;
                    }
                } else if ch == '}' {
                    if loop_depths.last().copied() == Some(brace_depth) {
                        loop_depths.pop();
                    }
                    brace_depth = brace_depth.saturating_sub(1);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn lsp_frame_roundtrip() {
        let mut buf = Vec::new();
        let payload = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"});
        write_lsp_frame(&mut buf, &payload).unwrap();
        let mut cursor = Cursor::new(buf);
        let decoded = read_lsp_frame(&mut cursor).unwrap();
        assert_eq!(decoded["method"], "initialize");
        assert_eq!(decoded["id"], 1);
    }

    #[test]
    fn parses_lsp_completion_items_and_uris() {
        let resp = json!({"isIncomplete": false, "items": [
            {"label": "getName()", "kind": 2, "insertText": "getName()"},
            {"label": "Name", "kind": 5},
            {"label": "put", "kind": 2, "insertText": "put(${1:key}, ${2:value})$0"}
        ]});
        let items = parse_completion_items(&resp);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, "method");
        assert_eq!(items[1].insert, "Name");
        assert_eq!(items[1].kind, "field");
        assert_eq!(items[2].insert, "put(key, value)");
        assert_eq!(parse_completion_items(&json!([{"label": "System", "kind": 7}]))[0].kind, "class");

        assert_eq!(path_to_file_uri(Path::new(r"C:\a b\Foo.cls")), "file:///C:/a%20b/Foo.cls");
    }

    #[test]
    fn lsp_frame_reader_skips_stray_log_lines() {
        let mut buf = b"some log output\r\n\r\n".to_vec();
        write_lsp_frame(&mut buf, &json!({"id": 7})).unwrap();
        let mut cursor = Cursor::new(buf);
        assert_eq!(read_lsp_frame(&mut cursor).unwrap()["id"], 7);
    }

    /// Live smoke test against a real Apex LSP: `APEX_LSP_JAR=... cargo test apex_lsp_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn apex_lsp_live_completion_smoke() {
        let jar = std::env::var("APEX_LSP_JAR").expect("set APEX_LSP_JAR");
        let root = std::env::temp_dir().join("forge_apex_lsp_smoke");
        let cls_dir = root.join("force-app/main/default/classes");
        std::fs::create_dir_all(&cls_dir).unwrap();
        std::fs::write(
            root.join("sfdx-project.json"),
            r#"{"packageDirectories":[{"path":"force-app","default":true}],"sourceApiVersion":"62.0"}"#,
        )
        .unwrap();
        let cls = cls_dir.join("Smoke.cls");
        let text = "public with sharing class Smoke {\n    public static void run() {\n        String s = 'x';\n        s.\n    }\n}\n";
        std::fs::write(&cls, text).unwrap();

        let mut client = LspClient::spawn("java", &["-jar", &jar], &root).expect("spawn");
        let t0 = std::time::Instant::now();
        while !client.is_ready() && t0.elapsed().as_secs() < 60 {
            thread::sleep(std::time::Duration::from_millis(200));
        }
        assert!(client.is_ready(), "initialize handshake timed out");
        let uri = path_to_file_uri(&cls);
        client.did_open(&uri, "apex", text);
        let mut got: Vec<LspCompletionItem> = Vec::new();
        for _ in 0..20 {
            let req = client.request_completion(&uri, 3, 10, Some('.'));
            let t1 = std::time::Instant::now();
            while t1.elapsed().as_secs() < 5 {
                for ev in client.poll_events() {
                    if let LspEvent::Completion(id, items) = ev
                        && id == req
                    {
                        got = items;
                    }
                }
                if !got.is_empty() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(100));
            }
            if !got.is_empty() {
                break;
            }
        }
        println!("{} items, e.g. {:?}", got.len(), got.iter().take(6).map(|i| (&i.label, &i.insert)).collect::<Vec<_>>());
        assert!(got.iter().any(|i| i.label.to_lowercase().starts_with("length")), "expected String.length()");
    }

    #[test]
    fn local_diagnostics_flags_missing_sharing_and_bad_json() {
        let apex_diags = run_local_diagnostics("Foo.cls", "public class Foo {\n}");
        assert_eq!(apex_diags.len(), 1);
        assert_eq!(apex_diags[0].severity, "warning");

        let json_diags = run_local_diagnostics("bad.json", "{ \"a\": ");
        assert_eq!(json_diags.len(), 1);
        assert_eq!(json_diags[0].severity, "error");
    }

    #[test]
    fn parses_hover_definition_signature_and_code_actions() {
        let hover = json!({"contents": {"kind": "markdown", "value": "fn hello() -> String"}});
        assert_eq!(parse_hover_text(&hover).as_deref(), Some("fn hello() -> String"));

        let locs = parse_lsp_locations(&json!([
            {"uri": "file:///C:/src/main.rs", "range": {"start": {"line": 9, "character": 4}}}
        ]));
        assert_eq!(locs.len(), 1);
        assert_eq!(locs[0].line, 10);
        assert_eq!(locs[0].character, 4);

        let sig = parse_signature_help(&json!({
            "activeSignature": 0,
            "signatures": [{"label": "query(soql: String) -> List<SObject>"}]
        }));
        assert_eq!(sig.as_deref(), Some("query(soql: String) -> List<SObject>"));

        let actions = parse_code_actions(&json!([{
            "title": "Add with sharing",
            "kind": "quickfix"
        }]));
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].title, "Add with sharing");
    }

    #[test]
    fn apex_replay_stops_at_editor_checkpoints_and_steps() {
        let src = "public with sharing class Demo {\n    public static void run() {\n        Integer x = 1;\n        Integer y = x + 2;\n        System.debug(y);\n    }\n}\n";
        let mut bps = HashSet::new();
        bps.insert(4);
        bps.insert(5);

        let mut dap = DapState::default();
        dap.start_replay("Demo.cls", src, &bps, &[], &[]);
        assert!(dap.active);
        assert_eq!(dap.current_line, Some(4));

        dap.continue_exec(&bps);
        assert!(dap.active);
        assert_eq!(dap.current_line, Some(5));

        dap.continue_exec(&bps);
        assert!(!dap.active);
        assert_eq!(dap.current_line, None);
    }
}
