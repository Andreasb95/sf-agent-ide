# Bille's IDE (`billes-ide`)

An agent-first, native **Salesforce & Polyglot IDE** built in Rust with GPU-accelerated **GPUI** (`gpui-kit`), `ropey`, and `billes-harness-adapter`, featuring a Precision Futurism dark-first UI (`ForgeDark` / `ForgeLight`), integrated Salesforce DevTools cockpit, Git Cockpit, and an AI Agent & SDD Harness Command Center.

## Key Features

- **GPU-Accelerated Code Editor:** Rope-backed (`ropey`) multi-language editor with `syntect` syntax highlighting, Sticky Scroll, `Ctrl+D` multi-occurrence selection, `Alt+Up` structural selection expansion, `Alt+Left`/`Alt+Right` Jump List, Git & Apex Coverage gutters, `Ctrl+K` Inline AI / Command Palette, and word-by-word ghost accept.
- **Salesforce DevTools Cockpit:** SOQL/SOSL Workbench with AI Query Builder, live `OrgSchemaCache` (`@SObject:`, `@Field:`), Bulk API 2.0 Studio, Anonymous Apex Scratchpad with Prod Guard & Execution Tree Replay, Async Jobs Monitor, Org Compare & Semantic Diff, 2D Field & PermSet Matrix, Apex/LWC Generators, Platform Events, and 4-step Deploy Wizard.
- **Git Cockpit:** Commit graph, Branch Delta → Salesforce Deploy, Worktrees & Reflog Time Machine, File History, AI Commit Messages, and 3-way Merge Conflict Resolver.
- **AI Agent & Command Center:** Ask / Agent / Harness workflows, Mission Control HUD, animated Multi-Lane Software Factory, Swarm Command (`Alt+1`), Human Gate Studio (`Alt+2`), Quarantine Inspector (`Alt+3`), Self-Healing Queue (`Alt+4`), Evals (`Alt+5`), Factory (`Alt+6`), Config & Sandbox (`Alt+7`), integrated PTY terminal (`portable-pty`), and 1-click `billes-agent-harness` updater.
- **Security, Secrets & Enterprise Policy:** User-scoped enterprise policy (`~/.billes-ide/policy.json`), Workspace Trust enforcement, 1Password CLI (`op://`) & `.env`/`.env.local` secret bindings (`secrets.json`), automatic secret redaction, and `audit.jsonl` logging.
- **Environment Doctor & Modular Addons:** Built-in Environment Doctor (`Settings → Run Environment Doctor`), built-in Jira CLI user story integration (`--open-jira`), and folder-dropped `addon.json` manifest addons (`~/.billes-ide/addons/` or `<workspace>/addons/`).

## Documentation

- **[Architecture & Module Reference](docs/architecture.md)** — High-level architecture, `src/` module map, and crash reporting (`~/.billes-ide/crashes/`).
- **[Design System (`DESIGN.md`)](DESIGN.md)** — Precision Futurism (`ForgeDark` / `ForgeLight`), color tokens, spacing, typography, and 9 core screens.
- **[Security, Secrets & Enterprise Policy](docs/security-and-secrets.md)** — `policy.json` guardrails, Workspace Trust, 1Password `op://`, `.env`, and `audit.jsonl`.
- **[Addons, CLI Flags & Keyboard Shortcuts](docs/addons-and-cli.md)** — Startup flags, Jira CLI addon, `addon.json` schema, and global/editor shortcuts.
- **[Development, CI/CD & Release Guide](docs/development-and-release.md)** — Build/lint/test checks, GitHub Actions workflows, Windows & macOS code signing (`scripts/sign-windows.ps1`).
- **[Cycle Rules](CYCLE_RULES.md)** & **[IDE Backlog](IDE_BACKLOG.md)** — Autonomous improvement loop rules and feature backlog.

## Frameworks & Core Dependencies

Bille's IDE is built on top of the following open-source frameworks and crates:

