use crate::harness_bridge::{sf_command, SoqlResultData};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct SfOperationCancel {
    pub cancelled: Arc<AtomicBool>,
    pub active_pid: Arc<Mutex<Option<u32>>>,
    pub active_label: Arc<Mutex<Option<String>>>,
}

impl SfOperationCancel {
    pub fn start(&self, label: &str) {
        self.cancelled.store(false, Ordering::SeqCst);
        if let Ok(mut g) = self.active_label.lock() {
            *g = Some(label.to_string());
        }
    }

    pub fn finish(&self) {
        if let Ok(mut g) = self.active_pid.lock() {
            *g = None;
        }
        if let Ok(mut g) = self.active_label.lock() {
            *g = None;
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    #[allow(dead_code)]
    pub fn current_label(&self) -> Option<String> {
        self.active_label.lock().ok().and_then(|g| g.clone())
    }

    pub fn cancel_active(&self) -> bool {
        self.cancelled.store(true, Ordering::SeqCst);
        let pid = self.active_pid.lock().ok().and_then(|mut g| g.take());
        if let Some(pid) = pid {
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill")
                    .args(["/F", "/T", "/PID", &pid.to_string()])
                    .creation_flags(0x0800_0000)
                    .output();
            }
            #[cfg(not(target_os = "windows"))]
            {
                let _ = Command::new("kill").args(["-9", &pid.to_string()]).output();
            }
            return true;
        }
        false
    }

    pub fn run_cancellable(&self, mut cmd: Command) -> Result<Output, String> {
        if self.is_cancelled() {
            return Err("Operation cancelled by user.".to_string());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let child = cmd.spawn().map_err(|e| format!("Failed to spawn command: {e}"))?;
        let pid = child.id();
        if let Ok(mut g) = self.active_pid.lock() {
            *g = Some(pid);
        }
        let output = child.wait_with_output().map_err(|e| e.to_string());
        if let Ok(mut g) = self.active_pid.lock()
            && *g == Some(pid) {
                *g = None;
            }
        if self.is_cancelled() {
            return Err("Operation cancelled by user.".to_string());
        }
        output
    }
}

static GLOBAL_SF_CANCEL: OnceLock<SfOperationCancel> = OnceLock::new();

pub fn global_sf_cancel() -> &'static SfOperationCancel {
    GLOBAL_SF_CANCEL.get_or_init(SfOperationCancel::default)
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct SfOrgSession {
    pub org_key: String,
    pub instance_url: String,
    pub access_token: String,
    pub api_version: String,
    pub user_id: String,
    pub username: String,
    pub fetched_at: Instant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AnonApexApiResult {
    pub compiled: bool,
    pub success: bool,
    pub compile_problem: Option<String>,
    pub exception_message: Option<String>,
    pub exception_stack_trace: Option<String>,
    pub line: Option<i64>,
    pub column: Option<i64>,
    pub raw_log: String,
}

pub struct SfApiClient {
    agent: ureq::Agent,
    sessions: Mutex<HashMap<String, SfOrgSession>>,
}

static SF_API_CLIENT: OnceLock<SfApiClient> = OnceLock::new();

pub fn sf_api() -> &'static SfApiClient {
    SF_API_CLIENT.get_or_init(|| SfApiClient {
        agent: ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .timeout_connect(Duration::from_secs(10))
            .build(),
        sessions: Mutex::new(HashMap::new()),
    })
}

impl SfApiClient {
    pub fn invalidate_session(&self, org: &str) {
        let key = normalize_org_key(org);
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(&key);
        }
    }

    pub fn get_session(&self, org: &str) -> Result<SfOrgSession, String> {
        let key = normalize_org_key(org);
        if let Ok(map) = self.sessions.lock()
            && let Some(cached) = map.get(&key)
                && cached.fetched_at.elapsed() < Duration::from_secs(20 * 60) {
                    return Ok(cached.clone());
                }
        let session = fetch_org_session_via_cli(org)?;
        if let Ok(mut map) = self.sessions.lock() {
            map.insert(key, session.clone());
        }
        Ok(session)
    }

    pub fn rest_json(
        &self,
        org: &str,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let mut refreshed = false;
        for attempt in 0..3 {
            match self.rest_json_once(org, method, path, body) {
                Ok(v) => return Ok(v),
                Err(err) if !refreshed && is_session_expired_error(&err) => {
                    refreshed = true;
                    self.invalidate_session(org);
                }
                Err(err) if attempt < 2 && is_retryable_sf_error(&err) => {
                    std::thread::sleep(std::time::Duration::from_millis(
                        250 * (attempt as u64 + 1) * 2,
                    ));
                }
                Err(err) => return Err(err),
            }
        }
        self.rest_json_once(org, method, path, body)
    }

    fn rest_json_once(
        &self,
        org: &str,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let session = self.get_session(org)?;
        let url = build_sf_api_url(&session.instance_url, &session.api_version, path);
        let mut req = self
            .agent
            .request(&method.to_ascii_uppercase(), &url)
            .set("Authorization", &format!("Bearer {}", session.access_token))
            .set("Accept", "application/json");
        let resp = if let Some(json_body) = body {
            req = req.set("Content-Type", "application/json");
            req.send_json(json_body.clone())
        } else {
            req.call()
        };
        match resp {
            Ok(r) => {
                let status = r.status();
                let mut text = String::new();
                let _ = r.into_reader().read_to_string(&mut text);
                if text.trim().is_empty() {
                    return Ok(serde_json::json!({ "status": status, "ok": true }));
                }
                serde_json::from_str(&text)
                    .or_else(|_| Ok(serde_json::json!({ "status": status, "raw": text })))
            }
            Err(ureq::Error::Status(code, r)) => {
                let mut text = String::new();
                let _ = r.into_reader().read_to_string(&mut text);
                Err(format!("HTTP {code}: {text}"))
            }
            Err(e) => Err(format!("REST request failed: {e}")),
        }
    }

    pub fn rest_text(&self, org: &str, path: &str) -> Result<String, String> {
        match self.rest_text_once(org, path) {
            Ok(v) => Ok(v),
            Err(err) if is_session_expired_error(&err) => {
                self.invalidate_session(org);
                self.rest_text_once(org, path)
            }
            Err(err) => Err(err),
        }
    }

    fn rest_text_once(&self, org: &str, path: &str) -> Result<String, String> {
        let session = self.get_session(org)?;
        let url = build_sf_api_url(&session.instance_url, &session.api_version, path);
        match self
            .agent
            .get(&url)
            .set("Authorization", &format!("Bearer {}", session.access_token))
            .call()
        {
            Ok(r) => {
                let mut text = String::new();
                r.into_reader().read_to_string(&mut text).map_err(|e| e.to_string())?;
                Ok(text)
            }
            Err(ureq::Error::Status(code, r)) => {
                let mut text = String::new();
                let _ = r.into_reader().read_to_string(&mut text);
                Err(format!("HTTP {code}: {text}"))
            }
            Err(e) => Err(format!("REST text request failed: {e}")),
        }
    }

    pub fn soql_query(&self, org: &str, soql: &str, use_tooling: bool) -> Result<SoqlResultData, String> {
        let clean = normalize_soql(soql);
        let endpoint = if use_tooling {
            format!("tooling/query/?q={}", url_encode(&clean))
        } else {
            format!("query/?q={}", url_encode(&clean))
        };
        let json = self.rest_json(org, "GET", &endpoint, None)?;
        Ok(parse_soql_records_json(&json))
    }

    pub fn execute_anonymous(&self, org: &str, apex_code: &str) -> Result<AnonApexApiResult, String> {
        let path = format!("tooling/executeAnonymous/?anonymousBody={}", url_encode(apex_code));
        let json = self.rest_json(org, "GET", &path, None)?;
        let compiled = json.get("compiled").and_then(|v| v.as_bool()).unwrap_or(false);
        let success = json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
        let compile_problem = json
            .get("compileProblem")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let exception_message = json
            .get("exceptionMessage")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let exception_stack_trace = json
            .get("exceptionStackTrace")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let line = json.get("line").and_then(|v| v.as_i64()).filter(|&n| n >= 0);
        let column = json.get("column").and_then(|v| v.as_i64()).filter(|&n| n >= 0);

        // Attempt to grab the latest ApexLog if execution ran
        let mut raw_log = String::new();
        if compiled
            && let Ok(logs) = self.rest_json(
                org,
                "GET",
                "tooling/query/?q=SELECT+Id+FROM+ApexLog+ORDER+BY+StartTime+DESC+LIMIT+1",
                None,
            )
                && let Some(log_id) = logs
                    .pointer("/records/0/Id")
                    .and_then(|v| v.as_str())
                    && let Ok(body) = self.rest_text(org, &format!("tooling/sobjects/ApexLog/{log_id}/Body")) {
                        raw_log = body;
                    }

        Ok(AnonApexApiResult {
            compiled,
            success,
            compile_problem,
            exception_message,
            exception_stack_trace,
            line,
            column,
            raw_log,
        })
    }
}

fn normalize_org_key(org: &str) -> String {
    let t = org.trim();
    if t.is_empty() {
        "__default__".to_string()
    } else {
        t.to_ascii_lowercase()
    }
}

fn is_session_expired_error(err: &str) -> bool {
    err.contains("HTTP 401")
        || err.contains("INVALID_SESSION_ID")
        || err.contains("INVALID_AUTH_HEADER")
}

pub fn is_retryable_sf_error(err: &str) -> bool {
    let l = err.to_ascii_lowercase();
    l.contains("http 429:")
        || l.contains("http 503:")
        || l.contains("request_limit_exceeded")
        || l.contains("server_unavailable")
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)? as u8;
        let lo = (bytes[i + 1] as char).to_digit(16)? as u8;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn read_local_sfdx_key() -> Option<String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)?;
    for dir in [".sfdx", ".sf"] {
        let key_path = home.join(dir).join("key.json");
        if let Ok(raw) = std::fs::read_to_string(&key_path)
            && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(k) = json.get("key").and_then(|v| v.as_str())
            && !k.is_empty()
        {
            return Some(k.to_string());
        }
    }
    None
}

