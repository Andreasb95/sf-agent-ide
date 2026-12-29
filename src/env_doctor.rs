use crate::agent::client::{AiProvider, LlmConfig};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoctorCheckItem {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn command_available(program: &str, arg: &str) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.arg(arg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout);
        let first = s.lines().next().unwrap_or("").trim().to_string();
        Some(if first.is_empty() {
            "available".to_string()
        } else {
            first
        })
    } else {
        None
    }
}

pub fn run_environment_doctor(ai_config: &LlmConfig) -> Vec<DoctorCheckItem> {
    let mut items = Vec::new();

    // 1. Salesforce CLI
    let sf_ok = crate::harness_bridge::resolve_sf_program();
    items.push(DoctorCheckItem {
        name: "Salesforce CLI (sf)".to_string(),
        ok: sf_ok.is_some(),
        detail: sf_ok
            .map(|p| format!("Found at {}", p.display()))
            .unwrap_or_else(|| "Not found in PATH — install @salesforce/cli".to_string()),
    });

    // 2. Git
    let git_ver = command_available("git", "--version");
    items.push(DoctorCheckItem {
        name: "Git".to_string(),
        ok: git_ver.is_some(),
        detail: git_ver.unwrap_or_else(|| "git not found in PATH".to_string()),
    });

    // 3. Java (for Apex LSP)
    let java_ver = command_available("java", "-version").or_else(|| {
        let mut cmd = Command::new("java");
        cmd.arg("-version");
        cmd.output().ok().and_then(|o| {
            let err = String::from_utf8_lossy(&o.stderr);
            err.lines().next().map(|s| s.trim().to_string())
        })
    });
    items.push(DoctorCheckItem {
        name: "Java Runtime (Apex LSP)".to_string(),
        ok: java_ver.is_some(),
        detail: java_ver.unwrap_or_else(|| "Java not found (needed for Apex Jorje LSP)".to_string()),
    });

    // 4. AI / Harness Provider
    let ai_ok = match ai_config.provider {
        AiProvider::Ollama => true,
        AiProvider::CliHarness => true,
        _ => {
            !ai_config.api_key_env.trim().is_empty()
                && std::env::var(ai_config.api_key_env.trim())
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
        }
    };
    items.push(DoctorCheckItem {
        name: format!("AI Provider ({:?})", ai_config.provider),
        ok: ai_ok,
        detail: if ai_ok {
            format!("Model: {}", ai_config.model)
        } else {
            format!("Env var `{}` not set", ai_config.api_key_env)
        },
    });

    // 5. 1Password CLI (op)
    let op_status = crate::secrets::detect_op_cli(None);
    items.push(DoctorCheckItem {
        name: "1Password CLI (op)".to_string(),
        ok: op_status.installed,
        detail: op_status.detail,
    });

    // 6. Enterprise Security Policy
    let policy = crate::security::load_enterprise_policy();
    items.push(DoctorCheckItem {
        name: "Enterprise Security Policy".to_string(),
        ok: policy.require_workspace_trust_for_secrets && policy.require_workspace_trust_for_addons,
        detail: format!(
            "Trust required: secrets={}, addons={} | Vault allowlist: {} | TTL: {}s | Audit: {}",
            policy.require_workspace_trust_for_secrets,
            policy.require_workspace_trust_for_addons,
            if policy.allowed_vaults.is_empty() {
                "all".to_string()
            } else {
                policy.allowed_vaults.len().to_string()
            },
            policy.secret_cache_ttl_seconds,
            policy.audit_logging
        ),
    });

    items
}

pub fn redact_sensitive_text(input: &str) -> String {
    let mut out = input.to_string();
    if let Ok(re_bearer) = Regex::new(r"(?i)Bearer\s+[A-Za-z0-9\-_\.=!]+") {
        out = re_bearer.replace_all(&out, "Bearer [REDACTED]").into_owned();
    }
    if let Ok(re_sk) = Regex::new(r"\bsk-[A-Za-z0-9\-_]{10,}") {
        out = re_sk.replace_all(&out, "sk-[REDACTED]").into_owned();
    }
    if let Ok(re_aiza) = Regex::new(r"\bAIza[A-Za-z0-9\-_]{10,}") {
        out = re_aiza.replace_all(&out, "AIza[REDACTED]").into_owned();
    }
    if let Ok(re_sid) = Regex::new(r"\b00D[A-Za-z0-9]{12,15}![A-Za-z0-9\._]+") {
        out = re_sid.replace_all(&out, "00D[REDACTED_SESSION]").into_owned();
    }
    if let Ok(re_url) = Regex::new(r"https://[A-Za-z0-9\-\.]+\.(?:my\.)?salesforce\.com") {
        out = re_url
            .replace_all(&out, "https://[REDACTED].salesforce.com")
            .into_owned();
    }
    out
}

pub fn export_diagnostics_bundle(
    workspace_root: &Path,
    logs: &[String],
    checks: &[DoctorCheckItem],
) -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| "Could not resolve home directory".to_string())?;
    let dir = PathBuf::from(home).join(".billes-ide").join("diagnostics");
    fs::create_dir_all(&dir).map_err(|e| format!("create diagnostics dir: {e}"))?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let path = dir.join(format!("diag-{ts}.txt"));

    let mut report = String::new();
    report.push_str(&format!(
        "Bille's IDE Diagnostics Bundle (epoch: {ts})\nOS: {}\nWorkspace: {}\n\n== Environment Doctor ==\n",
        std::env::consts::OS,
        workspace_root.display()
    ));
    for c in checks {
        report.push_str(&format!(
            "- [{}] {}: {}\n",
            if c.ok { "OK" } else { "WARN" },
            c.name,
            c.detail
        ));
    }
    report.push_str("\n== Recent Logs (Redacted) ==\n");
    for line in logs.iter().rev().take(200).rev() {
        report.push_str(&redact_sensitive_text(line));
        report.push('\n');
    }

    fs::write(&path, report).map_err(|e| format!("write diagnostics bundle: {e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_api_keys_and_salesforce_urls() {
        let raw = "Authorization: Bearer 00D123456789012!AQEAsecretKey at https://acme.my.salesforce.com using sk-proj-abc1234567890 and AIzaSyD1234567890";
        let clean = redact_sensitive_text(raw);
        assert!(!clean.contains("AQEAsecretKey"));
        assert!(!clean.contains("acme.my.salesforce.com"));
        assert!(!clean.contains("sk-proj-abc1234567890"));
        assert!(!clean.contains("AIzaSyD1234567890"));
        assert!(clean.contains("Bearer [REDACTED]"));
        assert!(clean.contains("https://[REDACTED].salesforce.com"));
    }

    #[test]
    fn environment_doctor_runs_checks_without_panicking() {
        let cfg = LlmConfig::default();
        let items = run_environment_doctor(&cfg);
        assert_eq!(items.len(), 6);
    }
}