| Framework / Crate | Purpose | License | Repository |
| --- | --- | --- | --- |
| **gpui-kit** | GPU-accelerated UI component library & dock layout | Apache-2.0 | [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit) |
| **gpui** / **gpui-fast** | Hardware-accelerated Rust UI framework | Apache-2.0 | [zed-industries/gpui](https://github.com/zed-industries/gpui) · [longbridge/gpui-fast](https://github.com/longbridge/gpui-fast) |
| **ropey** | High-performance UTF-8 text rope for the editor | MIT | [cessen/ropey](https://github.com/cessen/ropey) |
| **portable-pty** | Cross-platform pseudo-terminal (PTY) integration | MIT | [wezterm/wezterm](https://github.com/wezterm/wezterm) |
| **imara-diff** | Fast Myers/Histogram diff engine | Apache-2.0 | [pascalkuthe/imara-diff](https://github.com/pascalkuthe/imara-diff) |
| **serde** / **serde_json** | Serialization & JSON parsing | MIT OR Apache-2.0 | [serde-rs/serde](https://github.com/serde-rs/serde) · [serde-rs/json](https://github.com/serde-rs/json) |
| **notify** | Cross-platform filesystem watcher | CC0-1.0 | [notify-rs/notify](https://github.com/notify-rs/notify) |
| **ignore** / **walkdir** | Gitignore-aware directory traversal | Unlicense OR MIT | [BurntSushi/ripgrep](https://github.com/BurntSushi/ripgrep) · [BurntSushi/walkdir](https://github.com/BurntSushi/walkdir) |
| **regex** | Regular expression engine | MIT OR Apache-2.0 | [rust-lang/regex](https://github.com/rust-lang/regex) |
| **ureq** | Minimal HTTP client for APIs & updates | MIT OR Apache-2.0 | [algesten/ureq](https://github.com/algesten/ureq) |
| **aes-gcm** | Authenticated encryption for local secrets | Apache-2.0 OR MIT | [RustCrypto/AEADs](https://github.com/RustCrypto/AEADs) |
| **async-process** / **async-channel** / **futures-lite** | Async process & channel primitives (`smol-rs`) | Apache-2.0 OR MIT | [smol-rs/async-process](https://github.com/smol-rs/async-process) · [smol-rs/async-channel](https://github.com/smol-rs/async-channel) · [smol-rs/futures-lite](https://github.com/smol-rs/futures-lite) |
| **winres** *(Windows build)* | Windows executable icon & version resource embedding | MIT | [mxre/winres](https://github.com/mxre/winres) |
| **billes-harness-adapter** | Sibling harness adapter crate | Apache-2.0 | Local sibling (`../SF agent harness/crates/billes-harness-adapter`) |

## Prerequisites

- **Rust toolchain** (Edition 2024, `cargo`)
- **Sibling harness crate:** `../SF agent harness/crates/billes-harness-adapter` (referenced by `Cargo.toml`)
- **Salesforce CLI (`sf`)** and **Git** in `PATH`
- *(Optional)* Java Runtime for Apex Jorje LSP, Node.js for LWC Jest / Prettier

## Quick Start

```powershell
# Run in release mode (recommended for GPU-accelerated GPUI rendering)
cargo run --release

# Or build the standalone binary
cargo build --release
.\target\release\billes-ide.exe
```

You can pass a workspace path or startup flags directly:

```powershell
.\target\release\billes-ide.exe "C:\path\to\your\sfdx-project"
.\target\release\billes-ide.exe --demo-factory
.\target\release\billes-ide.exe --open-addons
.\target\release\billes-ide.exe --open-jira
```

## Verification

```powershell
cargo check --all-targets
cargo clippy -- -D warnings
cargo test
```

---

## License

### Project License — MIT License

Bille's IDE (`sf-agent-ide`) is licensed under the **MIT License** (also available in [LICENSE](LICENSE)):

```text
MIT License

Copyright (c) 2026 Andreas Bille

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

---

### Third-Party & Framework Licenses

When redistributing source or compiled binaries of Bille's IDE, the following third-party license requirements apply from the frameworks and transitive crates used:

1. **Apache License 2.0** — Required by `gpui-kit`, `gpui`, `gpui-fast`, `imara-diff`, `billes-harness-adapter`, and dual-licensed `MIT OR Apache-2.0` crates.
2. **MIT License** — Required by `ropey`, `portable-pty`, `winres`, and other MIT-licensed crates (see MIT text above).
3. **Mozilla Public License 2.0 (MPL-2.0)** — Transitive dependencies licensed under MPL-2.0 require informing recipients where to obtain the unmodified source code for those files:
   - [`dwrote`](https://github.com/servo/dwrote-rs) (`0.11.5`, Windows DirectWrite bindings used by text rendering)
   - [`option-ext`](https://github.com/soc/option-ext) (`0.2.0`)
   - [`cbindgen`](https://github.com/mozilla/cbindgen) *(build-time dependency)*
4. **Permissive Transitive Licenses** — Transitive crates in the `gpui` / `wgpu` / TLS dependency tree also include crates under `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `CDLA-Permissive-2.0`, `BSL-1.0`, `0BSD`, `CC0-1.0`, and `Unlicense`.

<details>
<summary>Full Apache License 2.0 Text (required by gpui-kit, gpui, gpui-fast, imara-diff, billes-harness-adapter)</summary>

```text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes
      direct or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own copyright
          notice to Your modifications and may provide additional
          or different license terms and conditions for use, reproduction,
          or distribution of Your modifications, or for any such
          Derivative Works as a whole, provided Your use, reproduction,
          and distribution of the Work otherwise complies with the
          conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no theory of
      liability, whether in contract, tort (including negligence), or
      otherwise, unless required by applicable law (such as deliberate
      and grossly negligent acts) or agreed to in writing, shall any
      Contributor be liable to You for damages, including any direct,
      indirect, special, incidental, or consequential damages of any
      character arising as a result of this License or out of the use or
      inability to use the Work (including but not limited to damages for
      loss of goodwill, work stoppage, computer failure or malfunction,
      or any and all other commercial damages or losses), even if such
      Contributor has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your acceptance of any such warranty or additional liability.
```

</details>

<details>
<summary>Mozilla Public License 2.0 (MPL-2.0) Notice (required by dwrote, option-ext)</summary>

Certain transitive dependencies (`dwrote`, `option-ext`) are licensed under the **Mozilla Public License Version 2.0** (https://www.mozilla.org/en-US/MPL/2.0/). Unmodified source code for those crates is available from their upstream repositories linked above.

</details>