fn decrypt_sfdx_value(value: &str, key_opt: Option<&str>) -> Option<String> {
    use aes_gcm::{
        aead::{Aead, KeyInit},
        Aes256Gcm, Nonce,
    };
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains("REDACTED") {
        return None;
    }
    if !trimmed.contains(':') {
        return Some(trimmed.to_string());
    }
    let (payload_hex, tag_hex) = trimmed.split_once(':')?;
    if payload_hex.is_empty() || tag_hex.len() != 32 {
        return None;
    }
    let key = key_opt?;
    let is_v2 = key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit());
    let (key_bytes, iv_bytes, secret_hex) = if is_v2 {
        if payload_hex.len() <= 24 {
            return None;
        }
        (
            decode_hex(key)?,
            decode_hex(&payload_hex[..24])?,
            &payload_hex[24..],
        )
    } else {
        if payload_hex.len() <= 12 {
            return None;
        }
        (
            key.as_bytes().to_vec(),
            payload_hex.as_bytes()[..12].to_vec(),
            &payload_hex[12..],
        )
    };
    let mut ciphertext = decode_hex(secret_hex)?;
    let tag = decode_hex(tag_hex)?;
    ciphertext.extend_from_slice(&tag);
    if key_bytes.len() != 32 || iv_bytes.len() != 12 {
        return None;
    }
    let cipher = Aes256Gcm::new_from_slice(&key_bytes).ok()?;
    let nonce = Nonce::from_slice(&iv_bytes);
    let plain = cipher.decrypt(nonce, ciphertext.as_ref()).ok()?;
    let s = String::from_utf8(plain).ok()?.trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn read_local_org_auth_fast(org: &str) -> Option<SfOrgSession> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)?;
    let mut target = org.trim().to_string();
    if target.is_empty() {
        for (dir, fname, key_name) in [
            (".sf", "config.json", "target-org"),
            (".sfdx", "sfdx-config.json", "defaultusername"),
        ] {
            if let Ok(raw) = std::fs::read_to_string(home.join(dir).join(fname))
                && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
                && let Some(val) = json.get(key_name).and_then(|v| v.as_str())
                && !val.trim().is_empty()
            {
                target = val.trim().to_string();
                break;
            }
        }
    }
    if target.is_empty() {
        return None;
    }

    let mut candidates = vec![target.clone()];
    for dir in [".sf", ".sfdx"] {
        if let Ok(raw) = std::fs::read_to_string(home.join(dir).join("alias.json"))
            && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(orgs) = json.get("orgs").and_then(|v| v.as_object())
        {
            for (alias, uname) in orgs {
                if alias.eq_ignore_ascii_case(&target)
                    && let Some(u) = uname.as_str()
                    && !candidates.iter().any(|c| c.eq_ignore_ascii_case(u))
                {
                    candidates.insert(0, u.to_string());
                }
            }
        }
    }

    let key = read_local_sfdx_key();
    for dir in [".sfdx", ".sf"] {
        for cand in &candidates {
            let auth_path = home.join(dir).join(format!("{cand}.json"));
            if let Ok(raw) = std::fs::read_to_string(&auth_path)
                && let Ok(data) = serde_json::from_str::<serde_json::Value>(&raw)
                && let Some(inst) = data.get("instanceUrl").and_then(|v| v.as_str())
                && let Some(enc_tok) = data.get("accessToken").and_then(|v| v.as_str())
                && let Some(access_token) = decrypt_sfdx_value(enc_tok, key.as_deref())
            {
                let api_version = data
                    .get("instanceApiVersion")
                    .or_else(|| data.get("apiVersion"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("62.0")
                    .trim_start_matches('v')
                    .to_string();
                let username = data
                    .get("username")
                    .and_then(|v| v.as_str())
                    .unwrap_or(cand)
                    .to_string();
                let user_id = data
                    .get("userId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                return Some(SfOrgSession {
                    org_key: normalize_org_key(org),
                    instance_url: inst.trim_end_matches('/').to_string(),
                    access_token,
                    api_version,
                    user_id,
                    username,
                    fetched_at: Instant::now(),
                });
            }
        }
    }
    None
}

