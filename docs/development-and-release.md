# Development, CI/CD & Release Guide

## Prerequisites

- **Rust toolchain** (Edition 2024, `cargo`, `clippy`, `rustfmt`)
- **Sibling harness crate:** `../SF agent harness/crates/billes-harness-adapter` (referenced by `Cargo.toml`)
- **Salesforce CLI (`sf`)** and **Git** in `PATH`
- *(Optional)* Java Runtime (for Apex Jorje LSP), Node.js (for LWC Jest / Prettier), 1Password CLI (`op`)

## Build & Verification

Run all verification checks in Windows PowerShell:

```powershell
cargo fmt --all -- --check
cargo check --all-targets
cargo clippy --all-targets -- -D warnings
cargo test
```

Build and run in release mode (recommended for GPU-accelerated GPUI rendering):

```powershell
cargo run --release
```

## CI/CD Workflows

Configured in `.github/workflows/`:

- **[ci.yml](../.github/workflows/ci.yml):** Runs on `push` and `pull_request` to `master`/`main` on `windows-latest` (`cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`).
- **[release-windows.yml](../.github/workflows/release-windows.yml):** Triggered on `v*` tags or `workflow_dispatch`. Builds `target/release/sf-agent-ide.exe`, optionally signs with Azure Trusted Signing (`azure/trusted-signing-action@v0`), uploads `billes-ide-windows-x64`, and creates a GitHub Release.
- **[release-macos.yml](../.github/workflows/release-macos.yml):** Triggered on `v*` tags or `workflow_dispatch`. Builds a macOS Universal Binary (`aarch64-apple-darwin` + `x86_64-apple-darwin` via `lipo`), generates a SHA-256 checksum, optionally signs with `codesign`, and uploads `billes-ide-macos-universal`.

## Windows Code Signing (`scripts/sign-windows.ps1`)

Use `scripts/sign-windows.ps1` to sign the release executable locally with Authenticode + SHA256 timestamping:

```powershell
# Local certificate from Windows Certificate Store
.\scripts\sign-windows.ps1 -Build -Mode Cert -Thumbprint "<SHA1-THUMBPRINT>"

# Microsoft Azure Trusted Signing
.\scripts\sign-windows.ps1 -Build -Mode Azure `
  -Endpoint "https://weu.codesigning.azure.net" `
  -Account "billes-ide" `
  -Profile "billes-ide-prod" `
  -DlibPath "C:\Tools\TrustedSigning\Azure.CodeSigning.Dlib.dll"
```

## Environment Doctor & Updaters

- **Environment Doctor:** Run `Settings → Run Environment Doctor` to verify `sf`, `git`, `java`, and configured AI/Harness provider credentials.
- **IDE Updater (`src/updater.rs`):** Checks GitHub Releases (`billes-ide/sf-agent-ide` by default) for new `billes-ide` binaries.
- **Harness Updater (`src/command_center/harness_updater.rs`):** 1-click installer/updater for `Andreasb95/billes-agent-harness` supporting both `Stable Releases` and `Main (Bleeding Edge)` channels, plus local git repo or global npm installations.

## Autonomous Improvement Loop

See [CYCLE_RULES.md](../CYCLE_RULES.md) for the 3-phase rotating improvement cycle rules and [IDE_BACKLOG.md](../IDE_BACKLOG.md) for the feature backlog.
