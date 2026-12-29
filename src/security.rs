use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::env_doctor::redact_sensitive_text;
use crate::harness_bridge::persistence::load_ide_state;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnterprisePolicy {
    #[serde(default = "default_true")]
    pub require_workspace_trust_for_secrets: bool,
    #[serde(default = "default_true")]
    pub require_workspace_trust_for_addons: bool,
    #[serde(default = "default_true")]
    pub allow_workspace_secrets_config: bool,
    #[serde(default = "default_true")]
    pub allow_workspace_addons: bool,
    #[serde(default = "default_true")]
    pub allow_dotenv: bool,
    #[serde(default)]
    pub allowed_vaults: Vec<String>,
    #[serde(default)]
    pub allowed_accounts: Vec<String>,
    #[serde(default = "default_cache_ttl")]
    pub secret_cache_ttl_seconds: u64,
    #[serde(default = "default_true")]
    pub audit_logging: bool,
}

fn default_true() -> bool {
    true
}

fn default_cache_ttl() -> u64 {
    300
}

impl Default for EnterprisePolicy {
    fn default() -> Self {
        Self {
            require_workspace_trust_for_secrets: true,
            require_workspace_trust_for_addons: true,
            allow_workspace_secrets_config: true,
            allow_workspace_addons: true,
            allow_dotenv: true,
            allowed_vaults: Vec::new(),
            allowed_accounts: Vec::new(),
            secret_cache_ttl_seconds: 300,
            audit_logging: true,
        }
    }
}

pub fn user_policy_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("policy.json"))
}

pub fn user_audit_log_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("audit.jsonl"))
}

/// Loads `~/.billes-ide/policy.json`. Never reads policy from the workspace repository
/// so untrusted repositories cannot weaken security controls.
pub fn load_enterprise_policy() -> EnterprisePolicy {
    let Some(path) = user_policy_path() else {
        return EnterprisePolicy::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<EnterprisePolicy>(&raw).ok())
        .unwrap_or_default()
}

pub fn ensure_user_policy_file() -> Result<PathBuf, String> {
    let path = user_policy_path()
        .ok_or_else(|| "Could not resolve home directory for policy.json".to_string())?;
    if path.is_file() {
        return Ok(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(&EnterprisePolicy::default())
        .map_err(|e| format!("Failed to serialize default policy: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(path)
}

fn normalize_path_key(path: &Path) -> String {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let s = canonical.to_string_lossy().replace('\\', "/");
    #[cfg(target_os = "windows")]
    {
        s.trim_start_matches("//?/").to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        s
    }
}

pub fn is_workspace_trusted(workspace_root: &Path) -> bool {
    let state = load_ide_state();
    is_workspace_trusted_in_list(workspace_root, &state.trusted_workspaces)
}

pub fn is_workspace_trusted_in_list(workspace_root: &Path, trusted_list: &[String]) -> bool {
    let target = normalize_path_key(workspace_root);
    trusted_list
        .iter()
        .any(|entry| normalize_path_key(Path::new(entry)) == target)
}

const BLOCKED_ENV_VARS: &[&str] = &[
    "PATH",
    "PATHEXT",
    "COMSPEC",
    "SHELL",
    "IFS",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "DYLD_FRAMEWORK_PATH",
    "OP_SERVICE_ACCOUNT_TOKEN",
    "OP_SESSION",
    "HOME",
    "USERPROFILE",
    "SYSTEMROOT",
    "WINDIR",
    "APPDATA",
    "LOCALAPPDATA",
    "TMP",
    "TEMP",
    "NODE_OPTIONS",
    "PYTHONPATH",
    "RUBYOPT",
    "PERL5OPT",
    "GIT_SSH_COMMAND",
    "GIT_EXEC_PATH",
];

pub fn validate_env_var_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Environment variable name cannot be empty.".to_string());
    }
    if trimmed != name
        || trimmed.contains('=')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(format!("Invalid environment variable name `{name}`."));
    }
    let upper = trimmed.to_ascii_uppercase();
    if BLOCKED_ENV_VARS.contains(&upper.as_str()) || upper.starts_with("OP_SESSION_") {
        return Err(format!(
            "Enterprise policy blocks overriding protected environment variable `{trimmed}`."
        ));
    }
    Ok(())
}

pub fn validate_op_reference(reference: &str, allowed_vaults: &[String]) -> Result<(), String> {
    let trimmed = reference.trim();
    let Some(rest) = trimmed.strip_prefix("op://") else {
        return Err(format!(
            "Invalid 1Password reference `{trimmed}` (expected `op://<vault>/<item>/<field>`)."
        ));
    };

    if trimmed.contains(['\r', '\n', '\0', ';', '|', '&', '`', '$', '<', '>']) {
        return Err(format!(
            "Enterprise policy rejected unsafe characters in 1Password reference `{trimmed}`."
        ));
    }

    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 3 || parts.iter().any(|p| p.trim().is_empty() || *p == "..") {
        return Err(format!(
            "Invalid 1Password reference `{trimmed}` (expected `op://<vault>/<item>/<field>`)."
        ));
    }

    let vault = parts[0].trim();
    if !allowed_vaults.is_empty()
        && !allowed_vaults
            .iter()
            .any(|v| v.trim().eq_ignore_ascii_case(vault))
    {
        return Err(format!(
            "Enterprise policy blocks 1Password vault `{vault}` (not in `allowed_vaults`)."
        ));
    }

    Ok(())
}

pub fn validate_op_account(account: Option<&str>, allowed_accounts: &[String]) -> Result<(), String> {
    if allowed_accounts.is_empty() {
        return Ok(());
    }
    let Some(acct) = account.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(
            "Enterprise policy requires an explicit 1Password `account` from `allowed_accounts`."
                .to_string(),
        );
    };
    if !allowed_accounts
        .iter()
        .any(|a| a.trim().eq_ignore_ascii_case(acct))
    {
        return Err(format!(
            "Enterprise policy blocks 1Password account `{acct}` (not in `allowed_accounts`)."
        ));
    }
    Ok(())
}

