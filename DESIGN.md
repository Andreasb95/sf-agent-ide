---
name: "Bille's IDE — Precision Futurism Design System"
description: "Precision Futurism dark-first design system for Bille's IDE (Design Direction C, Balanced density, Dark default + Light variant), unifying multi-language editing, AI Agents, Git, and Salesforce DX."
---

## Overview

Bille's IDE embodies **Precision Futurism** (Direction C): a next-generation, layered developer environment built in Rust with **Balanced** information density and **Dark** mode as the default alongside a full **Light** mode variant. Visual hierarchy comes from layered deep-navy/slate tonal surfaces, crisp 1px borders, subtle accent restraint, and mechanical 100–200 ms transitions that respect `prefers-reduced-motion`.

## Five Design Principles

1. **Futuristic, not flashy** — Subtle depth, precision hairlines, and calm accents; code and flow always win over visual effects.
2. **Focus first** — The editor is the hero workspace; every side panel and dock collapses independently.
3. **Layered interface** — Clear separation across Background, Surface, Elevated, and Overlay planes.
4. **Responsive interaction** — Hover, focus, active, loading, and error states resolve within 100–200 ms.
5. **AI-native** — AI Ask/Agent workflows, activity timelines, inline suggestions, and diff approvals are first-class citizens.

## Color Tokens

### Precision Futurism Dark (Default — `IdeThemePreset::ForgeDark`)

| Token | Hex | Usage |
| --- | --- | --- |
| Background (`surface_lowest`) | `#0B1018` | Main window & editor canvas |
| Surface (`surface` / `surface_low`) | `#111A27` | Sidebars, chrome, bottom dock |
| Elevated (`surface_high`) | `#192536` | Active tabs, cards, dropdowns |
| Overlay (`surface_highest`) | `#202F43` | Modals, popovers, hover states |
| Border (`outline`) | `#29394D` | Primary structural hairline |
| Border subtle (`outline_variant`) | `#1C2A3A` | Subtle pane separators |
| Primary (`primary`) | `#55A8FF` | Electric Blue — active nav, links, focus |
| Secondary (`secondary`) | `#9B85FF` | Violet — AI & intelligent actions |
| Cyan (`accent_cyan`) | `#43D5D5` | Salesforce & integration telemetry |
| Success (`success`) | `#45C995` | Deploys, passing tests, Git additions |
| Warning (`warning`) | `#F2B75D` | Warnings, test alerts, Production guard |
| Error (`error`) | `#F16D7A` | Errors, failures, critical blockers |

### Precision Futurism Light (`IdeThemePreset::ForgeLight`)

Full light-theme counterpart (`#F8FAFC` background, `#F1F5F9` surface, `#FFFFFF` elevated, `#1D6FE2` primary, `#6D4AFF` secondary, `#0E9B9B` Salesforce cyan).

Additional presets preserved: `CobaltForge`, `TokyoNight`, `CatppuccinMocha`, `NordicAurora`, `SolarLight`.

## Dimensions & Spacing

- Spacing scale: `4, 8, 12, 16, 24, 32 px`
- Border radius: `4 px` (sm), `8 px` (md), `12 px` (lg), `16 px` (xl)
- Activity bar: `48 px`
- Sidebar: `260 px` (default, resizable)
- Editor tabs: `38 px`
- Status bar: `24 px`
- Panel header: `36 px`
- Command palette: max `640 px`
- AI panel: `360 px` (default, resizable)
- Bottom panel: `240 px` (default, resizable)

## Typography

- UI: `Inter` / `Geist Sans` (`13 px` body, `12 px` panel headers, `16 px` view titles, `20 px` main headings, `11 px` status bar)
- Code: `JetBrains Mono` (`13 px`, line height `1.55`)

## Motion

- Hover: `100 ms`
- Button feedback: `100–140 ms`
- Dropdown: `140 ms`
- Panel transition: `180 ms`
- Modal: `180–200 ms`
- Reduced Motion toggle zeroes `style.animation_time` (`0.0 s`)

## 2026 Design Patterns

- **Tonal Surface Stepping & Zero Double-Borders** — Sidebars, top bar, agent workspace, and bottom dock separate visually via stepped tonal surfaces (`surface_lowest` → `surface_low` → `surface_container` → `surface_high`) with single subtle hairline dividers only at structural boundaries.
- **Rounded Windows & Bento Floating Panes** — Floating modals, Command Palette, and popups use `16 px` (`RADIUS_XL`) rounded corners with soft ambient shadows; menus and dropdowns use `12 px` (`RADIUS_LG`); main workspace panes sit as crisp `12 px` (`RADIUS_LG`) rounded islands over `surface_lowest`.
- **Segmented Pill Controls & `kbd` Chips** — Mode and view switchers (`Ask | Agent | Harness`, `Chat | Workspace | Timeline | Memory`) use pill-track segmented controls; keyboard shortcuts render as compact monospace `kbd` chips (`Ctrl+K`, `Esc`, `↵`).
- **AI-First Floating Prompt Composer** — The agent input sits inside a `12 px` rounded composer card with subtle primary focus rim, inline `@file`/diagnostics/diff/org context pills, and unified send/stop controls.

## Core 9 Screens

1. **Welcome / Start Page** — Recent projects (pin/remove), Open Folder, Clone Repository, Quick Actions, Salesforce Orgs quick access, Recent Files, Keyboard Shortcuts.
2. **Code Editor** — Tabs with file-type dots & pins, Breadcrumbs, Apex CodeLens (`Run Tests`, coverage, references, deploy, debug logs), Bille's AI inline suggestion banner, split editor, minimap, breakpoints, bookmarks, Git gutter.
3. **Command Palette** (`640 px`) — Context-smart ranking (`sf`, `test`, `deploy`), category badges, org switcher, Git branch checkout, symbols (`@`), go-to-line (`:`).
4. **Salesforce Workspace** — Organizations (Production/UAT/Development with Prod Guard), Metadata (Apex Classes, Triggers, LWC, Flows, Objects, Permission Sets), Development (Tests, Debug Logs, SF DevTools), Deployment (Wizard + History).
5. **4-Step Deployment Workflow** — Select Metadata → Review (dependencies, preflight, diff preview) → Deploy (validation only, test level, streaming output) → Result (component errors with jump-to-line, history).
6. **Git / Source Control** — Staged Changes, Changes, Branches, Remotes, Stashes, Commit History; Unified / Side-by-Side / Blame diff viewer with hunk-level Stage/Unstage and conflict marker highlights.
7. **AI / Agent Workspace** — Ask vs Agent modes, removable context chips, Agent Activity Timeline (`✓`/`●`/`○`), Stop/Resume, 5-role swarm pipeline, and Diff Preview Approval Gate.
8. **Test Runner** — Framework discovery (Apex, Vitest/Jest, LWC Jest, Cargo), Run All / Run Failed / Run Single / **Debug**, stacktraces, and Apex coverage.
9. **Settings** — Searchable 8-category window (`Appearance`, `Editor`, `Language`, `Extensions`, `Salesforce`, `AI`, `Git`, `Terminal`) with live Wave-1 LSP controls and WASM extension capability permissions.
