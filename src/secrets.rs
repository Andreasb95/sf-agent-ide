use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::env_doctor::redact_sensitive_text;
use crate::security::{
    EnterprisePolicy, is_workspace_trusted, load_enterprise_policy,
    record_audit_event_if_enabled, validate_env_var_name, validate_non_secret_env_entry,
    validate_op_account, validate_op_reference,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnePasswordSettings {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub cli_path: Option<String>,
}

impl Default for OnePasswordSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            account: None,
            cli_path: None,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SecretBinding {
    Reference(String),
    Detailed {
        #[serde(default)]
        source: Option<String>,
        reference: String,
        #[serde(default)]
        account: Option<String>,
        #[serde(default)]
        optional: Option<bool>,
    },
}

impl SecretBinding {
    pub fn reference(&self) -> &str {
        match self {
            SecretBinding::Reference(r) => r.as_str(),
            SecretBinding::Detailed { reference, .. } => reference.as_str(),
        }
    }

    pub fn account(&self) -> Option<&str> {
        match self {
            SecretBinding::Reference(_) => None,
            SecretBinding::Detailed { account, .. } => account.as_deref(),
        }
    }

    pub fn source(&self) -> &str {
        match self {
            SecretBinding::Reference(_) => "1password",
            SecretBinding::Detailed { source, .. } => source.as_deref().unwrap_or("1password"),
        }
    }

    pub fn is_optional(&self) -> bool {
        match self {
            SecretBinding::Reference(_) => false,
            SecretBinding::Detailed { optional, .. } => optional.unwrap_or(false),
        }
    }

    pub fn is_op_reference(&self) -> bool {
        self.reference().trim().starts_with("op://")
    }
}

fn default_env_files() -> Vec<String> {
    vec![".env".to_string(), ".env.local".to_string()]
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretsConfig {
    #[serde(default)]
    pub onepassword: OnePasswordSettings,
    /// Local dotenv files loaded in trusted workspaces (never logged or committed).
    #[serde(default = "default_env_files")]
    pub env_files: Vec<String>,
    /// Global environment variable bindings injected into scripts and addons.
    #[serde(default)]
    pub env: HashMap<String, SecretBinding>,
    /// Per-addon secret bindings keyed by addon ID (e.g. "jira-cli", "my-linter").
    #[serde(default)]
    pub addons: HashMap<String, HashMap<String, SecretBinding>>,
    /// Per-script secret bindings keyed by script name or command substring (e.g. "deploy.ps1").
    #[serde(default)]
    pub scripts: HashMap<String, HashMap<String, SecretBinding>>,
}

impl Default for SecretsConfig {
    fn default() -> Self {
        Self {
            onepassword: OnePasswordSettings::default(),
            env_files: default_env_files(),
            env: HashMap::new(),
            addons: HashMap::new(),
            scripts: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpCliStatus {
    pub installed: bool,
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub detail: String,
}

#[derive(Clone, Debug)]
struct CachedSecret {
    value: String,
    expires_at: Instant,
}

static SECRET_CACHE: OnceLock<Mutex<HashMap<(Option<String>, String), CachedSecret>>> =
    OnceLock::new();

fn secret_cache() -> &'static Mutex<HashMap<(Option<String>, String), CachedSecret>> {
    SECRET_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn clear_secret_cache() {
    if let Ok(mut guard) = secret_cache().lock() {
        guard.clear();
    }
}

pub fn user_secrets_config_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".billes-ide").join("secrets.json"))
}

pub fn workspace_secrets_config_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(".billes-ide").join("secrets.json")
}

pub fn ensure_workspace_secrets_config(workspace_root: &Path) -> Result<PathBuf, String> {
    let path = workspace_secrets_config_path(workspace_root);
    if path.is_file() {
        return Ok(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let template = r#"{
  "onepassword": {
    "enabled": true,
    "account": null,
    "cli_path": null
  },
  "env": {
    "EXAMPLE_TOKEN": {
      "source": "1password",
      "reference": "op://Vault/Item/credential",
      "optional": true
    }
  },
  "addons": {
    "jira-cli": {
      "JIRA_API_TOKEN": {
        "source": "1password",
        "reference": "op://Work/Jira/api_token",
        "optional": true
      }
    }
  },
  "scripts": {
    "deploy": {
      "DEPLOY_TOKEN": {
        "source": "1password",
        "reference": "op://Work/Deploy/token",
        "optional": true
      }
    }
  }
}
"#;
    fs::write(&path, template).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(path)
}

fn load_single_config(path: &Path) -> Option<SecretsConfig> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<SecretsConfig>(&raw).ok()
}

fn merge_binding_maps(
    base: &mut HashMap<String, SecretBinding>,
    overlay: HashMap<String, SecretBinding>,
) {
    for (k, v) in overlay {
        base.insert(k, v);
    }
}

/// Loads `~/.billes-ide/secrets.json` (if present) and, when `trusted` and
/// `policy.allow_workspace_secrets_config` allow it, merges `<workspace>/.billes-ide/secrets.json`
/// on top. Workspace config can never override `onepassword.cli_path`.
pub fn load_secrets_config_with_policy(
    workspace_root: &Path,
    trusted: bool,
    policy: &EnterprisePolicy,
) -> SecretsConfig {
    let mut merged = user_secrets_config_path()
        .as_deref()
        .and_then(load_single_config)
        .unwrap_or_default();

    let allow_ws = policy.allow_workspace_secrets_config
        && (!policy.require_workspace_trust_for_secrets || trusted);
    if !allow_ws {
        return merged;
    }

    let ws_path = workspace_secrets_config_path(workspace_root);
    if let Some(ws_cfg) = load_single_config(&ws_path) {
        if !ws_cfg.onepassword.enabled {
            merged.onepassword.enabled = false;
        }
        if ws_cfg.onepassword.account.is_some() {
            merged.onepassword.account = ws_cfg.onepassword.account;
        }
        if !ws_cfg.env_files.is_empty() {
            merged.env_files = ws_cfg.env_files;
        }
        // Security: never allow a workspace repository to override `cli_path`.
        merge_binding_maps(&mut merged.env, ws_cfg.env);
        for (addon_id, map) in ws_cfg.addons {
            let entry = merged.addons.entry(addon_id).or_default();
            merge_binding_maps(entry, map);
        }
        for (script_key, map) in ws_cfg.scripts {
            let entry = merged.scripts.entry(script_key).or_default();
            merge_binding_maps(entry, map);
        }
    }

    merged
}

pub fn load_secrets_config(workspace_root: &Path) -> SecretsConfig {
    let policy = load_enterprise_policy();
    let trusted = is_workspace_trusted(workspace_root);
    load_secrets_config_with_policy(workspace_root, trusted, &policy)
}

fn configure_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

pub fn resolve_op_program(configured_path: Option<&str>) -> Option<PathBuf> {
    if let Some(custom) = configured_path.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                for name in ["op.exe", "op.cmd", "op.bat"] {
                    let cand = dir.join(name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        let mut fallbacks = vec![
            PathBuf::from(r"C:\Program Files\1Password CLI\op.exe"),
            PathBuf::from(r"C:\ProgramData\chocolatey\bin\op.exe"),
        ];
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let p = PathBuf::from(profile);
            fallbacks.push(p.join("scoop").join("shims").join("op.exe"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let l = PathBuf::from(local);
            fallbacks.push(l.join("Microsoft").join("WinGet").join("Links").join("op.exe"));
            fallbacks.push(l.join("Programs").join("1Password CLI").join("op.exe"));
        }
        fallbacks.into_iter().find(|p| p.is_file())
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let cand = dir.join("op");
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
        for cand in ["/usr/local/bin/op", "/opt/homebrew/bin/op", "/usr/bin/op"] {
            let p = PathBuf::from(cand);
            if p.is_file() {
                return Some(p);
            }
        }
        None
    }
}

pub fn detect_op_cli(configured_path: Option<&str>) -> OpCliStatus {
    let Some(program) = resolve_op_program(configured_path) else {
        return OpCliStatus {
            installed: false,
            binary_path: None,
            version: None,
            detail: "1Password CLI (`op`) not found in PATH. Install 1Password CLI to resolve `op://` secrets.".to_string(),
        };
    };

    let path_str = program.to_string_lossy().to_string();
    let mut cmd = Command::new(&program);
    cmd.arg("--version");
    configure_command(&mut cmd);

    match cmd.output() {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if out.status.success() {
                let ver = stdout
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim().to_string())
                    .unwrap_or_else(|| "detected".to_string());
                OpCliStatus {
                    installed: true,
                    binary_path: Some(path_str),
                    version: Some(ver.clone()),
                    detail: format!("1Password CLI ready (v{ver})"),
                }
            } else {
                let msg = if !stderr.is_empty() { stderr } else { stdout };
                OpCliStatus {
                    installed: true,
                    binary_path: Some(path_str),
                    version: None,
                    detail: if msg.is_empty() {
                        "1Password CLI found".to_string()
                    } else {
                        msg
                    },
                }
            }
        }
        Err(err) => OpCliStatus {
            installed: false,
            binary_path: Some(path_str),
            version: None,
            detail: format!("Failed to execute 1Password CLI: {err}"),
        },
    }
}

fn resolve_op_reference(
    program: &Path,
    reference: &str,
    account: Option<&str>,
    policy: &EnterprisePolicy,
) -> Result<String, String> {
    let trimmed_ref = reference.trim();
    validate_op_reference(trimmed_ref, &policy.allowed_vaults)?;
    validate_op_account(account, &policy.allowed_accounts)?;

    let acct_key = account
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let cache_key = (acct_key.clone(), trimmed_ref.to_string());

    if policy.secret_cache_ttl_seconds > 0 {
        if let Ok(mut guard) = secret_cache().lock() {
            if let Some(cached) = guard.get(&cache_key) {
                if Instant::now() < cached.expires_at {
                    return Ok(cached.value.clone());
                }
            }
            guard.remove(&cache_key);
        }
    }

    let mut cmd = Command::new(program);
    cmd.arg("read").arg(trimmed_ref).arg("--no-newline");
    if let Some(acct) = &acct_key {
        cmd.arg("--account").arg(acct);
    }
    configure_command(&mut cmd);

    let out = cmd
        .output()
        .map_err(|e| format!("Failed to run `op read` for `{trimmed_ref}`: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let msg = if err.is_empty() {
            format!("`op read` exited with status {}", out.status)
        } else {
            err
        };
        record_audit_event_if_enabled(
            policy.audit_logging,
            "secret_resolve",
            trimmed_ref,
            "error",
            &msg,
        );
        return Err(format!("1Password failed for `{trimmed_ref}`: {msg}"));
    }

    let value = String::from_utf8_lossy(&out.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_string();

    if policy.secret_cache_ttl_seconds > 0 {
        if let Ok(mut guard) = secret_cache().lock() {
            guard.insert(
                cache_key,
                CachedSecret {
                    value: value.clone(),
                    expires_at: Instant::now()
                        + Duration::from_secs(policy.secret_cache_ttl_seconds),
                },
            );
        }
    }

    record_audit_event_if_enabled(
        policy.audit_logging,
        "secret_resolve",
        trimmed_ref,
        "allowed",
        "resolved via 1Password CLI",
    );
    Ok(value)
}

pub fn resolve_bindings(
    bindings: &HashMap<String, SecretBinding>,
    settings: &OnePasswordSettings,
) -> Result<HashMap<String, String>, String> {
    resolve_bindings_with_policy(bindings, settings, &EnterprisePolicy::default())
}

pub fn resolve_bindings_with_policy(
    bindings: &HashMap<String, SecretBinding>,
    settings: &OnePasswordSettings,
    policy: &EnterprisePolicy,
) -> Result<HashMap<String, String>, String> {
    let mut resolved = HashMap::new();
    if bindings.is_empty() {
        return Ok(resolved);
    }

    let needs_op = bindings.values().any(|b| b.is_op_reference());
    if needs_op && !settings.enabled {
        let has_required = bindings
            .values()
            .any(|b| b.is_op_reference() && !b.is_optional());
        if has_required {
            return Err("1Password secret resolution is disabled in secrets.json (`onepassword.enabled = false`).".to_string());
        }
    }

    let op_program = if needs_op && settings.enabled {
        resolve_op_program(settings.cli_path.as_deref())
    } else {
        None
    };

    for (env_name, binding) in bindings {
        if let Err(err) = validate_env_var_name(env_name) {
            record_audit_event_if_enabled(
                policy.audit_logging,
                "policy_block",
                env_name,
                "denied",
                &err,
            );
            return Err(err);
        }

        if !binding.is_op_reference() {
            let msg = format!(
                "Plaintext secrets are forbidden for `{env_name}`. Use a 1Password `op://...` reference."
            );
            record_audit_event_if_enabled(
                policy.audit_logging,
                "policy_block",
                env_name,
                "denied",
                &msg,
            );
            return Err(msg);
        }
        if !settings.enabled {
            continue;
        }

        if !binding.source().eq_ignore_ascii_case("1password") {
            let msg = format!(
                "Unsupported secret source `{}` for `{env_name}` (only `1password` is supported).",
                binding.source()
            );
            if binding.is_optional() {
                continue;
            }
            return Err(msg);
        }

        let Some(program) = op_program.as_deref() else {
            if binding.is_optional() {
                continue;
            }
            return Err(format!(
                "1Password CLI (`op`) not found while resolving `{env_name}` ({}).",
                binding.reference()
            ));
        };

        let account = binding.account().or(settings.account.as_deref());
        match resolve_op_reference(program, binding.reference(), account, policy) {
            Ok(val) => {
                resolved.insert(env_name.clone(), val);
            }
            Err(err) => {
                if !binding.is_optional() {
                    return Err(err);
                }
            }
        }
    }

    Ok(resolved)
}

/// Parses a local `.env` file (`KEY=VALUE` lines), validating variable names against
/// protected OS variables and never logging values.
pub fn parse_dotenv_str(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed
            .strip_prefix("export ")
            .map(str::trim)
            .unwrap_or(trimmed);
        let Some((raw_k, raw_v)) = body.split_once('=') else {
            continue;
        };
        let key = raw_k.trim();
        if validate_env_var_name(key).is_err() {
            continue;
        }
        let mut val = raw_v.trim().to_string();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = val[1..val.len() - 1].to_string();
        }
        map.insert(key.to_string(), val);
    }
    map
}

