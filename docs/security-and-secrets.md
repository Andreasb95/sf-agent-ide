# Security, Secrets & Enterprise Policy

Bille's IDE separates **user-level security policy** from **workspace configuration** so untrusted repositories cannot weaken guardrails or exfiltrate secrets.

## Enterprise Policy (`~/.billes-ide/policy.json`)

The enterprise policy file is **only** loaded from the user's home directory (`%USERPROFILE%\.billes-ide\policy.json` on Windows, `~/.billes-ide/policy.json` on macOS/Linux) — never from the workspace repository.

### Schema & Defaults

```json
{
  "require_workspace_trust_for_secrets": true,
  "require_workspace_trust_for_addons": true,
  "allow_workspace_secrets_config": true,
  "allow_workspace_addons": true,
  "allow_dotenv": true,
  "allowed_vaults": [],
  "allowed_accounts": [],
  "secret_cache_ttl_seconds": 300,
  "audit_logging": true
}
```

| Field | Default | Description |
| --- | --- | --- |
| `require_workspace_trust_for_secrets` | `true` | Require explicit workspace trust before resolving workspace secrets or `.env` files. |
| `require_workspace_trust_for_addons` | `true` | Require explicit workspace trust before running workspace-defined addons. |
| `allow_workspace_secrets_config` | `true` | Allow loading `<workspace>/.billes-ide/secrets.json`. |
| `allow_workspace_addons` | `true` | Allow discovering addons from `<workspace>/addons/`. |
| `allow_dotenv` | `true` | Allow loading `.env` / `.env.local` in trusted workspaces. |
| `allowed_vaults` | `[]` | Optional allowlist of 1Password vault names (`[]` = all vaults allowed). |
| `allowed_accounts` | `[]` | Optional allowlist of 1Password account shorthands/IDs (`[]` = all accounts allowed). |
| `secret_cache_ttl_seconds` | `300` | In-memory TTL for resolved 1Password secrets. |
| `audit_logging` | `true` | Append security & secret-resolution events to `~/.billes-ide/audit.jsonl`. |

## Secrets Configuration (`secrets.json`)

Secrets can be configured at the user level (`~/.billes-ide/secrets.json`) and, when permitted by policy and workspace trust, at the workspace level (`<workspace>/.billes-ide/secrets.json`).

### Features

- **1Password CLI (`op://`) Integration:** Bind `op://Vault/Item/Field` references globally (`env`), per-addon (`addons.<id>`), or per-script (`scripts.<name>`).
- **Local `.env` / `.env.local` Support:** Loaded in trusted workspaces when `allow_dotenv` is enabled.
- **Blocked Environment Variables:** Critical system/loader variables (e.g., `PATH`, `LD_PRELOAD`, `DYLD_INSERT_LIBRARIES`, `NODE_OPTIONS`, `PYTHONPATH`, `GIT_SSH_COMMAND`, `OP_SERVICE_ACCOUNT_TOKEN`, `HOME`, `USERPROFILE`) are blocked from override.
- **Secret Leak Prevention & Redaction:** Non-secret env entries are checked for accidental literal secret patterns, and resolved secret values are redacted from command output and audit logs.

### Example `secrets.json`

```json
{
  "onepassword": {
    "enabled": true,
    "account": "my-team.1password.com",
    "cli_path": null
  },
  "env_files": [".env", ".env.local"],
  "env": {
    "JIRA_API_TOKEN": "op://Engineering/Jira/token"
  },
  "addons": {
    "jira-cli": {
      "JIRA_URL": {
        "source": "1password",
        "reference": "op://Engineering/Jira/url",
        "optional": false
      }
    }
  },
  "scripts": {
    "deploy.ps1": {
      "SF_AUTH_URL": "op://Salesforce/Sandbox/sfdx_auth_url"
    }
  }
}
```

## Audit Log (`~/.billes-ide/audit.jsonl`)

When `audit_logging` is `true`, security-sensitive operations (secret resolution, addon execution, trust decisions) are appended as JSON Lines to `~/.billes-ide/audit.jsonl` with sensitive values automatically redacted.
