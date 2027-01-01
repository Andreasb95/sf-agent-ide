use super::*;
use crate::editor::{
    accept_ghost_next_word, compute_sticky_scroll_headers, expand_selection_range,
    find_next_occurrence_char_range,
};

impl SfAgentIdeApp {
    pub(super) fn find_sf_lsp_bin() -> Option<PathBuf> {
        if let Ok(env_bin) = std::env::var("SF_LSP_BIN") {
            let p = PathBuf::from(env_bin);
            if p.is_file() {
                return Some(p);
            }
        }
        let exe_name = if cfg!(windows) { "sf-lsp.exe" } else { "sf-lsp" };
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let sibling = dir.join(exe_name);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for candidate in [
            manifest_dir.join("sf-lsp").join("target").join("release").join(exe_name),
            manifest_dir.join("sf-lsp").join("target").join("debug").join(exe_name),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    pub(super) fn find_apex_lsp_jar() -> Option<PathBuf> {
        if let Ok(env_jar) = std::env::var("APEX_LSP_JAR") {
            let p = PathBuf::from(env_jar);
            if p.is_file() {
                return Some(p);
            }
        }
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)?;
        for ext_root in [
            home.join(".vscode").join("extensions"),
            home.join(".cursor").join("extensions"),
            home.join(".antigravity").join("extensions"),
        ] {
            if let Ok(entries) = fs::read_dir(&ext_root) {
                let mut matches: Vec<PathBuf> = entries
                    .flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        if name.starts_with("salesforce.salesforcedx-vscode-apex-") {
                            let jar = e.path().join("dist").join("apex-jorje-lsp.jar");
                            if jar.is_file() {
                                return Some(jar);
                            }
                        }
                        None
                    })
                    .collect();
                matches.sort();
                if let Some(latest) = matches.pop() {
                    return Some(latest);
                }
            }
        }
        None
    }

    /// Starts, restarts, or stops a language server in `active_lsp_clients`.
    pub(super) fn toggle_or_restart_lsp(&mut self, lang_id: &str, stop_if_running: bool) {
        let was_running = self.active_lsp_clients.remove(lang_id).is_some();
        if was_running && stop_if_running {
            self.language_registry.set_status(lang_id, LanguageServerStatus::Stopped);
            self.toast(ToastKind::Info, "LSP", format!("Stopped {lang_id} language server"));
            return;
        }
        if let Some(lang) = self.language_registry.languages.iter().find(|l| l.id == lang_id).cloned() {
            if let Some(cmd) = lang.server_command {
                let direct = LspClient::spawn(cmd, &lang.server_args, &self.workspace_root);
                let result = match direct {
                    Ok(client) => Ok((client, cmd.to_string())),
                    Err(err) if lang_id == "apex" || lang_id == "soql" => {
                        if let Some(sf_bin) = Self::find_sf_lsp_bin() {
                            let sf_str = sf_bin.to_string_lossy().to_string();
                            LspClient::spawn(&sf_str, &[], &self.workspace_root)
                                .map(|c| (c, sf_str))
                        } else if lang_id == "apex" {
                            if let Some(jar_path) = Self::find_apex_lsp_jar() {
                                let jar_str = jar_path.to_string_lossy().to_string();
                                let args = [
                                    "-Xmx2048M",
                                    "-Ddebug.internal.errors=true",
                                    "-Ddebug.semantic.errors=false",
                                    "-Ddebug.completion.statistics=false",
                                    "-Dlwc.typegeneration.disabled=true",
                                    "-jar",
                                    jar_str.as_str(),
                                ];
                                LspClient::spawn("java", &args, &self.workspace_root)
                                    .map(|c| (c, "java -jar apex-jorje-lsp.jar".to_string()))
                            } else {
                                Err(err)
                            }
                        } else {
                            Err(err)
                        }
                    }
                    Err(err) => Err(err),
                };
                match result {
                    Ok((client, launched_via)) => {
                        self.active_lsp_clients.insert(lang_id.to_string(), client);
                        // Force re-open of documents on the fresh server
                        self.lsp_synced_hash.clear();
                        self.lsp_completion_cache = None;
                        self.lsp_pending_completion = None;
                        self.language_registry.set_status(lang_id, LanguageServerStatus::Running);
                        self.logs.push(format!("[lsp] {} ready ({launched_via})", lang.name));
                        if was_running {
                            self.toast(ToastKind::Success, "LSP Restarted", format!("{} ({launched_via})", lang.name));
                        }
                    }
                    Err(err) => {
                        self.language_registry.set_status(lang_id, LanguageServerStatus::Error(err.clone()));
                        self.toast(ToastKind::Warning, "LSP Unavailable", err);
                    }
                }
            } else {
                self.toast(ToastKind::Info, "LSP", format!("{} uses built-in diagnostics", lang.name));
            }
        }
    }


    pub(super) fn generate_inline_ai_edit(
        prompt: &str,
        rel_path: &str,
        full_text: &str,
        original_slice: &str,
        selection_range: (usize, usize),
        diagnostics: &[DiagnosticItem],
    ) -> (String, String) {
        let lower = prompt.trim().to_lowercase();
        if (lower.contains("fix") || lower.is_empty()) && !diagnostics.is_empty()
            && let Some(d) = diagnostics.first()
                && let Some((next_full, _)) = apply_quick_fix_to_text(rel_path, full_text, &d.message) {
                    return (
                        format!("// Fixed: {}\n{}", d.message, original_slice),
                        next_full,
                    );
                }
        let indent: String = original_slice
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let is_apex = rel_path.ends_with(".cls") || rel_path.ends_with(".trigger");
        let proposed_slice = if lower.contains("test") {
            if is_apex {
                format!(
                    "{indent}@IsTest\n{indent}static void testGeneratedBehavior() {{\n{indent}    Test.startTest();\n{indent}    // TODO: assert expected outcome\n{indent}    System.assert(true, 'Verified');\n{indent}    Test.stopTest();\n{indent}}}"
                )
            } else {
                format!(
                    "{indent}#[test]\n{indent}fn test_generated_behavior() {{\n{indent}    assert!(true);\n{indent}}}"
                )
            }
        } else if lower.contains("doc") || lower.contains("comment") {
            if is_apex {
                format!("{indent}/**\n{indent} * @description Auto-documented by Bille's AI ({})\n{indent} */\n{original_slice}", prompt.trim())
            } else {
                format!("{indent}/// {}\n{original_slice}", prompt.trim())
            }
        } else if lower.contains("guard") || lower.contains("null") || lower.contains("try") {
            if is_apex {
                format!(
                    "{indent}try {{\n{original_slice}\n{indent}}} catch (Exception ex) {{\n{indent}    System.debug(LoggingLevel.ERROR, ex.getMessage());\n{indent}    throw ex;\n{indent}}}"
                )
            } else {
                format!("{indent}// Guarded: {}\n{original_slice}", prompt.trim())
            }
        } else {
            format!("{indent}// Bille's AI ({}):\n{original_slice}", prompt.trim())
        };

        let chars: Vec<char> = full_text.chars().collect();
        let s_c = selection_range.0.min(selection_range.1).min(chars.len());
        let e_c = selection_range.0.max(selection_range.1).min(chars.len());
        let s_b: usize = chars[..s_c].iter().map(|c| c.len_utf8()).sum();
        let e_b: usize = chars[..e_c].iter().map(|c| c.len_utf8()).sum();
        let mut next_full = full_text.to_string();
        next_full.replace_range(s_b..e_b, &proposed_slice);
        (proposed_slice, next_full)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_buffer_pane(
        ui: &mut egui::Ui,
        pane_id: usize,
        buf: &mut OpenBuffer,
        workspace_root: &std::path::Path,
        theme_preset: IdeThemePreset,
        p: CobaltForgePalette,
        font_size: f32,
        word_wrap: bool,
        show_minimap: bool,
        show_codelens: bool,
        show_ai_suggestion: bool,
        apex_refs: usize,
        apex_coverage: Option<f32>,
        apex_line_cov: Option<&crate::test_suite::ClassLineCoverage>,
        find_open: bool,
        find_query: &str,
        find_regex: bool,
        find_case: bool,
        find_match_idx: usize,
        autocomplete_open: bool,
        pending_goto_line: &mut Option<usize>,
        pending_select_range: &mut Option<(usize, usize)>,
        request_focus: bool,
        dap_state: &mut DapState,
        logs: &mut Vec<String>,
        mut inline_ai: Option<&mut InlineAiState>,
        tx: &Sender<BridgeEvent>,
        ai_config: &LlmConfig,
        ghost_suggestion: Option<&GhostSuggestion>,
    ) -> BufferPaneActions {
        let mut actions = BufferPaneActions::default();

        // Clean Borderless Breadcrumbs Bar + Toolbar
        egui::Frame::new()
            .fill(p.surface_container)
            .inner_margin(Margin::symmetric(14, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut parts = buf.file.rel_path.split('/').peekable();
                    let mut is_first = true;
                    while let Some(part) = parts.next() {
                        if !is_first {
                            ui.monospace(RichText::new(">").color(p.outline).size(11.0));
                        }
                        is_first = false;
                        let is_last = parts.peek().is_none();
                        let col = if is_last { p.on_surface } else { p.on_surface_variant };
                        ui.monospace(RichText::new(part).color(col).size(11.0));
                    }
                    if !buf.symbols.is_empty() {
                        ui.monospace(RichText::new(">").color(p.outline).size(11.0));
                        let active_sym = active_symbol_at_line(&buf.symbols, buf.cursor_line);
                        let active_sym_line = active_sym.map(|s| s.line).unwrap_or(0);
                        let active_sym_label = active_sym
                            .map(|s| format!("{} ▾", s.label))
                            .unwrap_or_else(|| format!("{} symbols ▾", buf.symbols.len()));
                        ui.menu_button(
                            RichText::new(active_sym_label).monospace().color(p.primary).size(11.0),
                            |ui| {
                                ui.set_min_width(240.0);
                                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                    for sym in &buf.symbols {
                                        let is_active = sym.line == active_sym_line;
                                        ui.horizontal(|ui| {
                                            ui.monospace(RichText::new(format!("{:<7}", sym.kind)).color(p.secondary).size(10.0));
                                            if ui
                                                .selectable_label(
                                                    is_active,
                                                    RichText::new(&sym.label).monospace().color(p.on_surface).size(11.0),
                                                )
                                                .clicked()
                                            {
                                                actions.goto_line = Some(sym.line);
                                                ui.close_menu();
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.monospace(RichText::new(format!("Ln {}", sym.line)).color(p.outline).size(9.8));
                                            });
                                        });
                                    }
                                });
                            },
                        );
                    }
                    if find_open && !find_query.is_empty() {
                        let hits = find_in_text(&buf.buf.text_cache, find_query, find_regex, find_case);
                        ui.separator();
                        ui.monospace(RichText::new(format!("{} hit(s)", hits.len())).color(p.secondary).size(11.0));
                    }
                    if buf.file.rel_path.to_lowercase().ends_with(".md") {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (ic, lbl) = if buf.md_preview {
                                (crate::ui::icons::UiIcon::Code, "Code")
                            } else {
                                (crate::ui::icons::UiIcon::Eye, "Preview")
                            };
                            if crate::ui::components::icon_text_button(ui, ic, lbl, false, p).clicked() {
                                buf.md_preview = !buf.md_preview;
                            }
                        });
                    }
                });
            });

        // Merge Conflict Resolver Banner
        if has_merge_conflict(&buf.buf.text_cache) {
            egui::Frame::new()
                .fill(p.surface_high)
                .inner_margin(Margin::symmetric(12, 6))
                .stroke(Stroke::new(1.0_f32, p.warning))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("⚠ Git Merge Conflict detected")
                                .color(p.warning)
                                .strong()
                                .size(11.0),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("🔀 3-Way Merge Resolver")
                                        .color(p.on_primary)
                                        .strong(),
                                )
                                .fill(p.primary),
                            )
                            .clicked()
                        {
                            actions.open_merge_resolver = true;
                        }
                        if ui.small_button("Accept Current").clicked()
                            && let Some(next) = resolve_first_merge_conflict(&buf.buf.text_cache, 0) {
                                let prev = buf.buf.text_cache.clone();
                                buf.buf.text_cache = next;
                                buf.buf.apply_edit(prev);
                                buf.dirty = true;
                            }
                        if ui.small_button("Accept Incoming").clicked()
                            && let Some(next) = resolve_first_merge_conflict(&buf.buf.text_cache, 1) {
                                let prev = buf.buf.text_cache.clone();
                                buf.buf.text_cache = next;
                                buf.buf.apply_edit(prev);
                                buf.dirty = true;
                            }
                        if ui.small_button("Accept Both").clicked()
                            && let Some(next) = resolve_first_merge_conflict(&buf.buf.text_cache, 2) {
                                let prev = buf.buf.text_cache.clone();
                                buf.buf.text_cache = next;
                                buf.buf.apply_edit(prev);
                                buf.dirty = true;
                            }
                    });
                });
        }

        // Screen 2: Clean Borderless Apex CodeLens Bar
        let lower_rel = buf.file.rel_path.to_ascii_lowercase();
        let is_soql_doc = lower_rel.ends_with(".soql");
        let is_apex_anon_doc = lower_rel.ends_with(".apex")
            || (buf.is_scratchpad && !lower_rel.ends_with(".cls") && !lower_rel.ends_with(".trigger") && !is_soql_doc);

        if show_codelens && (is_soql_doc || is_apex_anon_doc) {
            let sel_text: Option<String> = if buf.selection_end_char > buf.selection_start_char {
                let s: String = buf
                    .buf
                    .text_cache
                    .chars()
                    .skip(buf.selection_start_char)
                    .take(buf.selection_end_char - buf.selection_start_char)
                    .collect();
                if s.trim().is_empty() { None } else { Some(s) }
            } else {
                None
            };
            let directive_org = crate::sf_debug_center::extract_anon_apex_target_org(
                sel_text.as_deref().unwrap_or(&buf.buf.text_cache),
            )
            .or_else(|| crate::sf_debug_center::extract_anon_apex_target_org(&buf.buf.text_cache));

            let cl_resp = egui::Frame::new()
                .fill(p.surface_lowest)
                .inner_margin(Margin::symmetric(14, 5))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let org_badge = directive_org
                            .as_deref()
                            .map(|o| format!("☁ Target Org: [{o}] (Directive)"))
                            .unwrap_or_else(|| "☁ Target Org  ▼".to_string());
                        if is_soql_doc {
                            if ui.add(egui::Button::new(RichText::new(org_badge).color(p.accent_cyan).size(10.8)).frame(false)).clicked() {
                                actions.sf_set_soql_target_org = true;
                            }
                            let directive_tooling = buf.buf.text_cache.lines().take(12).any(|l| l.trim().starts_with("-- @tooling"));
                            let api_lbl = if directive_tooling { "🛠 API: [Tooling] ▼" } else { "🌐 API: [Standard/Tooling] ▼" };
                            if ui.add(egui::Button::new(RichText::new(api_lbl).color(p.secondary).size(10.8)).frame(false)).clicked() {
                                actions.sf_toggle_soql_tooling = true;
                            }
                            let run_lbl = if sel_text.is_some() { "▶ Run Selected Query" } else { "▶ Run Query" };
                            if ui.add(egui::Button::new(RichText::new(run_lbl).color(p.success).strong().size(10.8)).frame(false)).clicked() {
                                let q = sel_text.clone().unwrap_or_else(|| buf.buf.text_cache.clone());
                                actions.sf_run_soql = Some((q, directive_tooling));
                            }
                        } else {
                            if ui.add(egui::Button::new(RichText::new(org_badge).color(p.accent_cyan).size(10.8)).frame(false)).clicked() {
                                actions.sf_set_apex_target_org = true;
                            }
                            let run_lbl = if sel_text.is_some() { "▶ Run Selection" } else { "▶ Run Anonymous Apex" };
                            if ui.add(egui::Button::new(RichText::new(run_lbl).color(p.success).strong().size(10.8)).frame(false)).clicked() {
                                let code = sel_text.clone().unwrap_or_else(|| buf.buf.text_cache.clone());
                                actions.sf_run_apex = Some(code);
                            }
                            let dbg_lbl = if sel_text.is_some() { "🐞 Debug Selection" } else { "🐞 Debug" };
                            if ui.add(egui::Button::new(RichText::new(dbg_lbl).color(p.warning).size(10.8)).frame(false)).clicked() {
                                let code = sel_text.clone().unwrap_or_else(|| buf.buf.text_cache.clone());
                                actions.sf_debug_apex = Some(code);
                            }
                        }
                    });
                })
                .response;
            ui.painter().line_segment(
                [cl_resp.rect.left_bottom(), cl_resp.rect.right_bottom()],
                Stroke::new(1.0_f32, p.subtle_divider(theme_preset.is_dark())),
            );
        }

        if show_codelens
            && !is_soql_doc
            && !is_apex_anon_doc
            && matches!(buf.file.kind, SfFileKind::ApexClass | SfFileKind::ApexTrigger)
        {
            let cl_resp = egui::Frame::new()
                .fill(p.surface_lowest)
                .inner_margin(Margin::symmetric(14, 5))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if ui.add(egui::Button::new(RichText::new("▶ Run Tests").color(p.success).size(10.8)).frame(false)).clicked() {
                            actions.run_apex_tests = true;
                        }
                        let effective_cov = apex_coverage.or_else(|| apex_line_cov.map(|c| c.percent()));
                        let cov_txt = effective_cov
                            .map(|c| format!("Coverage: {c:.0}%"))
                            .unwrap_or_else(|| "Coverage: —".to_string());
                        let cov_col = match effective_cov {
                            Some(c) if c >= 75.0 => p.success,
                            Some(_) => p.warning,
                            None => p.on_surface_variant,
                        };
                        ui.monospace(RichText::new(cov_txt).color(cov_col).size(10.5));
                        if ui.add(egui::Button::new(RichText::new("↻ Cov").color(p.on_surface_variant).size(10.2)).frame(false)).on_hover_text("Fetch ApexCodeCoverageAggregate from active org").clicked() {
                            actions.refresh_apex_coverage = true;
                        }
                        if let Some(lc) = apex_line_cov
                            && !lc.uncovered.is_empty()
                            && ui.add(egui::Button::new(RichText::new("Cover Uncovered Branches").color(p.secondary).size(10.5).strong()).frame(false)).on_hover_text("Send uncovered lines to Agent / Harness to write tests").clicked()
                        {
                            actions.cover_uncovered_branches = true;
                        }
                        ui.monospace(RichText::new(format!("Refs: {apex_refs}")).color(p.primary).size(10.5));
                        if ui.add(egui::Button::new(RichText::new("Deploy Workflow").color(p.accent_cyan).size(10.8)).frame(false)).clicked() {
                            actions.open_deploy_wizard = true;
                        }
                        if ui.add(egui::Button::new(RichText::new("Debug Logs").color(p.on_surface_variant).size(10.8)).frame(false)).clicked() {
                            actions.open_debug_logs = true;
                        }
                    });
                })
                .response;
            ui.painter().line_segment(
                [cl_resp.rect.left_bottom(), cl_resp.rect.right_bottom()],
                Stroke::new(1.0_f32, p.subtle_divider(theme_preset.is_dark())),
            );
        }

        if buf.disk_changed_prompt {
            egui::Frame::new()
                .fill(p.warning.gamma_multiply(0.14))
                .stroke(egui::Stroke::new(1.0_f32, p.warning.gamma_multiply(0.6)))
                .inner_margin(Margin::symmetric(12, 5))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("File changed on disk while buffer has unsaved edits.")
                                .color(p.warning)
                                .size(11.0)
                                .strong(),
                        );
                        if ui.small_button("Reload from Disk").clicked() {
                            if let Ok(disk) = std::fs::read_to_string(&buf.file.abs_path) {
                                let prev = buf.buf.text_cache.clone();
                                buf.buf.text_cache = disk;
                                buf.buf.apply_edit(prev);
                                buf.dirty = false;
                                buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                            }
                            buf.disk_changed_prompt = false;
                        }
                        if ui.small_button("Keep Mine").clicked() {
                            buf.disk_changed_prompt = false;
                        }
                    });
                });
        }

        if buf.buf.text_cache.len() > 512 * 1024 {
            egui::Frame::new()
                .fill(p.surface_low)
                .inner_margin(Margin::symmetric(12, 3))
                .show(ui, |ui| {
                    ui.monospace(
                        RichText::new(format!(
                            "Large file mode ({:.1} MB) — syntax highlighting paused for 120fps responsiveness",
                            buf.buf.text_cache.len() as f64 / (1024.0 * 1024.0)
                        ))
                        .color(p.on_surface_variant)
                        .size(10.0),
                    );
                });
        }

        // Screen 2: Subtle Inline Bille's AI Suggestion Banner (skip on scratchpads)
        if show_ai_suggestion
            && !is_apex_anon_doc
            && !is_soql_doc
            && !buf.is_scratchpad
            && matches!(buf.file.kind, SfFileKind::ApexClass | SfFileKind::RustSource)
        {
            let suggestion = if let Some(d) = buf.diagnostics.first() {
                Some(format!("Fix diagnostic on Ln {}: {}", d.line, d.message))
            } else if buf.file.kind == SfFileKind::ApexClass && !buf.file.name.to_lowercase().contains("test") {
                Some(format!("Consider adding unit tests for `{}` creation and bulk paths.", buf.file.name.trim_end_matches(".cls")))
            } else {
                None
            };
            if let Some(msg) = suggestion {
                let ai_tint = Color32::from_rgba_unmultiplied(p.secondary.r(), p.secondary.g(), p.secondary.b(), 16);
                let ai_border = Color32::from_rgba_unmultiplied(p.secondary.r(), p.secondary.g(), p.secondary.b(), 60);
                egui::Frame::new()
                    .fill(ai_tint)
                    .stroke(Stroke::new(1.0_f32, ai_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), 22.0),
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if ui.small_button("Dismiss").clicked() {
                                    actions.dismiss_ai_suggestion = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Draft with Bille's AI")
                                                .color(p.on_secondary_container)
                                                .size(10.5),
                                        )
                                        .fill(p.secondary_container),
                                    )
                                    .clicked()
                                {
                                    actions.ai_draft_suggestion = Some(msg.clone());
                                }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.label(RichText::new("Bille's AI").color(p.secondary).strong().size(10.5));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&msg).color(p.on_surface_variant).size(10.8),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&msg);
                                });
                            },
                        );
                    });
            }
        }

        // Option A Inline Preflight Diagnostic Card
        if let Some(first_diag) = buf.diagnostics.first() {
            let diag_col = if first_diag.severity == "error" { p.error } else { p.warning };
            let diag_tint = Color32::from_rgba_unmultiplied(diag_col.r(), diag_col.g(), diag_col.b(), 16);
            let diag_border = Color32::from_rgba_unmultiplied(diag_col.r(), diag_col.g(), diag_col.b(), 75);
            let fixable = first_diag.message.contains("missing explicit `with sharing`")
                || first_diag.message.contains("Unescaped '&'")
                || first_diag.message.contains("Missing companion metadata file");
            let diag_msg = format!("Preflight (Ln {}): {}", first_diag.line, first_diag.message);
            ui.add_space(4.0);
            egui::Frame::new()
                .fill(diag_tint)
                .stroke(Stroke::new(1.0_f32, diag_border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 22.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if fixable
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Quick Fix").color(p.on_primary_container).strong().size(10.8),
                                        )
                                        .fill(p.primary_container),
                                    )
                                    .clicked()
                            {
                                actions.quick_fix_idx = Some(0);
                            }
                            if ui.small_button("Jump").clicked() {
                                actions.goto_line = Some(first_diag.line);
                            }
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let (dot_r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                                ui.painter().circle_filled(dot_r.center(), 3.6, diag_col);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&diag_msg).color(p.on_surface).size(11.2),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&diag_msg);
                            });
                        },
                    );
                });
        }

        let search_matches = if find_open && !find_query.is_empty() {
            find_all_match_offsets(&buf.buf.text_cache, find_query, find_regex, find_case)
        } else {
            Vec::new()
        };
        let search_hit_lines: Vec<usize> = search_matches.iter().map(|&(ln, _, _)| ln).collect();

        let target_goto = pending_goto_line.take();
        let target_sel = pending_select_range.take();
        let editor_id = egui::Id::new(format!("code_editor_{pane_id}_{}", buf.file.rel_path));
        let rel_path_copy = buf.file.rel_path.clone();
        let bracket_pair = find_matching_bracket(&buf.buf.text_cache, buf.cursor_char_idx);
        let bracket_bg = Color32::from_rgba_unmultiplied(p.accent_cyan.r(), p.accent_cyan.g(), p.accent_cyan.b(), 65);
        let word_occ_bg = Color32::from_rgba_unmultiplied(p.primary.r(), p.primary.g(), p.primary.b(), 36);
        let search_match_bg = Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 55);
        let search_active_bg = Color32::from_rgba_unmultiplied(p.secondary.r(), p.secondary.g(), p.secondary.b(), 105);
        let editor_bg = p.surface_lowest;
        let active_line_fill = if theme_preset.is_dark() {
            Color32::from_white_alpha(4)
        } else {
            Color32::from_black_alpha(5)
        };
        let rainbow_guides_dim: [Color32; 3] = [
            Color32::from_rgba_unmultiplied(0xFF, 0xD7, 0x00, 34), // Gold
            Color32::from_rgba_unmultiplied(0xDA, 0x70, 0xD6, 34), // Violet
            Color32::from_rgba_unmultiplied(0x17, 0x9F, 0xFF, 34), // Sky Blue
        ];
        let rainbow_guides_active: [Color32; 3] = [
            Color32::from_rgba_unmultiplied(0xFF, 0xD7, 0x00, 120),
            Color32::from_rgba_unmultiplied(0xDA, 0x70, 0xD6, 120),
            Color32::from_rgba_unmultiplied(0x17, 0x9F, 0xFF, 120),
        ];

        if buf.md_preview && buf.file.rel_path.to_lowercase().ends_with(".md") {
            egui::ScrollArea::vertical()
                .id_salt(format!("md_preview_{pane_id}"))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            render_markdown_preview(ui, &buf.buf.text_cache, p);
                        });
                });
            return actions;
        }

        // Precompute exact UTF-8 byte highlight overlays (word occurrences, search matches, matching brackets, diagnostics)
        let mut layout_overlays: Vec<HighlightOverlay> = Vec::new();
        let char_to_byte = |text: &str, ci: usize| -> usize {
            text.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(text.len())
        };
        // 1. Word-under-cursor occurrences (when no multi-char selection)
        if buf.selection_chars == 0
            && let Some((_, _, word)) = word_at_char_idx(&buf.buf.text_cache, buf.cursor_char_idx) {
                let occs = find_word_occurrences_bytes(&buf.buf.text_cache, &word);
                if occs.len() >= 2 {
                    for (s_b, e_b) in occs {
                        layout_overlays.push(HighlightOverlay {
                            byte_range: s_b..e_b,
                            background: Some(word_occ_bg),
                            underline: None,
                        });
                    }
                }
            }
        // 2. Search matches (all matches + active match highlight)
        if !search_matches.is_empty() {
            let active_idx = find_match_idx.min(search_matches.len().saturating_sub(1));
            for (idx, &(_, s_c, e_c)) in search_matches.iter().enumerate() {
                let s_b = char_to_byte(&buf.buf.text_cache, s_c);
                let e_b = char_to_byte(&buf.buf.text_cache, e_c);
                let is_active = idx == active_idx;
                layout_overlays.push(HighlightOverlay {
                    byte_range: s_b..e_b,
                    background: Some(if is_active { search_active_bg } else { search_match_bg }),
                    underline: None,
                });
            }
        }
        // 3. Exact single-char matching brackets
        if let Some((b_open, b_close)) = bracket_pair {
            for pos in [b_open, b_close] {
                let s_b = char_to_byte(&buf.buf.text_cache, pos);
                if let Some(ch) = buf.buf.text_cache[s_b..].chars().next() {
                    layout_overlays.push(HighlightOverlay {
                        byte_range: s_b..(s_b + ch.len_utf8()),
                        background: Some(bracket_bg),
                        underline: Some(Stroke::new(1.0_f32, p.accent_cyan)),
                    });
                }
            }
        }

        // 3b. Multi-cursor / Ctrl+D occurrence highlights
        let mc_bg = Color32::from_rgba_unmultiplied(p.secondary.r(), p.secondary.g(), p.secondary.b(), 44);
        for &(mc_s, mc_e) in &buf.multi_cursor_ranges {
            let s_b = char_to_byte(&buf.buf.text_cache, mc_s);
            let e_b = char_to_byte(&buf.buf.text_cache, mc_e);
            if s_b < e_b {
                layout_overlays.push(HighlightOverlay {
                    byte_range: s_b..e_b,
                    background: Some(mc_bg),
                    underline: Some(Stroke::new(1.0_f32, p.secondary)),
                });
            }
        }

        // Consume Tab / Shift+Tab inside focused editor for selection-aware indentation (unless autocomplete is open)
        let editor_focused = ui.ctx().memory(|m| m.has_focus(editor_id));
        if editor_focused {
            if ui.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::D)) {
                ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
                let query = if buf.selection_chars > 0 {
                    buf.buf
                        .text_cache
                        .chars()
                        .skip(buf.selection_start_char)
                        .take(buf.selection_chars)
                        .collect::<String>()
                } else if let Some((ws, we, word)) = word_at_char_idx(&buf.buf.text_cache, buf.cursor_char_idx) {
                    buf.multi_cursor_ranges.clear();
                    buf.multi_cursor_ranges.push((ws, we));
                    *pending_select_range = Some((ws, we));
                    word
                } else {
                    String::new()
                };
                if !query.is_empty() {
                    let after = buf
                        .multi_cursor_ranges
                        .last()
                        .map_or(buf.selection_end_char, |&(_, e)| e);
                    if let Some((ns, ne)) = find_next_occurrence_char_range(&buf.buf.text_cache, after, &query)
                        && !buf.multi_cursor_ranges.contains(&(ns, ne))
                    {
                        buf.multi_cursor_ranges.push((ns, ne));
                        *pending_select_range = Some((ns, ne));
                    }
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !buf.multi_cursor_ranges.is_empty() {
                buf.multi_cursor_ranges.clear();
            }
            if ui.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowUp)) {
                ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp));
                let (ns, ne) = expand_selection_range(
                    &buf.buf.text_cache,
                    buf.selection_start_char,
                    buf.selection_end_char,
                );
                *pending_select_range = Some((ns, ne));
            }
            if let Some(gs) = ghost_suggestion
                && gs.target_file == buf.file.rel_path
                && gs.char_idx == buf.cursor_char_idx
                && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::ArrowRight))
            {
                ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowRight));
                actions.accept_ghost_word = true;
            }
        }
        let mut tab_indent_delta: Option<(bool, usize, usize)> = None;
        if editor_focused && !autocomplete_open && ui.input(|i| i.key_pressed(egui::Key::Tab)) {
            let unindent = ui.input(|i| i.modifiers.shift);
            ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab));
            let (s_ln, _) = char_idx_to_line_col(&buf.buf.text_cache, buf.selection_start_char);
            let (e_ln, _) = char_idx_to_line_col(&buf.buf.text_cache, buf.selection_end_char);
            let (start_ln, end_ln) = if buf.selection_chars > 0 {
                (s_ln.min(e_ln), s_ln.max(e_ln))
            } else {
                (buf.cursor_line, buf.cursor_line)
            };
            tab_indent_delta = Some((unindent, start_ln, end_ln));
        }
        let enter_pressed_in_editor = editor_focused && !autocomplete_open && ui.input(|i| i.key_pressed(egui::Key::Enter));

        // Build per-line diagnostic lookup for gutter icons
        let mut diag_by_line: HashMap<usize, (&'static str, String)> = HashMap::new();
        for d in &buf.diagnostics {
            let entry = diag_by_line.entry(d.line).or_insert_with(|| (if d.severity == "error" { "error" } else { "warning" }, String::new()));
            if d.severity == "error" {
                entry.0 = "error";
            }
            if !entry.1.is_empty() {
                entry.1.push('\n');
            }
            entry.1.push_str(&format!("[{}] {}", d.severity.to_uppercase(), d.message));
        }

        egui::Frame::new()
            .fill(editor_bg)
            .inner_margin(Margin { left: 0, right: 6, top: 6, bottom: 6 })
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let show_minimap = show_minimap && buf.buf.line_count() >= 12;
                    let minimap_w = if show_minimap { 50.0 } else { 0.0 };
                    let editor_area_w = (ui.available_width() - minimap_w).max(200.0);
                    let editor_viewport_h = ui.available_height();

                    ui.allocate_ui_with_layout(
                        egui::vec2(editor_area_w, editor_viewport_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            egui::ScrollArea::both()
                                .id_salt(format!("editor_scroll_{pane_id}"))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        // Left Gutter: Breakpoints / Diagnostics + Bookmarks + Line Numbers + Git Marker
                                        let line_total = buf.buf.line_count();
                                        let mono_font = egui::FontId::monospace(font_size);
                                        let row_height = ui.fonts(|f| f.row_height(&mono_font));
                                        let char_w = ui.fonts(|f| f.glyph_width(&mono_font, ' '));
                                        let dim_line_num_col = Color32::from_rgba_unmultiplied(
                                            p.on_surface_variant.r(),
                                            p.on_surface_variant.g(),
                                            p.on_surface_variant.b(),
                                            88,
                                        );
                                        let gutter_resp = egui::Frame::new()
                                            .fill(p.surface_low)
                                            .inner_margin(Margin { left: 6, right: 4, top: 0, bottom: 0 })
                                            .show(ui, |ui| {
                                                ui.vertical(|ui| {
                                                    ui.spacing_mut().item_spacing.y = 0.0;
                                                    ui.set_min_width(58.0);
                                                    ui.set_min_height((editor_viewport_h - 12.0).max(140.0));
                                            for line_no in 1..=line_total {
                                                let has_bp = buf.buf.breakpoints.contains(&line_no);
                                                let has_bm = buf.buf.bookmarks.contains(&line_no);
                                                let is_cur = line_no == buf.cursor_line;
                                                let is_exec_line = dap_state.active
                                                    && dap_state.active_file.as_deref() == Some(buf.file.rel_path.as_str())
                                                    && dap_state.current_line == Some(line_no);
                                                let gutter_mark = buf.buf.git_gutter.get(&line_no).copied();
                                                let line_diag = diag_by_line.get(&line_no);

                                                let row_resp = ui.horizontal(|ui| {
                                                    ui.set_height(row_height);
                                                    let (bp_lbl, bp_col, bp_tip) = if is_exec_line && has_bp {
                                                        ("▶", p.warning, "Paused at Checkpoint (click to remove)".to_string())
                                                    } else if is_exec_line {
                                                        ("▶", p.accent_cyan, "Current execution line".to_string())
                                                    } else if has_bp {
                                                        ("●", p.error, "Checkpoint active (click or F9 to remove)".to_string())
                                                    } else if let Some((sev, msg)) = line_diag {
                                                        if *sev == "error" {
                                                            ("✖", p.error, msg.clone())
                                                        } else {
                                                            ("▲", p.warning, msg.clone())
                                                        }
                                                    } else if has_bm {
                                                        ("◆", p.accent_cyan, "Bookmarked line (click to toggle Checkpoint)".to_string())
                                                    } else {
                                                        (" ", p.on_surface_variant, "Click or press F9 to set Checkpoint".to_string())
                                                    };
                                                    if ui
                                                        .add(
                                                            egui::Button::new(RichText::new(bp_lbl).color(bp_col).monospace().size((font_size - 2.0).max(9.0)))
                                                                .frame(false),
                                                        )
                                                        .on_hover_text(bp_tip)
                                                        .clicked()
                                                    {
                                                        buf.buf.toggle_breakpoint(line_no);
                                                        dap_state.status = format!("Checkpoints: {} active", buf.buf.breakpoints.len());
                                                        if let Some(client) = &mut dap_state.client {
                                                            let mut lines: Vec<usize> = buf.buf.breakpoints.iter().copied().collect();
                                                            lines.sort();
                                                            client.set_breakpoints(&buf.file.abs_path, &lines);
                                                        }
                                                    }
                                                    let num_col = if is_cur { p.on_surface } else { dim_line_num_col };
                                                    let num_txt = RichText::new(format!("{line_no:>4}")).color(num_col).monospace().size((font_size - 1.0).max(10.0));
                                                    let num_txt = if is_cur { num_txt.strong() } else { num_txt };
                                                    if ui.add(egui::Button::new(num_txt).frame(false)).on_hover_text("Click to toggle Bookmark").clicked() {
                                                        buf.buf.toggle_bookmark(line_no);
                                                    }
                                                    let bar_col = match gutter_mark {
                                                        Some(GutterKind::Added) => p.success,
                                                        Some(GutterKind::Modified) => p.warning,
                                                        None => Color32::TRANSPARENT,
                                                    };
                                                    let (bar_r, _) = ui.allocate_exact_size(egui::vec2(3.0, row_height), egui::Sense::hover());
                                                    if bar_col != Color32::TRANSPARENT {
                                                        ui.painter().rect_filled(bar_r, 1.0, bar_col);
                                                    }
                                                    if let Some(lc) = apex_line_cov {
                                                        let cov_bar_col = if lc.covered.contains(&line_no) {
                                                            p.success.gamma_multiply(0.85)
                                                        } else if lc.uncovered.contains(&line_no) {
                                                            p.error.gamma_multiply(0.85)
                                                        } else {
                                                            Color32::TRANSPARENT
                                                        };
                                                        let (cov_r, _) = ui.allocate_exact_size(egui::vec2(3.0, row_height), egui::Sense::hover());
                                                        if cov_bar_col != Color32::TRANSPARENT {
                                                            ui.painter().rect_filled(cov_r, 1.0, cov_bar_col);
                                                        }
                                                    }
                                                });
                                                if target_goto == Some(line_no) {
                                                    ui.scroll_to_rect(row_resp.response.rect, Some(egui::Align::Center));
                                                }
                                            }
                                                });
                                            })
                                            .response;
                                        let g_div_col = p.subtle_divider(theme_preset.is_dark());
                                        ui.painter().line_segment(
                                            [
                                                egui::pos2(gutter_resp.rect.right(), gutter_resp.rect.top() - 6.0),
                                                egui::pos2(gutter_resp.rect.right(), gutter_resp.rect.bottom().max(gutter_resp.rect.top() + editor_viewport_h)),
                                            ],
                                            Stroke::new(1.0_f32, g_div_col),
                                        );

                                        // Rope-backed Polyglot Syntax-Highlighted Code Editor
                                        let prev_cursor = buf.cursor_char_idx;
                                        let overlays_for_layout = layout_overlays;
                                        let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                                            use std::hash::{Hash, Hasher};
                                            let mut base_hasher = std::collections::hash_map::DefaultHasher::new();
                                            text.hash(&mut base_hasher);
                                            rel_path_copy.hash(&mut base_hasher);
                                            (theme_preset as u8).hash(&mut base_hasher);
                                            font_size.to_bits().hash(&mut base_hasher);
                                            let base_key = base_hasher.finish();

                                            let mut hasher = std::collections::hash_map::DefaultHasher::new();
                                            base_key.hash(&mut hasher);
                                            if word_wrap {
                                                wrap_width.to_bits().hash(&mut hasher);
                                            } else {
                                                u32::MAX.hash(&mut hasher);
                                            }
                                            for ov in &overlays_for_layout {
                                                ov.byte_range.start.hash(&mut hasher);
                                                ov.byte_range.end.hash(&mut hasher);
                                            }
                                            let key = hasher.finish();
                                            if let Some((cached_key, cached_galley)) =
                                                ui.data(|d| d.get_temp::<(u64, std::sync::Arc<egui::Galley>)>(editor_id))
                                                && cached_key == key
                                            {
                                                return cached_galley;
                                            }
                                            let base_job_id = editor_id.with("base_job");
                                            let mut job = if let Some((cached_base_key, cached_job)) =
                                                ui.data(|d| d.get_temp::<(u64, std::sync::Arc<egui::text::LayoutJob>)>(base_job_id))
                                                && cached_base_key == base_key
                                            {
                                                (*cached_job).clone()
                                            } else {
                                                let j = if text.len() > 512 * 1024 {
                                                    std::sync::Arc::new(egui::text::LayoutJob::simple(
                                                        text.to_string(),
                                                        egui::FontId::monospace(font_size),
                                                        p.on_surface,
                                                        f32::INFINITY,
                                                    ))
                                                } else {
                                                    std::sync::Arc::new(highlight_code_for_file(
                                                        text,
                                                        &rel_path_copy,
                                                        theme_preset,
                                                        font_size,
                                                    ))
                                                };
                                                ui.data_mut(|d| d.insert_temp(base_job_id, (base_key, j.clone())));
                                                (*j).clone()
                                            };
                                            job.wrap.max_width = if word_wrap { wrap_width } else { f32::INFINITY };
                                            apply_layout_overlays(&mut job, &overlays_for_layout);
                                            let galley = ui.fonts(|f| f.layout_job(job));
                                            ui.data_mut(|d| d.insert_temp(editor_id, (key, galley.clone())));
                                            galley
                                        };
                                        let edit_output = egui::TextEdit::multiline(&mut buf.buf.text_cache)
                                            .id(editor_id)
                                            .font(mono_font)
                                            .code_editor()
                                            .frame(false)
                                            .desired_width(if word_wrap { (editor_area_w - 76.0).max(200.0) } else { f32::INFINITY })
                                            .min_size(egui::vec2((editor_area_w - 76.0).max(200.0), (editor_viewport_h - 12.0).max(160.0)))
                                            .layouter(&mut layouter)
                                            .show(ui);
                                        let prev_for_edit = edit_output.response.changed().then(|| buf.buf.rope.to_string());

                                        // Paint Diagnostic Squiggles + Straight Continuous Rainbow Indent Guides
                                        let edit_rect = edit_output.response.rect;
                                        let painter = ui.painter_at(edit_rect);
                                        let gpos = edit_output.galley_pos;
                                        let galley = &edit_output.galley;
                                        let (base_x, exact_char_w) = galley
                                            .rows
                                            .iter()
                                            .find_map(|r| {
                                                if r.glyphs.len() >= 8 {
                                                    let x0 = r.glyphs[0].pos.x;
                                                    let last = r.glyphs.len() - 1;
                                                    let w = (r.glyphs[last].pos.x - x0) / (last as f32);
                                                    if w > 0.0 {
                                                        return Some((gpos.x + x0, w));
                                                    }
                                                }
                                                None
                                            })
                                            .unwrap_or((gpos.x, char_w));

                                        if !word_wrap {
                                            let lower_rel = rel_path_copy.to_lowercase();
                                            let tab_cols = if lower_rel.ends_with(".js")
                                                || lower_rel.ends_with(".ts")
                                                || lower_rel.ends_with(".tsx")
                                                || lower_rel.ends_with(".jsx")
                                                || lower_rel.ends_with(".html")
                                                || lower_rel.ends_with(".xml")
                                                || lower_rel.ends_with(".json")
                                                || lower_rel.ends_with(".css")
                                            {
                                                2usize
                                            } else {
                                                4usize
                                            };
                                            let indent_cache_id = editor_id.with("indent_levels");
                                            let indent_text_hash = {
                                                use std::hash::{Hash, Hasher};
                                                let mut h = std::collections::hash_map::DefaultHasher::new();
                                                buf.buf.text_cache.hash(&mut h);
                                                tab_cols.hash(&mut h);
                                                h.finish()
                                            };
                                            let levels_per_line: std::sync::Arc<Vec<usize>> = if let Some((cached_hash, cached_levels)) =
                                                ui.data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<usize>>)>(indent_cache_id))
                                                && cached_hash == indent_text_hash
                                            {
                                                cached_levels
                                            } else {
                                                let computed = std::sync::Arc::new(compute_continuous_indent_levels(&buf.buf.text_cache, tab_cols));
                                                ui.data_mut(|d| d.insert_temp(indent_cache_id, (indent_text_hash, computed.clone())));
                                                computed
                                            };
                                            let active_lvl = levels_per_line
                                                .get(buf.cursor_line.saturating_sub(1))
                                                .copied()
                                                .unwrap_or(0);
                                            let first_visible = galley.rows.partition_point(|r| gpos.y + r.rect.bottom() < edit_rect.top());
                                            let sticky_headers = compute_sticky_scroll_headers(
                                                &buf.buf.text_cache,
                                                &buf.symbols,
                                                first_visible + 1,
                                            );
                                            if !sticky_headers.is_empty() {
                                                let sticky_h = (sticky_headers.len() as f32) * 18.0 + 4.0;
                                                let sticky_rect = egui::Rect::from_min_size(
                                                    edit_rect.left_top(),
                                                    egui::vec2(edit_rect.width(), sticky_h),
                                                );
                                                painter.rect_filled(sticky_rect, 0.0, p.surface.gamma_multiply(0.96));
                                                painter.line_segment(
                                                    [sticky_rect.left_bottom(), sticky_rect.right_bottom()],
                                                    Stroke::new(1.0_f32, p.outline_variant),
                                                );
                                                for (si, (sln, sig)) in sticky_headers.iter().enumerate() {
                                                    let ty = sticky_rect.top() + 2.0 + (si as f32) * 18.0;
                                                    painter.text(
                                                        egui::pos2(edit_rect.left() + 8.0, ty),
                                                        egui::Align2::LEFT_TOP,
                                                        format!("{sln:>4}  {sig}"),
                                                        egui::FontId::monospace((font_size - 1.5).max(10.0)),
                                                        p.on_surface_variant,
                                                    );
                                                }
                                            }
                                            for (offset, row) in galley.rows[first_visible..].iter().enumerate() {
                                                let Some(&levels) = levels_per_line.get(first_visible + offset) else {
                                                    break;
                                                };
                                                let y_top = gpos.y + row.rect.top();
                                                let y_bot = gpos.y + row.rect.bottom();
                                                if y_top > edit_rect.bottom() {
                                                    break;
                                                }
                                                for lvl in 1..=levels {
                                                    let col_idx = lvl * tab_cols;
                                                    let gx = (base_x + (col_idx as f32) * exact_char_w).round();
                                                    if gx >= gpos.x && gx < edit_rect.right() {
                                                        let col = if lvl == active_lvl {
                                                            rainbow_guides_active[(lvl - 1) % rainbow_guides_active.len()]
                                                        } else {
                                                            rainbow_guides_dim[(lvl - 1) % rainbow_guides_dim.len()]
                                                        };
                                                        painter.line_segment(
                                                            [egui::pos2(gx, y_top), egui::pos2(gx, y_bot)],
                                                            Stroke::new(1.0_f32, col),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        // Subtle active line highlight + crisp 2px left accent bar (no full-width box lines)
                                        if let Some(cur_row) = galley.rows.get(buf.cursor_line.saturating_sub(1)) {
                                            let y_t = gpos.y + cur_row.rect.top();
                                            let y_b = gpos.y + cur_row.rect.bottom();
                                            if y_t >= edit_rect.top() && y_b <= edit_rect.bottom() {
                                                let line_rect = egui::Rect::from_min_max(
                                                    egui::pos2(edit_rect.left(), y_t),
                                                    egui::pos2(edit_rect.right(), y_b),
                                                );
                                                painter.rect_filled(line_rect, 0.0, active_line_fill);
                                                let bar_rect = egui::Rect::from_min_max(
                                                    egui::pos2(edit_rect.left(), y_t + 1.0),
                                                    egui::pos2(edit_rect.left() + 2.0, (y_b - 1.0).max(y_t + 2.0)),
                                                );
                                                painter.rect_filled(bar_rect, 1.0, p.primary_container);
                                            }
                                        }
                                        let mut rendered_inline_diag_lines: HashSet<usize> = HashSet::new();
                                        for d in &buf.diagnostics {
                                            if d.line >= 1 && !word_wrap
                                                && let (Some(raw_line), Some(row)) = (
                                                    buf.buf.text_cache.split('\n').nth(d.line - 1),
                                                    galley.rows.get(d.line - 1),
                                                ) {
                                                    let lead_cols = raw_line.chars().take_while(|c| c.is_whitespace()).count();
                                                    let trim_len = raw_line.trim_end().chars().count();
                                                    let squiggle_col = if d.severity == "error" { p.error } else { p.warning };
                                                    if lead_cols < trim_len {
                                                        let x_start = row
                                                            .glyphs
                                                            .get(lead_cols)
                                                            .map(|g| gpos.x + g.pos.x)
                                                            .unwrap_or(gpos.x + (lead_cols as f32) * exact_char_w);
                                                        let x_end = (gpos.x + row.rect.right()).min(edit_rect.right());
                                                        let base_y = gpos.y + row.rect.bottom() - 2.0;
                                                        if base_y >= edit_rect.top() && base_y <= edit_rect.bottom() && x_end > x_start + 2.0 {
                                                            let mut pts = Vec::new();
                                                            let step = 3.0_f32;
                                                            let mut x = x_start;
                                                            let mut up = false;
                                                            while x <= x_end {
                                                                pts.push(egui::pos2(x, if up { base_y - 1.5 } else { base_y }));
                                                                x += step;
                                                                up = !up;
                                                            }
                                                            if pts.len() >= 2 {
                                                                painter.add(egui::Shape::line(pts, Stroke::new(1.1_f32, squiggle_col)));
                                                            }
                                                        }
                                                    }
                                                    // Subtle inline end-of-line diagnostic message (first diagnostic per line)
                                                    if rendered_inline_diag_lines.insert(d.line) {
                                                        let msg_x = gpos.x + row.rect.right() + 14.0;
                                                        let msg_y = gpos.y + row.rect.center().y;
                                                        if msg_x + 40.0 < edit_rect.right()
                                                            && msg_y >= edit_rect.top()
                                                            && msg_y <= edit_rect.bottom()
                                                        {
                                                            let inline_col = Color32::from_rgba_unmultiplied(
                                                                squiggle_col.r(),
                                                                squiggle_col.g(),
                                                                squiggle_col.b(),
                                                                185,
                                                            );
                                                            let prefix = if d.severity == "error" { "✖" } else { "▲" };
                                                            let short_msg: String = d.message.chars().take(72).collect();
                                                            painter.text(
                                                                egui::pos2(msg_x, msg_y),
                                                                egui::Align2::LEFT_CENTER,
                                                                format!("{prefix} {short_msg}"),
                                                                egui::FontId::monospace((font_size - 1.5).max(10.0)),
                                                                inline_col,
                                                            );
                                                        }
                                                    }
                                                }
                                        }

                                        // Right-Click Modern IDE Context Menu
                                        let word_under_cursor = word_at_char_idx(&buf.buf.text_cache, buf.cursor_char_idx).map(|(_, _, w)| w);
                                        let selected_snippet = if buf.selection_chars > 0 {
                                            let s = buf.selection_start_char.min(buf.selection_end_char);
                                            let e = buf.selection_start_char.max(buf.selection_end_char);
                                            Some(buf.buf.text_cache.chars().skip(s).take(e - s).collect::<String>())
                                        } else {
                                            None
                                        };
                                        edit_output.response.context_menu(|ui| {
                                            ui.set_min_width(210.0);
                                            let can_undo = !buf.buf.undo_stack.is_empty();
                                            let can_redo = !buf.buf.redo_stack.is_empty();
                                            if ui.add_enabled(can_undo, egui::Button::new("Undo  (Ctrl+Z)")).clicked() {
                                                actions.undo_file = true;
                                                ui.close_menu();
                                            }
                                            if ui.add_enabled(can_redo, egui::Button::new("Redo  (Ctrl+Y)")).clicked() {
                                                actions.redo_file = true;
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            let has_sel = buf.selection_chars > 0;
                                            if ui.add_enabled(has_sel, egui::Button::new("Cut  (Ctrl+X)")).clicked() {
                                                actions.cut_selection = true;
                                                ui.close_menu();
                                            }
                                            if ui.add_enabled(has_sel, egui::Button::new("Copy  (Ctrl+C)")).clicked() {
                                                actions.copy_selection = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("Paste  (Ctrl+V)").clicked() {
                                                actions.paste_clipboard = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("Select All  (Ctrl+A)").clicked() {
                                                actions.select_all = true;
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui.button("Go to Definition  (F12)").clicked() {
                                                actions.go_to_definition = true;
                                                ui.close_menu();
                                            }
                                            if let Some(ref w) = word_under_cursor
                                                && ui.button(format!("Find All References to `{w}`")).clicked() {
                                                    actions.find_references = Some(w.clone());
                                                    ui.close_menu();
                                                }
                                            ui.separator();
                                            if ui.button("Toggle Line Comment  (Ctrl+/)").clicked() {
                                                actions.toggle_comment = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("Duplicate Line  (Ctrl+D)").clicked() {
                                                actions.duplicate_line = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("Delete Line  (Ctrl+Shift+K)").clicked() {
                                                actions.delete_line = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("Format Document  (Alt+Shift+F)").clicked() {
                                                actions.should_format = true;
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui.button("Toggle Breakpoint").clicked() {
                                                buf.buf.toggle_breakpoint(buf.cursor_line);
                                                dap_state.status = format!("Breakpoints: {} active", buf.buf.breakpoints.len());
                                                ui.close_menu();
                                            }
                                            if ui.button("Toggle Bookmark  (F2)").clicked() {
                                                actions.toggle_bookmark_line = Some(buf.cursor_line);
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui.button("SF: Validate File (Dry-Run)").clicked() {
                                                actions.sf_validate_file = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("SF: Deploy File").clicked() {
                                                actions.sf_deploy_file = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("SF: Retrieve File").clicked() {
                                                actions.sf_retrieve_file = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("SF: Diff Against Org").clicked() {
                                                actions.sf_diff_org = true;
                                                ui.close_menu();
                                            }
                                            if ui.button("SF: Delete From Org").clicked() {
                                                actions.sf_delete_org = true;
                                                ui.close_menu();
                                            }
                                            if crate::sf_perm_builder::is_grantable_metadata_file(&buf.file.rel_path)
                                                && ui.button("Grant Access in Permission Set / Profile...").clicked() {
                                                    actions.sf_grant_access = true;
                                                    ui.close_menu();
                                                }
                                            ui.separator();
                                            let ai_label = if selected_snippet.is_some() {
                                                "Ask Bille's AI about Selection"
                                            } else {
                                                "Ask Bille's AI about Current Line"
                                            };
                                            if ui.button(ai_label).clicked() {
                                                let ctx_txt = selected_snippet.clone().unwrap_or_else(|| {
                                                    buf.buf.text_cache.lines().nth(buf.cursor_line.saturating_sub(1)).unwrap_or("").to_string()
                                                });
                                                actions.ask_ai_selection = Some(format!(
                                                    "Explain and suggest improvements for `{}` around line {}:\n```\n{}\n```",
                                                    buf.file.rel_path, buf.cursor_line, ctx_txt
                                                ));
                                                ui.close_menu();
                                            }
                                        });

                                        // Inline Ctrl+K AI Floating Prompt + Inline Diff anchored to cursor/selection
                                        if let Some(ref mut ai) = inline_ai
                                            && ai.open && ai.target_file == buf.file.rel_path {
                                                let anchor_row = galley.rows.get(ai.anchor_line.saturating_sub(1));
                                                let (anchor_y, target_rect) = if let Some(r) = anchor_row {
                                                    let yt = gpos.y + r.rect.top();
                                                    let yb = gpos.y + r.rect.bottom();
                                                    (
                                                        (yb + 6.0).clamp(edit_rect.top() + 10.0, (edit_rect.bottom() - 40.0).max(edit_rect.top() + 10.0)),
                                                        Some(egui::Rect::from_min_max(
                                                            egui::pos2(edit_rect.left(), yt),
                                                            egui::pos2(edit_rect.right(), yb),
                                                        )),
                                                    )
                                                } else {
                                                    (edit_rect.top() + 36.0, None)
                                                };
                                                if let Some(tr) = target_rect {
                                                    let tint = Color32::from_rgba_unmultiplied(p.secondary.r(), p.secondary.g(), p.secondary.b(), 26);
                                                    painter.rect_filled(tr, 2.0, tint);
                                                }
                                                let anchor_x = (gpos.x + 24.0).min((edit_rect.right() - 450.0).max(edit_rect.left() + 8.0));
                                                let area_id = ui.make_persistent_id(format!("inline_ai_area_{pane_id}"));
                                                let mut close_inline = false;
                                                let mut accept_inline = false;
                                                let mut trigger_generate = false;
                                                egui::Area::new(area_id)
                                                    .order(egui::Order::Foreground)
                                                    .fixed_pos(egui::pos2(anchor_x, anchor_y))
                                                    .show(ui.ctx(), |ui| {
                                                        egui::Frame::new()
                                                            .fill(p.surface_high)
                                                            .stroke(Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.55)))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .shadow(egui::Shadow {
                                                                offset: [0, 8],
                                                                blur: 20,
                                                                spread: 0,
                                                                color: Color32::from_black_alpha(120),
                                                            })
                                                            .inner_margin(Margin::same(10))
                                                            .show(ui, |ui| {
                                                                ui.set_width(430.0);
                                                                ui.horizontal(|ui| {
                                                                    ui.label(RichText::new("✦ Inline AI").color(p.secondary).strong().size(11.0));
                                                                    ui.monospace(RichText::new(format!("Ln {}", ai.anchor_line)).color(p.on_surface_variant).size(10.2));
                                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                        if ui.add(egui::Button::new(RichText::new("×").color(p.on_surface_variant)).frame(false)).clicked() {
                                                                            close_inline = true;
                                                                        }
                                                                        for (lbl, preset) in [("Guard", "Add try/catch guard"), ("Doc", "Add doc comment"), ("Test", "Generate unit test"), ("Fix", "Fix diagnostic")] {
                                                                            if ui.small_button(lbl).clicked() {
                                                                                ai.prompt = preset.to_string();
                                                                                trigger_generate = true;
                                                                            }
                                                                        }
                                                                    });
                                                                });
                                                                ui.add_space(6.0);
                                                                ui.horizontal(|ui| {
                                                                    let resp = ui.add(
                                                                        egui::TextEdit::singleline(&mut ai.prompt)
                                                                            .desired_width(340.0)
                                                                            .hint_text("Edit selection or line (e.g. 'Add null guard', 'Write test')..."),
                                                                    );
                                                                    if ai.focus_requested {
                                                                        resp.request_focus();
                                                                        ai.focus_requested = false;
                                                                    }
                                                                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                                        trigger_generate = true;
                                                                    }
                                                                    let gen_btn = egui::Button::new(RichText::new("Edit").color(p.on_secondary_container).strong().size(11.0))
                                                                        .fill(p.secondary_container)
                                                                        .stroke(Stroke::NONE);
                                                                    if ui.button("Edit").clicked() || ui.add(gen_btn).clicked() {
                                                                        trigger_generate = true;
                                                                    }
                                                                });
                                                                if ai.generating {
                                                                    ui.add_space(4.0);
                                                                    ui.horizontal(|ui| {
                                                                        ui.spinner();
                                                                        ui.label(RichText::new("Generating edit...").color(p.secondary).size(10.5));
                                                                    });
                                                                }
                                                                if let Some(ref proposed) = ai.proposed_slice {
                                                                    ui.add_space(6.0);
                                                                    egui::Frame::new()
                                                                        .fill(p.surface_lowest)
                                                                        .corner_radius(CornerRadius::same(6))
                                                                        .inner_margin(Margin::same(6))
                                                                        .show(ui, |ui| {
                                                                            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                                                                                let rem_bg = Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 26);
                                                                                let add_bg = Color32::from_rgba_unmultiplied(p.success.r(), p.success.g(), p.success.b(), 26);
                                                                                for line in ai.original_slice.lines().take(6) {
                                                                                    egui::Frame::new().fill(rem_bg).inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| {
                                                                                        ui.set_min_width(ui.available_width());
                                                                                        ui.monospace(RichText::new(format!("- {line}")).color(p.error).size(10.5));
                                                                                    });
                                                                                }
                                                                                for line in proposed.lines().take(8) {
                                                                                    egui::Frame::new().fill(add_bg).inner_margin(Margin::symmetric(4, 1)).show(ui, |ui| {
                                                                                        ui.set_min_width(ui.available_width());
                                                                                        ui.monospace(RichText::new(format!("+ {line}")).color(p.success).size(10.5));
                                                                                    });
                                                                                }
                                                                            });
                                                                        });
                                                                    ui.add_space(6.0);
                                                                    let preflight_count = ai
                                                                        .proposed_full
                                                                        .as_deref()
                                                                        .map(|full| run_local_diagnostics(&buf.file.rel_path, full).len())
                                                                        .unwrap_or(0);
                                                                    ui.horizontal(|ui| {
                                                                        if ui.input(|i| i.key_pressed(egui::Key::Tab)) {
                                                                            accept_inline = true;
                                                                        }
                                                                        if ui
                                                                            .add(
                                                                                egui::Button::new(RichText::new("✓ Accept (Tab)").color(p.on_primary).strong().size(11.0))
                                                                                    .fill(p.success)
                                                                                    .stroke(Stroke::NONE),
                                                                            )
                                                                            .clicked()
                                                                        {
                                                                            accept_inline = true;
                                                                        }
                                                                        if preflight_count == 0 {
                                                                            ui.label(RichText::new("✓ SF Preflight OK").color(p.success).size(10.0).strong());
                                                                        } else {
                                                                            ui.label(RichText::new(format!("⚠ {preflight_count} Issue(s)")).color(p.warning).size(10.0).strong());
                                                                        }
                                                                        if ui.button("Reject (Esc)").clicked() {
                                                                            close_inline = true;
                                                                        }
                                                                        if ui.small_button("Escalate to Harness").on_hover_text("Promote this task to Harness Agent mode").clicked() {
                                                                            actions.escalate_inline_ai_prompt = Some(ai.prompt.clone());
                                                                            close_inline = true;
                                                                        }
                                                                    });
                                                                }
                                                            });
                                                    });
                                                if trigger_generate && !ai.prompt.trim().is_empty() {
                                                    let (pslice, pfull) = Self::generate_inline_ai_edit(
                                                        &ai.prompt,
                                                        &buf.file.rel_path,
                                                        &buf.buf.text_cache,
                                                        &ai.original_slice,
                                                        ai.selection_range,
                                                        &buf.diagnostics,
                                                    );
                                                    ai.generating = true;
                                                    ai.proposed_slice = None;
                                                    ai.proposed_full = None;
                                                    spawn_inline_ai(
                                                        tx.clone(),
                                                        ai_config.clone(),
                                                        buf.file.rel_path.clone(),
                                                        ai.anchor_line,
                                                        ai.prompt.clone(),
                                                        buf.buf.text_cache.clone(),
                                                        ai.original_slice.clone(),
                                                        ai.selection_range,
                                                        pslice,
                                                        pfull,
                                                    );
                                                }
                                                if accept_inline {
                                                    if let Some(next_full) = ai.proposed_full.take() {
                                                        let prev_txt = buf.buf.text_cache.clone();
                                                        buf.buf.text_cache = next_full;
                                                        buf.buf.apply_edit(prev_txt);
                                                        buf.dirty = true;
                                                        buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                                                        buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                                                        buf.diagnostics.extend(run_local_metadata_preflight(workspace_root, &buf.file.rel_path, &buf.buf.text_cache));
                                                        actions.changed = true;
                                                    }
                                                    close_inline = true;
                                                }
                                                if close_inline {
                                                    **ai = InlineAiState::default();
                                                }
                                            }

                                        if let Some((sel_start, sel_end)) = target_sel {
                                            let mut state = edit_output.state.clone();
                                            state.cursor.set_char_range(Some(CCursorRange::two(
                                                CCursor::new(sel_start),
                                                CCursor::new(sel_end),
                                            )));
                                            state.store(ui.ctx(), editor_id);
                                            let (ln, col) = char_idx_to_line_col(&buf.buf.text_cache, sel_start);
                                            buf.cursor_line = ln;
                                            buf.cursor_col = col;
                                            buf.cursor_char_idx = sel_start;
                                            buf.selection_start_char = sel_start.min(sel_end);
                                            buf.selection_end_char = sel_start.max(sel_end);
                                            buf.selection_chars = sel_start.abs_diff(sel_end);
                                            edit_output.response.request_focus();
                                        } else if let Some(target_ln) = target_goto {
                                            let char_off = line_to_char_idx(&buf.buf.text_cache, target_ln);
                                            let mut state = edit_output.state.clone();
                                            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(char_off))));
                                            state.store(ui.ctx(), editor_id);
                                            buf.cursor_line = target_ln;
                                            buf.cursor_col = 1;
                                            buf.cursor_char_idx = char_off;
                                            buf.selection_start_char = char_off;
                                            buf.selection_end_char = char_off;
                                            buf.selection_chars = 0;
                                            edit_output.response.request_focus();
                                        } else if request_focus {
                                            edit_output.response.request_focus();
                                        } else if let Some(range) = edit_output.cursor_range {
                                            let primary_idx = range.primary.ccursor.index;
                                            let secondary_idx = range.secondary.ccursor.index;
                                            let (ln, col) = char_idx_to_line_col(&buf.buf.text_cache, primary_idx);
                                            buf.cursor_line = ln;
                                            buf.cursor_col = col;
                                            buf.cursor_char_idx = primary_idx;
                                            buf.selection_start_char = primary_idx.min(secondary_idx);
                                            buf.selection_end_char = primary_idx.max(secondary_idx);
                                            buf.selection_chars = primary_idx.abs_diff(secondary_idx);
                                            let caret_local = edit_output.galley.pos_from_cursor(&range.primary);
                                            buf.caret_screen_pos = Some(edit_output.galley_pos + egui::vec2(caret_local.min.x, caret_local.max.y));
                                            if let Some(gs) = ghost_suggestion
                                                && gs.target_file == buf.file.rel_path && gs.char_idx == buf.cursor_char_idx {
                                                    let first_line = gs.text.lines().next().unwrap_or("");
                                                    let ghost_pos = edit_output.galley_pos + egui::vec2(caret_local.min.x + 2.0, caret_local.min.y);
                                                    painter.text(
                                                        ghost_pos,
                                                        egui::Align2::LEFT_TOP,
                                                        format!("{first_line}  [Tab / Ctrl+→]"),
                                                        egui::FontId::monospace(font_size),
                                                        p.on_surface_variant.gamma_multiply(0.60),
                                                    );
                                                }
                                        }

                                        // Apply selection-aware Tab / Shift+Tab indentation
                                        if let Some((unindent, start_ln, end_ln)) = tab_indent_delta {
                                            let prev_tab = buf.buf.text_cache.clone();
                                            let (next_txt, first_delta, total_delta) =
                                                indent_lines_range(&buf.buf.text_cache, start_ln, end_ln, unindent);
                                            if next_txt != prev_tab {
                                                buf.buf.text_cache = next_txt;
                                                buf.buf.apply_edit(prev_tab);
                                                buf.dirty = true;
                                                actions.changed = true;
                                                let mut state = edit_output.state.clone();
                                                if buf.selection_chars > 0 {
                                                    let new_s = (buf.selection_start_char as isize + first_delta).max(0) as usize;
                                                    let new_e = (buf.selection_end_char as isize + total_delta).max(new_s as isize) as usize;
                                                    state.cursor.set_char_range(Some(CCursorRange::two(
                                                        CCursor::new(new_s),
                                                        CCursor::new(new_e),
                                                    )));
                                                    buf.selection_start_char = new_s;
                                                    buf.selection_end_char = new_e;
                                                    buf.cursor_char_idx = new_e;
                                                } else {
                                                    let new_pos = (buf.cursor_char_idx as isize + first_delta).max(0) as usize;
                                                    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_pos))));
                                                    buf.cursor_char_idx = new_pos;
                                                }
                                                state.store(ui.ctx(), editor_id);
                                            }
                                        }

                                        if let Some(prev) = prev_for_edit {
                                            // Smart Enter (with `{|}` expansion) or Auto-Close / Overtype / Pair Backspace
                                            let smart_edit = if enter_pressed_in_editor {
                                                apply_smart_enter(&buf.buf.text_cache, buf.cursor_char_idx)
                                            } else {
                                                apply_auto_pair_edit(&prev, &buf.buf.text_cache, buf.cursor_char_idx)
                                            };
                                            let is_smart = smart_edit.is_some();
                                            if let Some((next_txt, new_pos)) = smart_edit {
                                                buf.buf.text_cache = next_txt;
                                                let mut state = edit_output.state.clone();
                                                state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(new_pos))));
                                                state.store(ui.ctx(), editor_id);
                                                buf.cursor_char_idx = new_pos;
                                                buf.selection_start_char = new_pos;
                                                buf.selection_end_char = new_pos;
                                                buf.selection_chars = 0;
                                                let (ln, col) = char_idx_to_line_col(&buf.buf.text_cache, new_pos);
                                                buf.cursor_line = ln;
                                                buf.cursor_col = col;
                                            }

                                            // Auto-trigger / live-update autocomplete on `.` or while popup is open
                                            let typed_char = buf.cursor_char_idx.checked_sub(1).and_then(|ci| buf.buf.text_cache.chars().nth(ci));
                                            if autocomplete_open || typed_char == Some('.') {
                                                actions.trigger_autocomplete = true;
                                            }

                                            buf.buf.apply_edit_with_cursor(
                                                prev,
                                                prev_cursor,
                                                ui.input(|i| i.time),
                                                is_smart,
                                            );
                                            buf.dirty = true;
                                            actions.changed = true;
                                            if !buf.is_scratchpad {
                                                write_wal(workspace_root, &buf.file.rel_path, &buf.buf.text_cache);
                                            }
                                            buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                                            buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                                            buf.diagnostics.extend(run_local_metadata_preflight(
                                                workspace_root,
                                                &buf.file.rel_path,
                                                &buf.buf.text_cache,
                                            ));
                                            if buf.file.kind == SfFileKind::FlowMetadata {
                                                buf.flow_nodes = parse_flow_nodes(&buf.buf.text_cache);
                                            }
                                            logs.truncate(500);
                                        }
                                    });
                                });
                        },
                    );

                    if show_minimap
                        && let Some(clicked_ln) = render_minimap(
                            ui,
                            &buf.buf.text_cache,
                            buf.cursor_line,
                            &search_hit_lines,
                            &buf.buf.bookmarks,
                            &buf.buf.breakpoints,
                            &buf.buf.git_gutter,
                            &buf.diagnostics,
                            p,
                        ) {
                            actions.goto_line = Some(clicked_ln);
                        }
                });
            });

        actions
    }

    pub(super) fn apply_pane_actions(&mut self, ctx: &egui::Context, buf_idx: usize, mut act: BufferPaneActions) {
        if act.changed {
            // Keep LSP-published diagnostics visible after local re-analysis
            if let Some(buf) = self.open_buffers.get_mut(buf_idx)
                && let Some(lsp_diags) = self.lsp_diagnostics.get(&buf.file.rel_path) {
                    buf.diagnostics.extend(lsp_diags.iter().cloned());
                }
            // VS Code-style as-you-type completion when a language server is attached
            if !act.trigger_autocomplete
                && let Some(buf) = self.open_buffers.get(buf_idx)
                    && self.lsp_ready_lang(&buf.file.rel_path).is_some() {
                        let typed = buf.cursor_char_idx.checked_sub(1).and_then(|ci| buf.buf.text_cache.chars().nth(ci));
                        if typed.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                            act.trigger_autocomplete = true;
                        }
                    }
        }
        if act.should_save {
            self.save_buffer_at(buf_idx);
        } else if act.changed && self.auto_save
            && let Some(b) = self.open_buffers.get(buf_idx)
                && !b.is_scratchpad {
                    self.save_buffer_at(buf_idx);
                }
        if act.should_format {
            self.format_buffer_at(buf_idx);
        }
        if let Some(ln) = act.toggle_bookmark_line
            && let Some(buf) = self.open_buffers.get_mut(buf_idx) {
                let added = buf.buf.toggle_bookmark(ln);
                self.toast(
                    ToastKind::Info,
                    "Bookmark",
                    if added { format!("Bookmarked line {ln}") } else { format!("Cleared line {ln}") },
                );
            }
        if let Some(ln) = act.goto_line {
            self.pending_goto_line = Some(ln);
        }
        if let Some(diag_idx) = act.quick_fix_idx {
            self.apply_quick_fix_at(buf_idx, diag_idx);
        }
        if act.font_delta != 0.0 {
            self.editor_font_size = (self.editor_font_size + act.font_delta).clamp(10.0, 22.0);
            self.persist_editor_prefs();
        }
        if act.toggle_wrap {
            self.word_wrap = !self.word_wrap;
            self.persist_editor_prefs();
        }
        if act.toggle_minimap {
            self.show_minimap = !self.show_minimap;
            self.persist_editor_prefs();
        }
        if act.changed {
            self.last_edit_time = self.last_time;
            self.ghost_requested_for_edit = false;
            self.ghost_suggestion = None;
            if let Some(buf) = self.open_buffers.get_mut(buf_idx)
                && (buf.file.rel_path.ends_with(".js") || buf.file.rel_path.ends_with(".ts"))
            {
                let lwc_diags = crate::lwc_validator::validate_lwc_contracts(
                    &self.workspace_root,
                    &buf.file.rel_path,
                    &buf.buf.text_cache,
                    &self.schema_cache,
                );
                buf.diagnostics.retain(|d| !d.message.starts_with("LWC "));
                buf.diagnostics.extend(lwc_diags);
            }
        }
        if act.copy_path
            && let Some(buf) = self.open_buffers.get(buf_idx) {
                let rel = buf.file.rel_path.clone();
                self.logs.push(format!("[clipboard] Copied {rel}"));
                self.toast(ToastKind::Success, "Copied Path", rel);
            }
        if act.run_apex_tests && self.busy_task.is_none() {
            let class_name = self
                .open_buffers
                .get(buf_idx)
                .map(|b| b.file.name.trim_end_matches(".cls").trim_end_matches(".trigger").to_string())
                .unwrap_or_default();
            self.busy_task = Some(format!("sf apex test {class_name}"));
            self.bottom_tab = BottomTab::Tests;
            self.show_terminal = true;
            spawn_run_unit_tests(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                TestFramework::Apex,
                if class_name.is_empty() { None } else { Some(class_name) },
            );
        }
        if act.open_deploy_wizard {
            if let Some(buf) = self.open_buffers.get(buf_idx) {
                self.deploy_workflow.selected_paths.insert(buf.file.rel_path.clone());
            }
            self.deploy_workflow.open = true;
        }
        if act.open_merge_resolver
            && let Some(buf) = self.open_buffers.get(buf_idx) {
                let hunks = parse_merge_conflicts(&buf.buf.text_cache);
                if !hunks.is_empty() {
                    self.merge_resolver = Some(MergeConflictWindowState {
                        rel_path: buf.file.rel_path.clone(),
                        original_text: buf.buf.text_cache.clone(),
                        hunks,
                        selected_hunk: 0,
                    });
                }
            }
        if act.refresh_apex_coverage {
            crate::harness_bridge::spawn_sf_fetch_apex_coverage(
                self.tx.clone(),
                self.selected_org.clone(),
            );
        }
        if act.cover_uncovered_branches
            && let Some(buf) = self.open_buffers.get(buf_idx)
        {
            let class_name = buf
                .file
                .name
                .strip_suffix(".cls")
                .or_else(|| buf.file.name.strip_suffix(".trigger"))
                .unwrap_or(&buf.file.name);
            let ranges = self
                .apex_line_coverage
                .get(class_name)
                .map(|c| crate::test_suite::format_uncovered_ranges(&c.uncovered))
                .unwrap_or_default();
            self.agent_prompt = format!(
                "Write/extend Apex unit tests to cover uncovered branches in `{}` (@file:{}) on lines: {}.\nEnsure >= 75% code coverage and meaningful assertions.",
                class_name, buf.file.rel_path, ranges
            );
            self.show_right_panel = true;
            self.right_panel_tab = RightPanelTab::Chat;
        }
        if let Some(inline_prompt) = act.escalate_inline_ai_prompt
            && let Some(buf) = self.open_buffers.get(buf_idx)
        {
            self.agent_prompt = format!("{} (@file:{})", inline_prompt.trim(), buf.file.rel_path);
            self.show_right_panel = true;
            self.right_panel_tab = RightPanelTab::Chat;
        }
        if act.sf_validate_file
            && let Some(rel) = self.open_buffers.get(buf_idx).map(|b| b.file.rel_path.clone()) {
                self.trigger_sf_deploy_file(rel, true);
            }
        if act.sf_deploy_file
            && let Some(rel) = self.open_buffers.get(buf_idx).map(|b| b.file.rel_path.clone()) {
                self.trigger_sf_deploy_file(rel, false);
            }
        if act.sf_retrieve_file
            && let Some(rel) = self.open_buffers.get(buf_idx).map(|b| b.file.rel_path.clone()) {
                self.trigger_sf_retrieve_file(rel);
            }
        if let Some(code) = act.sf_run_apex && self.busy_task.is_none() {
            let target_org = crate::sf_debug_center::extract_anon_apex_target_org(&code)
                .or_else(|| self.apex_exec_target_org.clone())
                .unwrap_or_else(|| self.selected_org.clone());
            self.busy_task = Some("sf apex run".to_string());
            spawn_sf_anon_apex(self.tx.clone(), self.workspace_root.clone(), target_org, code);
        }
        if let Some(_code) = act.sf_debug_apex {
            self.bottom_tab = BottomTab::ApexExecution;
            self.show_terminal = true;
            if self.busy_task.is_none() {
                let target_org = self
                    .apex_exec_logs_target_org
                    .clone()
                    .unwrap_or_else(|| self.selected_org.clone());
                self.busy_task = Some("Fetch Debug Logs".to_string());
                spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), target_org);
            }
        }
        if let Some((query, dir_tooling)) = act.sf_run_soql && self.busy_task.is_none() {
            let trimmed = query.trim().trim_end_matches(';').to_string();
            let target_org = self.soql_target_org.clone().unwrap_or_else(|| self.selected_org.clone());
            let use_tooling = dir_tooling || self.soql_use_tooling;
            self.busy_task = Some("SOQL Query".to_string());
            crate::harness_bridge::spawn_sf_soql_query_with_api(self.tx.clone(), self.workspace_root.clone(), target_org, trimmed, use_tooling);
        }
        if act.sf_set_apex_target_org || act.sf_set_soql_target_org {
            self.show_org_manager = true;
        }
        if act.sf_toggle_soql_tooling {
            self.soql_use_tooling = !self.soql_use_tooling;
            self.toast(
                ToastKind::Info,
                "SOQL API",
                if self.soql_use_tooling { "Switched to Tooling API" } else { "Switched to Standard REST API" },
            );
        }
        if act.sf_diff_org
            && let Some(rel) = self.open_buffers.get(buf_idx).map(|b| b.file.rel_path.clone()) {
                self.trigger_diff_against_org(rel);
            }
        if act.sf_delete_org
            && let Some(rel) = self.open_buffers.get(buf_idx).map(|b| b.file.rel_path.clone()) {
                self.trigger_delete_from_org(rel);
            }
        if act.sf_grant_access
            && let Some(rel) = self.open_buffers.get(buf_idx).map(|b| b.file.rel_path.clone()) {
                self.trigger_grant_access_modal(rel);
            }
        if act.undo_file {
            self.active_tab = buf_idx;
            self.perform_undo();
        }
        if act.redo_file {
            self.active_tab = buf_idx;
            self.perform_redo();
        }
        if act.copy_selection
            && let Some(buf) = self.open_buffers.get(buf_idx)
                && buf.selection_chars > 0 {
                    let s = buf.selection_start_char;
                    let e = buf.selection_end_char;
                    let sel: String = buf.buf.text_cache.chars().skip(s).take(e.saturating_sub(s)).collect();
                    ctx.copy_text(sel);
                }
        if act.cut_selection
            && let Some(buf) = self.open_buffers.get_mut(buf_idx)
                && buf.selection_chars > 0 {
                    let s_c = buf.selection_start_char;
                    let e_c = buf.selection_end_char;
                    let chars: Vec<char> = buf.buf.text_cache.chars().collect();
                    let sel: String = chars[s_c..e_c.min(chars.len())].iter().collect();
                    ctx.copy_text(sel);
                    let s_b: usize = chars[..s_c.min(chars.len())].iter().map(|c| c.len_utf8()).sum();
                    let e_b: usize = chars[..e_c.min(chars.len())].iter().map(|c| c.len_utf8()).sum();
                    let prev = buf.buf.text_cache.clone();
                    buf.buf.text_cache.replace_range(s_b..e_b, "");
                    buf.buf.apply_edit_with_cursor(prev, s_c, ctx.input(|i| i.time), true);
                    buf.dirty = true;
                    if !buf.is_scratchpad {
                        write_wal(&self.workspace_root, &buf.file.rel_path, &buf.buf.text_cache);
                    }
                    buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                    buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                    self.pending_select_range = Some((s_c, s_c));
                }
        if act.paste_clipboard {
            ctx.input_mut(|i| {
                i.events.push(egui::Event::Key {
                    key: egui::Key::V,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                });
            });
            self.request_editor_focus = true;
        }
        if act.select_all
            && let Some(buf) = self.open_buffers.get(buf_idx) {
                let len = buf.buf.text_cache.chars().count();
                self.pending_select_range = Some((0, len));
            }
        if act.open_debug_logs && self.busy_task.is_none() {
            self.busy_task = Some("sf apex list log".to_string());
            spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
        }
        if let Some(prompt) = act.ai_draft_suggestion {
            self.show_right_panel = true;
            self.agent_sessions.active_mut().mode = AgentMode::Agent;
            self.agent_prompt = prompt;
            self.dispatch_agent();
        }
        if act.dismiss_ai_suggestion
            && let Some(buf) = self.open_buffers.get(buf_idx) {
                self.dismissed_ai_suggestion_file = Some(buf.file.rel_path.clone());
            }
        if act.accept_ghost_word
            && let Some(gs) = self.ghost_suggestion.take()
            && let Some(buf) = self.open_buffers.get_mut(buf_idx)
            && gs.target_file == buf.file.rel_path
        {
            let (word_chunk, rest) = accept_ghost_next_word(&gs.text);
            if !word_chunk.is_empty() {
                let prev = buf.buf.text_cache.clone();
                let byte_pos = buf
                    .buf
                    .text_cache
                    .char_indices()
                    .nth(gs.char_idx)
                    .map_or(buf.buf.text_cache.len(), |(b, _)| b);
                buf.buf.text_cache.insert_str(byte_pos, word_chunk);
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                let next_char = gs.char_idx + word_chunk.chars().count();
                self.pending_select_range = Some((next_char, next_char));
                if !rest.is_empty() {
                    self.ghost_suggestion = Some(GhostSuggestion {
                        target_file: gs.target_file,
                        char_idx: next_char,
                        text: rest.to_string(),
                    });
                }
            }
        }
        if act.go_to_definition {
            self.push_jump_location();
            self.go_to_definition_at(buf_idx);
        }
        if let Some(word) = act.find_references {
            self.find_references_for_symbol(&word);
        }
        if act.toggle_comment {
            self.toggle_comment_for_buffer(buf_idx);
        }
        if act.duplicate_line
            && let Some(buf) = self.open_buffers.get_mut(buf_idx) {
                let prev = buf.buf.text_cache.clone();
                let (next_txt, ln) = duplicate_line_at(&buf.buf.text_cache, buf.cursor_line);
                buf.buf.text_cache = next_txt;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.pending_goto_line = Some(ln);
            }
        if act.delete_line {
            self.delete_lines_for_buffer(buf_idx);
        }
        if act.trigger_autocomplete {
            self.refresh_autocomplete(buf_idx, false);
        }
        if let Some(prompt) = act.ask_ai_selection {
            self.show_right_panel = true;
            self.agent_sessions.active_mut().mode = AgentMode::Ask;
            self.agent_prompt = prompt;
            self.dispatch_agent();
        }
    }

    pub(super) fn selected_line_bounds(buf: &OpenBuffer) -> (usize, usize) {
        if buf.selection_chars > 0 {
            let (s_ln, _) = char_idx_to_line_col(&buf.buf.text_cache, buf.selection_start_char);
            let (e_ln, _) = char_idx_to_line_col(&buf.buf.text_cache, buf.selection_end_char);
            (s_ln.min(e_ln), s_ln.max(e_ln))
        } else {
            (buf.cursor_line, buf.cursor_line)
        }
    }

    pub(super) fn toggle_comment_for_buffer(&mut self, buf_idx: usize) {
        if let Some(buf) = self.open_buffers.get_mut(buf_idx) {
            let (s_ln, e_ln) = Self::selected_line_bounds(buf);
            let prev = buf.buf.text_cache.clone();
            let (next_txt, ln) = toggle_line_comment_range(&buf.buf.text_cache, s_ln, e_ln, &buf.file.rel_path);
            if next_txt != prev {
                buf.buf.text_cache = next_txt;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.pending_goto_line = Some(ln);
            }
        }
    }

    pub(super) fn delete_lines_for_buffer(&mut self, buf_idx: usize) {
        if let Some(buf) = self.open_buffers.get_mut(buf_idx) {
            let (s_ln, e_ln) = Self::selected_line_bounds(buf);
            let prev = buf.buf.text_cache.clone();
            let (next_txt, ln) = delete_lines_range(&buf.buf.text_cache, s_ln, e_ln);
            if next_txt != prev {
                buf.buf.text_cache = next_txt;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.pending_goto_line = Some(ln);
            }
        }
    }

    pub(super) fn find_references_for_symbol(&mut self, word: &str) {
        if let Some(buf) = self.open_buffers.get(self.active_tab) {
            let rel = buf.file.rel_path.clone();
            if let Some(lang_id) = self.lsp_ready_lang(&rel) {
                self.lsp_sync_buffer(self.active_tab);
                if let Some(buf) = self.open_buffers.get(self.active_tab) {
                    let before: String = buf.buf.text_cache.chars().take(buf.cursor_char_idx).collect();
                    let line = before.matches('\n').count();
                    let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
                    let character = before[line_start..].encode_utf16().count();
                    let uri = path_to_file_uri(&buf.file.abs_path);
                    if let Some(client) = self.active_lsp_clients.get_mut(&lang_id) {
                        let req_id = client.request_references(&uri, line, character);
                        self.lsp_pending_references = Some((req_id, word.to_string()));
                        return;
                    }
                }
            }
        }
        let refs = self.code_index.find_references(&self.workspace_root, word, &self.files, 120);
        let count = refs.len();
        self.references_query = word.to_string();
        self.references_results = refs;
        self.bottom_tab = BottomTab::References;
        self.show_terminal = true;
        self.toast(
            ToastKind::Info,
            "References",
            format!("Found {count} reference(s) to `{word}`."),
        );
    }

    pub(super) fn run_active_project(&mut self) {
        let cmd = detect_project_run_command(&self.workspace_root);
        let Some((label, run_cmd)) = cmd else {
            self.toast(
                ToastKind::Warning,
                "Run Project",
                "No Cargo.toml, package.json, sfdx-project.json, pyproject.toml, or go.mod found.".to_string(),
            );
            return;
        };
        if self.pty_sessions.is_empty()
            && let Ok(pty) = PtyTerminalSession::spawn("pwsh-1", &self.workspace_root) {
                self.pty_sessions.push(pty);
                self.active_pty = 0;
            }
        if let Some(sess) = self.pty_sessions.get(self.active_pty) {
            sess.send_line(&run_cmd);
            self.bottom_tab = BottomTab::Terminal;
            self.show_terminal = true;
            self.toast(ToastKind::Info, label, format!("Running `{run_cmd}`"));
        }
    }

    pub(super) fn go_to_definition_at(&mut self, buf_idx: usize) {
        let Some(buf) = self.open_buffers.get(buf_idx) else {
            return;
        };
        let rel = buf.file.rel_path.clone();
        if let Some((cls_rel, ln)) = crate::lwc_validator::find_lwc_apex_definition(
            &self.workspace_root,
            &buf.buf.text_cache,
            buf.cursor_line,
        )
            && let Some(wf) = self.files.iter().find(|f| f.rel_path == cls_rel).cloned()
        {
            self.open_file_at_line(wf, ln);
            return;
        }
        let Some((_, _, word)) = word_at_char_idx(&buf.buf.text_cache, buf.cursor_char_idx) else {
            self.toast(ToastKind::Info, "Go to Definition", "Place cursor on a symbol name");
            return;
        };
        if let Some(lang_id) = self.lsp_ready_lang(&rel) {
            self.lsp_sync_buffer(buf_idx);
            if let Some(buf) = self.open_buffers.get(buf_idx) {
                let before: String = buf.buf.text_cache.chars().take(buf.cursor_char_idx).collect();
                let line = before.matches('\n').count();
                let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
                let character = before[line_start..].encode_utf16().count();
                let uri = path_to_file_uri(&buf.file.abs_path);
                if let Some(client) = self.active_lsp_clients.get_mut(&lang_id) {
                    let req_id = client.request_definition(&uri, line, character);
                    self.lsp_pending_definition = Some((req_id, word.clone()));
                    return;
                }
            }
        }
        self.go_to_definition_fallback(buf_idx, &word);
    }

    pub(super) fn go_to_definition_fallback(&mut self, buf_idx: usize, word: &str) {
        let Some(buf) = self.open_buffers.get(buf_idx) else {
            return;
        };
        if let Some(ln) = find_symbol_definition_line(&buf.symbols, word)
            && ln != buf.cursor_line {
                self.pending_goto_line = Some(ln);
                self.toast(ToastKind::Info, "Go to Definition", format!("Jumped to `{word}` (Ln {ln})"));
                return;
            }
        if let Some(def) = self
            .code_index
            .find_definitions(word)
            .into_iter()
            .find(|d| d.rel_path != buf.file.rel_path || d.line != buf.cursor_line)
        {
            let target_rel = def.rel_path.clone();
            let target_ln = def.line;
            if let Some(file) = self.files.iter().find(|f| f.rel_path == target_rel).cloned() {
                let name = file.name.clone();
                self.open_file_at_line(file, target_ln);
                self.toast(ToastKind::Success, "Go to Definition", format!("Opened `{word}` in {name}:{target_ln}"));
                return;
            }
        }
        // Search across workspace files for a matching symbol definition
        let mut found: Option<(WorkspaceFile, usize)> = None;
        for f in &self.files {
            if let Ok(content) = read_text_file(&f.abs_path) {
                let syms = extract_symbols(&content, &f.kind);
                if let Some(ln) = find_symbol_definition_line(&syms, word) {
                    found = Some((f.clone(), ln));
                    break;
                }
            }
        }
        if let Some((file, ln)) = found {
            let name = file.name.clone();
            self.open_file_at_line(file, ln);
            self.toast(ToastKind::Success, "Go to Definition", format!("Opened `{word}` in {name}:{ln}"));
        } else {
            // Fall back to workspace search for references
            self.left_tab = LeftTab::Search;
            self.show_left_sidebar = true;
            self.global_query = word.to_string();
            self.global_regex = false;
            self.global_case = true;
            spawn_project_search(self.tx.clone(), self.workspace_root.clone(), word.to_string(), false, true);
            self.toast(ToastKind::Info, "References", format!("Searching workspace for `{word}`"));
        }
    }

    /// Returns the language id when an attached, initialized language server serves `rel_path`.
    pub(super) fn lsp_ready_lang(&self, rel_path: &str) -> Option<String> {
        let def = self.language_registry.find_for_path(rel_path)?;
        let client = self.active_lsp_clients.get(def.id)?;
        client.is_ready().then(|| def.id.to_string())
    }

    /// Sends `didOpen` / `didChange` for a buffer if its text changed since the last sync.
    pub(super) fn lsp_sync_buffer(&mut self, buf_idx: usize) {
        use std::hash::{Hash, Hasher};
        let Some(buf) = self.open_buffers.get(buf_idx) else {
            return;
        };
        let Some(lang_id) = self.lsp_ready_lang(&buf.file.rel_path) else {
            return;
        };
        let uri = path_to_file_uri(&buf.file.abs_path);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        buf.buf.text_cache.hash(&mut hasher);
        let h = hasher.finish();
        let Some(client) = self.active_lsp_clients.get_mut(&lang_id) else {
            return;
        };
        if !client.is_open(&uri) {
            client.did_open(&uri, &lang_id, &buf.buf.text_cache);
            self.lsp_synced_hash.insert(uri, h);
        } else if self.lsp_synced_hash.get(&uri) != Some(&h) {
            client.did_change(&uri, &buf.buf.text_cache);
            self.lsp_synced_hash.insert(uri, h);
        }
    }

    pub(super) fn normalize_uri(uri: &str) -> String {
        uri.replace("%3A", ":").replace("%3a", ":").replace("%20", " ").replace('\\', "/").to_lowercase()
    }

    pub(super) fn open_uri_at_line(&mut self, uri: &str, line: usize) {
        let norm = Self::normalize_uri(uri);
        if let Some(file) = self
            .files
            .iter()
            .find(|f| Self::normalize_uri(&path_to_file_uri(&f.abs_path)) == norm)
            .cloned()
        {
            self.open_file_at_line(file, line);
            return;
        }
        let raw_path = uri
            .strip_prefix("file:///")
            .or_else(|| uri.strip_prefix("file://"))
            .unwrap_or(uri)
            .replace("%20", " ");
        let p = PathBuf::from(&raw_path);
        if p.exists() {
            let rel = p
                .strip_prefix(&self.workspace_root)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| raw_path.clone());
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| rel.clone());
            let wf = WorkspaceFile {
                name,
                rel_path: rel,
                abs_path: p,
                kind: crate::workspace::SfFileKind::Other,
            };
            self.open_file_at_line(wf, line);
        }
    }

    pub(super) fn toggle_checkpoint_on_active_line(&mut self) {
        let Some(buf) = self.open_buffers.get_mut(self.active_tab) else {
            return;
        };
        let ln = buf.cursor_line;
        buf.buf.toggle_breakpoint(ln);
        let added = buf.buf.breakpoints.contains(&ln);
        let rel = buf.file.rel_path.clone();
        let count = buf.buf.breakpoints.len();
        self.dap_state.status = format!("Checkpoints: {count} active in {rel}");
        self.sync_active_breakpoints_to_dap();
        self.toast(
            ToastKind::Info,
            "Checkpoint",
            if added { format!("Checkpoint set at {rel}:{ln}") } else { format!("Checkpoint removed at {rel}:{ln}") },
        );
    }

    pub(super) fn sync_active_breakpoints_to_dap(&mut self) {
        if !self.dap_state.active {
            return;
        }
        let pairs: Vec<(PathBuf, Vec<usize>)> = self
            .open_buffers
            .iter()
            .filter(|b| !b.buf.breakpoints.is_empty())
            .map(|b| {
                let mut lines: Vec<usize> = b.buf.breakpoints.iter().copied().collect();
                lines.sort();
                (b.file.abs_path.clone(), lines)
            })
            .collect();
        if let Some(client) = &mut self.dap_state.client {
            for (path, lines) in pairs {
                client.set_breakpoints(&path, &lines);
            }
        }
    }

    pub(super) fn start_debugging_active_file(&mut self) {
        let Some((rel_path, abs_path, text_cache, breakpoints, symbols)) = self
            .open_buffers
            .get(self.active_tab)
            .map(|b| {
                (
                    b.file.rel_path.clone(),
                    b.file.abs_path.clone(),
                    b.buf.text_cache.clone(),
                    b.buf.breakpoints.clone(),
                    b.symbols.clone(),
                )
            })
        else {
            self.toast(ToastKind::Warning, "Debugger", "Open a file before starting the debugger.");
            return;
        };
        let effective_adapter = match self.dap_state.adapter_kind {
            DapAdapterKind::Auto => {
                let lower = rel_path.to_lowercase();
                if lower.ends_with(".rs") || lower.ends_with(".toml") {
                    DapAdapterKind::Rust
                } else if lower.ends_with(".ts") || lower.ends_with(".tsx") || lower.ends_with(".js") || lower.ends_with(".jsx") {
                    DapAdapterKind::TypeScript
                } else {
                    DapAdapterKind::ApexReplay
                }
            }
            other => other,
        };

        match effective_adapter {
            DapAdapterKind::ApexReplay | DapAdapterKind::Auto => {
                let log_lines: Vec<String> = self.anon_apex_output.lines().map(|l| l.to_string()).collect();
                self.dap_state.start_replay(
                    &rel_path,
                    &text_cache,
                    &breakpoints,
                    &symbols,
                    &log_lines,
                );
                if let Some(line) = self.dap_state.current_line {
                    self.pending_goto_line = Some(line);
                }
                self.bottom_tab = BottomTab::Debugger;
                self.show_terminal = true;
            }
            DapAdapterKind::Rust => {
                let mut client_res = crate::lsp_dap::DapClient::spawn("lldb-dap", &[], &self.workspace_root, "lldb");
                if client_res.is_err() {
                    client_res = crate::lsp_dap::DapClient::spawn("codelldb", &[], &self.workspace_root, "lldb");
                }
                match client_res {
                    Ok(mut client) => {
                        let bps: Vec<usize> = {
                            let mut v: Vec<usize> = breakpoints.iter().copied().collect();
                            v.sort();
                            v
                        };
                        let target_bin = self.workspace_root.join("target").join("debug").join(
                            self.workspace_root
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "app".to_string()),
                        );
                        client.launch(
                            &target_bin.to_string_lossy(),
                            &[],
                            &self.workspace_root,
                            bps.is_empty(),
                        );
                        if !bps.is_empty() {
                            client.set_breakpoints(&abs_path, &bps);
                        }
                        client.configuration_done();
                        self.dap_state.client = Some(client);
                        self.dap_state.active = true;
                        self.dap_state.paused = false;
                        self.dap_state.active_file = Some(rel_path);
                        self.dap_state.status = format!("Rust DAP launched ({} checkpoint(s))", bps.len());
                        self.bottom_tab = BottomTab::Debugger;
                        self.show_terminal = true;
                    }
                    Err(err) => {
                        // Graceful fallback to built-in line-stepping replay so checkpoints still work
                        self.dap_state.start_replay(
                            &rel_path,
                            &text_cache,
                            &breakpoints,
                            &symbols,
                            &[],
                        );
                        self.dap_state.console_output.push(DapConsoleEntry {
                            category: "stderr".to_string(),
                            text: format!("{err} — using built-in checkpoint stepper."),
                        });
                        if let Some(line) = self.dap_state.current_line {
                            self.pending_goto_line = Some(line);
                        }
                        self.bottom_tab = BottomTab::Debugger;
                        self.show_terminal = true;
                    }
                }
            }
            DapAdapterKind::TypeScript => {
                match crate::lsp_dap::DapClient::spawn("node", &["--inspect-brk=0"], &self.workspace_root, "node") {
                    Ok(mut client) => {
                        let bps: Vec<usize> = {
                            let mut v: Vec<usize> = breakpoints.iter().copied().collect();
                            v.sort();
                            v
                        };
                        client.launch(&abs_path.to_string_lossy(), &[], &self.workspace_root, bps.is_empty());
                        if !bps.is_empty() {
                            client.set_breakpoints(&abs_path, &bps);
                        }
                        client.configuration_done();
                        self.dap_state.client = Some(client);
                        self.dap_state.active = true;
                        self.dap_state.paused = false;
                        self.dap_state.active_file = Some(rel_path);
                        self.dap_state.status = format!("TypeScript/Node DAP launched ({} checkpoint(s))", bps.len());
                        self.bottom_tab = BottomTab::Debugger;
                        self.show_terminal = true;
                    }
                    Err(err) => {
                        self.dap_state.start_replay(
                            &rel_path,
                            &text_cache,
                            &breakpoints,
                            &symbols,
                            &[],
                        );
                        self.dap_state.console_output.push(DapConsoleEntry {
                            category: "stderr".to_string(),
                            text: format!("{err} — using built-in checkpoint stepper."),
                        });
                        if let Some(line) = self.dap_state.current_line {
                            self.pending_goto_line = Some(line);
                        }
                        self.bottom_tab = BottomTab::Debugger;
                        self.show_terminal = true;
                    }
                }
            }
        }
    }

    pub(super) fn poll_dap(&mut self, ctx: &egui::Context) {
        let Some(client) = &mut self.dap_state.client else {
            return;
        };
        if !client.is_alive() {
            self.dap_state.stop();
            return;
        }
        let events = client.poll_events();
        for ev in events {
            match ev {
                DapEvent::Initialized => {
                    self.sync_active_breakpoints_to_dap();
                }
                DapEvent::Stopped { reason, thread_id, description } => {
                    self.dap_state.paused = true;
                    self.dap_state.thread_id = thread_id;
                    self.dap_state.status = if description.is_empty() {
                        format!("Paused ({reason})")
                    } else {
                        format!("Paused ({reason}): {description}")
                    };
                    if let Some(c) = &mut self.dap_state.client {
                        c.stack_trace(thread_id);
                    }
                }
                DapEvent::Continued => {
                    self.dap_state.paused = false;
                    self.dap_state.status = "Running...".to_string();
                }
                DapEvent::Terminated => {
                    self.dap_state.stop();
                    break;
                }
                DapEvent::Output { category, text } => {
                    self.dap_state.console_output.push(DapConsoleEntry { category, text });
                }
                DapEvent::StackFrames(frames) => {
                    if let Some(top) = frames.first().cloned() {
                        self.dap_state.current_line = Some(top.line);
                        if !top.file.is_empty() {
                            let uri = path_to_file_uri(std::path::Path::new(&top.file));
                            self.open_uri_at_line(&uri, top.line);
                        }
                        if let Some(c) = &mut self.dap_state.client {
                            c.scopes(top.id);
                        }
                    }
                    self.dap_state.stack_frames = frames;
                }
                DapEvent::Scopes(scopes) => {
                    if let Some((_, vref)) = scopes.first()
                        && let Some(c) = &mut self.dap_state.client {
                            c.variables(*vref);
                        }
                }
                DapEvent::Variables(vars) => {
                    self.dap_state.variables = vars;
                }
                DapEvent::EvaluateResult(expr, res) => {
                    if let Some(entry) = self.dap_state.watch_expressions.iter_mut().find(|(e, _)| e == &expr) {
                        entry.1 = res.clone();
                    }
                    self.dap_state.console_output.push(DapConsoleEntry {
                        category: "console".to_string(),
                        text: format!("{expr} => {res}"),
                    });
                }
            }
        }
        if self.dap_state.active {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    /// Drains LSP events (diagnostics + completion/hover/definition/references), detects crashed servers, auto-starts Apex/TS/Rust LSP.
    pub(super) fn poll_lsp(&mut self, ctx: &egui::Context) {
        // Auto-start Apex, TypeScript/LWC, or Rust language server the first time a matching file is active (trusted workspaces only)
        if self.trusted_workspace
            && let Some(buf) = self.open_buffers.get(self.active_tab)
                && let Some(def) = self.language_registry.find_for_path(&buf.file.rel_path) {
                    let id = def.id.to_string();
                    if matches!(id.as_str(), "apex" | "typescript" | "javascript" | "rust")
                        && !self.active_lsp_clients.contains_key(&id)
                        && self.lsp_autostart_attempted.insert(id.clone())
                    {
                        self.toggle_or_restart_lsp(&id, false);
                    }
                }

        // Detect exited servers
        let mut dead: Vec<String> = Vec::new();
        for (id, client) in self.active_lsp_clients.iter_mut() {
            if !client.is_alive() {
                dead.push(id.clone());
            }
        }
        for id in dead {
            self.active_lsp_clients.remove(&id);
            self.language_registry.set_status(&id, LanguageServerStatus::Error("Server process exited".to_string()));
            self.toast(ToastKind::Warning, "LSP Stopped", format!("{id} language server exited — click status bar to restart"));
        }

        let mut events: Vec<LspEvent> = Vec::new();
        for client in self.active_lsp_clients.values() {
            events.extend(client.poll_events());
        }
        let mut refresh_completion = false;
        for ev in events {
            match ev {
                LspEvent::Diagnostics(uri, diags) => {
                    let norm = Self::normalize_uri(&uri);
                    if let Some(buf) = self
                        .open_buffers
                        .iter_mut()
                        .find(|b| Self::normalize_uri(&path_to_file_uri(&b.file.abs_path)) == norm)
                    {
                        let rel = buf.file.rel_path.clone();
                        let mapped: Vec<DiagnosticItem> = diags
                            .into_iter()
                            .filter(|d| d.severity != "info")
                            .map(|mut d| {
                                d.file = rel.clone();
                                d.message = format!("[LSP] {}", d.message);
                                d
                            })
                            .collect();
                        let mut merged = run_local_diagnostics(&rel, &buf.buf.text_cache);
                        merged.extend(run_local_metadata_preflight(&self.workspace_root, &rel, &buf.buf.text_cache));
                        merged.extend(mapped.iter().cloned());
                        buf.diagnostics = merged;
                        self.lsp_diagnostics.insert(rel, mapped);
                    }
                }
                LspEvent::Completion(id, items) => {
                    if let Some((pending_id, rel, anchor)) = self.lsp_pending_completion.clone()
                        && pending_id == id {
                            self.lsp_pending_completion = None;
                            let converted: Vec<CompletionItem> = items
                                .into_iter()
                                .map(|it| {
                                    // `abbreviate(arg0)` -> insert `abbreviate()` (cursor lands inside the parens on accept)
                                    let insert = if matches!(it.kind, "method" | "ctor") {
                                        match it.insert.find('(') {
                                            Some(paren) => format!("{}()", &it.insert[..paren]),
                                            None => it.insert,
                                        }
                                    } else {
                                        it.insert
                                    };
                                    CompletionItem { label: it.label, detail: it.kind, insert }
                                })
                                .collect();
                            self.lsp_completion_cache = Some((rel, anchor, converted));
                            refresh_completion = true;
                        }
                }
                LspEvent::Hover(id, text) => {
                    if let Some((pending_id, rel, line)) = self.lsp_pending_hover.clone()
                        && pending_id == id {
                            self.lsp_pending_hover = None;
                            self.lsp_hover_popup = text.map(|t| (rel, line, t));
                        }
                }
                LspEvent::Definition(id, locs) => {
                    if let Some((pending_id, word)) = self.lsp_pending_definition.clone()
                        && pending_id == id {
                            self.lsp_pending_definition = None;
                            if let Some(first) = locs.first() {
                                self.open_uri_at_line(&first.uri, first.line);
                                self.toast(ToastKind::Success, "Go to Definition", format!("Jumped to `{word}` (Ln {})", first.line));
                            } else {
                                self.go_to_definition_fallback(self.active_tab, &word);
                            }
                        }
                }
                LspEvent::References(id, locs) => {
                    if let Some((pending_id, word)) = self.lsp_pending_references.clone()
                        && pending_id == id {
                            self.lsp_pending_references = None;
                            let mut mapped: Vec<crate::code_index::IndexedReference> = Vec::new();
                            for loc in locs {
                                let norm = Self::normalize_uri(&loc.uri);
                                let rel = self
                                    .files
                                    .iter()
                                    .find(|f| Self::normalize_uri(&path_to_file_uri(&f.abs_path)) == norm)
                                    .map(|f| f.rel_path.clone())
                                    .unwrap_or_else(|| loc.uri.clone());
                                mapped.push(crate::code_index::IndexedReference {
                                    symbol_name: word.clone(),
                                    from_rel_path: rel,
                                    line: loc.line,
                                    snippet: format!("{word} (col {})", loc.character + 1),
                                });
                            }
                            if mapped.is_empty() {
                                mapped = self.code_index.find_references(&self.workspace_root, &word, &self.files, 120);
                            }
                            let count = mapped.len();
                            self.references_query = word.clone();
                            self.references_results = mapped;
                            self.bottom_tab = BottomTab::References;
                            self.show_terminal = true;
                            self.toast(ToastKind::Info, "References", format!("Found {count} reference(s) to `{word}`."));
                        }
                }
                LspEvent::SignatureHelp(id, sig) => {
                    if let Some((pending_id, rel)) = self.lsp_pending_signature.clone()
                        && pending_id == id {
                            self.lsp_pending_signature = None;
                            self.lsp_signature_hint = sig.map(|s| (rel, s));
                        }
                }
                LspEvent::CodeActions(_, actions) => {
                    if let Some(first) = actions.first() {
                        self.toast(ToastKind::Info, "LSP Code Action", first.title.clone());
                    }
                }
            }
        }
        if refresh_completion
            && let Some((rel, anchor, _)) = &self.lsp_completion_cache {
                let still_here = self
                    .open_buffers
                    .get(self.active_tab)
                    .is_some_and(|b| &b.file.rel_path == rel && b.cursor_char_idx >= *anchor);
                if still_here {
                    self.refresh_autocomplete(self.active_tab, false);
                }
            }

        // Keep the active document in sync (also covers edits made outside the TextEdit, e.g. format / AI accept)
        self.lsp_sync_buffer(self.active_tab);
        if let Some(split) = self.split_tab {
            self.lsp_sync_buffer(split);
        }

        if self.lsp_pending_completion.is_some() || self.active_lsp_clients.values().any(|c| !c.is_ready()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }

    pub(super) fn refresh_autocomplete(&mut self, buf_idx: usize, toast_on_empty: bool) {
        let Some(buf) = self.open_buffers.get(buf_idx) else {
            return;
        };
        let (start, prefix) = word_prefix_at(&buf.buf.text_cache, buf.cursor_char_idx);
        let (ident_start, ident) = match prefix.rfind('.') {
            Some(dot) => (start + prefix[..=dot].chars().count(), prefix[dot + 1..].to_string()),
            None => (start, prefix.clone()),
        };
        let rel = buf.file.rel_path.clone();
        let local = collect_completions(&prefix, &buf.file.rel_path, &buf.symbols, &buf.buf.text_cache);

        if let Some(lang_id) = self.lsp_ready_lang(&rel) {
            let cache_hit = matches!(&self.lsp_completion_cache, Some((r, a, _)) if *r == rel && *a == ident_start);
            if cache_hit {
                let q = ident.to_lowercase();
                let mut items: Vec<CompletionItem> = self
                    .lsp_completion_cache
                    .as_ref()
                    .map(|(_, _, cached)| {
                        cached
                            .iter()
                            .filter(|it| {
                                let key = it.label.split('(').next().unwrap_or(&it.label).to_lowercase();
                                q.is_empty() || key.starts_with(&q) || key.contains(&q)
                            })
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                items.sort_by_key(|it| {
                    let key = it.label.split('(').next().unwrap_or(&it.label).to_lowercase();
                    (if key == q { 0 } else if key.starts_with(&q) { 1 } else { 2 }, key.len())
                });
                if !prefix.contains('.') {
                    let mut seen: HashSet<String> = items.iter().map(|i| i.label.split('(').next().unwrap_or(&i.label).to_string()).collect();
                    for it in local.iter().filter(|i| !i.label.contains('.')) {
                        if seen.insert(it.label.clone()) {
                            items.push(it.clone());
                        }
                    }
                }
                items.truncate(60);
                // Hide when the only suggestion is exactly what is already typed
                let exact_only = items.len() == 1 && items[0].insert == ident;
                if !items.is_empty() && !exact_only {
                    self.autocomplete_open = true;
                    self.autocomplete_items = items;
                    self.autocomplete_idx = self.autocomplete_idx.min(self.autocomplete_items.len().saturating_sub(1));
                    self.autocomplete_prefix_start = ident_start;
                    return;
                }
                if !local.is_empty() {
                    self.autocomplete_open = true;
                    self.autocomplete_items = local;
                    self.autocomplete_idx = 0;
                    self.autocomplete_prefix_start = start;
                } else {
                    self.autocomplete_open = false;
                }
                return;
            }

            // Cache miss: sync document, then ask the server (response handled in `poll_lsp`)
            self.lsp_sync_buffer(buf_idx);
            if let Some(buf) = self.open_buffers.get(buf_idx) {
                let before: String = buf.buf.text_cache.chars().take(buf.cursor_char_idx).collect();
                let line = before.matches('\n').count();
                let line_start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
                let character = before[line_start..].encode_utf16().count();
                let trigger = if prefix.ends_with('.') { Some('.') } else { None };
                let uri = path_to_file_uri(&buf.file.abs_path);
                if let Some(client) = self.active_lsp_clients.get_mut(&lang_id) {
                    let req_id = client.request_completion(&uri, line, character, trigger);
                    self.lsp_pending_completion = Some((req_id, rel.clone(), ident_start));
                    self.lsp_completion_cache = None;
                }
            }
        }

        if !local.is_empty() {
            self.autocomplete_open = true;
            self.autocomplete_items = local;
            self.autocomplete_idx = self.autocomplete_idx.min(self.autocomplete_items.len().saturating_sub(1));
            self.autocomplete_prefix_start = start;
        } else {
            self.autocomplete_open = false;
            if toast_on_empty && self.lsp_pending_completion.is_none() {
                self.toast(ToastKind::Info, "Autocomplete", "No matching completions");
            }
        }
    }

    pub(super) fn accept_autocomplete_item(&mut self, item: CompletionItem) {
        self.autocomplete_open = false;
        if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
            let start_c = self.autocomplete_prefix_start.min(buf.cursor_char_idx);
            let end_c = buf.cursor_char_idx;
            let chars: Vec<char> = buf.buf.text_cache.chars().collect();
            let start_b: usize = chars[..start_c].iter().map(|c| c.len_utf8()).sum();
            let end_b: usize = chars[..end_c].iter().map(|c| c.len_utf8()).sum();
            let prev = buf.buf.text_cache.clone();
            buf.buf.text_cache.replace_range(start_b..end_b, &item.insert);
            buf.buf.apply_edit(prev);
            buf.dirty = true;
            let mut new_pos = start_c + item.insert.chars().count();
            // Methods that take arguments: place the caret between the parentheses
            if matches!(item.detail, "method" | "ctor") && item.insert.ends_with("()") && !item.label.ends_with("()") && item.label.contains('(') {
                new_pos -= 1;
            }
            self.pending_select_range = Some((new_pos, new_pos));
        }
    }

    pub(super) fn is_code_editor_focused(&self, ctx: &egui::Context) -> bool {
        let focused = ctx.memory(|m| m.focused());
        let Some(fid) = focused else {
            return !self.cmd_palette_open
                && !self.settings_open
                && !self.new_project_open
                && !self.clone_modal_open;
        };
        let main_match = self
            .open_buffers
            .get(self.active_tab)
            .is_some_and(|b| fid == egui::Id::new(format!("code_editor_0_{}", b.file.rel_path)));
        let split_match = self
            .split_tab
            .and_then(|st| self.open_buffers.get(st))
            .is_some_and(|b| fid == egui::Id::new(format!("code_editor_1_{}", b.file.rel_path)));
        main_match || split_match
    }

    pub(super) fn perform_undo(&mut self) {
        if let Some(buf) = self.open_buffers.get_mut(self.active_tab)
            && let Some(restored_cursor) = buf.buf.undo_with_cursor(buf.cursor_char_idx) {
                buf.dirty = true;
                if !buf.is_scratchpad {
                    write_wal(&self.workspace_root, &buf.file.rel_path, &buf.buf.text_cache);
                }
                buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                buf.diagnostics.extend(run_local_metadata_preflight(
                    &self.workspace_root,
                    &buf.file.rel_path,
                    &buf.buf.text_cache,
                ));
                self.pending_select_range = Some((restored_cursor, restored_cursor));
                self.request_editor_focus = true;
            }
    }

    pub(super) fn perform_redo(&mut self) {
        if let Some(buf) = self.open_buffers.get_mut(self.active_tab)
            && let Some(restored_cursor) = buf.buf.redo_with_cursor(buf.cursor_char_idx) {
                buf.dirty = true;
                if !buf.is_scratchpad {
                    write_wal(&self.workspace_root, &buf.file.rel_path, &buf.buf.text_cache);
                }
                buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                buf.diagnostics.extend(run_local_metadata_preflight(
                    &self.workspace_root,
                    &buf.file.rel_path,
                    &buf.buf.text_cache,
                ));
                self.pending_select_range = Some((restored_cursor, restored_cursor));
                self.request_editor_focus = true;
            }
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // Consume autocomplete navigation keys BEFORE TextEdit sees them
        if self.autocomplete_open && !self.autocomplete_items.is_empty() {
            let n = self.autocomplete_items.len();
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.autocomplete_open = false;
                return;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                self.autocomplete_idx = (self.autocomplete_idx + 1) % n;
                return;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                self.autocomplete_idx = self.autocomplete_idx.checked_sub(1).unwrap_or(n - 1);
                return;
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
            }) {
                if let Some(item) = self.autocomplete_items.get(self.autocomplete_idx).cloned() {
                    self.accept_autocomplete_item(item);
                }
                return;
            }
        }

        // Double-Shift (Search Everywhere) detection
        let (shift_down, only_shift_mods, has_other_activity, now) = ctx.input(|i| {
            let only_shift = !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command;
            let other_activity = !i.keys_down.is_empty()
                || i.events.iter().any(|ev| {
                    matches!(ev, egui::Event::Key { .. } | egui::Event::Text(_))
                });
            (i.modifiers.shift, only_shift, other_activity, i.time)
        });

        if shift_down && !self.prev_shift_down {
            self.shift_tap_clean = only_shift_mods && !has_other_activity;
        } else if shift_down && (!only_shift_mods || has_other_activity) {
            self.shift_tap_clean = false;
            self.last_shift_tap_time = None;
        } else if !shift_down && self.prev_shift_down {
            if self.shift_tap_clean && only_shift_mods && !has_other_activity {
                if let Some(prev_t) = self.last_shift_tap_time
                    && (now - prev_t) <= 0.35
                {
                    self.last_shift_tap_time = None;
                    if self.cmd_palette_open {
                        self.cmd_palette_open = false;
                    } else {
                        self.open_palette_with("");
                    }
                } else {
                    self.last_shift_tap_time = Some(now);
                }
            } else {
                self.last_shift_tap_time = None;
            }
            self.shift_tap_clean = false;
        } else if !shift_down && has_other_activity {
            self.last_shift_tap_time = None;
        }
        self.prev_shift_down = shift_down;

        self.handle_sf_shortcuts(ctx);
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Comma)) {
            self.settings_open = !self.settings_open;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::O)) && self.busy_task.is_none() {
            self.busy_task = Some("folder picker".to_string());
            spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
        }
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::S)) {
            self.save_all_buffers();
        } else if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
            self.save_buffer_at(self.active_tab);
        }
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::P)) {
            self.open_palette_with(">");
        } else if ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::P)) {
            self.open_palette_with("");
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::G)) {
            self.open_palette_with(":");
        }
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::O)) {
            self.open_palette_with("@");
        }
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::N)) {
            self.open_new_project_modal();
        } else if ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::N)) {
            self.open_scratchpad("scratch", "cls", "// Scratchpad\n");
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::W))
            && self.open_buffers.get(self.active_tab).is_some_and(|b| !b.pinned) {
                self.close_tab(self.active_tab);
            }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Tab)) && !self.open_buffers.is_empty() {
            self.active_tab = (self.active_tab + 1) % self.open_buffers.len();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
            self.show_left_sidebar = !self.show_left_sidebar;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::J)) {
            self.show_terminal = !self.show_terminal;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Backslash)) {
            if self.split_tab.is_some() {
                self.split_tab = None;
            } else if self.open_buffers.len() > 1 {
                self.split_tab = Some(if self.active_tab == 0 { 1 } else { 0 });
            }
        }
        if ctx.input(|i| i.modifiers.alt && i.modifiers.shift && i.key_pressed(egui::Key::F)) {
            self.format_buffer_at(self.active_tab);
        }
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::F)) {
            self.left_tab = LeftTab::Search;
            self.show_left_sidebar = true;
        } else if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::H)) {
            self.find_open = true;
            self.replace_focus_requested = true;
            if let Some(buf) = self.open_buffers.get(self.active_tab)
                && buf.selection_chars > 0 && buf.selection_chars <= 80 {
                    let s = buf.selection_start_char.min(buf.selection_end_char);
                    let e = buf.selection_start_char.max(buf.selection_end_char);
                    let sel: String = buf.buf.text_cache.chars().skip(s).take(e - s).collect();
                    if !sel.contains('\n') {
                        self.find_query = sel;
                    }
                }
        } else if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            self.find_open = true;
            self.find_focus_requested = true;
            if let Some(buf) = self.open_buffers.get(self.active_tab)
                && buf.selection_chars > 0 && buf.selection_chars <= 80 {
                    let s = buf.selection_start_char.min(buf.selection_end_char);
                    let e = buf.selection_start_char.max(buf.selection_end_char);
                    let sel: String = buf.buf.text_cache.chars().skip(s).take(e - s).collect();
                    if !sel.contains('\n') {
                        self.find_query = sel;
                    }
                }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F12)) {
            if ctx.input(|i| i.modifiers.shift) {
                if let Some(buf) = self.open_buffers.get(self.active_tab)
                    && let Some((_, _, word)) = word_at_char_idx(&buf.buf.text_cache, buf.cursor_char_idx) {
                        self.find_references_for_symbol(&word);
                    }
            } else {
                self.go_to_definition_at(self.active_tab);
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F9)) {
            self.toggle_checkpoint_on_active_line();
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            let shift = ctx.input(|i| i.modifiers.shift);
            let ctrl = ctx.input(|i| i.modifiers.command);
            if shift && self.dap_state.active {
                self.dap_state.stop();
            } else if ctrl {
                self.run_active_project();
            } else if self.dap_state.active {
                let bps = self
                    .open_buffers
                    .get(self.active_tab)
                    .map(|b| b.buf.breakpoints.clone())
                    .unwrap_or_default();
                self.dap_state.continue_exec(&bps);
                if let Some(line) = self.dap_state.current_line {
                    self.pending_goto_line = Some(line);
                }
            } else if self.bottom_tab == BottomTab::Debugger
                || self.open_buffers.get(self.active_tab).is_some_and(|b| !b.buf.breakpoints.is_empty())
            {
                self.start_debugging_active_file();
            } else {
                self.run_active_project();
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F10)) && self.dap_state.active {
            self.dap_state.step_next();
            if let Some(line) = self.dap_state.current_line {
                self.pending_goto_line = Some(line);
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F2))
            && let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                let ln = buf.cursor_line;
                let added = buf.buf.toggle_bookmark(ln);
                self.toast(
                    ToastKind::Info,
                    "Bookmark",
                    if added { format!("Bookmarked line {ln}") } else { format!("Cleared line {ln}") },
                );
            }
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            if self.dap_state.active {
                if ctx.input(|i| i.modifiers.shift) {
                    self.dap_state.step_out();
                } else {
                    self.dap_state.step_in();
                }
                if let Some(line) = self.dap_state.current_line {
                    self.pending_goto_line = Some(line);
                }
            } else {
                self.zen_mode = !self.zen_mode;
            }
        }
        if ctx.input(|i| i.modifiers.command && (i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus))) {
            self.editor_font_size = (self.editor_font_size + 1.0).clamp(10.0, 22.0);
            self.persist_editor_prefs();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Minus)) {
            self.editor_font_size = (self.editor_font_size - 1.0).clamp(10.0, 22.0);
            self.persist_editor_prefs();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Num0)) {
            self.editor_font_size = 13.0;
            self.persist_editor_prefs();
        }
        if self.is_code_editor_focused(ctx) {
            let redo_pressed = ctx.input(|i| {
                (i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::Z))
                    || (i.modifiers.command && i.key_pressed(egui::Key::Y))
            });
            let undo_pressed = !redo_pressed && ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z));
            if redo_pressed {
                ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z);
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
                    i.events.retain(|ev| {
                        !matches!(
                            ev,
                            egui::Event::Key {
                                key: egui::Key::Z | egui::Key::Y,
                                modifiers,
                                ..
                            } if modifiers.command
                        )
                    });
                });
                self.perform_redo();
            } else if undo_pressed {
                ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
                    i.events.retain(|ev| {
                        !matches!(
                            ev,
                            egui::Event::Key {
                                key: egui::Key::Z,
                                modifiers,
                                ..
                            } if modifiers.command
                        )
                    });
                });
                self.perform_undo();
            } else if ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::L)) {
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::L));
                if let Some(buf) = self.open_buffers.get(self.active_tab) {
                    let s = line_to_char_idx(&buf.buf.text_cache, buf.cursor_line);
                    let e = line_to_char_idx(&buf.buf.text_cache, buf.cursor_line + 1);
                    self.pending_select_range = Some((s, e));
                    self.request_editor_focus = true;
                }
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.inline_ai.open {
                self.inline_ai = InlineAiState::default();
            } else if self.ghost_suggestion.is_some() {
                self.ghost_suggestion = None;
            } else if self.cmd_palette_open {
                self.cmd_palette_open = false;
            } else if self.autocomplete_open {
                self.autocomplete_open = false;
            } else if self.find_open {
                self.find_open = false;
                self.request_editor_focus = true;
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.new_project_open {
                self.new_project_open = false;
            } else if self.clone_modal_open {
                self.clone_modal_open = false;
            }
        }
        // Accept Ghost Suggestion with Tab
        if let Some(gs) = self.ghost_suggestion.clone()
            && ctx.input(|i| !i.modifiers.any() && i.key_pressed(egui::Key::Tab))
                && let Some(buf) = self.open_buffers.get_mut(self.active_tab)
                    && buf.file.rel_path == gs.target_file && buf.cursor_char_idx == gs.char_idx {
                        let prev = buf.buf.text_cache.clone();
                        let b_idx: usize = buf.buf.text_cache.chars().take(gs.char_idx).map(|c| c.len_utf8()).sum();
                        buf.buf.text_cache.insert_str(b_idx, &gs.text);
                        buf.buf.apply_edit(prev);
                        buf.dirty = true;
                        buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                        self.ghost_suggestion = None;
                    }
        // Debounced Ghost Suggestion after typing pause (650ms)
        if self.show_ai_suggestions
            && !self.ghost_requested_for_edit
            && self.last_edit_time > 0.0
            && (self.last_time - self.last_edit_time) >= 0.65
        {
            self.ghost_requested_for_edit = true;
            if let Some(buf) = self.open_buffers.get(self.active_tab) {
                let c_idx = buf.cursor_char_idx;
                let prefix: String = buf.buf.text_cache.chars().take(c_idx).collect();
                let suffix: String = buf.buf.text_cache.chars().skip(c_idx).collect();
                spawn_ghost_suggestion(
                    self.tx.clone(),
                    self.ai_config.clone(),
                    buf.file.rel_path.clone(),
                    c_idx,
                    prefix,
                    suffix,
                );
            }
        }
        // Alt+\ Manual Ghost Suggestion Trigger
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::Backslash))
            && let Some(buf) = self.open_buffers.get(self.active_tab) {
                let c_idx = buf.cursor_char_idx;
                let prefix: String = buf.buf.text_cache.chars().take(c_idx).collect();
                let suffix: String = buf.buf.text_cache.chars().skip(c_idx).collect();
                spawn_ghost_suggestion(
                    self.tx.clone(),
                    self.ai_config.clone(),
                    buf.file.rel_path.clone(),
                    c_idx,
                    prefix,
                    suffix,
                );
            }
        // Ctrl+K Inline AI Prompt (anchored to selection or current line)
        if ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::K))
            && let Some(buf) = self.open_buffers.get(self.active_tab) {
                let (sel_start, sel_end, orig) = if buf.selection_chars > 0 {
                    let s = buf.selection_start_char.min(buf.selection_end_char);
                    let e = buf.selection_start_char.max(buf.selection_end_char);
                    let slice: String = buf.buf.text_cache.chars().skip(s).take(e - s).collect();
                    (s, e, slice)
                } else {
                    let s = line_to_char_idx(&buf.buf.text_cache, buf.cursor_line);
                    let line_str = buf.buf.text_cache.lines().nth(buf.cursor_line.saturating_sub(1)).unwrap_or("").to_string();
                    let e = s + line_str.chars().count();
                    (s, e, line_str)
                };
                self.inline_ai = InlineAiState {
                    open: true,
                    prompt: String::new(),
                    focus_requested: true,
                    generating: false,
                    target_file: buf.file.rel_path.clone(),
                    anchor_line: buf.cursor_line,
                    selection_range: (sel_start, sel_end),
                    original_slice: orig,
                    proposed_slice: None,
                    proposed_full: None,
                };
            }
        // Ctrl+/ Toggle Line Comment (selection-aware)
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Slash)) {
            self.toggle_comment_for_buffer(self.active_tab);
        }
        // Ctrl+Shift+K Delete Line(s)
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::K)) {
            self.delete_lines_for_buffer(self.active_tab);
        }
        // Ctrl+Shift+Enter Insert Line Above / Ctrl+Enter Insert Line Below
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::Enter)) {
            if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                let prev = buf.buf.text_cache.clone();
                let (next_txt, new_pos) = insert_line_above_at(&buf.buf.text_cache, buf.cursor_line);
                buf.buf.text_cache = next_txt;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.pending_select_range = Some((new_pos, new_pos));
            }
        } else if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter))
            && let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                let prev = buf.buf.text_cache.clone();
                let (next_txt, new_pos) = insert_line_below_at(&buf.buf.text_cache, buf.cursor_line);
                buf.buf.text_cache = next_txt;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.pending_select_range = Some((new_pos, new_pos));
            }
        // Ctrl+D Duplicate Line
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::D))
            && let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                let prev = buf.buf.text_cache.clone();
                let (next_txt, ln) = duplicate_line_at(&buf.buf.text_cache, buf.cursor_line);
                buf.buf.text_cache = next_txt;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.pending_goto_line = Some(ln);
            }
        // Alt+Up / Alt+Down Move Line(s) (selection-aware)
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowUp))
            && let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                let (s_ln, e_ln) = Self::selected_line_bounds(buf);
                if let Some((next_txt, new_s, _)) = move_lines_range(&buf.buf.text_cache, s_ln, e_ln, true) {
                    let prev = buf.buf.text_cache.clone();
                    buf.buf.text_cache = next_txt;
                    buf.buf.apply_edit(prev);
                    buf.dirty = true;
                    self.pending_goto_line = Some(new_s);
                }
            }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowDown))
            && let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                let (s_ln, e_ln) = Self::selected_line_bounds(buf);
                if let Some((next_txt, new_s, _)) = move_lines_range(&buf.buf.text_cache, s_ln, e_ln, false) {
                    let prev = buf.buf.text_cache.clone();
                    buf.buf.text_cache = next_txt;
                    buf.buf.apply_edit(prev);
                    buf.dirty = true;
                    self.pending_goto_line = Some(new_s);
                }
            }
        // Ctrl+Space Trigger Inline Autocomplete
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Space)) {
            self.refresh_autocomplete(self.active_tab, true);
        }
    }

    pub(super) fn render_autocomplete_popup(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.autocomplete_open || self.autocomplete_items.is_empty() {
            return;
        }
        let mut chosen: Option<CompletionItem> = None;

        // Anchor directly below the active editor caret (clamped to screen bounds)
        let screen = ctx.screen_rect();
        let popup_w = 340.0_f32;
        let popup_h = (self.autocomplete_items.len() as f32 * 22.0 + 44.0).min(280.0);
        let pos = self
            .open_buffers
            .get(self.active_tab)
            .and_then(|b| b.caret_screen_pos)
            .map(|caret| {
                let x = caret.x.clamp(screen.left() + 12.0, (screen.right() - popup_w - 12.0).max(12.0));
                let y = if caret.y + popup_h + 12.0 > screen.bottom() {
                    (caret.y - popup_h - 22.0).max(screen.top() + 12.0)
                } else {
                    caret.y + 4.0
                };
                egui::pos2(x, y)
            })
            .unwrap_or_else(|| egui::pos2((screen.center().x - popup_w * 0.5).max(12.0), (screen.center().y - 80.0).max(40.0)));

        egui::Area::new(egui::Id::new("inline_autocomplete_popup"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.surface_high)
                    .stroke(Stroke::new(1.0_f32, p.primary))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_width(popup_w);
                        ui.set_max_width(popup_w);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("SUGGESTIONS").color(p.primary).strong().size(10.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new("↑/↓ · Enter/Tab · Esc").color(p.on_surface_variant).size(9.8));
                            });
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            for (idx, item) in self.autocomplete_items.iter().enumerate() {
                                let selected = idx == self.autocomplete_idx;
                                let (badge_txt, badge_col) = match item.detail {
                                    "keyword" | "attr" | "annotation" => ("KW", p.accent_purple),
                                    "method" | "fn" | "macro" | "ctor" => ("FN", p.primary),
                                    "class" | "struct" | "enum" | "trait" | "type" | "interface" | "namespace" => ("TY", p.accent_cyan),
                                    "field" | "property" | "var" | "constant" | "enum member" => ("FD", p.success),
                                    "apex" | "soql" | "lwc" | "js" | "snippet" => ("SN", p.secondary),
                                    _ => ("ID", p.on_surface_variant),
                                };
                                ui.horizontal(|ui| {
                                    ui.monospace(RichText::new(badge_txt).color(badge_col).strong().size(9.5));
                                    if ui
                                        .selectable_label(selected, RichText::new(&item.label).monospace().color(p.on_surface).size(11.5))
                                        .clicked()
                                    {
                                        chosen = Some(item.clone());
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.monospace(RichText::new(item.detail).color(p.on_surface_variant).size(9.8));
                                    });
                                });
                            }
                        });
                    });
            });

        if let Some(item) = chosen {
            self.accept_autocomplete_item(item);
        }
    }
}
