use super::*;

impl SfAgentIdeApp {
    pub(super) fn render_settings_window(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let mut changed_prefs = false;
        let mut selected_theme = self.theme_preset;
        let mut trigger_reset = false;
        let mut trigger_trust_toggle = false;
        let mut lsp_toggle_req: Option<String> = None;

        let categories: &[(&str, &str)] = &[
            ("Appearance", "theme color font layout animation motion reduced"),
            ("Editor", "font minimap wrap autosave codelens suggestions diff format"),
            ("Language", "lsp language server formatter grammar rust python apex typescript"),
            ("Extensions", "wasm builtin permissions marketplace copado prettier"),
            ("Salesforce", "cli auth org deploy test level production guard"),
            ("AI", "provider model agent approval context harness cli"),
            ("Git", "identity branch diff commit remote stash blame"),
            ("Terminal", "profile shell powershell bash environment pty"),
            ("Updates", "update release github version upgrade check download"),
        ];

        let screen = ctx.screen_rect();
        let win_w = (screen.width() - 48.0).clamp(520.0, 780.0);
        let win_h = (screen.height() - 40.0).clamp(440.0, 680.0);
        let body_h = (win_h - 104.0).max(260.0);
        let right_w = (win_w - 208.0).max(260.0);
        let card_w = (right_w - 24.0).max(220.0);
        let hairline = p.subtle_divider(self.theme_preset.is_dark());
        let mut close_clicked = ctx.input(|i| i.key_pressed(egui::Key::Escape));

        // Subtle modal backdrop scrim
        egui::Area::new(egui::Id::new("settings_backdrop_scrim"))
            .fixed_pos(screen.min)
            .order(egui::Order::Middle)
            .interactable(true)
            .show(ctx, |ui| {
                ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(135));
            });

