# Architecture & Module Reference

Bille's IDE (`billes-ide`) is a native Rust desktop application built on **GPUI** (`gpui-kit` with `gpui-fast`) and integrated with `billes-harness-adapter` for AI agent orchestration.

## High-Level Architecture

```text
+-------------------------------------------------------------------+
|  gpui_app (GPUI DockArea, TitleBar, Mission Control HUD, Modals)  |
+------------------+------------------------+-----------------------+
|  Code Editor     |  Salesforce & Git      |  AI Command Center    |
|  - editor.rs     |  - sf_devtools.rs      |  - factory_panel.rs   |
|  - lsp_dap.rs    |  - sf_api.rs           |  - swarm_command_*    |
|  - apex_syntax   |  - sf_schema_cache.rs  |  - human_gate_panel   |
|  - lwc_validator |  - deploy_workflow.rs  |  - quarantine_panel   |
|  - code_index.rs |  - git_cockpit.rs      |  - self_healing_panel |
|  - search.rs     |  - sf_org_compare.rs   |  - evals_panel.rs     |
+------------------+------------------------+-----------------------+
|  Platform & Security Layer                                        |
|  - security.rs (EnterprisePolicy, Workspace Trust, audit.jsonl)   |
|  - secrets.rs (1Password op://, .env/.env.local, AES-GCM)         |
|  - addons/ (Built-in Jira CLI + folder-dropped addon.json)        |
|  - env_doctor.rs · updater.rs · terminal.rs (portable-pty)        |
+-------------------------------------------------------------------+
|  harness_bridge & command_center/sidecar.rs                       |
|  - Connects to billes-agent-harness via billes-harness-adapter    |
+-------------------------------------------------------------------+
```

## Source Directory Map

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Entry point, CLI flag parsing, panic crash-report hook (`~/.billes-ide/crashes/crash-<ts>.log`). |
| `src/gpui_app/` | GPUI window bootstrap, `DockArea` layout, `devtools_panels.rs`, `workspace_panels.rs`, and theme bridge. |
| `src/editor.rs` | Rope-backed (`ropey`) multi-cursor code editor, `syntect` highlighting, gutters, and inline AI. |
| `src/lsp_dap.rs` | Language Server Protocol (Apex Jorje, etc.) and Debug Adapter Protocol integration. |
| `src/apex_syntax.rs`, `src/lwc_validator.rs` | Apex syntax support and Lightning Web Component validation. |
| `src/code_index.rs`, `src/search.rs` | Workspace symbol indexing and fast ripgrep-style file/text search. |
| `src/sf_devtools.rs`, `src/sf_api.rs` | Salesforce DevTools cockpit, REST/Tooling API client, and org management. |
| `src/sf_schema_cache.rs` | Live `OrgSchemaCache` for `@SObject:` and `@Field:` autocomplete in SOQL Workbench & Editor. |
| `src/sf_bulk_api.rs`, `src/sf_async_monitor.rs` | Bulk API 2.0 Studio and Async Apex Jobs Monitor. |
| `src/sf_debug_center.rs`, `src/sf_explorers.rs` | Anonymous Apex Scratchpad with Prod Guard, Debug Logs, and Metadata Explorers. |
| `src/sf_generators.rs`, `src/sf_lwc_apex.rs` | Apex & LWC code generators. |
| `src/sf_org_compare.rs`, `src/sf_semantic_diff.rs` | Org Compare and semantic metadata diffing. |
| `src/sf_perm_builder.rs` | 2D Field & Permission Set Matrix builder. |
| `src/deploy_workflow.rs`, `src/sf_deploy_list.rs` | 4-step Salesforce Deploy Wizard and deployment history. |
| `src/git_cockpit.rs` | Commit graph, branch delta deploys, worktrees, reflog time machine, and 3-way conflict resolver. |
| `src/command_center/` | AI Command Center panels (`FactoryPanel`, `SwarmCommandPanel`, `HumanGateStudioPanel`, `QuarantineInspectorPanel`, `SelfHealingQueuePanel`, `EvalsPanel`, `ConfigSandboxPanel`, `EventStreamPanel`, `MissionControlHUD`), `SidecarManager`, `HarnessStore`, and `harness_updater.rs`. |
| `src/agent/` | Agent chat runtime, session persistence, tools, and workspace UI. |
| `src/harness_bridge/` | Native bridge to `billes-agent-harness`, `sf` CLI wrapper, Git helpers, test runner, and contract tests. |
| `src/addons/` | Modular Addons panel (`AddonsPanel`), built-in `jira` CLI integration, and custom `addon.json` discovery. |
| `src/security.rs`, `src/secrets.rs` | Enterprise policy enforcement, workspace trust, 1Password & `.env` secret resolution, audit logging. |
| `src/env_doctor.rs`, `src/updater.rs` | Environment Doctor diagnostics and GitHub Release self-updater for `billes-ide`. |
| `src/terminal.rs`, `src/test_suite.rs` | `portable-pty` embedded terminal and multi-framework Test Runner. |
| `src/platform.rs`, `src/project_templates.rs`, `src/workspace.rs` | OS helpers, project scaffolding templates, and workspace state. |

## Crash Diagnostics

`src/main.rs` installs a panic hook that writes crash reports to:

- **Windows:** `%USERPROFILE%\.billes-ide\crashes\crash-<unix-timestamp>.log`
- **macOS / Linux:** `~/.billes-ide/crashes/crash-<unix-timestamp>.log`

Each report records the timestamp, source file/line/column, and panic message.