fn fetch_org_session_via_cli(org: &str) -> Result<SfOrgSession, String> {
    if let Some(fast) = read_local_org_auth_fast(org) {
        return Ok(fast);
    }
    let mut cmd = sf_command();
    cmd.args(["org", "display", "--verbose", "--json"]);
    if !org.trim().is_empty() {
        cmd.args(["--target-org", org.trim()]);
    }
    let out = cmd.output().map_err(|e| format!("Failed to run `sf org display`: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json: serde_json::Value = serde_json::from_str(&stdout)
        .map_err(|_| format!("Invalid JSON from `sf org display`: {}", stdout.trim()))?;
    let res = json.get("result").ok_or_else(|| {
        json.get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Missing result in `sf org display`")
            .to_string()
    })?;
    let instance_url = res
        .get("instanceUrl")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    let access_token = res
        .get("accessToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if instance_url.is_empty() || access_token.is_empty() || access_token.contains("REDACTED") {
        return Err("Org session token is missing or redacted; ensure local SFDX auth file is readable.".to_string());
    }
    let api_version = res
        .get("apiVersion")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("62.0")
        .to_string();
    let username = res
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let user_id = res
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Ok(SfOrgSession {
        org_key: normalize_org_key(org),
        instance_url,
        access_token,
        api_version,
        user_id,
        username,
        fetched_at: Instant::now(),
    })
}

pub fn build_sf_api_url(instance_url: &str, api_version: &str, path: &str) -> String {
    let base = instance_url.trim_end_matches('/');
    let trimmed = path.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed.to_string();
    }
    if trimmed.starts_with("/services/") {
        return format!("{base}{trimmed}");
    }
    if trimmed.starts_with("services/") {
        return format!("{base}/{trimmed}");
    }
    let rel = trimmed.trim_start_matches('/');
    format!("{base}/services/data/v{api_version}/{rel}")
}

pub fn normalize_soql(soql: &str) -> String {
    soql.trim().trim_end_matches(';').trim().to_string()
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => {
                out.push('%');
                out.push_str(&format!("{other:02X}"));
            }
        }
    }
    out
}