        egui::Window::new("Bille's IDE Settings")
            .title_bar(false)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .constrain(true)
            .order(egui::Order::Foreground)
            .fixed_size([win_w, win_h])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Bille's IDE Settings").color(p.on_surface).strong().size(14.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::ui::components::icon_button(ui, crate::ui::icons::UiIcon::X, false, "Close (Esc)", p).clicked() {
                            close_clicked = true;
                        }
                    });
                });
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(p.surface_lowest)
                    .stroke(Stroke::new(1.0_f32, hairline))
                    .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Search, 12.0, p.on_surface_variant);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.settings_search)
                                    .frame(false)
                                    .desired_width((win_w - 72.0).max(220.0))
                                    .hint_text("Search settings (theme, LSP, WASM, deploy, AI, motion)..."),
                            );
                            if !self.settings_search.is_empty()
                                && ui.add(egui::Button::new(RichText::new("×").color(p.on_surface_variant)).frame(false)).clicked()
                            {
                                self.settings_search.clear();
                            }
                        });
                    });
                ui.add_space(6.0);
                ui.separator();
                let search_q = self.settings_search.trim().to_lowercase();

                ui.horizontal_top(|ui| {
                    // Left 8-category navigation rail
                    ui.vertical(|ui| {
                        ui.set_width(142.0);
                        for (idx, (lbl, keywords)) in categories.iter().enumerate() {
                            if !search_q.is_empty()
                                && !lbl.to_lowercase().contains(&search_q)
                                && !keywords.contains(&search_q)
                            {
                                continue;
                            }
                            let active = self.settings_tab == idx;
                            let resp = egui::Frame::new()
                                .fill(if active { p.surface_high } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_min_width(116.0);
                                    ui.label(
                                        RichText::new(*lbl)
                                            .color(if active { p.on_surface } else { p.on_surface_variant })
                                            .strong(),
                                    );
                                })
                                .response
                                .interact(egui::Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if active {
                                let bar = egui::Rect::from_min_size(
                                    egui::pos2(resp.rect.left(), resp.rect.top() + 5.0),
                                    egui::vec2(2.5, (resp.rect.height() - 10.0).max(6.0)),
                                );
                                ui.painter().rect_filled(bar, 1.0, p.primary);
                            }
                            if resp.clicked() {
                                self.settings_tab = idx;
                            }
                        }
                    });
                    ui.separator();

                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        ui.visuals_mut().widgets.inactive.bg_fill = p.surface_highest;
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = p.surface_highest;
                        egui::ScrollArea::vertical()
                            .id_salt("settings_body_scroll")
                            .max_height(body_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(right_w - 14.0);
                                match self.settings_tab {
                                0 => {
                                    ui.label(RichText::new("COLOR THEME").color(p.on_surface_variant).strong().size(10.5));
                                    ui.add_space(4.0);
                                    for &preset in IdeThemePreset::ALL {
                                        let pal = CobaltForgePalette::for_preset(preset);
                                        let is_sel = selected_theme == preset;
                                        let resp = egui::Frame::new()
                                            .fill(if is_sel { p.surface_high } else { p.surface_container })
                                            .stroke(Stroke::new(1.0_f32, if is_sel { p.primary } else { p.outline_variant }))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(10, 7))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.radio_value(&mut selected_theme, preset, RichText::new(preset.label()).strong());
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        for swatch in [pal.accent_cyan, pal.secondary, pal.primary, pal.surface_lowest] {
                                                            let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                                            ui.painter().rect_filled(r, 3.0, swatch);
                                                            ui.painter().rect_stroke(r, 3.0, Stroke::new(1.0_f32, p.outline_variant), egui::StrokeKind::Inside);
                                                        }
                                                    });
                                                });
                                            })
                                            .response
                                            .interact(egui::Sense::click());
                                        if resp.clicked() {
                                            selected_theme = preset;
                                        }
                                        ui.add_space(4.0);
                                    }
                                    ui.separator();
                                    ui.label(RichText::new("LAYOUT & MOTION").color(p.on_surface_variant).strong().size(10.5));
                                    ui.checkbox(&mut self.show_left_sidebar, "Show Sidebar (Ctrl+B)");
                                    ui.checkbox(&mut self.show_terminal, "Show Bottom Panel (Ctrl+J)");
                                    ui.checkbox(&mut self.show_right_panel, "Show AI Agent Workspace");
                                    ui.checkbox(&mut self.zen_mode, "Zen Mode (F11)");
                                    if ui.checkbox(&mut self.reduced_motion, "Reduced Motion (disable UI transitions)").changed() {
                                        changed_prefs = true;
                                    }
                                }
                                1 => {
                                    ui.label(RichText::new("CODE EDITOR").color(p.on_surface_variant).strong().size(10.5));
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.label("Font Size:");
                                        if ui.add(egui::Slider::new(&mut self.editor_font_size, 10.0..=22.0).suffix(" px")).changed() {
                                            changed_prefs = true;
                                        }
                                    });
                                    if ui.checkbox(&mut self.show_codelens, "Show Apex CodeLens (Run Tests, Coverage, Refs)").changed() {
                                        changed_prefs = true;
                                    }
                                    if ui.checkbox(&mut self.show_ai_suggestions, "Show Inline Bille's AI Suggestions").changed() {
                                        changed_prefs = true;
                                    }
                                    if ui.checkbox(&mut self.show_minimap, "Show Code Minimap").changed() {
                                        changed_prefs = true;
                                    }
                                    if ui.checkbox(&mut self.word_wrap, "Word Wrap").changed() {
                                        changed_prefs = true;
                                    }
                                    if ui.checkbox(&mut self.auto_save, "Auto-Save on Edit").changed() {
                                        changed_prefs = true;
                                    }
                                    if ui.checkbox(&mut self.show_flow_panel, "Show Vertical Flow Preview Panel").changed() {
                                        changed_prefs = true;
                                    }
                                    ui.separator();
                                    ui.label(RichText::new("DEFAULT DIFF VIEW").color(p.on_surface_variant).strong().size(10.5));
                                    ui.radio_value(&mut self.diff_view_mode, DiffViewMode::SideBySide, "Side-by-Side");
                                    ui.radio_value(&mut self.diff_view_mode, DiffViewMode::Unified, "Unified");
                                    ui.radio_value(&mut self.diff_view_mode, DiffViewMode::Blame, "Blame");
                                }
                                2 => {
                                    ui.label(RichText::new("LANGUAGE PLATFORM (WAVE 1)").color(p.on_surface_variant).strong().size(10.5));
                                    ui.label(RichText::new("Tree-sitter grammars & LSP server lifecycle management.").color(p.on_surface_variant).size(11.0));
                                    ui.add_space(6.0);
                                    for lang in &self.language_registry.languages {
                                        if !search_q.is_empty()
                                            && !lang.name.to_lowercase().contains(&search_q)
                                            && !lang.group.to_lowercase().contains(&search_q)
                                            && !search_q.contains("lang")
                                            && !search_q.contains("lsp")
                                        {
                                            continue;
                                        }
                                        egui::Frame::new()
                                            .fill(p.surface_container)
                                            .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.vertical(|ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.label(RichText::new(lang.name).color(p.on_surface).strong().size(12.0));
                                                            ui.monospace(RichText::new(format!("[{}]", lang.group)).color(p.accent_cyan).size(10.0));
                                                        });
                                                        ui.monospace(
                                                            RichText::new(format!(
                                                                "{}  ·  {}  ·  {}  ·  fmt: {}",
                                                                lang.extensions.join(", "),
                                                                lang.grammar,
                                                                lang.server_command.unwrap_or("builtin"),
                                                                lang.formatter.unwrap_or("none")
                                                            ))
                                                            .color(p.on_surface_variant)
                                                            .size(10.2),
                                                        );
                                                    });
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        if lang.server_command.is_some() {
                                                            let is_running = matches!(lang.status, LanguageServerStatus::Running);
                                                            let btn_txt = if is_running { "Stop" } else { "Start LSP" };
                                                            if ui.small_button(btn_txt).clicked() {
                                                                lsp_toggle_req = Some(lang.id.to_string());
                                                            }
                                                        }
                                                        let st_col = match lang.status {
                                                            LanguageServerStatus::Running => p.success,
                                                            LanguageServerStatus::Error(_) => p.error,
                                                            LanguageServerStatus::Stopped => p.on_surface_variant,
                                                        };
                                                        ui.monospace(RichText::new(lang.status.label()).color(st_col).size(10.5));
                                                    });
                                                });
                                                if let LanguageServerStatus::Error(ref msg) = lang.status {
                                                    ui.monospace(RichText::new(msg).color(p.warning).size(10.0));
                                                }
                                            });
                                        ui.add_space(4.0);
                                    }
                                }
                                3 => {
                                    ui.label(RichText::new("EXTENSIONS & CAPABILITY SANDBOX").color(p.on_surface_variant).strong().size(10.5));
                                    ui.label(RichText::new("Built-in modules, WASM extensions & isolated external hosts.").color(p.on_surface_variant).size(11.0));
                                    ui.add_space(6.0);
                                    for ext in &mut self.extension_registry.extensions {
                                        egui::Frame::new()
                                            .fill(p.surface_container)
                                            .stroke(Stroke::new(1.0_f32, if ext.enabled { p.outline } else { p.outline_variant }))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.checkbox(&mut ext.enabled, RichText::new(&ext.name).strong().size(12.0));
                                                    ui.monospace(RichText::new(format!("v{}", ext.version)).color(p.on_surface_variant).size(10.5));
                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                        ui.monospace(RichText::new(ext.runtime.label()).color(p.secondary).size(10.5));
                                                    });
                                                });
                                                ui.label(RichText::new(&ext.description).color(p.on_surface_variant).size(10.8));
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.checkbox(&mut ext.permissions.workspace_read, "ws:read");
                                                    ui.checkbox(&mut ext.permissions.workspace_write, "ws:write");
                                                    ui.checkbox(&mut ext.permissions.network, "network");
                                                    ui.checkbox(&mut ext.permissions.process_execution, "process");
                                                });
                                            });
                                        ui.add_space(5.0);
                                    }
                                }
                                4 => {
                                    ui.label(RichText::new("SALESFORCE CLI & DEPLOYMENT").color(p.accent_cyan).strong().size(10.5));
                                    ui.add_space(6.0);

                                    // Active / Target Org Configuration
                                    egui::Frame::new()
                                        .fill(p.surface_low)
                                        .stroke(Stroke::new(1.0_f32, hairline))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::same(12))
                                        .show(ui, |ui| {
                                            ui.set_width(card_w);
                                            ui.label(RichText::new("Target Org").color(p.on_surface).strong().size(11.5));
                                            ui.add_space(6.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                                let org_lbl = if self.selected_org.is_empty() {
                                                    "Select Org...".to_string()
                                                } else {
                                                    self.selected_org.clone()
                                                };
                                                let mut next_org = self.selected_org.clone();
                                                egui::ComboBox::from_id_salt("settings_target_org")
                                                    .selected_text(&org_lbl)
                                                    .width(190.0)
                                                    .show_ui(ui, |ui| {
                                                        for org in &self.orgs {
                                                            let name = org.display_name().to_string();
                                                            let mark = if is_production_org(&name, &self.orgs) { " [PROD]" } else { "" };
                                                            let def = if org.is_default_username { " ★" } else { "" };
                                                            ui.selectable_value(&mut next_org, name.clone(), format!("{name}{mark}{def}"));
                                                        }
                                                    });
                                                if next_org != self.selected_org {
                                                    self.set_selected_org(next_org);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        self.busy_task.is_none(),
                                                        egui::Button::new(RichText::new("Refresh SF Orgs").color(p.on_surface).size(11.0))
                                                            .fill(p.surface_highest)
                                                            .stroke(Stroke::new(1.0_f32, hairline))
                                                            .corner_radius(CornerRadius::same(5)),
                                                    )
                                                    .clicked()
                                                {
                                                    self.busy_task = Some("sf org list".to_string());
                                                    spawn_sf_org_list(self.tx.clone());
                                                }
                                                if !self.selected_org.is_empty()
                                                    && crate::ui::components::secondary_button(ui, "Set CLI Default", p).clicked()
                                                {
                                                    crate::harness_bridge::spawn_sf_set_default_org(
                                                        self.tx.clone(),
                                                        self.workspace_root.clone(),
                                                        self.selected_org.clone(),
                                                    );
                                                }
                                                if crate::ui::components::secondary_button(ui, "Org Browser...", p).clicked() {
                                                    self.show_org_manager = true;
                                                }
                                            });
                                            if let Some(entry) = self.orgs.iter().find(|o| o.display_name() == self.selected_org) {
                                                ui.add_space(5.0);
                                                ui.monospace(
                                                    RichText::new(format!(
                                                        "{} · {} · {}",
                                                        entry.username,
                                                        entry.org_type,
                                                        if entry.connected_status.is_empty() { "Cached" } else { &entry.connected_status }
                                                    ))
                                                    .color(p.on_surface_variant)
                                                    .size(10.0),
                                                );
                                            }
                                        });

                                    ui.add_space(8.0);

                                    // Deploy Guard & Safety
                                    egui::Frame::new()
                                        .fill(p.surface_low)
                                        .stroke(Stroke::new(1.0_f32, hairline))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::same(12))
                                        .show(ui, |ui| {
                                            ui.set_width(card_w);
                                            ui.label(RichText::new("Deploy Guard & Safety").color(p.on_surface).strong().size(11.5));
                                            ui.add_space(6.0);
                                            if ui
                                                .checkbox(
                                                    &mut self.sf_cli_options.deploy_guard_enabled,
                                                    "Enable Deploy Guard (confirm/block deploys to Production & write-protected orgs)",
                                                )
                                                .changed()
                                            {
                                                changed_prefs = true;
                                            }
                                            if !self.selected_org.is_empty() {
                                                ui.add_space(4.0);
                                                let is_prot = self.is_org_write_protected(&self.selected_org);
                                                let is_auto_prod = is_production_org(&self.selected_org, &self.orgs);
                                                let status_col = if !self.sf_cli_options.deploy_guard_enabled {
                                                    p.warning
                                                } else if is_prot {
                                                    p.error
                                                } else {
                                                    p.success
                                                };
                                                let status_txt = if !self.sf_cli_options.deploy_guard_enabled {
                                                    "Guard Disabled"
                                                } else if is_prot {
                                                    "Production Guard Active"
                                                } else {
                                                    "Guard Safe (Sandbox / Dev)"
                                                };
                                                ui.horizontal(|ui| {
                                                    egui::Frame::new()
                                                        .fill(Color32::from_rgba_unmultiplied(status_col.r(), status_col.g(), status_col.b(), 24))
                                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(status_col.r(), status_col.g(), status_col.b(), 80)))
                                                        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_SM))
                                                        .inner_margin(Margin::symmetric(7, 2))
                                                        .show(ui, |ui| {
                                                            ui.label(RichText::new(status_txt).color(status_col).strong().size(10.5));
                                                        });
                                                    if !is_auto_prod
                                                        && crate::ui::components::secondary_button(
                                                            ui,
                                                            if is_prot { "Remove Org Protection" } else { "Protect This Org" },
                                                            p,
                                                        )
                                                        .clicked()
                                                    {
                                                        let org_name = self.selected_org.clone();
                                                        self.toggle_org_write_protection(&org_name);
                                                    }
                                                });
                                            }
                                            ui.add_space(5.0);
                                            egui::Frame::new()
                                                .fill(Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 20))
                                                .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 70)))
                                                .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_SM))
                                                .inner_margin(Margin::symmetric(7, 2))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new("Folder Deploy/Retrieve: BLOCKED (file-level only)")
                                                            .color(p.warning)
                                                            .size(10.2),
                                                    );
                                                });
                                        });

                                    ui.add_space(8.0);

                                    // SF CLI Deploy & Retrieve Flags
                                    egui::Frame::new()
                                        .fill(p.surface_low)
                                        .stroke(Stroke::new(1.0_f32, hairline))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::same(12))
                                        .show(ui, |ui| {
                                            ui.set_width(card_w);
                                            ui.label(RichText::new("SF CLI Deploy & Retrieve Flags").color(p.on_surface).strong().size(11.5));
                                            ui.add_space(4.0);
                                            if ui
                                                .checkbox(
                                                    &mut self.sf_cli_options.check_conflicts,
                                                    "Check for Conflicts (uncheck to pass --ignore-conflicts / -c)",
                                                )
                                                .changed()
                                            {
                                                changed_prefs = true;
                                            }
                                            if ui
                                                .checkbox(
                                                    &mut self.sf_cli_options.ignore_warnings,
                                                    "Ignore Warnings (--ignore-warnings / -g)",
                                                )
                                                .changed()
                                            {
                                                changed_prefs = true;
                                            }
                                            if ui
                                                .checkbox(
                                                    &mut self.sf_cli_options.ignore_errors,
                                                    "Ignore Errors & Don't Roll Back (--ignore-errors / -r)",
                                                )
                                                .changed()
                                            {
                                                changed_prefs = true;
                                            }
                                            if ui
                                                .checkbox(
                                                    &mut self.sf_cli_options.async_mode,
                                                    "Async Deploy (--async)",
                                                )
                                                .changed()
                                            {
                                                changed_prefs = true;
                                            }
                                            ui.add_space(6.0);
                                            egui::Grid::new("sf_cli_flags_dropdown_grid")
                                                .num_columns(2)
                                                .spacing([12.0, 6.0])
                                                .show(ui, |ui| {
                                                    ui.label("Deploy Test Level (--test-level):");
                                                    egui::ComboBox::from_id_salt("settings_test_level")
                                                        .selected_text(&self.deploy_test_level)
                                                        .width(156.0)
                                                        .show_ui(ui, |ui| {
                                                            for lvl in ["NoTestRun", "RunLocalTests", "RunAllTestsInOrg", "RunRelevantTests", "RunSpecifiedTests"] {
                                                                if ui.selectable_value(&mut self.deploy_test_level, lvl.to_string(), lvl).changed() {
                                                                    self.deploy_workflow.test_level = self.deploy_test_level.clone();
                                                                    changed_prefs = true;
                                                                }
                                                            }
                                                        });
                                                    ui.end_row();

                                                    ui.label("Output Verbosity:");
                                                    egui::ComboBox::from_id_salt("settings_deploy_verbosity")
                                                        .selected_text(self.sf_cli_options.verbosity.label())
                                                        .width(156.0)
                                                        .show_ui(ui, |ui| {
                                                            for v in SfDeployVerbosity::ALL {
                                                                if ui.selectable_value(&mut self.sf_cli_options.verbosity, *v, v.label()).changed() {
                                                                    changed_prefs = true;
                                                                }
                                                            }
                                                        });
                                                    ui.end_row();
                                                });
                                            if self.deploy_test_level == "RunSpecifiedTests" {
                                                ui.add_space(4.0);
                                                ui.horizontal(|ui| {
                                                    ui.label("Specific Tests (--tests):");
                                                    ui.add(egui::TextEdit::singleline(&mut self.deploy_workflow.specific_tests).desired_width(240.0).hint_text("TestClassA,TestClassB"));
                                                });
                                            }
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                ui.label("Wait Timeout (--wait mins):");
                                                if ui.add(egui::DragValue::new(&mut self.sf_cli_options.wait_minutes).range(0..=240)).changed() {
                                                    changed_prefs = true;
                                                }
                                                ui.add_space(10.0);
                                                ui.label("API Version (--api-version):");
                                                egui::Frame::new()
                                                    .fill(p.surface_highest)
                                                    .stroke(Stroke::new(1.0_f32, hairline))
                                                    .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_SM))
                                                    .inner_margin(Margin::symmetric(7, 3))
                                                    .show(ui, |ui| {
                                                        if ui
                                                            .add(
                                                                egui::TextEdit::singleline(&mut self.sf_cli_options.api_version)
                                                                    .frame(false)
                                                                    .desired_width(64.0)
                                                                    .hint_text("default"),
                                                            )
                                                            .changed()
                                                        {
                                                            changed_prefs = true;
                                                        }
                                                    });
                                            });
                                        });

                                    ui.add_space(8.0);
                                    if crate::ui::components::secondary_button(ui, "Open 4-Step Deployment Wizard", p).clicked() {
                                        self.deploy_workflow.open = true;
                                    }
                                    ui.add_space(12.0);
                                }
                                5 => {
                                    ui.label(RichText::new("AI & AGENT PLATFORM").color(p.secondary).strong().size(10.5));
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.label("Provider:");
                                        let prev_prov = self.ai_config.provider;
                                        egui::ComboBox::from_id_salt("settings_ai_provider")
                                            .selected_text(self.ai_config.provider.label())
                                            .show_ui(ui, |ui| {
                                                for prov in AiProvider::all() {
                                                    ui.selectable_value(&mut self.ai_config.provider, prov, prov.label());
                                                }
                                            });
                                        if self.ai_config.provider != prev_prov {
                                            self.ai_config.model = self.ai_config.provider.default_model().to_string();
                                            self.ai_config.base_url = self.ai_config.provider.default_base_url().to_string();
                                            self.ai_config.api_key_env = self.ai_config.provider.default_key_env().to_string();
                                            changed_prefs = true;
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Model:");
                                        if ui.text_edit_singleline(&mut self.ai_config.model).changed() {
                                            changed_prefs = true;
                                        }
                                    });
                                    if self.ai_config.provider != AiProvider::CliHarness {
                                        ui.horizontal(|ui| {
                                            ui.label("Base URL:");
                                            if ui.text_edit_singleline(&mut self.ai_config.base_url).changed() {
                                                changed_prefs = true;
                                            }
                                        });
                                    }
                                    if !matches!(self.ai_config.provider, AiProvider::Ollama | AiProvider::CliHarness) {
                                        ui.horizontal(|ui| {
                                            ui.label("API Key Env:");
                                            if ui.text_edit_singleline(&mut self.ai_config.api_key_env).changed() {
                                                changed_prefs = true;
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("Session Key (in-memory):");
                                            ui.add(egui::TextEdit::singleline(&mut self.ai_config.session_api_key).password(true).hint_text("Optional override"));
                                        });
                                    }
                                    if ui.button("Test Provider Connection").clicked() {
                                        spawn_test_connection(
                                            self.tx.clone(),
                                            self.ai_config.clone(),
                                            self.workspace_root.clone(),
                                        );
                                        self.toast(ToastKind::Info, "AI Provider", "Testing connection...");
                                    }
                                    ui.separator();
                                    if ui.checkbox(&mut self.ai_require_approval, "Require Diff & Command Approval").changed() {
                                        changed_prefs = true;
                                    }
                                    if ui.checkbox(&mut self.ai_auto_verify, "Auto-Verify Tests after applying Agent Patch").changed() {
                                        changed_prefs = true;
                                    }
                                    ui.checkbox(&mut self.agent_live_cli, "Enable Live CLI Execution (`SF agent harness`)");
                                    ui.checkbox(&mut self.agent_attach_active_file, "Attach Active File Context");
                                    ui.checkbox(&mut self.agent_attach_diagnostics, "Attach Preflight Diagnostics");
                                    ui.checkbox(&mut self.agent_attach_git_diff, "Attach Git Change Summary");
                                    ui.checkbox(&mut self.agent_attach_org, "Attach Active Salesforce Org");
                                    if let Some(cfg) = &self.routing_config {
                                        ui.horizontal(|ui| {
                                            ui.label("Routing Profile:");
                                            let mut names: Vec<String> = cfg.profiles.keys().cloned().collect();
                                            names.sort();
                                            let prev = self.selected_profile.clone();
                                            egui::ComboBox::from_id_salt("settings_profile_select")
                                                .selected_text(&self.selected_profile)
                                                .show_ui(ui, |ui| {
                                                    for name in names {
                                                        ui.selectable_value(&mut self.selected_profile, name.clone(), name);
                                                    }
                                                });
                                            if self.selected_profile != prev {
                                                self.persisted_state.selected_profile = Some(self.selected_profile.clone());
                                                save_ide_state(&self.persisted_state);
                                            }
                                        });
                                    }
                                }
                                6 => {
                                    ui.label(RichText::new("GIT & SOURCE CONTROL").color(p.on_surface_variant).strong().size(10.5));
                                    ui.add_space(4.0);
                                    ui.monospace(format!("Active Branch: {}", self.git_summary.branch));
                                    ui.monospace(format!("Remotes: {}  ·  Stashes: {}  ·  Commits loaded: {}", self.git_summary.remotes.len(), self.git_summary.stashes.len(), self.git_summary.commits.len()));
                                    ui.add_space(4.0);
                                    ui.label("Default Diff Viewer:");
                                    ui.radio_value(&mut self.diff_view_mode, DiffViewMode::SideBySide, "Side-by-Side");
                                    ui.radio_value(&mut self.diff_view_mode, DiffViewMode::Unified, "Unified (with Hunk Staging)");
                                    ui.radio_value(&mut self.diff_view_mode, DiffViewMode::Blame, "Blame");
                                }
                                7 => {
                                    ui.label(RichText::new("TERMINAL & WORKSPACE TRUST").color(p.on_surface_variant).strong().size(10.5));
                                    ui.add_space(4.0);
                                    ui.monospace(format!("Active PTY Sessions: {}", self.pty_sessions.len()));
                                    ui.separator();
                                    if ui.checkbox(&mut self.trusted_workspace, "Trust This Workspace for CLI & LSP").changed() {
                                        trigger_trust_toggle = true;
                                    }
                                    ui.add_space(8.0);
                                    if ui.button("Reset Layout & Defaults").clicked() {
                                        trigger_reset = true;
                                    }
                                }
                                _ => {
                                    ui.label(RichText::new("IDE UPDATES (GITHUB RELEASES)").color(p.on_surface_variant).strong().size(10.5));
                                    ui.add_space(4.0);
                                    ui.monospace(format!("Installed Version: v{}", crate::updater::CURRENT_VERSION));
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label("GitHub Repository (owner/repo):");
                                        let resp = ui.add(
                                            egui::TextEdit::singleline(&mut self.update_state.repo_slug)
                                                .desired_width(240.0)
                                                .hint_text("owner/sf-agent-ide"),
                                        );
                                        if resp.changed() {
                                            self.persisted_state.update_github_repo = Some(self.update_state.repo_slug.clone());
                                            save_ide_state(&self.persisted_state);
                                        }
                                    });
                                    if ui.checkbox(&mut self.update_state.auto_check, "Automatically check for updates on startup").changed() {
                                        self.persisted_state.auto_check_updates = Some(self.update_state.auto_check);
                                        save_ide_state(&self.persisted_state);
                                    }
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if ui.add_enabled(!self.update_state.checking, egui::Button::new("Check for Updates")).clicked() {
                                            self.trigger_check_for_updates(false);
                                        }
                                        if (self.update_state.available_release.is_some() || self.update_state.staged_update.is_some())
                                            && ui.button(RichText::new("Open Update Window...").color(p.primary).strong()).clicked() {
                                                self.update_state.modal_open = true;
                                            }
                                    });
                                    ui.add_space(6.0);
                                    if self.update_state.checking {
                                        ui.horizontal(|ui| {
                                            ui.spinner();
                                            ui.label("Checking GitHub Releases...");
                                        });
                                    } else if let Some(err) = &self.update_state.error_message {
                                        ui.label(RichText::new(err).color(p.error).size(11.5));
                                    } else if let Some(msg) = &self.update_state.status_message {
                                        let col = if self.update_state.available_release.is_some() { p.primary } else { p.success };
                                        ui.label(RichText::new(msg).color(col).size(11.5));
                                    }
                                    ui.add_space(10.0);
                                    ui.separator();
                                    ui.label(RichText::new("Environment Doctor & Diagnostics").strong().color(p.on_surface).size(12.5));
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.small_button("Run Environment Doctor").clicked() {
                                            self.doctor_results = crate::env_doctor::run_environment_doctor(&self.ai_config);
                                        }
                                        if ui.small_button("Export Redacted Diagnostics").clicked() {
                                            let checks = if self.doctor_results.is_empty() {
                                                crate::env_doctor::run_environment_doctor(&self.ai_config)
                                            } else {
                                                self.doctor_results.clone()
                                            };
                                            match crate::env_doctor::export_diagnostics_bundle(&self.workspace_root, &self.logs, &checks) {
                                                Ok(path) => {
                                                    self.logs.push(format!("[diagnostics] Exported redacted bundle to {}", path.display()));
                                                    self.update_state.status_message = Some(format!("Diagnostics saved: {}", path.display()));
                                                }
                                                Err(err) => {
                                                    self.update_state.error_message = Some(err);
                                                }
                                            }
                                        }
                                    });
                                    for item in &self.doctor_results {
                                        let col = if item.ok { p.success } else { p.warning };
                                        ui.horizontal_wrapped(|ui| {
                                            ui.monospace(RichText::new(if item.ok { "[OK]" } else { "[WARN]" }).color(col).strong().size(10.5));
                                            ui.label(RichText::new(&item.name).color(p.on_surface).size(11.0).strong());
                                            ui.label(RichText::new(&item.detail).color(p.on_surface_variant).size(10.5));
                                        });
                                    }
                                }
                            }
                        });
                    });
                });
            });

        if close_clicked {
            open = false;
        }

        if let Some(lang_id) = lsp_toggle_req {
            self.toggle_or_restart_lsp(&lang_id, true);
        }
        if selected_theme != self.theme_preset {
            self.set_theme(selected_theme);
        }
        if changed_prefs {
            self.persist_editor_prefs();
        }
        if trigger_trust_toggle {
            let ws_str = self.workspace_root.to_string_lossy().to_string();
            if self.trusted_workspace {
                if !self.persisted_state.trusted_workspaces.contains(&ws_str) {
                    self.persisted_state.trusted_workspaces.push(ws_str);
                }
            } else {
                self.persisted_state.trusted_workspaces.retain(|w| w != &ws_str);
            }
            save_ide_state(&self.persisted_state);
        }
        if trigger_reset {
            self.reset_layout_defaults();
        }
        self.settings_open = open;
    }

    pub(super) fn open_new_project_modal(&mut self) {
        if self.new_project_parent.trim().is_empty() {
            self.new_project_parent = self
                .workspace_root
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| self.workspace_root.to_string_lossy().to_string());
        }
        self.new_project_error = None;
        self.new_project_open = true;
    }

    pub(super) fn open_clone_modal(&mut self) {
        if self.clone_modal_parent.trim().is_empty() {
            self.clone_modal_parent = self
                .workspace_root
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| self.workspace_root.to_string_lossy().to_string());
        }
        self.clone_modal_open = true;
    }

    pub(super) fn render_new_project_modal(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.new_project_open {
            return;
        }
        let mut open = self.new_project_open;
        let mut cancel_clicked = false;
        egui::Window::new("New Project")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Create a new Salesforce DX or multi-language project")
                        .color(p.on_surface_variant)
                        .size(12.0),
                );
                ui.add_space(10.0);

                ui.label(RichText::new("1. Project Type / Language").color(p.primary).strong().size(12.0));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for kind in ProjectTemplateKind::ALL {
                        let selected = self.new_project_kind == *kind;
                        let fill = if selected { p.primary_container } else { p.surface_high };
                        let text_col = if selected { p.on_primary_container } else { p.on_surface };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("[{}] {}", kind.badge(), kind.label()))
                                        .color(text_col)
                                        .size(11.5),
                                )
                                .fill(fill)
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if selected { p.primary } else { p.outline_variant },
                                )),
                            )
                            .clicked()
                        {
                            self.new_project_kind = *kind;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(self.new_project_kind.description())
                        .color(p.on_surface_variant)
                        .size(11.0),
                );

                ui.add_space(10.0);
                ui.label(RichText::new("2. Name & Location").color(p.primary).strong().size(12.0));
                ui.add_space(4.0);

                egui::Grid::new("new_project_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Project Name:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_project_name)
                                .desired_width(380.0)
                                .hint_text("e.g. my-salesforce-app"),
                        );
                        ui.end_row();

                        ui.label("Location:");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_project_parent)
                                    .desired_width(310.0),
                            );
                            if ui.button("Browse...").clicked() && self.busy_task.is_none() {
                                self.busy_task = Some("folder picker".to_string());
                                let init = PathBuf::from(self.new_project_parent.trim());
                                spawn_pick_folder_for(
                                    self.tx.clone(),
                                    if init.exists() { init } else { self.workspace_root.clone() },
                                    "Select Parent Folder for New Project",
                                    FolderPickPurpose::NewProjectParent,
                                );
                            }
                        });
                        ui.end_row();

                        if self.new_project_kind == ProjectTemplateKind::SalesforceDx {
                            ui.label("SFDX Template:");
                            ui.horizontal(|ui| {
                                for v in SfdxTemplateVariant::ALL {
                                    ui.selectable_value(&mut self.new_project_sfdx_variant, *v, v.label());
                                }
                            });
                            ui.end_row();

                            ui.label("API Version:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_project_sfdx_api)
                                    .desired_width(90.0),
                            );
                            ui.end_row();
                        } else if self.new_project_kind == ProjectTemplateKind::Rust {
                            ui.label("Crate Type:");
                            ui.horizontal(|ui| {
                                ui.selectable_value(
                                    &mut self.new_project_rust_variant,
                                    RustTemplateVariant::Binary,
                                    RustTemplateVariant::Binary.label(),
                                );
                                ui.selectable_value(
                                    &mut self.new_project_rust_variant,
                                    RustTemplateVariant::Library,
                                    RustTemplateVariant::Library.label(),
                                );
                            });
                            ui.end_row();
                        }
                    });

                let name_valid = validate_project_name(&self.new_project_name);
                let target_preview = PathBuf::from(self.new_project_parent.trim())
                    .join(self.new_project_name.trim());
                ui.add_space(4.0);
                ui.monospace(
                    RichText::new(format!("Target: {}", target_preview.display()))
                        .color(p.accent_cyan)
                        .size(11.0),
                );

                ui.add_space(10.0);
                ui.label(RichText::new("3. Git & Setup Options").color(p.primary).strong().size(12.0));
                ui.checkbox(&mut self.new_project_gitignore, "Create language-tailored .gitignore");
                ui.checkbox(&mut self.new_project_init_git, "Initialize Git repository (git init -b main)");
                ui.add_enabled_ui(self.new_project_init_git, |ui| {
                    ui.checkbox(&mut self.new_project_initial_commit, "Create initial commit (if git user.name & email are configured)");
                });

                if let Err(err) = &name_valid {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).color(p.error).size(11.5));
                }
                if let Some(err) = &self.new_project_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).color(p.error).size(11.5));
                }

                ui.add_space(12.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_create = !self.new_project_creating
                            && self.busy_task.is_none()
                            && name_valid.is_ok()
                            && !self.new_project_parent.trim().is_empty();
                        let btn_label = if self.new_project_creating {
                            "Creating..."
                        } else {
                            "Create & Open Project"
                        };
                        if ui
                            .add_enabled(
                                can_create,
                                egui::Button::new(RichText::new(btn_label).color(p.on_primary).strong())
                                    .fill(p.primary),
                            )
                            .clicked()
                        {
                            self.new_project_error = None;
                            self.new_project_creating = true;
                            self.busy_task = Some("create project".to_string());
                            spawn_create_project(
                                self.tx.clone(),
                                NewProjectOptions {
                                    name: self.new_project_name.trim().to_string(),
                                    parent_dir: PathBuf::from(self.new_project_parent.trim()),
                                    kind: self.new_project_kind,
                                    sfdx_variant: self.new_project_sfdx_variant,
                                    sfdx_api_version: self.new_project_sfdx_api.trim().to_string(),
                                    rust_variant: self.new_project_rust_variant,
                                    init_git: self.new_project_init_git,
                                    create_gitignore: self.new_project_gitignore,
                                    initial_commit: self.new_project_initial_commit,
                                },
                            );
                        }
                    });
                });
            });
        if cancel_clicked {
            open = false;
        }
        self.new_project_open = open;
    }

    pub(super) fn render_clone_modal(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.clone_modal_open {
            return;
        }
        let mut open = self.clone_modal_open;
        let mut cancel_clicked = false;
        egui::Window::new("Clone Git Repository")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Clone an existing Git repository and open it in Bille's IDE.")
                        .color(p.on_surface_variant)
                        .size(12.0),
                );
                ui.add_space(10.0);
                egui::Grid::new("clone_repo_grid")
                    .num_columns(2)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Repository URL:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.clone_modal_url)
                                .desired_width(360.0)
                                .hint_text("https://github.com/org/repo.git"),
                        );
                        ui.end_row();

                        ui.label("Parent Folder:");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.clone_modal_parent)
                                    .desired_width(290.0),
                            );
                            if ui.button("Browse...").clicked() && self.busy_task.is_none() {
                                self.busy_task = Some("folder picker".to_string());
                                let init = PathBuf::from(self.clone_modal_parent.trim());
                                spawn_pick_folder_for(
                                    self.tx.clone(),
                                    if init.exists() { init } else { self.workspace_root.clone() },
                                    "Select Parent Folder for Cloned Repo",
                                    FolderPickPurpose::CloneTarget,
                                );
                            }
                        });
                        ui.end_row();
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let can_clone = self.busy_task.is_none()
                            && !self.clone_modal_url.trim().is_empty()
                            && !self.clone_modal_parent.trim().is_empty();
                        if ui
                            .add_enabled(
                                can_clone,
                                egui::Button::new(RichText::new("Clone & Open").color(p.on_primary).strong())
                                    .fill(p.primary),
                            )
                            .clicked()
                        {
                            let url = self.clone_modal_url.trim().to_string();
                            let parent = PathBuf::from(self.clone_modal_parent.trim());
                            self.clone_modal_open = false;
                            self.busy_task = Some("git clone".to_string());
                            spawn_git_clone(self.tx.clone(), parent, url);
                        }
                    });
                });
            });
        if cancel_clicked {
            open = false;
        }
        self.clone_modal_open = open;
    }

    pub(super) fn trigger_check_for_updates(&mut self, silent_on_error: bool) {
        if self.update_state.checking || self.update_state.downloading {
            return;
        }
        self.update_state.checking = true;
        self.update_state.error_message = None;
        self.update_state.status_message = Some("Checking GitHub Releases...".to_string());
        crate::updater::spawn_check_for_updates(
            self.tx.clone(),
            self.update_state.repo_slug.clone(),
            silent_on_error,
        );
    }

    pub(super) fn render_update_modal(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.update_state.modal_open {
            return;
        }
        let mut open = self.update_state.modal_open;
        let mut close_clicked = false;
        let mut trigger_check = false;
        let mut trigger_download: Option<(String, String, String)> = None;
        let mut trigger_restart: Option<crate::updater::StagedUpdate> = None;
        let mut open_url: Option<String> = None;

        egui::Window::new("Bille's IDE Updates")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .default_width(540.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Current version: v{}", crate::updater::CURRENT_VERSION))
                            .color(p.on_surface)
                            .strong()
                            .size(12.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("GitHub Releases").color(p.on_surface_variant).size(11.0));
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Repository:");
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.update_state.repo_slug)
                            .desired_width(250.0)
                            .hint_text("owner/sf-agent-ide"),
                    );
                    if resp.changed() {
                        self.persisted_state.update_github_repo = Some(self.update_state.repo_slug.clone());
                        save_ide_state(&self.persisted_state);
                    }
                    if ui
                        .add_enabled(
                            !self.update_state.checking && !self.update_state.downloading,
                            egui::Button::new("Check Now"),
                        )
                        .clicked()
                    {
                        trigger_check = true;
                    }
                });
                ui.add_space(8.0);
                ui.separator();

                if self.update_state.checking {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking GitHub for the latest release...");
                    });
                    ui.add_space(8.0);
                } else if let Some(err) = &self.update_state.error_message {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).color(p.error).size(12.0));
                    ui.add_space(6.0);
                }

                if let Some(rel) = self.update_state.available_release.clone() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("New Release Available: {}", rel.release_name))
                                .color(p.primary)
                                .strong()
                                .size(13.5),
                        );
                        if !rel.published_at.is_empty() {
                            let date = rel.published_at.get(..10).unwrap_or(&rel.published_at);
                            ui.label(RichText::new(format!("({date})")).color(p.on_surface_variant).size(11.0));
                        }
                    });
                    if let Some(name) = &rel.asset_name {
                        let size_str = rel
                            .asset_size
                            .map(crate::updater::format_bytes)
                            .unwrap_or_else(|| "unknown size".to_string());
                        ui.monospace(RichText::new(format!("Package: {name} · {size_str}")).color(p.on_surface_variant).size(11.0));
                    } else {
                        ui.label(
                            RichText::new("No downloadable binary asset found on this release. Use 'Open on GitHub' to download manually.")
                                .color(p.warning)
                                .size(11.5),
                        );
                    }

                    if !rel.release_notes.trim().is_empty() {
                        ui.add_space(6.0);
                        ui.label(RichText::new("Release Notes").color(p.on_surface_variant).strong().size(10.5));
                        egui::Frame::new()
                            .fill(p.surface_low)
                            .stroke(Stroke::new(1.0_f32, p.outline_variant))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("update_release_notes_scroll")
                                    .max_height(180.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(&rel.release_notes).size(11.5).color(p.on_surface));
                                    });
                            });
                    }

                    if self.update_state.downloading {
                        ui.add_space(8.0);
                        let (frac, label) = match self.update_state.download_progress {
                            Some((dl, Some(tot))) if tot > 0 => (
                                (dl as f32 / tot as f32).clamp(0.0, 1.0),
                                format!(
                                    "Downloading {} / {}...",
                                    crate::updater::format_bytes(dl),
                                    crate::updater::format_bytes(tot)
                                ),
                            ),
                            Some((dl, None)) => (
                                0.5,
                                format!("Downloading {}...", crate::updater::format_bytes(dl)),
                            ),
                            _ => (0.0, "Starting download...".to_string()),
                        };
                        ui.add(egui::ProgressBar::new(frac).text(label).animate(true));
                    } else if let Some(staged) = &self.update_state.staged_update {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Update {} is ready to install. The IDE will close, replace the executable, and relaunch.",
                                staged.version_tag
                            ))
                            .color(p.success)
                            .size(11.5),
                        );
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Close").clicked() {
                            close_clicked = true;
                        }
                        if !rel.html_url.is_empty() && ui.button("Open on GitHub").clicked() {
                            open_url = Some(rel.html_url.clone());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(staged) = self.update_state.staged_update.clone() {
                                if ui
                                    .button(
                                        RichText::new("Restart & Apply Update")
                                            .color(p.on_primary)
                                            .strong(),
                                    )
                                    .clicked()
                                {
                                    trigger_restart = Some(staged);
                                }
                            } else if let (Some(url), Some(name)) = (rel.asset_url.clone(), rel.asset_name.clone())
                                && ui
                                    .add_enabled(
                                        !self.update_state.downloading,
                                        egui::Button::new(
                                            RichText::new("Download & Install Update")
                                                .color(p.on_primary)
                                                .strong(),
                                        )
                                        .fill(p.primary),
                                    )
                                    .clicked()
                                {
                                    trigger_download = Some((url, name, rel.latest_version.clone()));
                                }
                        });
                    });
                } else {
                    if !self.update_state.checking
                        && let Some(msg) = &self.update_state.status_message {
                            ui.add_space(6.0);
                            ui.label(RichText::new(msg).color(p.success).size(12.0));
                        }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Close").clicked() {
                            close_clicked = true;
                        }
                    });
                }
            });

        if close_clicked {
            open = false;
        }
        self.update_state.modal_open = open;

        if trigger_check {
            self.trigger_check_for_updates(false);
        }
        if let Some((url, name, tag)) = trigger_download {
            self.update_state.downloading = true;
            self.update_state.download_progress = Some((0, None));
            self.update_state.error_message = None;
            crate::updater::spawn_download_update(self.tx.clone(), url, name, tag);
        }
        if let Some(url) = open_url {
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        if let Some(staged) = trigger_restart {
            let has_dirty = self.open_buffers.iter().any(|b| b.dirty);
            if has_dirty {
                self.save_all_buffers();
            }
            match crate::updater::launch_updater_and_prepare_exit(&staged) {
                Ok(()) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(err) => {
                    self.update_state.error_message = Some(err.clone());
                    self.toast(ToastKind::Error, "Update Failed", err);
                }
            }
        }
    }


}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HarnessGateShortcutAction {
    None,
    Minimize,
    Approve,
    RequestRevision,
    SubmitInput,
    SelectChoice(usize),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct HarnessGateShortcutInput {
    pub(super) kind: HarnessGateKind,
    pub(super) ctrl_enter: bool,
    pub(super) esc: bool,
    pub(super) digit_choice_idx: Option<usize>,
    pub(super) choice_count: usize,
    pub(super) allow_custom: bool,
    pub(super) has_input_text: bool,
    pub(super) has_feedback_text: bool,
    pub(super) text_focused: bool,
}

/// Resolves keyboard shortcuts for the active Harness Gate modal.
pub(super) fn resolve_harness_gate_shortcut(input: HarnessGateShortcutInput) -> HarnessGateShortcutAction {
    if input.esc {
        return HarnessGateShortcutAction::Minimize;
    }
    if input.ctrl_enter {
        return match input.kind {
            HarnessGateKind::Approval => HarnessGateShortcutAction::Approve,
            HarnessGateKind::Review => {
                if input.has_feedback_text {
                    HarnessGateShortcutAction::RequestRevision
                } else {
                    HarnessGateShortcutAction::Approve
                }
            }
            HarnessGateKind::Input => {
                if (input.allow_custom || input.choice_count == 0) && input.has_input_text {
                    HarnessGateShortcutAction::SubmitInput
                } else {
                    HarnessGateShortcutAction::None
                }
            }
        };
    }
    if !input.text_focused
        && matches!(input.kind, HarnessGateKind::Input)
        && let Some(idx) = input.digit_choice_idx
        && idx < input.choice_count
    {
        return HarnessGateShortcutAction::SelectChoice(idx);
    }
    HarnessGateShortcutAction::None
}

/// Returns the footer keyboard-shortcut hint for a Harness Gate modal.
pub(super) fn harness_gate_shortcut_hint(
    kind: HarnessGateKind,
    has_choices: bool,
    has_feedback: bool,
) -> &'static str {
    match kind {
        HarnessGateKind::Approval => "Ctrl+Enter: Approve · Esc: Minimize to inspect code",
        HarnessGateKind::Review => {
            if has_feedback {
                "Ctrl+Enter: Request Revision · Esc: Minimize to inspect code"
            } else {
                "Ctrl+Enter: Approve · Esc: Minimize to inspect code"
            }
        }
        HarnessGateKind::Input => {
            if has_choices {
                "1-9: Pick choice · Ctrl+Enter: Submit · Esc: Minimize to inspect code"
            } else {
                "Ctrl+Enter: Submit · Esc: Minimize to inspect code"
            }
        }
    }
}