pub fn load_workspace_dotenv(
    workspace_root: &Path,
    env_files: &[String],
    trusted: bool,
    policy: &EnterprisePolicy,
) -> HashMap<String, String> {
    let mut merged = HashMap::new();
    if !trusted || !policy.allow_dotenv {
        return merged;
    }
    for rel in env_files {
        let rel_trimmed = rel.trim();
        if rel_trimmed.is_empty() || rel_trimmed.contains("..") {
            continue;
        }
        let cand = workspace_root.join(rel_trimmed);
        if !cand.is_file() {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&cand) {
            for (k, v) in parse_dotenv_str(&raw) {
                merged.insert(k, v);
            }
        }
    }
    merged
}

pub fn dotenv_status(workspace_root: &Path, env_files: &[String]) -> (usize, bool) {
    let existing = env_files
        .iter()
        .filter(|rel| {
            let r = rel.trim();
            !r.is_empty() && !r.contains("..") && workspace_root.join(r).is_file()
        })
        .count();
    let gitignored = fs::read_to_string(workspace_root.join(".gitignore"))
        .map(|gi| {
            gi.lines().any(|l| {
                let t = l.trim();
                !t.starts_with('#') && (t == ".env" || t == ".env*" || t == "*.env" || t == ".env.*")
            })
        })
        .unwrap_or(false);
    (existing, gitignored)
}

