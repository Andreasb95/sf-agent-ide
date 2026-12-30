# Addons, CLI Flags & Keyboard Shortcuts

## CLI Startup Options

`billes-ide` accepts an optional workspace path and startup flags:

```powershell
# Open a specific workspace
.\target\release\billes-ide.exe "C:\path\to\your\sfdx-project"

# Launch directly into the animated Software Factory demo
.\target\release\billes-ide.exe --demo-factory

# Open the Addons panel on startup
.\target\release\billes-ide.exe --open-addons

# Open the built-in Jira Stories panel on startup
.\target\release\billes-ide.exe --open-jira
```

If no workspace path is provided, `billes-ide` reopens the last saved workspace if it exists, or falls back to the current working directory.

## Modular Addons

Bille's IDE discovers addons from two locations:

1. **Built-in Addons (`src/addons/*`):**
   - **Jira CLI (`jira-cli`):** Integrates Jira user stories directly into the IDE and optionally bridges them into the Software Factory (`jira-cli.factory-bridge`). Launchable via `--open-jira` or the Addons panel.
2. **Folder-Dropped Manifest Addons:**
   - Workspace addons: `<workspace>/addons/<name>/addon.json` (when `allow_workspace_addons` is enabled in `~/.billes-ide/policy.json`).
   - User-global addons: `~/.billes-ide/addons/<name>/addon.json`.

### `addon.json` Manifest Schema

```json
{
  "id": "my-custom-addon",
  "name": "My Custom Addon",
  "category": "Custom Add-on",
  "description": "Runs a custom workflow script with injected secrets.",
  "requires_cli": "node",
  "command": "node index.js",
  "settings": [
    {
      "key": "my-custom-addon.verbose",
      "label": "Verbose output",
      "default_enabled": false
    }
  ],
  "env": {
    "LOG_LEVEL": "info"
  },
  "secrets": {
    "API_KEY": "op://Engineering/MyService/api_key"
  }
}
```

## Global Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Open Command Palette |
| `Ctrl+S` | Save active editor file |
| `Ctrl+B` | Toggle Left Dock |
| `Ctrl+J` | Toggle Bottom Dock |
| `Ctrl+M` | Inject mock harness sequence into Command Center (for testing/demo) |
| `Alt+1` | Open **Swarm Command** panel (Left Dock) |
| `Alt+2` | Open **Human Gate Studio** panel (Center) |
| `Alt+3` | Open **Quarantine Inspector** panel (Center) |
| `Alt+4` | Open **Self-Healing Queue** panel (Right Dock) |
| `Alt+5` | Open **Evals** panel (Center) |
| `Alt+6` | Open **Software Factory** panel (Center) |
| `Alt+7` | Open **Config & Sandbox** panel (Center) |
| `Ctrl+Shift+Enter` | Approve current Human Gate |
| `Ctrl+Shift+Backspace` | Abort all running harness tasks (`HarnessCommand::AbortAll`) |

### Editor Shortcuts

- `Ctrl+D` — Select next occurrence (multi-cursor)
- `Alt+Up` — Structural selection expansion
- `Alt+Left` / `Alt+Right` — Navigate Jump List back / forward
- `Ctrl+K` — Inline AI prompt / Command Palette
