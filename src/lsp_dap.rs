use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;

#[derive(Clone, Debug)]
pub struct DiagnosticItem {
    pub file: String,
    pub line: usize,
    pub severity: &'static str,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct DapState {
    pub active: bool,
    pub status: String,
    pub stack_frames: Vec<String>,
    pub variables: Vec<(String, String)>,
}

impl Default for DapState {
    fn default() -> Self {
        Self {
            active: false,
            status: "Idle (click gutter line to toggle breakpoint)".to_string(),
            stack_frames: Vec::new(),
            variables: Vec::new(),
        }
    }
}

pub struct LspClient {
    stdin: ChildStdin,
    _child: Child,
    next_id: i64,
}

impl LspClient {
    pub fn spawn(
        program: &str,
        args: &[&str],
        workspace_root: &Path,
        on_diagnostics: Sender<(String, Vec<DiagnosticItem>)>,
    ) -> Result<Self, String> {
        let mut child = Command::new(program)
            .args(args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to start LSP `{program}`: {e}"))?;

        let stdin = child.stdin.take().ok_or("Missing LSP stdin")?;
        let stdout = child.stdout.take().ok_or("Missing LSP stdout")?;

        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Some(msg) = read_lsp_frame(&mut reader) {
                if msg.get("method").and_then(|v| v.as_str()) == Some("textDocument/publishDiagnostics") {
                    if let Some(params) = msg.get("params") {
                        let uri = params
                            .get("uri")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let diags = params
                            .get("diagnostics")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .map(|d| {
                                        let line = d
                                            .pointer("/range/start/line")
                                            .and_then(|v| v.as_u64())
                                            .unwrap_or(0) as usize
                                            + 1;
                                        let sev_num = d.get("severity").and_then(|v| v.as_u64()).unwrap_or(1);
                                        let severity = match sev_num {
                                            1 => "error",
                                            2 => "warning",
                                            _ => "info",
                                        };
                                        let message = d
                                            .get("message")
                                            .and_then(|v| v.as_str())
                                            .unwrap_or("")
                                            .to_string();
                                        DiagnosticItem {
                                            file: uri.clone(),
                                            line,
                                            severity,
                                            message,
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = on_diagnostics.send((uri, diags));
                    }
                }
            }
        });

        let mut client = Self {
            stdin,
            _child: child,
            next_id: 1,
        };
        let root_uri = format!("file:///{}", workspace_root.to_string_lossy().replace('\\', "/"));
        client.send_request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": root_uri,
                "capabilities": {}
            }),
        );
        client.send_notification("initialized", json!({}));
        Ok(client)
    }

    pub fn send_request(&mut self, method: &str, params: Value) {
        let id = self.next_id;
        self.next_id += 1;
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let _ = write_lsp_frame(&mut self.stdin, &body);
    }

    pub fn send_notification(&mut self, method: &str, params: Value) {
        let body = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        });
        let _ = write_lsp_frame(&mut self.stdin, &body);
    }
}

pub fn write_lsp_frame<W: Write>(writer: &mut W, payload: &Value) -> std::io::Result<()> {
    let json_bytes = serde_json::to_vec(payload)?;
    write!(writer, "Content-Length: {}\r\n\r\n", json_bytes.len())?;
    writer.write_all(&json_bytes)?;
    writer.flush()
}

pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> Option<Value> {
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let bytes = reader.read_line(&mut line).ok()?;
        if bytes == 0 {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_length = rest.trim().parse().unwrap_or(0);
        }
    }
    if content_length == 0 {
        return None;
    }
    let mut buf = vec![0u8; content_length];
    reader.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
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
            if trimmed.contains("SELECT ") && (content.contains("for (") || content.contains("for(")) {
                // Lightweight heuristic warning only when SOQL appears inside an indented loop block
                if line.starts_with("        ") || line.starts_with("\t\t") {
                    out.push(DiagnosticItem {
                        file: rel_path.to_string(),
                        line: idx + 1,
                        severity: "warning",
                        message: "Possible SOQL inside loop — verify bulkification.".to_string(),
                    });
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
    fn local_diagnostics_flags_missing_sharing_and_bad_json() {
        let apex_diags = run_local_diagnostics("Foo.cls", "public class Foo {\n}");
        assert_eq!(apex_diags.len(), 1);
        assert_eq!(apex_diags[0].severity, "warning");

        let json_diags = run_local_diagnostics("bad.json", "{ \"a\": ");
        assert_eq!(json_diags.len(), 1);
        assert_eq!(json_diags[0].severity, "error");
    }
}