impl SfAgentIdeApp {
    pub(super) fn render_harness_gate_window(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        let Some(mut gate) = self.active_harness_gate.take() else {
            return;
        };
        if gate.minimized {
            self.active_harness_gate = Some(gate);
            return;
        }
        let mut keep_open = true;
        let mut response_to_send: Option<HarnessGateResponse> = None;
        let mut copied_pr_url = false;
        let mut text_focused = false;

        egui::Window::new(format!("Harness Gate — {}", gate.req.title))
            .id(egui::Id::new("harness_gate_modal"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if gate.req.is_deploy_gate || gate.req.is_org_selection_gate || gate.req.is_interactive_chat {
                        if gate.req.is_deploy_gate {
                            crate::ui::components::badge(ui, "DEPLOY GATE", crate::ui::components::BadgeTone::Warning, p);
                        }
                        if gate.req.is_org_selection_gate {
                            crate::ui::components::badge(ui, "ORG SELECTION", crate::ui::components::BadgeTone::Accent, p);
                        }
                        if gate.req.is_interactive_chat {
                            crate::ui::components::badge(ui, "INTERACTIVE", crate::ui::components::BadgeTone::Info, p);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("Minimize (Esc)")
                            .on_hover_text("Hide gate temporarily to inspect files or diffs")
                            .clicked()
                        {
                            gate.minimized = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new(&gate.req.description).color(p.on_surface));
                if let Some(ref url) = gate.req.pr_url {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(RichText::new(format!("PR: {url}")).color(p.accent_cyan).size(11.0));
                        if ui.small_button("Copy PR").on_hover_text("Copy PR URL").clicked() {
                            ui.ctx().copy_text(url.clone());
                            copied_pr_url = true;
                        }
                        if ui.small_button("Open PR").on_hover_text("Open PR in browser").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
                        }
                    });
                }
                ui.add_space(8.0);

                match gate.req.kind {
                    HarnessGateKind::Approval => {
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Approve").color(p.on_primary_container).strong())
                                        .fill(p.primary_container),
                                )
                                .clicked()
                            {
                                response_to_send = Some(HarnessGateResponse::approve());
                                keep_open = false;
                            }
                            if ui
                                .add(egui::Button::new(RichText::new("Reject").color(p.error)).fill(p.surface_high))
                                .clicked()
                            {
                                response_to_send = Some(HarnessGateResponse::reject());
                                keep_open = false;
                            }
                        });
                    }
                    HarnessGateKind::Review => {
                        ui.label(RichText::new("Revision feedback (if revising):").size(11.5).color(p.on_surface_variant));
                        let te = ui.add(
                            egui::TextEdit::multiline(&mut gate.feedback_text)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY),
                        );
                        text_focused |= te.has_focus();
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("Approve").color(p.on_primary_container).strong())
                                        .fill(p.primary_container),
                                )
                                .clicked()
                            {
                                response_to_send = Some(HarnessGateResponse::review_approve());
                                keep_open = false;
                            }
                            if ui
                                .add_enabled(!gate.feedback_text.trim().is_empty(), egui::Button::new("Request Revision"))
                                .clicked()
                            {
                                response_to_send = Some(HarnessGateResponse::review_revise(gate.feedback_text.trim()));
                                keep_open = false;
                            }
                            if ui
                                .add(egui::Button::new(RichText::new("Cancel Run").color(p.error)).fill(p.surface_high))
                                .clicked()
                            {
                                response_to_send = Some(HarnessGateResponse::review_cancel());
                                keep_open = false;
                            }
                        });
                    }
                    HarnessGateKind::Input => {
                        if let Some(ref choices) = gate.req.choices {
                            ui.horizontal_wrapped(|ui| {
                                for (idx, choice) in choices.iter().enumerate() {
                                    let label = if idx < 9 {
                                        format!("[{}] {choice}", idx + 1)
                                    } else {
                                        choice.clone()
                                    };
                                    if ui.button(label).clicked() {
                                        response_to_send = Some(HarnessGateResponse::input(choice.clone()));
                                        keep_open = false;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                        }
                        if gate.req.allow_custom || gate.req.choices.is_none() {
                            ui.horizontal(|ui| {
                                let te = ui.add(
                                    egui::TextEdit::singleline(&mut gate.input_text)
                                        .desired_width(340.0)
                                        .hint_text("Enter response..."),
                                );
                                text_focused |= te.has_focus();
                                if ui.button("Submit").clicked() {
                                    response_to_send = Some(HarnessGateResponse::input(gate.input_text.trim()));
                                    keep_open = false;
                                }
                            });
                        }
                    }
                }

                ui.add_space(6.0);
                ui.separator();
                let has_choices = gate.req.choices.as_ref().is_some_and(|c| !c.is_empty());
                let hint = harness_gate_shortcut_hint(
                    gate.req.kind,
                    has_choices,
                    !gate.feedback_text.trim().is_empty(),
                );
                ui.label(RichText::new(hint).color(p.on_surface_variant).size(10.0));
            });

        if copied_pr_url {
            self.toast(ToastKind::Info, "Copied", "PR URL copied to clipboard.");
        }

        if response_to_send.is_none() && keep_open && !gate.minimized {
            const DIGIT_KEYS: [egui::Key; 9] = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
                egui::Key::Num7,
                egui::Key::Num8,
                egui::Key::Num9,
            ];
            let (ctrl_enter, esc, digit_choice_idx) = ctx.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter) && (i.modifiers.ctrl || i.modifiers.mac_cmd),
                    i.key_pressed(egui::Key::Escape),
                    DIGIT_KEYS.iter().position(|&k| i.key_pressed(k)),
                )
            });
            let choice_count = gate.req.choices.as_ref().map_or(0, Vec::len);
            match resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: gate.req.kind,
                ctrl_enter,
                esc,
                digit_choice_idx,
                choice_count,
                allow_custom: gate.req.allow_custom,
                has_input_text: !gate.input_text.trim().is_empty(),
                has_feedback_text: !gate.feedback_text.trim().is_empty(),
                text_focused,
            }) {
                HarnessGateShortcutAction::None => {}
                HarnessGateShortcutAction::Minimize => {
                    gate.minimized = true;
                }
                HarnessGateShortcutAction::Approve => {
                    response_to_send = Some(if matches!(gate.req.kind, HarnessGateKind::Review) {
                        HarnessGateResponse::review_approve()
                    } else {
                        HarnessGateResponse::approve()
                    });
                    keep_open = false;
                }
                HarnessGateShortcutAction::RequestRevision => {
                    response_to_send = Some(HarnessGateResponse::review_revise(gate.feedback_text.trim()));
                    keep_open = false;
                }
                HarnessGateShortcutAction::SubmitInput => {
                    response_to_send = Some(HarnessGateResponse::input(gate.input_text.trim()));
                    keep_open = false;
                }
                HarnessGateShortcutAction::SelectChoice(idx) => {
                    if let Some(choice) = gate.req.choices.as_ref().and_then(|c| c.get(idx)) {
                        response_to_send = Some(HarnessGateResponse::input(choice.clone()));
                        keep_open = false;
                    }
                }
            }
        }

        if let Some(resp) = response_to_send
            && let Err(err) = gate.req.bridge.respond_gate(&gate.req.gate_id, resp) {
                keep_open = true;
                self.toast(ToastKind::Error, "Harness Gate Error", err.to_string());
            }
        if keep_open {
            self.active_harness_gate = Some(gate);
        }
    }
}