pub fn parse_soql_records_json(json: &serde_json::Value) -> SoqlResultData {
    let total_size = json
        .get("totalSize")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let records = json
        .get("records")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut columns = Vec::new();
    for rec in &records {
        if let Some(obj) = rec.as_object() {
            for k in obj.keys() {
                if k != "attributes" && !columns.contains(k) {
                    columns.push(k.clone());
                }
            }
        }
    }

    let mut rows = Vec::with_capacity(records.len());
    for rec in &records {
        let mut row = Vec::with_capacity(columns.len());
        for col in &columns {
            let val = rec.get(col);
            let cell = match val {
                None | Some(serde_json::Value::Null) => String::new(),
                Some(serde_json::Value::String(s)) => s.clone(),
                Some(serde_json::Value::Number(n)) => n.to_string(),
                Some(serde_json::Value::Bool(b)) => b.to_string(),
                Some(other) => {
                    if let Some(name) = other.get("Name").and_then(|v| v.as_str()) {
                        name.to_string()
                    } else {
                        other.to_string()
                    }
                }
            };
            row.push(cell);
        }
        rows.push(row);
    }

    let total_size = if total_size == 0 { rows.len() } else { total_size };
    SoqlResultData {
        columns,
        rows,
        total_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_relative_and_full_salesforce_urls() {
        assert_eq!(
            build_sf_api_url("https://acme.my.salesforce.com/", "62.0", "query/?q=SELECT+Id+FROM+Account"),
            "https://acme.my.salesforce.com/services/data/v62.0/query/?q=SELECT+Id+FROM+Account"
        );
        assert_eq!(
            build_sf_api_url("https://acme.my.salesforce.com", "62.0", "/services/apexrest/Orders"),
            "https://acme.my.salesforce.com/services/apexrest/Orders"
        );
    }

    #[test]
    fn normalizes_trailing_semicolon_and_parses_soql_json() {
        assert_eq!(normalize_soql("  SELECT Id FROM Account;  "), "SELECT Id FROM Account");
        let sample = serde_json::json!({
            "totalSize": 1,
            "records": [
                {
                    "attributes": { "type": "Account" },
                    "Id": "001xx000003DGbYAAW",
                    "Name": "Acme Corp"
                }
            ]
        });
        let parsed = parse_soql_records_json(&sample);
        assert_eq!(parsed.total_size, 1);
        assert_eq!(parsed.columns, vec!["Id", "Name"]);
        assert_eq!(parsed.rows, vec![vec!["001xx000003DGbYAAW", "Acme Corp"]]);
        assert!(is_retryable_sf_error("HTTP 429: REQUEST_LIMIT_EXCEEDED"));
        assert!(!is_retryable_sf_error("HTTP 400: MALFORMED_QUERY"));
    }
}
