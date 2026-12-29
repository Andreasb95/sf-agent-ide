# Bille's IDE (`sf-agent-ide`)

An agent-first, native **Salesforce & Polyglot IDE** built in Rust (`eframe`/`egui` + `wgpu` + `ropey`), featuring a Precision Futurism dark-first UI, integrated Salesforce DevTools cockpit, GPU Git Cockpit, and native integration with `billes-harness-adapter`.

## Prerequisites

- **Rust toolchain** (Edition 2024, `cargo`)
- **Sibling harness crate:** `../SF agent harness/crates/billes-harness-adapter` (referenced by `Cargo.toml`)
- **Salesforce CLI (`sf`)** and **Git** in `PATH`
- *(Optional)* Java Runtime for Apex Jorje LSP, Node.js for LWC Jest / Prettier

## Quick Start

```powershell
# Run in release mode (recommended for 120fps wgpu rendering)
cargo run --release

# Or build the standalone binary
cargo build --release
.\target\release\sf-agent-ide.exe
```

You can also pass a workspace path directly:

```powershell
.\target\release\sf-agent-ide.exe "C:\path\to\your\sfdx-project"
```

## Verification

```powershell
cargo check --all-targets
cargo clippy -- -D warnings
cargo test
```

## Key Features

- **Code Editor:** Rope-backed (`ropey`) multi-language editor with Galley caching, Sticky Scroll, `Ctrl+D` multi-occurrence selection, `Alt+Up` structural selection expansion, `Alt+Left`/`Alt+Right` Jump List, Git & Apex Coverage gutters, `Ctrl+K` Inline AI with SF Preflight badge, and `Ctrl+Right` word-by-word ghost accept.
- **Salesforce DevTools Cockpit (14 Tools):** SOQL/SOSL Workbench with AI Query Builder, Org-Schema Cache (`@SObject:`, `@Field:`), Bulk API 2.0 Studio, Anonymous Apex Scratchpad with Prod Guard & Execution Tree Replay, Async Jobs Monitor, Org Compare, 2D Field & PermSet Matrix, Apex/LWC Generators, Platform Events, and 4-step Deploy Wizard.
- **GPU Git Cockpit:** `egui::Painter` commit graph, Branch Delta → Salesforce Deploy, Worktrees & Reflog Time Machine, File History, AI Commit Msg, and 3-way Merge Conflict Resolver.
- **Agent Chat & SDD Harness:** Bubble-free anchor-card UI, collapsible `Activity Rail`, Salesforce code-block action bar (`Run SOQL`, `Scratchpad`, `Run` in PTY), `Fork`, `/compact`, prompt queue, and Environment Doctor (`Settings → Run Environment Doctor`).