impl SfAgentIdeApp {
    /// Screen 5: Dedicated 4-Step Visual Salesforce Deployment Workflow.
    pub(super) fn render_deploy_workflow_window(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.deploy_workflow.open {
            return;
        }
        let mut open = self.deploy_workflow.open;
        let is_prod = self.is_deploy_guarded(&self.selected_org);
        let mut trigger_start_deploy = false;
        let mut jump_to_error: Option<(String, usize)> = None;
        let mut preview_diff_path: Option<String> = None;

        egui::Window::new("Salesforce Deployment Workflow")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([740.0, 500.0])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                // Stepper Header
                ui.horizontal(|ui| {
                    for st in [
                        DeployStep::SelectMetadata,
                        DeployStep::Review,
                        DeployStep::Deploy,
                        DeployStep::Result,
                    ] {
                        let active = self.deploy_workflow.step == st;
                        if render_underline_tab(ui, st.label(), None, active, p).clicked() {
                            self.deploy_workflow.step = st;
                        }
                        ui.add_space(10.0);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let org_txt = if self.selected_org.is_empty() { "default" } else { &self.selected_org };
                        ui.monospace(
                            RichText::new(format!(
                                "Org: {org_txt}{}",
                                if is_prod { " [PROD LOCKED]" } else { "" }
                            ))
                            .color(if is_prod { p.warning } else { p.accent_cyan })
                            .size(11.0),
                        );
                    });
                });
                ui.separator();
                ui.add_space(4.0);