/// Resolves global `env` + `addons[addon_id]` + manifest `secrets` (manifest `env` as base,
/// plus local `.env` files in trusted workspaces).
pub fn resolve_addon_env(
    workspace_root: &Path,
    addon_id: &str,
    manifest_env: &HashMap<String, String>,
    manifest_secrets: &HashMap<String, SecretBinding>,
) -> Result<HashMap<String, String>, String> {
    let policy = load_enterprise_policy();
    let trusted = is_workspace_trusted(workspace_root);
    let config = load_secrets_config_with_policy(workspace_root, trusted, &policy);
    let dotenv_vars = load_workspace_dotenv(workspace_root, &config.env_files, trusted, &policy);

    let mut resolved_plain_env = HashMap::new();
    for (k, v) in manifest_env {
        if let Err(err) = validate_non_secret_env_entry(k, v) {
            record_audit_event_if_enabled(
                policy.audit_logging,
                "policy_block",
                k,
                "denied",
                &err,
            );
            return Err(err);
        }
        resolved_plain_env.insert(k.clone(), v.clone());
    }
    let mut bindings = config.env;
    for (k, v) in manifest_secrets {
        bindings.insert(k.clone(), v.clone());
    }
    if let Some(addon_overrides) = config.addons.get(addon_id) {
        for (k, v) in addon_overrides {
            bindings.insert(k.clone(), v.clone());
        }
    }
    let mut resolved = resolve_bindings_with_policy(&bindings, &config.onepassword, &policy)?;
    for (k, v) in dotenv_vars {
        resolved.entry(k).or_insert(v);
    }
    for (k, v) in resolved_plain_env {
        resolved.entry(k).or_insert(v);
    }
    Ok(resolved)
}