const SENSITIVE_ENV_KEY_MARKERS: &[&str] = &[
    "SECRET",
    "TOKEN",
    "PASSWORD",
    "PASSWD",
    "API_KEY",
    "APIKEY",
    "CREDENTIAL",
    "PRIVATE_KEY",
    "AUTH_URL",
    "CLIENT_SECRET",
];

pub fn looks_like_secret_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("bearer ")
        || trimmed.starts_with("sk-")
        || trimmed.starts_with("AIza")
        || trimmed.starts_with("ghp_")
        || trimmed.starts_with("gho_")
        || trimmed.starts_with("github_pat_")
        || trimmed.starts_with("xoxb-")
        || trimmed.starts_with("xoxp-")
        || trimmed.starts_with("ops_")
    {
        return true;
    }
    redact_sensitive_text(trimmed) != trimmed
}

/// Ensures plaintext `env` maps (e.g. in `addon.json`) never store secrets or tokens.
pub fn validate_non_secret_env_entry(key: &str, value: &str) -> Result<(), String> {
    validate_env_var_name(key)?;
    let upper = key.trim().to_ascii_uppercase();
    if SENSITIVE_ENV_KEY_MARKERS.iter().any(|m| upper.contains(m)) {
        return Err(format!(
            "Enterprise policy forbids `{key}` in plaintext `env`. Move it to `secrets` using an `op://...` 1Password reference."
        ));
    }
    if value.trim().starts_with("op://") {
        return Err(format!(
            "Move `op://` reference `{key}` from `env` to `secrets` so it is resolved via 1Password."
        ));
    }
    if looks_like_secret_value(value) {
        return Err(format!(
            "Enterprise policy rejected `{key}`: value looks like a plaintext secret/token. Store it in 1Password and reference it via `op://...`."
        ));
    }
    Ok(())
}

#[derive(Serialize)]
struct AuditRecord<'a> {
    epoch_secs: u64,
    action: &'a str,
    target: &'a str,
    outcome: &'a str,
    detail: String,
}

pub fn record_audit_event_if_enabled(
    enabled: bool,
    action: &str,
    target: &str,
    outcome: &str,
    detail: &str,
) {
    if !enabled {
        return;
    }
    let Some(path) = user_audit_log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let record = AuditRecord {
        epoch_secs,
        action,
        target,
        outcome,
        detail: redact_sensitive_text(detail),
    };
    if let Ok(line) = serde_json::to_string(&record) {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_dangerous_env_vars_and_allows_normal_ones() {
        assert!(validate_env_var_name("JIRA_API_TOKEN").is_ok());
        assert!(validate_env_var_name("PATH").is_err());
        assert!(validate_env_var_name("LD_PRELOAD").is_err());
        assert!(validate_env_var_name("OP_SERVICE_ACCOUNT_TOKEN").is_err());
        assert!(validate_env_var_name("OP_SESSION_my").is_err());
        assert!(validate_env_var_name("BAD=NAME").is_err());
    }

    #[test]
    fn validates_op_references_and_vault_allowlist() {
        let allowed = vec!["Engineering".to_string(), "Prod".to_string()];
        assert!(validate_op_reference("op://Engineering/Jira/token", &allowed).is_ok());
        assert!(validate_op_reference("op://Personal/Jira/token", &allowed).is_err());
        assert!(validate_op_reference("op://Engineering/../Secret/token", &[]).is_err());
        assert!(validate_op_reference("op://Engineering/Jira/token;rm", &[]).is_err());
        assert!(validate_op_reference("op://Engineering/OnlyTwo", &[]).is_err());
    }

    #[test]
    fn validates_op_account_allowlist() {
        let allowed = vec!["acme.1password.com".to_string()];
        assert!(validate_op_account(Some("acme.1password.com"), &allowed).is_ok());
        assert!(validate_op_account(Some("personal.1password.com"), &allowed).is_err());
        assert!(validate_op_account(None, &allowed).is_err());
    }

    #[test]
    fn checks_workspace_trust_normalization() {
        let dir = std::env::temp_dir();
        let list = vec![dir.to_string_lossy().to_string()];
        assert!(is_workspace_trusted_in_list(&dir, &list));
    }

    #[test]
    fn rejects_plaintext_secrets_in_env_maps() {
        assert!(validate_non_secret_env_entry("MODE", "production").is_ok());
        assert!(validate_non_secret_env_entry("API_TOKEN", "abc123").is_err());
        assert!(validate_non_secret_env_entry("DB_PASSWORD", "hunter2").is_err());
        assert!(validate_non_secret_env_entry("CONFIG_VAL", "sk-proj-1234567890abcdef").is_err());
        assert!(validate_non_secret_env_entry("CONFIG_VAL", "op://Vault/Item/field").is_err());
    }
}