                match self.deploy_workflow.step {
                    DeployStep::SelectMetadata => {
                        let grouped = classify_salesforce_metadata(&self.files);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.deploy_workflow.search_filter)
                                    .desired_width(260.0)
                                    .hint_text("Filter metadata components..."),
                            );
                            if ui.small_button("Select All").clicked() {
                                for (_, items) in &grouped {
                                    for f in items {
                                        self.deploy_workflow.selected_paths.insert(f.rel_path.clone());
                                    }
                                }
                            }
                            if ui.small_button("Deselect All").clicked() {
                                self.deploy_workflow.selected_paths.clear();
                            }
                            if ui.small_button("Select Git Changed").clicked() {
                                for ch in &self.git_summary.changes {
                                    if ch.path.contains("force-app") || ch.path.ends_with(".cls") || ch.path.ends_with(".trigger") || ch.path.ends_with(".xml") {
                                        self.deploy_workflow.selected_paths.insert(ch.path.clone());
                                    }
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.monospace(RichText::new(format!("{} selected", self.deploy_workflow.selected_paths.len())).color(p.accent_cyan).size(11.0));
                            });
                        });
                        ui.separator();
                        let q = self.deploy_workflow.search_filter.to_lowercase();
                        egui::ScrollArea::vertical().id_salt("deploy_select_scroll").max_height(320.0).show(ui, |ui| {
                            for (cat, items) in grouped {
                                if items.is_empty() {
                                    continue;
                                }
                                egui::CollapsingHeader::new(RichText::new(format!("{} ({})", cat.label(), items.len())).strong().color(p.primary))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        for f in items {
                                            if !q.is_empty() && !f.rel_path.to_lowercase().contains(&q) {
                                                continue;
                                            }
                                            let mut checked = self.deploy_workflow.selected_paths.contains(&f.rel_path);
                                            ui.horizontal(|ui| {
                                                if ui.checkbox(&mut checked, RichText::new(&f.rel_path).monospace().size(11.0)).changed() {
                                                    if checked {
                                                        self.deploy_workflow.selected_paths.insert(f.rel_path.clone());
                                                    } else {
                                                        self.deploy_workflow.selected_paths.remove(&f.rel_path);
                                                    }
                                                }
                                                if self.git_summary.statuses.contains_key(&f.rel_path) {
                                                    ui.monospace(RichText::new("[GIT]").color(p.warning).size(9.8));
                                                }
                                            });
                                        }
                                    });
                            }
                        });
                        ui.separator();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("Next: Review →").color(p.on_primary_container).strong()).fill(p.primary_container)).clicked() {
                                self.deploy_workflow.step = DeployStep::Review;
                            }
                        });
                    }
                    DeployStep::Review => {
                        let org_txt = if self.selected_org.is_empty() { "default" } else { &self.selected_org };
                        egui::Frame::new()
                            .fill(p.surface_high)
                            .stroke(Stroke::new(1.0_f32, if is_prod { p.warning } else { p.accent_cyan }))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Local Workspace  →  {org_txt}  ({} component(s) selected)",
                                        self.deploy_workflow.selected_paths.len()
                                    ))
                                    .strong()
                                    .color(p.on_surface),
                                );
                                if is_prod {
                                    ui.label(RichText::new("Production Guard Active: only dry-run validation is permitted on Production / DevHub orgs.").color(p.warning).size(11.0));
                                }
                            });
                        ui.add_space(6.0);
                        let deps = detect_metadata_dependencies(&self.workspace_root, &self.deploy_workflow.selected_paths);
                        egui::ScrollArea::vertical().id_salt("deploy_review_scroll").max_height(280.0).show(ui, |ui| {
                            ui.label(RichText::new("DEPENDENCY & PREFLIGHT CHECKS").color(p.on_surface_variant).strong().size(10.5));
                            if deps.is_empty() {
                                ui.monospace(RichText::new("✓ No missing companion metadata or unresolved __c references detected.").color(p.success).size(11.0));
                            } else {
                                for w in deps {
                                    ui.monospace(RichText::new(format!("⚠ {w}")).color(p.warning).size(10.8));
                                }
                            }
                            ui.separator();
                            ui.label(RichText::new("SELECTED COMPONENTS").color(p.on_surface_variant).strong().size(10.5));
                            let mut sorted: Vec<String> = self.deploy_workflow.selected_paths.iter().cloned().collect();
                            sorted.sort();
                            for rel in sorted {
                                ui.horizontal(|ui| {
                                    ui.monospace(RichText::new(&rel).color(p.on_surface).size(10.8));
                                    if ui.small_button("Diff").clicked() {
                                        preview_diff_path = Some(rel);
                                    }
                                });
                            }
                        });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("← Back").clicked() {
                                self.deploy_workflow.step = DeployStep::SelectMetadata;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add(egui::Button::new(RichText::new("Next: Deploy →").color(p.on_primary_container).strong()).fill(p.primary_container)).clicked() {
                                    self.deploy_workflow.step = DeployStep::Deploy;
                                }
                            });
                        });
                    }
                    DeployStep::Deploy => {
                        if is_prod {
                            self.deploy_workflow.dry_run = true;
                        }
                        let mut cli_opts_changed = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled(
                                !is_prod,
                                egui::Checkbox::new(&mut self.deploy_workflow.dry_run, "Validation Only (--dry-run)"),
                            );
                            if ui.checkbox(&mut self.sf_cli_options.deploy_guard_enabled, "Deploy Guard").changed() {
                                cli_opts_changed = true;
                            }
                            if ui.checkbox(&mut self.sf_cli_options.check_conflicts, "Check Conflicts").changed() {
                                cli_opts_changed = true;
                            }
                            if ui.checkbox(&mut self.sf_cli_options.ignore_warnings, "--ignore-warnings").changed() {
                                cli_opts_changed = true;
                            }
                            if ui.checkbox(&mut self.sf_cli_options.ignore_errors, "--ignore-errors").changed() {
                                cli_opts_changed = true;
                            }
                            if ui.checkbox(&mut self.sf_cli_options.async_mode, "--async").changed() {
                                cli_opts_changed = true;
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Test Level:");
                            egui::ComboBox::from_id_salt("deploy_wf_test_level")
                                .selected_text(&self.deploy_workflow.test_level)
                                .show_ui(ui, |ui| {
                                    for lvl in ["NoTestRun", "RunLocalTests", "RunAllTestsInOrg", "RunRelevantTests", "RunSpecifiedTests"] {
                                        ui.selectable_value(&mut self.deploy_workflow.test_level, lvl.to_string(), lvl);
                                    }
                                });
                            ui.label("Verbosity:");
                            egui::ComboBox::from_id_salt("deploy_wf_verbosity")
                                .selected_text(self.sf_cli_options.verbosity.label())
                                .show_ui(ui, |ui| {
                                    for v in SfDeployVerbosity::ALL {
                                        if ui.selectable_value(&mut self.sf_cli_options.verbosity, *v, v.label()).changed() {
                                            cli_opts_changed = true;
                                        }
                                    }
                                });
                            ui.label("Wait(m):");
                            if ui.add(egui::DragValue::new(&mut self.sf_cli_options.wait_minutes).range(0..=240)).changed() {
                                cli_opts_changed = true;
                            }
                            ui.label("API:");
                            if ui.add(egui::TextEdit::singleline(&mut self.sf_cli_options.api_version).desired_width(55.0).hint_text("auto")).changed() {
                                cli_opts_changed = true;
                            }
                        });
                        if cli_opts_changed {
                            self.persist_sf_cli_options();
                        }
                        if self.deploy_workflow.test_level == "RunSpecifiedTests" {
                            ui.horizontal(|ui| {
                                ui.label("Specific Tests (comma-separated):");
                                ui.add(egui::TextEdit::singleline(&mut self.deploy_workflow.specific_tests).desired_width(320.0));
                            });
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let label = if self.deploy_workflow.dry_run { "Start Validation" } else { "Start Deployment" };
                            if ui
                                .add_enabled(
                                    !self.deploy_workflow.in_progress && self.busy_task.is_none(),
                                    egui::Button::new(RichText::new(label).color(p.on_primary_container).strong()).fill(p.primary_container),
                                )
                                .clicked()
                            {
                                trigger_start_deploy = true;
                            }
                            if self.deploy_workflow.in_progress {
                                ui.spinner();
                                ui.monospace(RichText::new("Streaming deployment status...").color(p.accent_cyan).size(11.0));
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().id_salt("deploy_live_scroll").max_height(210.0).stick_to_bottom(true).show(ui, |ui| {
                            if self.deploy_workflow.live_output.is_empty() {
                                ui.weak("Deployment output will stream here.");
                            }
                            for line in &self.deploy_workflow.live_output {
                                ui.monospace(RichText::new(line).color(p.on_surface).size(10.8));
                            }
                        });
                        ui.separator();
                        if ui.button("← Back").clicked() {
                            self.deploy_workflow.step = DeployStep::Review;
                        }
                    }
                    DeployStep::Result => {
                        if let Some(rec) = self.deploy_workflow.active_result.clone() {
                            let col = if rec.succeeded { p.success } else { p.error };
                            egui::Frame::new()
                                .fill(p.surface_high)
                                .stroke(Stroke::new(1.0_f32, col))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} {} — {} ({} component(s), {} error(s))",
                                            if rec.succeeded { "✓ SUCCEEDED" } else { "✕ FAILED" },
                                            rec.timestamp_label,
                                            rec.target_org,
                                            rec.component_count,
                                            rec.errors.len()
                                        ))
                                        .color(col)
                                        .strong(),
                                    );
                                    ui.monospace(RichText::new(format!("Job ID: {}  ·  Test Level: {}", rec.id, rec.test_level)).color(p.on_surface_variant).size(10.5));
                                });
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical().id_salt("deploy_result_scroll").max_height(220.0).show(ui, |ui| {
                                if !rec.errors.is_empty() {
                                    ui.label(RichText::new("COMPONENT ERRORS").color(p.error).strong().size(10.5));
                                    for err in &rec.errors {
                                        let lbl = format!("{} ({}:{}) — {}", err.component, err.file_path, err.line, err.problem);
                                        if ui.selectable_label(false, RichText::new(lbl).color(p.error).monospace().size(10.8)).clicked() && !err.file_path.is_empty() {
                                            jump_to_error = Some((err.file_path.clone(), err.line));
                                        }
                                    }
                                    ui.separator();
                                }
                                ui.monospace(RichText::new(&rec.output_log).color(p.on_surface).size(10.5));
                            });
                        } else {
                            ui.weak("No deployment result yet. Run a validation/deploy in Step 3.");
                        }

                        if !self.persisted_state.deployment_history.is_empty() {
                            ui.separator();
                            ui.label(RichText::new("DEPLOYMENT HISTORY").color(p.on_surface_variant).strong().size(10.2));
                            ui.horizontal_wrapped(|ui| {
                                for rec in self.persisted_state.deployment_history.iter().take(6).cloned() {
                                    let col = if rec.succeeded { p.success } else { p.error };
                                    if ui.small_button(RichText::new(format!("{} {}", rec.target_org, rec.id.chars().take(8).collect::<String>())).color(col)).clicked() {
                                        self.deploy_workflow.active_result = Some(rec);
                                    }
                                }
                            });
                        }
                    }
                }
            });

        if trigger_start_deploy {
            let paths: Vec<String> = self.deploy_workflow.selected_paths.iter().cloned().collect();
            self.deploy_workflow.in_progress = true;
            self.deploy_workflow.live_output.push(format!(
                "[deploy] Starting {} against `{}` ({} selected path(s))...",
                if self.deploy_workflow.dry_run { "validation" } else { "deploy" },
                if self.selected_org.is_empty() { "default" } else { &self.selected_org },
                paths.len()
            ));
            self.busy_task = Some("sf deploy workflow".to_string());
            spawn_sf_deploy_workflow(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                paths,
                self.deploy_workflow.test_level.clone(),
                self.deploy_workflow.specific_tests.clone(),
                self.deploy_workflow.dry_run,
                self.sf_cli_options.clone(),
            );
        }
        if let Some(rel) = preview_diff_path {
            self.active_diff_staged = false;
            self.active_blame = None;
            spawn_git_diff(self.tx.clone(), self.workspace_root.clone(), rel, false);
            open = false;
        }
        if let Some((rel, ln)) = jump_to_error {
            let abs = self.workspace_root.join(&rel);
            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            let kind = SfFileKind::from_path(&abs);
            self.open_file_at_line(WorkspaceFile { name, rel_path: rel, abs_path: abs, kind }, ln);
            open = false;
        }
        self.deploy_workflow.open = open;
    }

    pub(super) fn render_merge_resolver_modal(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        let Some(mut state) = self.merge_resolver.take() else {
            return;
        };
        if state.hunks.is_empty() {
            return;
        }
        if state.selected_hunk >= state.hunks.len() {
            state.selected_hunk = 0;
        }

        let mut keep_open = true;
        let mut cancel_clicked = false;
        let mut apply_merge = false;
        let total_hunks = state.hunks.len();
        let resolved_count = state.hunks.iter().filter(|h| h.choice.is_some()).count();

        egui::Window::new(format!("3-Way Merge Conflict Resolver — {}", state.rel_path))
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .default_size([1160.0, 640.0])
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(modal_window_frame(ctx, p))
            .show(ctx, |ui| {
                // Top navigation + bulk actions
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{resolved_count} / {total_hunks} resolved"))
                            .color(if resolved_count == total_hunks { p.success } else { p.warning })
                            .strong()
                            .size(11.5),
                    );
                    ui.separator();
                    if ui.small_button("◀ Prev").clicked() {
                        state.selected_hunk = if state.selected_hunk == 0 {
                            total_hunks - 1
                        } else {
                            state.selected_hunk - 1
                        };
                    }
                    let cur_ln = state.hunks[state.selected_hunk].start_line + 1;
                    ui.label(
                        RichText::new(format!(
                            "Conflict #{} / {} (Ln {cur_ln})",
                            state.selected_hunk + 1,
                            total_hunks
                        ))
                        .color(p.on_surface)
                        .strong()
                        .size(11.0),
                    );
                    if ui.small_button("Next ▶").clicked() {
                        state.selected_hunk = (state.selected_hunk + 1) % total_hunks;
                    }
                    ui.separator();
                    if ui.small_button("All Current").clicked() {
                        for h in &mut state.hunks {
                            h.choice = Some(0);
                        }
                    }
                    if ui.small_button("All Incoming").clicked() {
                        for h in &mut state.hunks {
                            h.choice = Some(1);
                        }
                    }
                    if ui.small_button("All Both").clicked() {
                        for h in &mut state.hunks {
                            h.choice = Some(2);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancel").clicked() {
                            cancel_clicked = true;
                        }
                        if ui
                            .add_enabled(
                                resolved_count > 0,
                                egui::Button::new(
                                    RichText::new("✓ Apply Merge to Editor")
                                        .color(p.on_primary)
                                        .strong(),
                                )
                                .fill(p.success),
                            )
                            .clicked()
                        {
                            apply_merge = true;
                        }
                    });
                });

                ui.separator();

                // Active hunk action bar
                let cur_choice = state.hunks[state.selected_hunk].choice;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Hunk #{} Action:", state.selected_hunk + 1))
                            .color(p.secondary)
                            .strong()
                            .size(11.0),
                    );
                    if ui
                        .selectable_label(cur_choice == Some(0), "✓ Accept Current (Left)")
                        .clicked()
                    {
                        state.hunks[state.selected_hunk].choice = Some(0);
                    }
                    if ui
                        .selectable_label(cur_choice == Some(1), "✓ Accept Incoming (Right)")
                        .clicked()
                    {
                        state.hunks[state.selected_hunk].choice = Some(1);
                    }
                    if ui
                        .selectable_label(cur_choice == Some(2), "✓ Accept Both")
                        .clicked()
                    {
                        state.hunks[state.selected_hunk].choice = Some(2);
                    }
                    if ui.small_button("↺ Reset Hunk").clicked() {
                        state.hunks[state.selected_hunk].choice = None;
                    }
                });

                ui.separator();

                let active_hunk = &state.hunks[state.selected_hunk];
                let current_view = build_side_preview(&state.original_text, &state.hunks, true);
                let merged_view = build_merged_preview_lines(&state.original_text, &state.hunks);
                let incoming_view = build_side_preview(&state.original_text, &state.hunks, false);

                // 3-Split Columns: Current (Old) | Merged Result | Incoming (New)
                ui.columns(3, |cols| {
                    cols[0].label(
                        RichText::new(format!(
                            "CURRENT / OLD ({})",
                            if active_hunk.ours_label.is_empty() {
                                "HEAD"
                            } else {
                                &active_hunk.ours_label
                            }
                        ))
                        .color(p.primary)
                        .strong()
                        .size(10.8),
                    );
                    cols[0].separator();
                    egui::ScrollArea::both()
                        .id_salt("merge_col_current")
                        .max_height(490.0)
                        .show(&mut cols[0], |ui| {
                            for (i, (line, is_active_hunk)) in current_view.iter().enumerate() {
                                let col = if *is_active_hunk { p.primary } else { p.on_surface_variant };
                                ui.monospace(RichText::new(format!("{:>4} | {line}", i + 1)).color(col).size(10.2));
                            }
                        });

                    cols[1].label(
                        RichText::new("MERGED RESULT (LIVE PREVIEW)")
                            .color(if resolved_count == total_hunks { p.success } else { p.warning })
                            .strong()
                            .size(10.8),
                    );
                    cols[1].separator();
                    egui::ScrollArea::both()
                        .id_salt("merge_col_result")
                        .max_height(490.0)
                        .show(&mut cols[1], |ui| {
                            for (i, (line, tag)) in merged_view.iter().enumerate() {
                                let col = match tag {
                                    1 => p.success,
                                    2 => p.warning,
                                    _ => p.on_surface,
                                };
                                ui.monospace(RichText::new(format!("{:>4} | {line}", i + 1)).color(col).size(10.2));
                            }
                        });

                    cols[2].label(
                        RichText::new(format!(
                            "INCOMING / NEW ({})",
                            if active_hunk.theirs_label.is_empty() {
                                "incoming"
                            } else {
                                &active_hunk.theirs_label
                            }
                        ))
                        .color(p.accent_cyan)
                        .strong()
                        .size(10.8),
                    );
                    cols[2].separator();
                    egui::ScrollArea::both()
                        .id_salt("merge_col_incoming")
                        .max_height(490.0)
                        .show(&mut cols[2], |ui| {
                            for (i, (line, is_active_hunk)) in incoming_view.iter().enumerate() {
                                let col = if *is_active_hunk { p.accent_cyan } else { p.on_surface_variant };
                                ui.monospace(RichText::new(format!("{:>4} | {line}", i + 1)).color(col).size(10.2));
                            }
                        });
                });
            });

        if apply_merge {
            let merged_text = build_merged_preview(&state.original_text, &state.hunks);
            if let Some(buf) = self
                .open_buffers
                .iter_mut()
                .find(|b| b.file.rel_path == state.rel_path)
            {
                let prev = buf.buf.text_cache.clone();
                buf.buf.text_cache = merged_text;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                self.toast(
                    ToastKind::Success,
                    "Merge Applied",
                    format!("Applied {resolved_count}/{total_hunks} conflict resolution(s) to {}", state.rel_path),
                );
            }
            return;
        }

        if keep_open && !cancel_clicked {
            self.merge_resolver = Some(state);
        }
    }
}