/// Resolves global `env` + any `scripts[key]` whose key appears in `command_line` (case-insensitive),
/// plus local `.env` files in trusted workspaces.
pub fn resolve_script_env(
    workspace_root: &Path,
    command_line: &str,
) -> Result<HashMap<String, String>, String> {
    let policy = load_enterprise_policy();
    let trusted = is_workspace_trusted(workspace_root);
    let config = load_secrets_config_with_policy(workspace_root, trusted, &policy);
    let dotenv_vars = load_workspace_dotenv(workspace_root, &config.env_files, trusted, &policy);

    let mut bindings = config.env;
    let lower_cmd = command_line.to_lowercase();
    let mut matching_keys: Vec<&String> = config
        .scripts
        .keys()
        .filter(|key| {
            let k = key.trim();
            !k.is_empty() && lower_cmd.contains(&k.to_lowercase())
        })
        .collect();
    matching_keys.sort();
    for key in matching_keys {
        if let Some(map) = config.scripts.get(key) {
            for (env_k, binding) in map {
                bindings.insert(env_k.clone(), binding.clone());
            }
        }
    }
    let mut resolved = resolve_bindings_with_policy(&bindings, &config.onepassword, &policy)?;
    for (k, v) in dotenv_vars {
        resolved.entry(k).or_insert(v);
    }
    if !resolved.is_empty() {
        record_audit_event_if_enabled(
            policy.audit_logging,
            "script_env_inject",
            command_line,
            "allowed",
            &format!("injected {} env var(s)", resolved.len()),
        );
    }
    Ok(resolved)
}

/// Replaces any resolved secret values (len >= 4) and common token patterns with redacted markers.
pub fn redact_resolved_secrets(text: &str, resolved: &HashMap<String, String>) -> String {
    let mut out = redact_sensitive_text(text);
    for val in resolved.values() {
        if val.len() >= 4 && out.contains(val.as_str()) {
            out = out.replace(val.as_str(), "[REDACTED_SECRET]");
        }
    }
    out
}

/// Counts total `op://` bindings across `env`, `addons`, and `scripts` in `SecretsConfig`.
pub fn count_op_bindings(config: &SecretsConfig) -> usize {
    let env_count = config.env.values().filter(|b| b.is_op_reference()).count();
    let addon_count: usize = config
        .addons
        .values()
        .flat_map(|m| m.values())
        .filter(|b| b.is_op_reference())
        .count();
    let script_count: usize = config
        .scripts
        .values()
        .flat_map(|m| m.values())
        .filter(|b| b.is_op_reference())
        .count();
    env_count + addon_count + script_count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_shorthand_and_detailed_secret_bindings() {
        let raw = r#"{
            "onepassword": { "enabled": true, "account": "acme.1password.com" },
            "env": {
                "NPM_TOKEN": "op://Dev/npm/token",
                "PLAIN_VAR": "hello"
            },
            "addons": {
                "jira-cli": {
                    "JIRA_API_TOKEN": {
                        "source": "1password",
                        "reference": "op://Work/Jira/token",
                        "account": "work.1password.com",
                        "optional": true
                    }
                }
            },
            "scripts": {
                "deploy.ps1": {
                    "SF_AUTH": "op://Prod/SF/auth_url"
                }
            }
        }"#;

        let cfg: SecretsConfig = serde_json::from_str(raw).unwrap();
        assert!(cfg.onepassword.enabled);
        assert_eq!(cfg.onepassword.account.as_deref(), Some("acme.1password.com"));
        assert_eq!(cfg.env["NPM_TOKEN"].reference(), "op://Dev/npm/token");
        assert!(cfg.env["NPM_TOKEN"].is_op_reference());
        assert!(!cfg.env["PLAIN_VAR"].is_op_reference());
        assert_eq!(
            cfg.addons["jira-cli"]["JIRA_API_TOKEN"].account(),
            Some("work.1password.com")
        );
        assert!(cfg.addons["jira-cli"]["JIRA_API_TOKEN"].is_optional());
        assert_eq!(count_op_bindings(&cfg), 3);
    }

    #[test]
    fn rejects_plaintext_secrets_and_skips_optional_when_disabled() {
        let mut plaintext_bindings = HashMap::new();
        plaintext_bindings.insert(
            "PLAIN".to_string(),
            SecretBinding::Reference("plain-value".to_string()),
        );
        let settings = OnePasswordSettings {
            enabled: true,
            account: None,
            cli_path: None,
        };
        assert!(resolve_bindings(&plaintext_bindings, &settings).is_err());

        let mut optional_op = HashMap::new();
        optional_op.insert(
            "OPT_OP".to_string(),
            SecretBinding::Detailed {
                source: Some("1password".to_string()),
                reference: "op://Vault/Item/field".to_string(),
                account: None,
                optional: Some(true),
            },
        );
        let disabled = OnePasswordSettings {
            enabled: false,
            account: None,
            cli_path: None,
        };
        let resolved = resolve_bindings(&optional_op, &disabled).unwrap();
        assert!(!resolved.contains_key("OPT_OP"));
    }

    #[test]
    fn loads_workspace_secrets_only_when_trusted_and_redacts_output() {
        let ws = temp_dir("billes-secrets-test");
        let cfg_path = ensure_workspace_secrets_config(&ws).unwrap();
        assert!(cfg_path.is_file());

        let policy = EnterprisePolicy::default();
        let untrusted = load_secrets_config_with_policy(&ws, false, &policy);
        assert!(untrusted.env.is_empty() || !untrusted.env.contains_key("EXAMPLE_TOKEN"));

        let trusted = load_secrets_config_with_policy(&ws, true, &policy);
        assert!(trusted.onepassword.enabled);
        assert!(trusted.addons.contains_key("jira-cli"));

        let mut resolved = HashMap::new();
        resolved.insert("API_KEY".to_string(), "super-secret-token-123".to_string());
        let redacted = redact_resolved_secrets("Authorization: super-secret-token-123 ok", &resolved);
        assert_eq!(redacted, "Authorization: [REDACTED_SECRET] ok");

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn parses_and_loads_trusted_dotenv_and_checks_gitignore() {
        let ws = temp_dir("billes-dotenv-test");
        fs::write(
            ws.join(".env"),
            "# comment\nAPI_KEY=\"my-local-secret-999\"\nexport MODE='dev'\nPATH=/evil\n",
        )
        .unwrap();
        fs::write(ws.join(".gitignore"), "target/\n.env\n").unwrap();

        let policy = EnterprisePolicy::default();
        let files = vec![".env".to_string()];
        assert!(load_workspace_dotenv(&ws, &files, false, &policy).is_empty());

        let loaded = load_workspace_dotenv(&ws, &files, true, &policy);
        assert_eq!(
            loaded.get("API_KEY").map(String::as_str),
            Some("my-local-secret-999")
        );
        assert_eq!(loaded.get("MODE").map(String::as_str), Some("dev"));
        assert!(!loaded.contains_key("PATH"));

        let (count, gitignored) = dotenv_status(&ws, &files);
        assert_eq!(count, 1);
        assert!(gitignored);

        let _ = fs::remove_dir_all(&ws);
    }
}