pub(super) fn parse_merge_conflicts(text: &str) -> Vec<MergeConflictHunk> {
    let lines: Vec<&str> = text.lines().collect();
    let mut hunks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if let Some(rest) = lines[i].strip_prefix("<<<<<<<") {
            let ours_label = rest.trim().to_string();
            let start_line = i;
            if let Some(mid_rel) = lines[i + 1..].iter().position(|l| l.starts_with("=======")) {
                let mid = i + 1 + mid_rel;
                if let Some(end_rel) = lines[mid + 1..].iter().position(|l| l.starts_with(">>>>>>>")) {
                    let end = mid + 1 + end_rel;
                    let theirs_label = lines[end]
                        .strip_prefix(">>>>>>>")
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    hunks.push(MergeConflictHunk {
                        start_line,
                        end_line: end,
                        ours_label,
                        theirs_label,
                        ours_lines: lines[start_line + 1..mid].iter().map(|s| (*s).to_string()).collect(),
                        theirs_lines: lines[mid + 1..end].iter().map(|s| (*s).to_string()).collect(),
                        choice: None,
                    });
                    i = end + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    hunks
}

pub(super) fn build_side_preview(text: &str, hunks: &[MergeConflictHunk], is_ours: bool) -> Vec<(String, bool)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut hunk_idx = 0;
    while i < lines.len() {
        if hunk_idx < hunks.len() && i == hunks[hunk_idx].start_line {
            let h = &hunks[hunk_idx];
            let slice = if is_ours { &h.ours_lines } else { &h.theirs_lines };
            for l in slice {
                out.push((l.clone(), true));
            }
            i = h.end_line + 1;
            hunk_idx += 1;
        } else {
            out.push((lines[i].to_string(), false));
            i += 1;
        }
    }
    out
}

/// Returns `(line, tag)` where tag: 0 = normal, 1 = resolved hunk line, 2 = unresolved conflict line
pub(super) fn build_merged_preview_lines(text: &str, hunks: &[MergeConflictHunk]) -> Vec<(String, u8)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut hunk_idx = 0;
    while i < lines.len() {
        if hunk_idx < hunks.len() && i == hunks[hunk_idx].start_line {
            let h = &hunks[hunk_idx];
            match h.choice {
                Some(0) => {
                    for l in &h.ours_lines {
                        out.push((l.clone(), 1));
                    }
                }
                Some(1) => {
                    for l in &h.theirs_lines {
                        out.push((l.clone(), 1));
                    }
                }
                Some(2) => {
                    for l in &h.ours_lines {
                        out.push((l.clone(), 1));
                    }
                    for l in &h.theirs_lines {
                        out.push((l.clone(), 1));
                    }
                }
                _ => {
                    for l in &lines[h.start_line..=h.end_line] {
                        out.push(((*l).to_string(), 2));
                    }
                }
            }
            i = h.end_line + 1;
            hunk_idx += 1;
        } else {
            out.push((lines[i].to_string(), 0));
            i += 1;
        }
    }
    out
}

pub(super) fn build_merged_preview(text: &str, hunks: &[MergeConflictHunk]) -> String {
    let lines = build_merged_preview_lines(text, hunks);
    let mut joined = lines
        .into_iter()
        .map(|(l, _)| l)
        .collect::<Vec<_>>()
        .join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

pub(super) fn detect_project_run_command(root: &std::path::Path) -> Option<(&'static str, String)> {
    if root.join("Cargo.toml").exists() {
        return Some(("Cargo Run", "cargo run".to_string()));
    }
    if root.join("package.json").exists() {
        if let Ok(raw) = std::fs::read_to_string(root.join("package.json"))
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
                && let Some(scripts) = val.get("scripts").and_then(|s| s.as_object()) {
                    for key in ["dev", "start", "test", "build"] {
                        if scripts.contains_key(key) {
                            return Some(("NPM Script", format!("npm run {key}")));
                        }
                    }
                }
        return Some(("NPM Start", "npm start".to_string()));
    }
    if root.join("sfdx-project.json").exists() {
        return Some((
            "SF Apex Tests",
            "sf apex run test --result-format human".to_string(),
        ));
    }
    if root.join("pyproject.toml").exists() || root.join("main.py").exists() {
        return Some(("Python", "python main.py".to_string()));
    }
    if root.join("go.mod").exists() {
        return Some(("Go Run", "go run .".to_string()));
    }
    None
}

pub(super) fn has_merge_conflict(text: &str) -> bool {
    text.contains("<<<<<<<") && text.contains("=======") && text.contains(">>>>>>>")
}

/// mode: 0 = Current, 1 = Incoming, 2 = Both
pub(super) fn resolve_first_merge_conflict(text: &str, mode: u8) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|l| l.starts_with("<<<<<<<"))?;
    let mid = lines[start + 1..].iter().position(|l| l.starts_with("======="))? + start + 1;
    let end = lines[mid + 1..].iter().position(|l| l.starts_with(">>>>>>>"))? + mid + 1;

    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    out.extend_from_slice(&lines[..start]);
    match mode {
        0 => out.extend_from_slice(&lines[start + 1..mid]),
        1 => out.extend_from_slice(&lines[mid + 1..end]),
        _ => {
            out.extend_from_slice(&lines[start + 1..mid]);
            out.extend_from_slice(&lines[mid + 1..end]);
        }
    }
    out.extend_from_slice(&lines[end + 1..]);
    let mut joined = out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    Some(joined)
}

pub(super) fn render_markdown_preview(ui: &mut egui::Ui, text: &str, p: CobaltForgePalette) {
    let mut in_code = false;
    let mut code_buf = String::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            if in_code {
                egui::Frame::new()
                    .fill(p.surface_lowest)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.monospace(RichText::new(code_buf.trim_end()).color(p.accent_cyan).size(11.5));
                    });
                ui.add_space(6.0);
                code_buf.clear();
                in_code = false;
            } else {
                in_code = true;
            }
            continue;
        }
        if in_code {
            code_buf.push_str(line);
            code_buf.push('\n');
            continue;
        }
        let trimmed = line.trim();
        if let Some(h) = trimmed.strip_prefix("### ") {
            ui.add_space(6.0);
            ui.label(RichText::new(h).color(p.secondary).strong().size(14.5));
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            ui.add_space(8.0);
            ui.label(RichText::new(h).color(p.primary).strong().size(17.0));
        } else if let Some(h) = trimmed.strip_prefix("# ") {
            ui.add_space(10.0);
            ui.label(RichText::new(h).color(p.on_surface).strong().size(20.0));
            ui.separator();
        } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("•").color(p.accent_cyan).size(13.0));
                ui.label(RichText::new(&trimmed[2..]).color(p.on_surface).size(13.0));
            });
        } else if let Some(q) = trimmed.strip_prefix("> ") {
            egui::Frame::new()
                .fill(p.surface_low)
                .inner_margin(Margin::symmetric(10, 4))
                .stroke(Stroke::new(1.0_f32, p.outline))
                .show(ui, |ui| {
                    ui.label(RichText::new(q).color(p.on_surface_variant).italics().size(12.5));
                });
        } else if trimmed == "---" {
            ui.separator();
        } else if trimmed.is_empty() {
            ui.add_space(4.0);
        } else {
            ui.label(RichText::new(line).color(p.on_surface).size(13.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_gate_shortcut_esc_minimizes_all_kinds() {
        for kind in [
            HarnessGateKind::Approval,
            HarnessGateKind::Review,
            HarnessGateKind::Input,
        ] {
            let act = resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind,
                ctrl_enter: true,
                esc: true,
                digit_choice_idx: Some(0),
                choice_count: 3,
                allow_custom: true,
                has_input_text: true,
                has_feedback_text: true,
                text_focused: true,
            });
            assert_eq!(act, HarnessGateShortcutAction::Minimize);
        }
    }

    #[test]
    fn harness_gate_shortcut_ctrl_enter_resolves_approval_and_review() {
        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Approval,
                ctrl_enter: true,
                esc: false,
                digit_choice_idx: None,
                choice_count: 0,
                allow_custom: false,
                has_input_text: false,
                has_feedback_text: false,
                text_focused: false,
            }),
            HarnessGateShortcutAction::Approve
        );

        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Review,
                ctrl_enter: true,
                esc: false,
                digit_choice_idx: None,
                choice_count: 0,
                allow_custom: false,
                has_input_text: false,
                has_feedback_text: false,
                text_focused: true,
            }),
            HarnessGateShortcutAction::Approve
        );

        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Review,
                ctrl_enter: true,
                esc: false,
                digit_choice_idx: None,
                choice_count: 0,
                allow_custom: false,
                has_input_text: false,
                has_feedback_text: true,
                text_focused: true,
            }),
            HarnessGateShortcutAction::RequestRevision
        );
    }

    #[test]
    fn harness_gate_shortcut_input_digit_and_submit() {
        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Input,
                ctrl_enter: false,
                esc: false,
                digit_choice_idx: Some(1),
                choice_count: 3,
                allow_custom: true,
                has_input_text: false,
                has_feedback_text: false,
                text_focused: false,
            }),
            HarnessGateShortcutAction::SelectChoice(1)
        );

        // Digit keys must not fire while typing in custom input.
        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Input,
                ctrl_enter: false,
                esc: false,
                digit_choice_idx: Some(1),
                choice_count: 3,
                allow_custom: true,
                has_input_text: false,
                has_feedback_text: false,
                text_focused: true,
            }),
            HarnessGateShortcutAction::None
        );

        // Out-of-bounds digit choice is ignored.
        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Input,
                ctrl_enter: false,
                esc: false,
                digit_choice_idx: Some(4),
                choice_count: 2,
                allow_custom: false,
                has_input_text: false,
                has_feedback_text: false,
                text_focused: false,
            }),
            HarnessGateShortcutAction::None
        );

        // Ctrl+Enter submits custom input only when non-empty.
        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Input,
                ctrl_enter: true,
                esc: false,
                digit_choice_idx: None,
                choice_count: 2,
                allow_custom: true,
                has_input_text: true,
                has_feedback_text: false,
                text_focused: true,
            }),
            HarnessGateShortcutAction::SubmitInput
        );
        assert_eq!(
            resolve_harness_gate_shortcut(HarnessGateShortcutInput {
                kind: HarnessGateKind::Input,
                ctrl_enter: true,
                esc: false,
                digit_choice_idx: None,
                choice_count: 2,
                allow_custom: true,
                has_input_text: false,
                has_feedback_text: false,
                text_focused: true,
            }),
            HarnessGateShortcutAction::None
        );
    }

    #[test]
    fn harness_gate_shortcut_hints_reflect_context() {
        assert!(harness_gate_shortcut_hint(HarnessGateKind::Approval, false, false).contains("Approve"));
        assert!(harness_gate_shortcut_hint(HarnessGateKind::Review, false, false).contains("Approve"));
        assert!(harness_gate_shortcut_hint(HarnessGateKind::Review, false, true).contains("Request Revision"));
        assert!(harness_gate_shortcut_hint(HarnessGateKind::Input, true, false).contains("1-9"));
        assert!(!harness_gate_shortcut_hint(HarnessGateKind::Input, false, false).contains("1-9"));
    }
}
