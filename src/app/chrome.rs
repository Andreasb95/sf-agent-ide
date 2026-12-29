use super::*;

impl SfAgentIdeApp {
    pub(super) fn render_app_menus(&mut self, ui: &mut egui::Ui, p: CobaltForgePalette) {
        // File menu
        ui.menu_button(RichText::new("File").color(p.on_surface).size(11.5), |ui| {
                        if ui.button("New Project... (Ctrl+Shift+N)").clicked() {
                            self.open_new_project_modal();
                            ui.close_menu();
                        }
                        if ui.button("New Scratchpad (Ctrl+N)").clicked() {
                            self.open_scratchpad("scratch", "cls", "// Scratchpad\n");
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("New File...").clicked() {
                            self.left_tab = LeftTab::Explorer;
                            self.show_left_sidebar = true;
                            self.explorer_create_kind = Some("file");
                            self.new_item_name.clear();
                            ui.close_menu();
                        }
                        if ui.button("New Folder...").clicked() {
                            self.left_tab = LeftTab::Explorer;
                            self.show_left_sidebar = true;
                            self.explorer_create_kind = Some("dir");
                            self.new_item_name.clear();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Open Workspace... (Ctrl+O)").clicked() {
                            if self.busy_task.is_none() {
                                self.busy_task = Some("folder picker".to_string());
                                spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
                            }
                            ui.close_menu();
                        }
                        if ui.button("Clone Repository...").clicked() {
                            self.open_clone_modal();
                            ui.close_menu();
                        }
                        ui.menu_button("Recent Files", |ui| {
                            let recents = self.persisted_state.recent_files.clone();
                            if recents.is_empty() {
                                ui.weak("No recent files");
                            } else {
                                for rel in recents {
                                    let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                                    if ui.button(format!("{name}  ·  {rel}")).clicked() {
                                        let abs = self.workspace_root.join(&rel);
                                        let kind = SfFileKind::from_path(&abs);
                                        self.open_file(WorkspaceFile { name, rel_path: rel, abs_path: abs, kind });
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui.button("Clear Recent Files").clicked() {
                                    self.persisted_state.recent_files.clear();
                                    save_ide_state(&self.persisted_state);
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        if ui.add_enabled(!self.open_buffers.is_empty(), egui::Button::new("Save (Ctrl+S)")).clicked() {
                            self.save_buffer_at(self.active_tab);
                            ui.close_menu();
                        }
                        if ui.add_enabled(!self.open_buffers.is_empty(), egui::Button::new("Save All (Ctrl+Shift+S)")).clicked() {
                            self.save_all_buffers();
                            ui.close_menu();
                        }
                        if ui.checkbox(&mut self.auto_save, "Auto-Save on Edit").changed() {
                            self.persist_editor_prefs();
                        }
                        ui.separator();
                        if ui.add_enabled(!self.open_buffers.is_empty(), egui::Button::new("Close Tab (Ctrl+W)")).clicked() {
                            self.close_tab(self.active_tab);
                            ui.close_menu();
                        }
                        if ui.button("Close Saved Tabs").clicked() {
                            self.open_buffers.retain(|b| b.pinned || b.dirty);
                            self.active_tab = self.active_tab.min(self.open_buffers.len().saturating_sub(1));
                            self.split_tab = None;
                            ui.close_menu();
                        }
                        if ui.button("Close All Tabs").clicked() {
                            self.open_buffers.retain(|b| b.pinned);
                            self.active_tab = 0;
                            self.split_tab = None;
                            ui.close_menu();
                        }
                    });

                    // Edit menu
                    ui.menu_button(RichText::new("Edit").color(p.on_surface).size(11.5), |ui| {
                        let can_undo = self.open_buffers.get(self.active_tab).is_some_and(|b| !b.buf.undo_stack.is_empty());
                        let can_redo = self.open_buffers.get(self.active_tab).is_some_and(|b| !b.buf.redo_stack.is_empty());
                        if ui.add_enabled(can_undo, egui::Button::new("Undo (Ctrl+Z)")).clicked() {
                            self.perform_undo();
                            ui.close_menu();
                        }
                        if ui.add_enabled(can_redo, egui::Button::new("Redo (Ctrl+Y)")).clicked() {
                            self.perform_redo();
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Find / Replace in File (Ctrl+F)").clicked() {
                            self.find_open = !self.find_open;
                            ui.close_menu();
                        }
                        if ui.button("Search & Replace in Project (Ctrl+Shift+F)").clicked() {
                            self.left_tab = LeftTab::Search;
                            self.show_left_sidebar = true;
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.add_enabled(!self.open_buffers.is_empty(), egui::Button::new("Format Document (Alt+Shift+F)")).clicked() {
                            self.format_buffer_at(self.active_tab);
                            ui.close_menu();
                        }
                        if ui.add_enabled(!self.open_buffers.is_empty(), egui::Button::new("Toggle Bookmark (F2)")).clicked() {
                            if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                                let ln = buf.cursor_line;
                                let added = buf.buf.toggle_bookmark(ln);
                                self.toast(ToastKind::Info, "Bookmark", if added { format!("Bookmarked line {ln}") } else { format!("Cleared line {ln}") });
                            }
                            ui.close_menu();
                        }
                        ui.menu_button("Line Ending", |ui| {
                            if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                                if ui.radio_value(&mut buf.buf.line_ending, LineEnding::Lf, "LF (Unix)").changed() {
                                    buf.dirty = true;
                                }
                                if ui.radio_value(&mut buf.buf.line_ending, LineEnding::Crlf, "CRLF (Windows)").changed() {
                                    buf.dirty = true;
                                }
                            } else {
                                ui.weak("No active file");
                            }
                        });
                    });

                    // View menu
                    ui.menu_button(RichText::new("View").color(p.on_surface).size(11.5), |ui| {
                        if ui.button("Command Palette... (Ctrl+Shift+P)").clicked() {
                            self.open_palette_with(">");
                            ui.close_menu();
                        }
                        if ui.button("Go to File... (Ctrl+P)").clicked() {
                            self.open_palette_with("");
                            ui.close_menu();
                        }
                        if ui.button("Go to Symbol... (Ctrl+Shift+O)").clicked() {
                            self.open_palette_with("@");
                            ui.close_menu();
                        }
                        if ui.button("Go to Line... (Ctrl+G)").clicked() {
                            self.open_palette_with(":");
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.checkbox(&mut self.show_left_sidebar, "Explorer Sidebar (Ctrl+B)");
                        ui.checkbox(&mut self.show_terminal, "Bottom Workspace Dock (Ctrl+J)");
                        ui.checkbox(&mut self.show_right_panel, "AI Agent Studio");
                        if ui.checkbox(&mut self.show_flow_panel, "Flow Preview Panel").changed() {
                            self.persist_editor_prefs();
                        }
                        let mut split_on = self.split_tab.is_some();
                        if ui.checkbox(&mut split_on, "Split Editor (Ctrl+\\)").changed() {
                            if split_on && self.open_buffers.len() > 1 {
                                self.split_tab = Some(if self.active_tab == 0 { 1 } else { 0 });
                            } else {
                                self.split_tab = None;
                            }
                        }
                        ui.checkbox(&mut self.zen_mode, "Zen Mode (F11)");
                        ui.separator();
                        if ui.checkbox(&mut self.show_minimap, "Code Minimap").changed() {
                            self.persist_editor_prefs();
                        }
                        if ui.checkbox(&mut self.word_wrap, "Word Wrap").changed() {
                            self.persist_editor_prefs();
                        }
                        ui.menu_button("Diff View Mode", |ui| {
                            ui.radio_value(&mut self.diff_view_mode, DiffViewMode::SideBySide, "Side-by-Side");
                            ui.radio_value(&mut self.diff_view_mode, DiffViewMode::Unified, "Unified");
                        });
                        ui.menu_button("Editor Font Size", |ui| {
                            if ui.button("Zoom In (Ctrl+=)").clicked() {
                                self.editor_font_size = (self.editor_font_size + 1.0).clamp(10.0, 22.0);
                                self.persist_editor_prefs();
                            }
                            if ui.button("Zoom Out (Ctrl+-)").clicked() {
                                self.editor_font_size = (self.editor_font_size - 1.0).clamp(10.0, 22.0);
                                self.persist_editor_prefs();
                            }
                            if ui.button("Reset 13px (Ctrl+0)").clicked() {
                                self.editor_font_size = 13.0;
                                self.persist_editor_prefs();
                            }
                            ui.separator();
                            if ui.add(egui::Slider::new(&mut self.editor_font_size, 10.0..=22.0).suffix("px")).changed() {
                                self.persist_editor_prefs();
                            }
                        });
                    });

                    // Salesforce menu
                    ui.menu_button(RichText::new("Salesforce").color(p.on_surface).size(11.5), |ui| {
                        ui.menu_button("Target Org", |ui| {
                            if ui.button("Refresh SF Orgs").clicked() && self.busy_task.is_none() {
                                self.busy_task = Some("sf org list".to_string());
                                spawn_sf_org_list(self.tx.clone());
                                ui.close_menu();
                            }
                            if !self.selected_org.is_empty() && ui.button("Set Active as CLI Default").clicked() {
                                crate::harness_bridge::spawn_sf_set_default_org(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    self.selected_org.clone(),
                                );
                                ui.close_menu();
                            }
                            if !self.orgs.is_empty() {
                                ui.separator();
                                let mut next_org = self.selected_org.clone();
                                for org in self.orgs.clone() {
                                    let name = org.display_name().to_string();
                                    let prod_mark = if is_production_org(&name, &self.orgs) { " [PROD]" } else { "" };
                                    ui.selectable_value(&mut next_org, name.clone(), format!("{name}{prod_mark}"));
                                }
                                if next_org != self.selected_org {
                                    self.set_selected_org(next_org);
                                }
                            }
                        });
                        ui.menu_button("Deploy Test Level", |ui| {
                            for lvl in ["NoTestRun", "RunLocalTests", "RunAllTestsInOrg", "RunRelevantTests", "RunSpecifiedTests"] {
                                if ui.radio_value(&mut self.deploy_test_level, lvl.to_string(), lvl).changed() {
                                    self.deploy_workflow.test_level = self.deploy_test_level.clone();
                                    self.persist_editor_prefs();
                                }
                            }
                        });
                        if ui.checkbox(&mut self.sf_cli_options.deploy_guard_enabled, "Deploy Guard (Protect Prod/Folders)").changed() {
                            self.persist_sf_cli_options();
                        }
                        if ui.checkbox(&mut self.sf_cli_options.check_conflicts, "Check for Conflicts").changed() {
                            self.persist_sf_cli_options();
                        }
                        if ui.button("Configure Deploy & CLI Options...").clicked() {
                            self.settings_open = true;
                            self.settings_tab = 4;
                            ui.close_menu();
                        }
                        ui.separator();
                        let guard_blocked = self.is_deploy_guarded(&self.selected_org);
                        let active_sf_file = self.active_file_rel_path();
                        let has_sf_file = active_sf_file.is_some();
                        if ui
                            .add_enabled(self.busy_task.is_none() && has_sf_file, egui::Button::new("Validate Active File (Dry-Run)"))
                            .clicked()
                        {
                            if let Some(rel) = active_sf_file.clone() {
                                self.trigger_sf_deploy_file(rel, true);
                            }
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(self.busy_task.is_none() && !guard_blocked && has_sf_file, egui::Button::new("Deploy Active File"))
                            .clicked()
                        {
                            if let Some(rel) = active_sf_file.clone() {
                                self.trigger_sf_deploy_file(rel, false);
                            }
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(self.busy_task.is_none() && has_sf_file, egui::Button::new("Retrieve Active File"))
                            .clicked()
                        {
                            if let Some(rel) = active_sf_file {
                                self.trigger_sf_retrieve_file(rel);
                            }
                            ui.close_menu();
                        }
                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Run Local Apex Tests")).clicked() {
                            self.busy_task = Some("sf apex run test".to_string());
                            spawn_sf_apex_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui.button("Open SOQL Runner").clicked() {
                            self.left_tab = LeftTab::SfDevTools;
                            self.sf_devtool_tab = SfDevToolTab::Soql;
                            ui.close_menu();
                        }
                        if ui.button("Open SObject Describe").clicked() {
                            self.left_tab = LeftTab::SfDevTools;
                            self.sf_devtool_tab = SfDevToolTab::Describe;
                            ui.close_menu();
                        }
                        if ui.button("Open Anonymous Apex").clicked() {
                            self.left_tab = LeftTab::SfDevTools;
                            self.sf_devtool_tab = SfDevToolTab::AnonApex;
                            ui.close_menu();
                        }
                    });

                    // Agents menu
                    ui.menu_button(RichText::new("Agents").color(p.on_surface).size(11.5), |ui| {
                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Start Bille's Agent Harness")).clicked() {
                            self.agent_sessions.active_mut().mode = AgentMode::Harness;
                            self.dispatch_agent();
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button("Workflow", |ui| {
                            for flow in ["SDD", "System Design", "Build on the Go"] {
                                ui.radio_value(&mut self.selected_flow, flow.to_string(), flow);
                            }
                        });
                        if let Some(cfg) = &self.routing_config {
                            let mut names: Vec<String> = cfg.profiles.keys().cloned().collect();
                            names.sort();
                            ui.menu_button("Routing Profile", |ui| {
                                let prev = self.selected_profile.clone();
                                for name in names {
                                    ui.selectable_value(&mut self.selected_profile, name.clone(), name);
                                }
                                if self.selected_profile != prev {
                                    self.persisted_state.selected_profile = Some(self.selected_profile.clone());
                                    save_ide_state(&self.persisted_state);
                                }
                            });
                        }
                        ui.menu_button("Context Attachments", |ui| {
                            ui.checkbox(&mut self.agent_attach_active_file, "Active File");
                            ui.checkbox(&mut self.agent_attach_diagnostics, "Diagnostics");
                            ui.checkbox(&mut self.agent_attach_git_diff, "Git Changes");
                        });
                        ui.checkbox(&mut self.agent_live_cli, "Live CLI Execution");
                    });

                    // Settings menu
                    ui.menu_button(RichText::new("Settings").color(p.primary).size(11.5), |ui| {
                        if ui.button("Open Settings... (Ctrl+,)").clicked() {
                            self.settings_open = true;
                            ui.close_menu();
                        }
                        if ui.button("Check for Updates...").clicked() {
                            self.update_state.modal_open = true;
                            self.trigger_check_for_updates(false);
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button("Color Theme", |ui| {
                            let mut next = self.theme_preset;
                            for &preset in IdeThemePreset::ALL {
                                ui.radio_value(&mut next, preset, preset.label());
                            }
                            if next != self.theme_preset {
                                self.set_theme(next);
                            }
                        });
                        ui.menu_button("Editor Preferences", |ui| {
                            if ui.checkbox(&mut self.auto_save, "Auto-Save on Edit").changed() {
                                self.persist_editor_prefs();
                            }
                            if ui.checkbox(&mut self.show_minimap, "Code Minimap").changed() {
                                self.persist_editor_prefs();
                            }
                            if ui.checkbox(&mut self.word_wrap, "Word Wrap").changed() {
                                self.persist_editor_prefs();
                            }
                            if ui.checkbox(&mut self.show_flow_panel, "Flow Preview Panel").changed() {
                                self.persist_editor_prefs();
                            }
                        });
                        if ui.checkbox(&mut self.trusted_workspace, "Trust This Workspace").changed() {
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
                        ui.separator();
                        if ui.button("Reset Layout & Defaults").clicked() {
                            self.reset_layout_defaults();
                            ui.close_menu();
                        }
                    });
        ui.separator();
        if ui.button("Settings (Ctrl+,)").clicked() {
            self.settings_open = !self.settings_open;
            ui.close_menu();
        }
    }


    pub(super) fn render_top_bar(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        let hairline = p.subtle_divider(self.theme_preset.is_dark());
        egui::TopBottomPanel::top("top_bar")
            .exact_height(44.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                let top_r = ui.max_rect().expand2(egui::vec2(14.0, 6.0));
                ui.painter().line_segment(
                    [egui::pos2(top_r.left(), top_r.bottom()), egui::pos2(top_r.right(), top_r.bottom())],
                    Stroke::new(1.0_f32, hairline),
                );
                ui.horizontal_centered(|ui| {
                    // Compact Menu Trigger
                    ui.menu_button(
                        RichText::new("≡").color(p.on_surface_variant).size(15.0),
                        |ui| {
                            self.render_app_menus(ui, p);
                        },
                    )
                    .response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Menu (File, Edit, View, Salesforce, Agents, Settings)");

                    // Brand mark + title
                    paint_brand_mark(ui, p);
                    ui.label(RichText::new("Bille's IDE").color(p.on_surface).strong().size(13.5));
                    ui.label(RichText::new("/").color(p.outline).size(12.5));

                    // Workspace switcher (borderless tonal chip)
                    let ws_label = self
                        .workspace_root
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace");
                    let ws_resp = egui::Frame::new()
                        .fill(p.surface_high)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
                        .inner_margin(Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (icon_r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                                paint_workspace_split_icon(ui.painter(), icon_r.center(), p.secondary);
                                ui.monospace(RichText::new(ws_label).color(p.on_surface).size(11.5));
                                crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::ChevronDown, 11.0, p.on_surface_variant);
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if ws_resp
                        .on_hover_text("Open a different workspace folder")
                        .clicked()
                        && self.busy_task.is_none()
                    {
                        self.busy_task = Some("folder picker".to_string());
                        spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
                    }

                    // Git branch pill (borderless tonal chip)
                    egui::Frame::new()
                        .fill(p.surface_high)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
                        .inner_margin(Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let (br_r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                                paint_git_branch_icon(ui.painter(), br_r.center(), p.primary);
                                ui.monospace(RichText::new(&self.git_summary.branch).color(p.on_surface).size(11.5));
                            });
                        });

                    if !self.trusted_workspace
                        && crate::ui::components::secondary_button(ui, "Trust", p)
                            .on_hover_text("Trust this workspace for CLI & LSP execution")
                            .clicked()
                    {
                        self.trusted_workspace = true;
                        let ws_str = self.workspace_root.to_string_lossy().to_string();
                        if !self.persisted_state.trusted_workspaces.contains(&ws_str) {
                            self.persisted_state.trusted_workspaces.push(ws_str);
                            save_ide_state(&self.persisted_state);
                        }
                        self.toast(ToastKind::Success, "Trusted", "Workspace marked as trusted");
                    }

                    ui.add_space(12.0);

                    // Wider Spotlight Command / Search Trigger
                    let cmd_resp = egui::Frame::new()
                        .fill(p.surface_lowest)
                        .stroke(Stroke::new(1.0_f32, hairline))
                        .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
                        .inner_margin(Margin::symmetric(12, 4))
                        .show(ui, |ui| {
                            ui.set_min_width(290.0);
                            ui.set_max_width(360.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let (sr_r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                                paint_search_icon(ui.painter(), sr_r.center(), p.on_surface_variant);
                                ui.label(
                                    RichText::new("Search files, > commands...")
                                        .color(p.on_surface_variant)
                                        .size(11.5),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    render_kbd_chip(ui, "Ctrl+P", p);
                                });
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if cmd_resp
                        .on_hover_text("Search Everywhere (Double Shift / Ctrl+P / Ctrl+Shift+P)")
                        .clicked()
                    {
                        self.open_palette_with("");
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let active_sf_file = self.active_file_rel_path();
                        let has_sf_file = active_sf_file.is_some();
                        let retrieve_btn = egui::Button::new(RichText::new("Retrieve").color(p.on_surface).size(11.5))
                            .fill(p.surface_high)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(egui::vec2(0.0, 26.0))
                            .stroke(Stroke::NONE);
                        if ui
                            .add_enabled(self.busy_task.is_none() && has_sf_file, retrieve_btn)
                            .on_hover_text(
                                active_sf_file
                                    .as_deref()
                                    .map(|rel| format!("Retrieve `{rel}` from selected org"))
                                    .unwrap_or_else(|| "Open a file to Retrieve (folder-level retrieve is disabled)".to_string()),
                            )
                            .clicked()
                            && let Some(rel) = active_sf_file.clone() {
                                self.trigger_sf_retrieve_file(rel);
                            }

                        if crate::ui::components::icon_text_button(
                            ui,
                            crate::ui::icons::UiIcon::Play,
                            "Run",
                            false,
                            p,
                        )
                        .on_hover_text("Run active project in Terminal (F5)")
                        .clicked()
                        {
                            self.run_active_project();
                        }

                        if let Some(job_id) = self.validated_job_id.clone() {
                            let guard_blocked = self.is_deploy_guarded(&self.selected_org);
                            let qd_btn = egui::Button::new(
                                RichText::new(format!("Quick ({})", &job_id[..job_id.len().min(8)]))
                                    .color(p.on_secondary_container)
                                    .size(11.0),
                            )
                            .fill(p.secondary_container);
                            if ui.add_enabled(self.busy_task.is_none() && !guard_blocked, qd_btn).clicked() {
                                self.busy_task = Some(format!("sf quick-deploy {job_id}"));
                                self.bottom_tab = BottomTab::Terminal;
                                self.show_terminal = true;
                                spawn_sf_quick_deploy(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    self.selected_org.clone(),
                                    job_id,
                                );
                            }
                        }

                        let guard_blocked = self.is_deploy_guarded(&self.selected_org);
                        let is_prot = self.is_org_write_protected(&self.selected_org);
                        let deploy_btn = egui::Button::new(
                            RichText::new("Deploy").color(p.on_primary_container).strong().size(11.5),
                        )
                        .fill(if guard_blocked { p.error } else { p.primary_container })
                        .corner_radius(CornerRadius::same(6))
                        .min_size(egui::vec2(0.0, 26.0))
                        .stroke(Stroke::NONE);
                        if ui
                            .add_enabled(self.busy_task.is_none() && !guard_blocked && has_sf_file, deploy_btn)
                            .on_hover_text(if guard_blocked {
                                "BLOCKED: Deploy Guard active on Production/protected org (click Guard pill to configure)".to_string()
                            } else if let Some(rel) = active_sf_file.as_deref() {
                                format!("Deploy `{rel}` to selected org")
                            } else {
                                "Open a file to Deploy (folder-level deploy is disabled)".to_string()
                            })
                            .clicked()
                            && let Some(rel) = active_sf_file.clone() {
                                self.trigger_sf_deploy_file(rel, false);
                            }

                        let validate_btn = egui::Button::new(RichText::new("Validate").color(p.on_surface).size(11.5))
                            .fill(p.surface_high)
                            .corner_radius(CornerRadius::same(6))
                            .min_size(egui::vec2(0.0, 26.0))
                            .stroke(Stroke::NONE);
                        if ui
                            .add_enabled(self.busy_task.is_none() && has_sf_file, validate_btn)
                            .on_hover_text(
                                active_sf_file
                                    .as_deref()
                                    .map(|rel| format!("Validate `{rel}` (--dry-run)"))
                                    .unwrap_or_else(|| "Open a file to Validate (folder-level validate is disabled)".to_string()),
                            )
                            .clicked()
                            && let Some(rel) = active_sf_file {
                                self.trigger_sf_deploy_file(rel, true);
                            }

                        // Compound Org Selector + Guard Status Label (single dot inside Org ComboBox)
                        egui::Frame::new()
                            .fill(p.surface_high)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let guard_col = if !self.sf_cli_options.deploy_guard_enabled {
                                    p.warning
                                } else if is_prot {
                                    p.error
                                } else {
                                    p.success
                                };
                                let guard_txt = if !self.sf_cli_options.deploy_guard_enabled {
                                    "Guard Off"
                                } else if is_prot {
                                    "Prod Locked"
                                } else {
                                    "Guard Safe"
                                };

                                let guard_resp = egui::Frame::new()
                                    .fill(Color32::from_rgba_unmultiplied(guard_col.r(), guard_col.g(), guard_col.b(), 24))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(guard_txt)
                                                .color(guard_col)
                                                .size(10.0)
                                                .strong(),
                                        );
                                    })
                                    .response
                                    .interact(egui::Sense::click())
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Click to configure Deploy Guard, Check Conflicts & SF CLI Options");
                                if guard_resp.clicked() {
                                    self.settings_open = true;
                                    self.settings_tab = 4;
                                }

                                let org_label = if self.selected_org.is_empty() {
                                    "Select Org".to_string()
                                } else {
                                    self.selected_org.clone()
                                };
                                ui.scope(|ui| {
                                    let vis = ui.visuals_mut();
                                    vis.widgets.inactive.bg_fill = Color32::TRANSPARENT;
                                    vis.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                    vis.widgets.inactive.bg_stroke = Stroke::NONE;
                                    vis.widgets.hovered.bg_stroke = Stroke::NONE;
                                    egui::ComboBox::from_id_salt("top_org_selector")
                                        .selected_text(RichText::new(&org_label).color(p.on_surface).size(11.5))
                                        .width(78.0)
                                        .show_ui(ui, |ui| {
                                            let mut next_org = self.selected_org.clone();
                                            if self.orgs.is_empty() {
                                                ui.weak("No cached orgs");
                                            } else {
                                                for org in self.orgs.clone() {
                                                    let name = org.display_name().to_string();
                                                    let prod_mark = if is_production_org(&name, &self.orgs) { " [PROD]" } else { "" };
                                                    let def_mark = if org.is_default_username { " ★" } else { "" };
                                                    let label = format!("{name}{prod_mark}{def_mark}");
                                                    ui.selectable_value(&mut next_org, name, label);
                                                }
                                                ui.separator();
                                            }
                                            if next_org != self.selected_org {
                                                self.set_selected_org(next_org);
                                            }
                                            if !self.selected_org.is_empty() && ui.button("Set as CLI Default").clicked() {
                                                crate::harness_bridge::spawn_sf_set_default_org(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    self.selected_org.clone(),
                                                );
                                            }
                                            if ui.button("Refresh SF Orgs...").clicked() && self.busy_task.is_none() {
                                                self.busy_task = Some("sf org list".to_string());
                                                spawn_sf_org_list(self.tx.clone());
                                            }
                                            if ui.button("Configure Deploy & CLI...").clicked() {
                                                self.settings_open = true;
                                                self.settings_tab = 4;
                                            }
                                        });
                                });

                                let (dot_r, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
                                ui.painter().circle_filled(dot_r.center(), 3.2, guard_col);
                            });
                    });
                });
            });
    }

    pub(super) fn render_activity_bar(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if self.zen_mode {
            return;
        }
        let divider = p.subtle_divider(self.theme_preset.is_dark());
        egui::SidePanel::left("activity_bar")
            .exact_width(ForgeDesignTokens::ACTIVITY_BAR_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .outer_margin(Margin::same(0))
                    .inner_margin(Margin::symmetric(8, 10))
                    .corner_radius(CornerRadius::ZERO)
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect().expand2(egui::vec2(8.0, 10.0));
                ui.painter().line_segment(
                    [egui::pos2(r.right(), r.top()), egui::pos2(r.right(), r.bottom())],
                    Stroke::new(1.0_f32, divider),
                );
                ui.vertical_centered(|ui| {
                    let git_count = self.git_summary.changes.len();
                    let bm_count = self.total_bookmark_count();

                    for (tab, icon, badge, tip) in [
                        (LeftTab::Explorer, ActivityIcon::Explorer, 0, "Explorer (Ctrl+B)"),
                        (LeftTab::Search, ActivityIcon::Search, 0, "Global Search & Replace (Ctrl+Shift+F)"),
                        (LeftTab::Git, ActivityIcon::Git, git_count, "Source Control"),
                        (LeftTab::Salesforce, ActivityIcon::Salesforce, self.sf_debug_logs.len(), "Salesforce Workspace"),
                        (LeftTab::SfDevTools, ActivityIcon::SfDevTools, 0, "SF DevTools Workbench"),
                        (LeftTab::Outline, ActivityIcon::Outline, bm_count, "Outline & Bookmarks"),
                    ] {
                        let is_active = if tab == LeftTab::SfDevTools {
                            self.left_tab == LeftTab::SfDevTools
                        } else {
                            self.show_left_sidebar && self.left_tab == tab
                        };
                        if render_activity_button(ui, icon, is_active, badge, tip, p).clicked() {
                            if tab == LeftTab::SfDevTools {
                                if is_active {
                                    self.left_tab = LeftTab::Explorer;
                                    self.show_left_sidebar = true;
                                } else {
                                    self.left_tab = LeftTab::SfDevTools;
                                }
                            } else if is_active {
                                self.show_left_sidebar = false;
                            } else {
                                self.left_tab = tab;
                                self.show_left_sidebar = true;
                            }
                        }
                        ui.add_space(4.0);
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        if render_activity_button(
                            ui,
                            ActivityIcon::Settings,
                            self.settings_open,
                            0,
                            "Settings (Ctrl+,)",
                            p,
                        )
                        .clicked()
                        {
                            self.settings_open = !self.settings_open;
                        }
                        ui.add_space(4.0);
                        if render_activity_button(
                            ui,
                            ActivityIcon::Theme,
                            false,
                            0,
                            "Cycle Theme Preset",
                            p,
                        )
                        .clicked()
                        {
                            self.set_theme(self.theme_preset.next());
                        }
                        ui.add_space(4.0);
                        if render_activity_button(
                            ui,
                            ActivityIcon::Zen,
                            self.zen_mode,
                            0,
                            "Zen Mode (F11)",
                            p,
                        )
                        .clicked()
                        {
                            self.zen_mode = !self.zen_mode;
                        }
                        ui.add_space(4.0);
                        if render_activity_button(
                            ui,
                            ActivityIcon::Agent,
                            self.show_right_panel,
                            0,
                            "Toggle AI Agent Workspace",
                            p,
                        )
                        .clicked()
                        {
                            self.show_right_panel = !self.show_right_panel;
                        }
                        ui.add_space(4.0);
                        if render_activity_button(
                            ui,
                            ActivityIcon::Terminal,
                            self.show_terminal,
                            self.total_problem_count(),
                            "Toggle Bottom Panel (Ctrl+J)",
                            p,
                        )
                        .clicked()
                        {
                            self.show_terminal = !self.show_terminal;
                        }
                    });
                });
            });
    }

    pub(super) fn render_status_bar(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        let divider = p.subtle_divider(self.theme_preset.is_dark());
        let is_prod = crate::sf_devtools::is_production_org(&self.selected_org, &self.orgs)
            || self.is_org_write_protected(&self.selected_org);
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(26.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .inner_margin(Margin::symmetric(14, 3))
                    .stroke(Stroke::NONE),
            )
            .show(ctx, |ui| {
                let r = ui.max_rect().expand2(egui::vec2(14.0, 3.0));
                let top_stroke = if is_prod {
                    Stroke::new(2.0_f32, p.error)
                } else {
                    Stroke::new(1.0_f32, divider)
                };
                ui.painter().line_segment(
                    [egui::pos2(r.left(), r.top()), egui::pos2(r.right(), r.top())],
                    top_stroke,
                );
                ui.horizontal_centered(|ui| {
                    if self.zen_mode {
                        if ui
                            .link(RichText::new("ZEN").color(p.primary).strong().monospace().size(11.0))
                            .clicked()
                        {
                            self.zen_mode = false;
                        }
                        ui.separator();
                    }
                    if let Some(task) = &self.busy_task {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("⊘ Stop ({task})"))
                                        .color(p.surface_lowest)
                                        .strong()
                                        .size(10.5),
                                )
                                .fill(p.warning),
                            )
                            .on_hover_text("Terminate active Salesforce operation (Ctrl+Alt+Backspace)")
                            .clicked()
                        {
                            crate::sf_api::global_sf_cancel().cancel_active();
                            self.busy_task = None;
                        }
                        ui.separator();
                    }
                    let org_disp = if self.selected_org.is_empty() {
                        "Not Connected"
                    } else {
                        self.selected_org.as_str()
                    };
                    crate::ui::icons::icon(
                        ui,
                        crate::ui::icons::UiIcon::Cloud,
                        12.0,
                        if is_prod { p.error } else { p.on_surface_variant },
                    );
                    if ui
                        .link(
                            RichText::new(format!("SF: {org_disp}"))
                                .color(if is_prod { p.error } else { p.on_surface_variant })
                                .monospace()
                                .size(11.0),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Click to open Salesforce Org Browser / Switch Target Org")
                        .clicked()
                    {
                        self.show_org_manager = true;
                    }
                    if is_prod {
                        egui::Frame::new()
                            .fill(p.error.gamma_multiply(0.18))
                            .stroke(Stroke::new(1.0_f32, p.error.gamma_multiply(0.65)))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.monospace(RichText::new("PROD").color(p.error).size(9.5).strong());
                            });
                    }
                    if let Some(buf) = self.open_buffers.get(self.active_tab) {
                        let rel_l = buf.file.rel_path.to_ascii_lowercase();
                        if rel_l.ends_with(".apex") || (buf.is_scratchpad && !rel_l.ends_with(".soql") && !rel_l.ends_with(".cls")) {
                            let is_custom = self.apex_exec_target_org.is_some();
                            let lbl = self.apex_exec_target_org.as_deref().unwrap_or(org_disp);
                            crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Play, 11.0, if is_custom { p.warning } else { p.on_surface_variant });
                            if ui
                                .link(
                                    RichText::new(format!("Apex Org: [{lbl}]"))
                                        .color(if is_custom { p.warning } else { p.on_surface_variant })
                                        .monospace()
                                        .size(10.5),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Anonymous Apex Target Org (click to manage)")
                                .clicked()
                            {
                                self.bottom_tab = BottomTab::ApexExecution;
                                self.show_terminal = true;
                            }
                        } else if rel_l.ends_with(".soql") {
                            let is_custom = self.soql_target_org.is_some();
                            let lbl = self.soql_target_org.as_deref().unwrap_or(org_disp);
                            crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Database, 12.0, if is_custom { p.warning } else { p.on_surface_variant });
                            if ui
                                .link(
                                    RichText::new(format!("SOQL Org: [{lbl}]"))
                                        .color(if is_custom { p.warning } else { p.on_surface_variant })
                                        .monospace()
                                        .size(10.5),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("SOQL Target Org (click to manage)")
                                .clicked()
                            {
                                self.bottom_tab = BottomTab::ApexSoql;
                                self.show_terminal = true;
                            }
                        }
                    }
                    crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Code, 11.5, p.on_surface_variant);
                    if ui
                        .link(RichText::new("Anon Apex").color(p.on_surface_variant).monospace().size(11.0))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Open Anonymous Apex Scratchpad (Ctrl+Alt+N)")
                        .clicked()
                    {
                        self.open_scratchpad("anon_scratch", "apex", "// @targetOrg: \nSystem.debug('Hello from Bille\\'s IDE');\n");
                    }
                    if self.is_sfdx && self.cached_sobject_names.is_empty() && !self.selected_org.is_empty() {
                        crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::AlertTriangle, 12.0, p.warning);
                        if ui
                            .link(RichText::new("No SObject Index").color(p.warning).monospace().size(10.5))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Click to refresh SObject definitions from org (Ctrl+Alt+R)")
                            .clicked()
                            && self.busy_task.is_none()
                        {
                            self.busy_task = Some("Refresh SObject index".to_string());
                            crate::harness_bridge::spawn_sf_refresh_sobjects(self.tx.clone(), self.selected_org.clone());
                        }
                    }
                    ui.separator();
                    let active_lsp_info = self.open_buffers.get(self.active_tab).map(|b| {
                        if let Some(def) = self.language_registry.find_for_path(&b.file.rel_path) {
                            let dot_col = match &def.status {
                                LanguageServerStatus::Running => p.success,
                                LanguageServerStatus::Error(_) => p.error,
                                LanguageServerStatus::Stopped => p.on_surface_variant,
                            };
                            (
                                Some(def.id.to_string()),
                                format!("{} - LSP ({})", def.name, def.status.label()),
                                dot_col,
                            )
                        } else {
                            (
                                None,
                                format!("{} Ready", HighlightLang::from_path(&b.file.rel_path).label()),
                                p.on_surface_variant,
                            )
                        }
                    });
                    if let Some((lang_id_opt, lsp_label, dot_col)) = active_lsp_info {
                        let (dot_r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.2, dot_col);
                        if let Some(lang_id) = lang_id_opt {
                            if ui
                                .link(RichText::new(lsp_label).color(p.on_surface_variant).monospace().size(11.0))
                                .on_hover_text("Click to start / restart LSP server")
                                .clicked()
                            {
                                self.toggle_or_restart_lsp(&lang_id, false);
                            }
                        } else {
                            ui.monospace(RichText::new(lsp_label).color(p.on_surface_variant).size(11.0));
                        }
                    } else if ui
                        .link(RichText::new("Apex - LSP").color(p.on_surface_variant).monospace().size(11.0))
                        .on_hover_text("Click to start / restart Apex LSP server")
                        .clicked()
                    {
                        self.toggle_or_restart_lsp("apex", false);
                    }
                    ui.separator();
                    let probs = self.total_problem_count();
                    let prob_col = if probs > 0 { p.warning } else { p.on_surface_variant };
                    if ui
                        .link(RichText::new(format!("Problems: {probs}")).color(prob_col).monospace().size(11.0))
                        .clicked()
                    {
                        self.bottom_tab = BottomTab::Problems;
                        self.show_terminal = true;
                        self.zen_mode = false;
                    }
                    ui.separator();
                    let total_tests: usize = self.test_suites.iter().map(|s| s.tests.len()).sum();
                    let fail_tests: usize = self
                        .test_suites
                        .iter()
                        .flat_map(|s| s.tests.iter())
                        .filter(|t| t.status == TestStatus::Failed)
                        .count();
                    let test_col = if fail_tests > 0 { p.error } else { p.on_surface_variant };
                    if ui
                        .link(RichText::new(format!("Tests: {total_tests} ({fail_tests} fail)")).color(test_col).monospace().size(11.0))
                        .clicked()
                    {
                        self.bottom_tab = BottomTab::Tests;
                        self.show_terminal = true;
                        self.zen_mode = false;
                    }
                    ui.separator();
                    let active_steps = &self.agent_sessions.active().steps;
                    let is_agent_busy = active_steps.iter().any(|s| s.status == "running")
                        || self.agent_sessions.active().harness_cycle.is_some();
                    let active_role = active_steps
                        .iter()
                        .find(|s| s.status == "running")
                        .map(|s| format!("Harness: {}", s.role))
                        .unwrap_or_else(|| {
                            if let Some((c, m)) = self.agent_sessions.active().harness_cycle {
                                format!("Harness: Cycle {c}/{m}")
                            } else {
                                "Agent Ready".to_string()
                            }
                        });
                    ui.monospace(
                        RichText::new(active_role)
                            .color(if is_agent_busy { p.secondary } else { p.on_surface_variant })
                            .size(11.0),
                    );
                    let total_tok = self.agent_sessions.active().total_tokens;
                    if total_tok > 0 {
                        let tok_label = if total_tok >= 1000 {
                            format!("{:.1}k tok", total_tok as f64 / 1000.0)
                        } else {
                            format!("{total_tok} tok")
                        };
                        ui.monospace(RichText::new(tok_label).color(p.on_surface_variant).size(10.5))
                            .on_hover_text("Total tokens used in active Agent Chat thread");
                    }
                    if let Some(cs) = &self.agent_sessions.active().pending_changeset {
                        let patch_cnt = cs.patches.iter().filter(|p| p.accepted.is_none()).count();
                        if patch_cnt > 0 {
                            ui.separator();
                            let lbl = if patch_cnt == 1 {
                                "1 Pending Patch".to_string()
                            } else {
                                format!("{patch_cnt} Pending Patches")
                            };
                            if ui
                                .link(RichText::new(lbl).color(p.warning).strong().monospace().size(11.0))
                                .on_hover_text("Click to review and approve/reject AI file patches")
                                .clicked()
                            {
                                self.agent_diff_review_open = true;
                                self.show_right_panel = true;
                            }
                        }
                    }

                    if let Some(staged) = &self.update_state.staged_update {
                        ui.separator();
                        if ui
                            .link(
                                RichText::new(format!("↻ Restart to Update ({})", staged.version_tag))
                                    .color(p.success)
                                    .strong()
                                    .monospace()
                                    .size(11.0),
                            )
                            .on_hover_text("Click to open the update window and restart")
                            .clicked()
                        {
                            self.update_state.modal_open = true;
                        }
                    } else if let Some(rel) = &self.update_state.available_release {
                        ui.separator();
                        if ui
                            .link(
                                RichText::new(format!("⬆ Update {}", rel.latest_version))
                                    .color(p.primary)
                                    .strong()
                                    .monospace()
                                    .size(11.0),
                            )
                            .on_hover_text("A new GitHub release is available — click to update")
                            .clicked()
                        {
                            self.update_state.modal_open = true;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let frame_col = if self.last_update_ms > 16.0 {
                            p.error
                        } else if self.last_update_ms > 8.0 {
                            p.warning
                        } else {
                            p.on_surface_variant
                        };
                        ui.monospace(RichText::new(format!("{:.1} ms", self.last_update_ms)).color(frame_col).size(10.5))
                            .on_hover_text(&self.last_frame_breakdown);
                        ui.separator();
                        if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                            let eol_label = buf.buf.line_ending.label();
                            if ui
                                .link(RichText::new(eol_label).color(p.on_surface_variant).monospace().size(11.0))
                                .on_hover_text("Toggle LF / CRLF")
                                .clicked()
                            {
                                buf.buf.line_ending = match buf.buf.line_ending {
                                    LineEnding::Lf => LineEnding::Crlf,
                                    LineEnding::Crlf => LineEnding::Lf,
                                };
                                buf.dirty = true;
                            }
                            ui.separator();
                            ui.monospace(RichText::new("UTF-8").color(p.on_surface_variant).size(11.0));
                            ui.separator();
                            let sel_info = if buf.selection_chars > 0 {
                                format!(" ({} sel)", buf.selection_chars)
                            } else {
                                String::new()
                            };
                            let ln_col = format!("Ln {}, Col {}{sel_info}", buf.cursor_line, buf.cursor_col);
                            if ui
                                .link(RichText::new(ln_col).color(p.on_surface).monospace().size(11.0))
                                .on_hover_text("Go to Line (Ctrl+G)")
                                .clicked()
                            {
                                self.open_palette_with(":");
                            }
                        } else {
                            ui.monospace(RichText::new("UTF-8").color(p.on_surface_variant).size(11.0));
                        }
                    });
                });
            });
    }

    pub(super) fn render_command_palette(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.cmd_palette_open {
            return;
        }
        let mut open = self.cmd_palette_open;
        let mut close_after = false;
        let mut open_file_target: Option<WorkspaceFile> = None;
        let mut goto_line_target: Option<usize> = None;
        let mut triggered_action: Option<String> = None;

        let raw_q = self.cmd_query.trim();
        let mode_commands = raw_q.starts_with('>');
        let mode_symbols = raw_q.starts_with('@');
        let mode_line = raw_q.starts_with(':');
        let mode_agent = raw_q.starts_with('?');
        let inner_q = if mode_commands || mode_symbols || mode_line || mode_agent {
            raw_q[1..].trim().to_lowercase()
        } else {
            raw_q.to_lowercase()
        };
        let agent_prompt_raw = if mode_agent {
            raw_q[1..].trim().to_string()
        } else {
            String::new()
        };

        let active_org_label = if self.selected_org.is_empty() { "default" } else { &self.selected_org };
        let is_prod = is_production_org(&self.selected_org, &self.orgs);
        let deploy_hint = format!(
            "Target: {} {}",
            active_org_label,
            if is_prod { "[PROD GUARD]" } else { "[Safe]" }
        );

        let mut command_entries: Vec<(String, &'static str, &'static str, String)> = vec![
            ("Salesforce: Open 4-Step Deployment Workflow".to_string(), "Deploy", "", "deploy_wizard".to_string()),
            ("Salesforce: Dry-Run Validate Org".to_string(), "Deploy", "", "deploy_dry".to_string()),
            ("Salesforce: Open Workspace Panel".to_string(), "Salesforce", "", "sf_panel".to_string()),
            ("Salesforce: Run Local Apex Tests".to_string(), "Tests", "", "apex_tests".to_string()),
            ("Salesforce: Refresh Org List".to_string(), "Org", "", "orgs".to_string()),
            ("Salesforce: Refresh Debug Logs".to_string(), "Salesforce", "", "debug_logs".to_string()),
            ("Tests: Open Test Runner".to_string(), "Tests", "", "open_tests".to_string()),
            ("AI: Dispatch Agent / Ask Forge".to_string(), "AI", "", "dispatch".to_string()),
            ("AI: New Agent Thread".to_string(), "AI", "", "ai_new_thread".to_string()),
            ("AI: Rollback Last Checkpoint".to_string(), "AI", "", "ai_rollback".to_string()),
            ("AI: Trigger Ghost Suggestion".to_string(), "AI", "Alt+\\", "ai_ghost".to_string()),
            ("AI: Test Provider Connection".to_string(), "AI", "", "ai_test_conn".to_string()),
            ("Preferences: Open Settings...".to_string(), "View", "Ctrl+,", "open_settings".to_string()),
            ("IDE: Check for Updates...".to_string(), "System", "", "check_updates".to_string()),
            ("Workspace: New Project...".to_string(), "File", "Ctrl+Shift+N", "new_project".to_string()),
            ("Workspace: Open Folder...".to_string(), "View", "Ctrl+O", "open_folder".to_string()),
            ("Git: Clone Repository...".to_string(), "Git", "", "clone_repo".to_string()),
            ("Git: Initialize Repository".to_string(), "Git", "", "git_init".to_string()),
            ("File: New Scratchpad Buffer".to_string(), "Editor", "Ctrl+N", "new_scratchpad".to_string()),
            ("Editor: Format Document".to_string(), "Editor", "Alt+Shift+F", "format".to_string()),
            ("Editor: Toggle Bookmark at Cursor".to_string(), "Editor", "F2", "bookmark".to_string()),
            ("Editor: Toggle Minimap".to_string(), "Editor", "", "minimap".to_string()),
            ("Editor: Toggle Word Wrap".to_string(), "Editor", "", "wrap".to_string()),
            ("Editor: Toggle Split Pane".to_string(), "Editor", "Ctrl+\\", "split".to_string()),
            ("Editor: Find / Replace in File".to_string(), "Editor", "Ctrl+F", "find_in_file".to_string()),
            ("Editor: Zoom In Font".to_string(), "Editor", "Ctrl+=", "zoom_in".to_string()),
            ("Editor: Zoom Out Font".to_string(), "Editor", "Ctrl+-", "zoom_out".to_string()),
            ("Editor: Reset Font Size".to_string(), "Editor", "Ctrl+0", "zoom_reset".to_string()),
            ("View: Toggle Zen Mode".to_string(), "View", "F11", "zen".to_string()),
            ("View: Toggle Left Sidebar".to_string(), "View", "Ctrl+B", "sidebar".to_string()),
            ("View: Toggle Bottom Panel".to_string(), "View", "Ctrl+J", "terminal".to_string()),
            ("View: Toggle AI Agent Workspace".to_string(), "AI", "", "agent_panel".to_string()),
            ("Theme: Cycle Theme Preset".to_string(), "View", "", "theme".to_string()),
            ("Search: Global Project Search".to_string(), "Editor", "Ctrl+Shift+F", "global_search".to_string()),
            ("Git: Refresh Status".to_string(), "Git", "", "git_refresh".to_string()),
            ("Git: Open Git Cockpit (Graph, Delta, Worktrees)".to_string(), "Git", "", "git_cockpit".to_string()),
            ("Explorer: Refresh Workspace Files".to_string(), "View", "", "refresh".to_string()),
        ];

        for br in &self.git_summary.branches {
            command_entries.push((format!("Git: Checkout {br}"), "Git", "", format!("git_checkout:{br}")));
        }
        for org in &self.orgs {
            let name = org.display_name().to_string();
            command_entries.push((format!("Org: Switch to {name}"), "Org", "", format!("org_switch:{name}")));
        }
        for (label, id) in [
            ("SF DevTools: SOQL / SOSL Workbench", "sf_tool:soql"),
            ("SF DevTools: Describe SObject", "sf_tool:describe"),
            ("SF DevTools: Bulk API 2.0 Studio", "sf_tool:bulk"),
            ("SF DevTools: Anonymous Apex", "sf_tool:anon"),
            ("SF DevTools: Debug & TraceFlags", "sf_tool:debug"),
            ("SF DevTools: Apex & LWC Generators", "sf_tool:generators"),
            ("SF DevTools: Prettier & LWC", "sf_tool:prettier"),
            ("SF DevTools: REST Explorer", "sf_tool:rest"),
            ("SF DevTools: Platform Events", "sf_tool:events"),
            ("SF DevTools: Async Jobs Monitor", "sf_tool:async"),
            ("SF DevTools: Deploy List", "sf_tool:deploy"),
            ("SF DevTools: Org Metadata", "sf_tool:retrieve"),
            ("SF DevTools: Org Compare", "sf_tool:compare"),
            ("SF DevTools: PermSet Builder & 2D Matrix", "sf_tool:perm"),
        ] {
            command_entries.push((label.to_string(), "Salesforce", "", id.to_string()));
        }

        let mut filtered_cmds: Vec<(i32, String, &'static str, &'static str, String)> =
            if mode_symbols || mode_line || mode_agent {
                Vec::new()
            } else {
                command_entries
                    .into_iter()
                    .filter_map(|(label, cat, shortcut, id)| {
                        let mut score = if inner_q.is_empty() {
                            0
                        } else {
                            let label_score = fuzzy_match_score(&inner_q, &label);
                            let cat_score = fuzzy_match_score(&inner_q, cat).map(|s| s + 15);
                            match (label_score, cat_score) {
                                (Some(a), Some(b)) => a.min(b),
                                (Some(a), None) => a,
                                (None, Some(b)) => b,
                                (None, None) => return None,
                            }
                        };
                        if inner_q.contains("sf") && matches!(cat, "Salesforce" | "Deploy" | "Org") {
                            score -= 20;
                        }
                        if inner_q.contains("test") && cat == "Tests" {
                            score -= 20;
                        }
                        if inner_q.contains("deploy") && cat == "Deploy" {
                            score -= 25;
                        }
                        Some((score, label, cat, shortcut, id))
                    })
                    .collect()
            };
        filtered_cmds.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let active_symbols: Vec<CodeSymbol> = if mode_symbols {
            self.open_buffers
                .get(self.active_tab)
                .map(|b| {
                    let mut syms: Vec<(i32, CodeSymbol)> = b
                        .symbols
                        .iter()
                        .filter_map(|s| {
                            if inner_q.is_empty() {
                                Some((0, s.clone()))
                            } else {
                                fuzzy_match_score(&inner_q, &s.label).map(|sc| (sc, s.clone()))
                            }
                        })
                        .collect();
                    syms.sort_by_key(|(sc, s)| (*sc, s.line));
                    syms.into_iter().map(|(_, s)| s).collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let filtered_files: Vec<WorkspaceFile> = if mode_commands || mode_symbols || mode_line || mode_agent {
            Vec::new()
        } else {
            filter_command_palette_files(&self.files, &inner_q, &self.persisted_state.recent_files)
        };

        let parsed_line: Option<usize> = if mode_line {
            inner_q.parse::<usize>().ok().filter(|&n| n > 0)
        } else {
            None
        };

        let total_items = if mode_agent {
            if agent_prompt_raw.is_empty() { 0 } else { 2 }
        } else if mode_line {
            usize::from(parsed_line.is_some())
        } else if mode_symbols {
            active_symbols.len()
        } else {
            filtered_cmds.len() + filtered_files.len()
        };

        if total_items > 0 {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.cmd_selected_idx = (self.cmd_selected_idx + 1) % total_items;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.cmd_selected_idx = self.cmd_selected_idx.checked_sub(1).unwrap_or(total_items - 1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                if mode_agent {
                    triggered_action = Some(if self.cmd_selected_idx == 1 {
                        format!("ai_quick_ask:{agent_prompt_raw}")
                    } else {
                        format!("ai_quick_agent:{agent_prompt_raw}")
                    });
                    close_after = true;
                } else if mode_line {
                    goto_line_target = parsed_line;
                    close_after = true;
                } else if mode_symbols {
                    if let Some(sym) = active_symbols.get(self.cmd_selected_idx) {
                        goto_line_target = Some(sym.line);
                        close_after = true;
                    }
                } else if self.cmd_selected_idx < filtered_cmds.len() {
                    triggered_action = Some(filtered_cmds[self.cmd_selected_idx].4.clone());
                    close_after = true;
                } else if let Some(f) = filtered_files.get(self.cmd_selected_idx - filtered_cmds.len()) {
                    open_file_target = Some(f.clone());
                    close_after = true;
                }
            }
        }

        egui::Window::new("Command Palette")
            .open(&mut open)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 56.0])
            .fixed_size([ForgeDesignTokens::COMMAND_PALETTE_MAX_W, 420.0])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.surface_highest)
                    .stroke(Stroke::new(1.0_f32, p.primary))
                    .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_XL))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let mode_tag = if mode_agent {
                        "ASK / RUN AGENT"
                    } else if mode_line {
                        "GO TO LINE"
                    } else if mode_symbols {
                        "SYMBOLS"
                    } else if mode_commands {
                        "COMMANDS"
                    } else {
                        "BILLE'S COMMAND PALETTE"
                    };
                    ui.label(
                        RichText::new(mode_tag)
                            .color(if mode_agent { p.secondary } else { p.primary })
                            .strong()
                            .size(11.0),
                    );
                    if inner_q.contains("deploy") || inner_q.contains("sf") {
                        ui.separator();
                        ui.monospace(RichText::new(&deploy_hint).color(if is_prod { p.warning } else { p.accent_cyan }).size(10.5));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new("> cmds · @ sym · :line · ? agent").color(p.on_surface_variant).size(10.2));
                    });
                });
                ui.add_space(4.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.cmd_query)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("Type file, > command, @ symbol, :line, or ? prompt for AI Agent..."),
                );
                if resp.changed() {
                    self.cmd_selected_idx = 0;
                }
                if self.cmd_focus_pending {
                    resp.request_focus();
                    self.cmd_focus_pending = false;
                }
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    if mode_agent {
                        if agent_prompt_raw.is_empty() {
                            ui.label(
                                RichText::new("Type a question or task after `?` (e.g. `? fix diagnostics in active file`)")
                                    .color(p.on_surface_variant),
                            );
                        } else {
                            if ui
                                .selectable_label(
                                    self.cmd_selected_idx == 0,
                                    RichText::new(format!("[Agent] {agent_prompt_raw}"))
                                        .color(p.secondary)
                                        .strong()
                                        .size(12.0),
                                )
                                .clicked()
                            {
                                triggered_action = Some(format!("ai_quick_agent:{agent_prompt_raw}"));
                                close_after = true;
                            }
                            if ui
                                .selectable_label(
                                    self.cmd_selected_idx == 1,
                                    RichText::new(format!("[Ask]   {agent_prompt_raw}"))
                                        .color(p.primary)
                                        .size(12.0),
                                )
                                .clicked()
                            {
                                triggered_action = Some(format!("ai_quick_ask:{agent_prompt_raw}"));
                                close_after = true;
                            }
                        }
                    } else if mode_line {
                        if let Some(ln) = parsed_line {
                            if ui.selectable_label(true, RichText::new(format!("Jump to line {ln}")).color(p.accent_cyan).monospace()).clicked() {
                                goto_line_target = Some(ln);
                                close_after = true;
                            }
                        } else {
                            ui.label(RichText::new("Enter a line number (e.g. :42)").color(p.on_surface_variant));
                        }
                    } else if mode_symbols {
                        if active_symbols.is_empty() {
                            ui.label(RichText::new("No matching symbols in active file.").color(p.on_surface_variant));
                        }
                        for (idx, sym) in active_symbols.iter().enumerate() {
                            let selected = idx == self.cmd_selected_idx;
                            let row = format!("{:<8} L{:<4} {}", sym.kind, sym.line, sym.label);
                            if ui.selectable_label(selected, RichText::new(row).monospace().color(p.accent_cyan).size(11.5)).clicked() {
                                goto_line_target = Some(sym.line);
                                close_after = true;
                            }
                        }
                    } else {
                        for (idx, (_, label, cat, shortcut, action_id)) in filtered_cmds.iter().enumerate() {
                            let selected = idx == self.cmd_selected_idx;
                            let cat_col = match *cat {
                                "Salesforce" | "Deploy" | "Org" => p.accent_cyan,
                                "AI" => p.secondary,
                                "Tests" => p.success,
                                "Git" => p.warning,
                                _ => p.primary,
                            };
                            ui.horizontal(|ui| {
                                egui::Frame::new()
                                    .fill(p.surface_high)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.monospace(RichText::new(format!("{cat:<10}")).color(cat_col).size(9.8));
                                    });
                                if ui.selectable_label(selected, RichText::new(label).color(p.on_surface).size(12.0)).clicked() {
                                    triggered_action = Some(action_id.clone());
                                    close_after = true;
                                }
                                if !shortcut.is_empty() {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.monospace(RichText::new(*shortcut).color(p.on_surface_variant).size(10.5));
                                    });
                                }
                            });
                        }

                        if !filtered_files.is_empty() && !filtered_cmds.is_empty() {
                            ui.separator();
                        }

                        for (f_idx, file) in filtered_files.iter().enumerate() {
                            let selected = filtered_cmds.len() + f_idx == self.cmd_selected_idx;
                            let row = format!("[{:>4}] {}", file.kind.badge(), file.rel_path);
                            if ui.selectable_label(selected, RichText::new(row).monospace().size(11.5)).clicked() {
                                open_file_target = Some(file.clone());
                                close_after = true;
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    render_kbd_chip(ui, "↑↓", p);
                    ui.label(RichText::new("Navigate").color(p.on_surface_variant).size(10.2));
                    ui.add_space(6.0);
                    render_kbd_chip(ui, "↵", p);
                    ui.label(RichText::new("Open").color(p.on_surface_variant).size(10.2));
                    ui.add_space(6.0);
                    render_kbd_chip(ui, "Esc", p);
                    ui.label(RichText::new("Close").color(p.on_surface_variant).size(10.2));
                });
            });

        if let Some(ln) = goto_line_target {
            self.pending_goto_line = Some(ln);
        }

        if let Some(act) = triggered_action {
            if let Some(prompt_text) = act.strip_prefix("ai_quick_agent:") {
                self.agent_sessions.active_mut().mode = crate::agent::session::AgentMode::Agent;
                self.agent_prompt = prompt_text.to_string();
                self.show_right_panel = true;
                self.dispatch_agent();
            } else if let Some(prompt_text) = act.strip_prefix("ai_quick_ask:") {
                self.agent_sessions.active_mut().mode = crate::agent::session::AgentMode::Ask;
                self.agent_prompt = prompt_text.to_string();
                self.show_right_panel = true;
                self.dispatch_agent();
            } else if let Some(branch) = act.strip_prefix("git_checkout:") {
                if self.busy_task.is_none() {
                    self.busy_task = Some(format!("git checkout {branch}"));
                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["checkout".into(), branch.to_string()]);
                }
            } else if act == "git_cockpit" {
                self.show_git_cockpit = true;
                self.refresh_git_cockpit();
            } else if let Some(tool_key) = act.strip_prefix("sf_tool:") {
                self.left_tab = LeftTab::SfDevTools;
                self.show_left_sidebar = true;
                self.sf_devtool_tab = match tool_key {
                    "soql" => SfDevToolTab::Soql,
                    "describe" => SfDevToolTab::Describe,
                    "bulk" => SfDevToolTab::BulkStudio,
                    "anon" => SfDevToolTab::AnonApex,
                    "debug" => SfDevToolTab::DebugCenter,
                    "generators" => SfDevToolTab::Generators,
                    "prettier" => SfDevToolTab::PrettierHub,
                    "rest" => SfDevToolTab::RestExplorer,
                    "events" => SfDevToolTab::PlatformEvents,
                    "async" => SfDevToolTab::AsyncMonitor,
                    "deploy" => SfDevToolTab::DeployList,
                    "retrieve" => SfDevToolTab::RetrieveMetadata,
                    "compare" => SfDevToolTab::OrgCompare,
                    "perm" => SfDevToolTab::PermBuilder,
                    _ => SfDevToolTab::Soql,
                };
            } else if let Some(org_name) = act.strip_prefix("org_switch:") {
                self.set_selected_org(org_name.to_string());
                self.toast(ToastKind::Info, "Target Org", format!("Switched to {org_name}"));
            } else {
                match act.as_str() {
                    "deploy_wizard" => {
                        self.deploy_workflow.open = true;
                    }
                    "sf_panel" => {
                        self.left_tab = LeftTab::Salesforce;
                        self.show_left_sidebar = true;
                    }
                    "debug_logs" => {
                        if self.busy_task.is_none() {
                            self.busy_task = Some("sf apex list log".to_string());
                            spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                        }
                    }
                    "open_tests" => {
                        self.bottom_tab = BottomTab::Tests;
                        self.show_terminal = true;
                    }
                    "open_settings" => self.settings_open = true,
                    "check_updates" => {
                        self.update_state.modal_open = true;
                        self.trigger_check_for_updates(false);
                    }
                    "new_project" => self.open_new_project_modal(),
                    "clone_repo" => self.open_clone_modal(),
                    "git_init" => {
                        if !self.git_summary.is_repo && self.busy_task.is_none() {
                            self.busy_task = Some("git init".to_string());
                            spawn_git_init(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.git_init_branch.clone(),
                                self.git_init_gitignore,
                            );
                        } else {
                            self.left_tab = LeftTab::Git;
                            self.show_left_sidebar = true;
                        }
                    }
                    "open_folder" => {
                        if self.busy_task.is_none() {
                            self.busy_task = Some("folder picker".to_string());
                            spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
                        }
                    }
                    "new_scratchpad" => self.open_scratchpad("scratch", "cls", "// Scratchpad\n"),
                    "format" => self.format_buffer_at(self.active_tab),
                    "bookmark" => {
                        if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                            let ln = buf.cursor_line;
                            let added = buf.buf.toggle_bookmark(ln);
                            self.toast(
                                ToastKind::Info,
                                "Bookmark",
                                if added { format!("Added bookmark at line {ln}") } else { format!("Removed bookmark at line {ln}") },
                            );
                        }
                    }
                    "minimap" => {
                        self.show_minimap = !self.show_minimap;
                        self.persist_editor_prefs();
                    }
                    "wrap" => {
                        self.word_wrap = !self.word_wrap;
                        self.persist_editor_prefs();
                    }
                    "zoom_in" => {
                        self.editor_font_size = (self.editor_font_size + 1.0).clamp(10.0, 22.0);
                        self.persist_editor_prefs();
                    }
                    "zoom_out" => {
                        self.editor_font_size = (self.editor_font_size - 1.0).clamp(10.0, 22.0);
                        self.persist_editor_prefs();
                    }
                    "zoom_reset" => {
                        self.editor_font_size = 13.0;
                        self.persist_editor_prefs();
                    }
                    "zen" => self.zen_mode = !self.zen_mode,
                    "sidebar" => self.show_left_sidebar = !self.show_left_sidebar,
                    "agent_panel" => self.show_right_panel = !self.show_right_panel,
                    "dispatch" => self.dispatch_agent(),
                    "ai_new_thread" => {
                        let mode = self.agent_sessions.active().mode;
                        self.agent_sessions.create_new_session(mode);
                        self.agent_sessions.save_for_workspace(&self.workspace_root);
                        self.show_right_panel = true;
                    }
                    "ai_rollback" => self.rollback_last_checkpoint(),
                    "ai_ghost" => {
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
                    "ai_test_conn" => {
                        spawn_test_connection(
                            self.tx.clone(),
                            self.ai_config.clone(),
                            self.workspace_root.clone(),
                        );
                        self.toast(ToastKind::Info, "AI Provider", "Testing connection...");
                    }
                    "deploy_dry" => {
                        if let Some(rel) = self.active_file_rel_path() {
                            self.trigger_sf_deploy_file(rel, true);
                        } else {
                            self.toast(
                                ToastKind::Warning,
                                "No Active File",
                                "Open a file first (folder-level deploy is disabled).",
                            );
                        }
                    }
                    "apex_tests" => {
                        if self.busy_task.is_none() {
                            self.busy_task = Some("sf apex run test".to_string());
                            spawn_sf_apex_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                        }
                    }
                    "global_search" => {
                        self.left_tab = LeftTab::Search;
                        self.show_left_sidebar = true;
                    }
                    "find_in_file" => self.find_open = !self.find_open,
                    "split" => {
                        if self.split_tab.is_some() {
                            self.split_tab = None;
                        } else if self.open_buffers.len() > 1 {
                            self.split_tab = Some(if self.active_tab == 0 { 1 } else { 0 });
                        } else {
                            self.split_tab = Some(self.active_tab);
                        }
                    }
                    "git_refresh" => self.git_summary = load_git_summary(&self.workspace_root),
                    "orgs" => {
                        if self.busy_task.is_none() {
                            self.busy_task = Some("sf org list".to_string());
                            spawn_sf_org_list(self.tx.clone());
                        }
                    }
                    "refresh" => {
                        self.files = scan_workspace_files(&self.workspace_root, 600);
                        self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                        self.git_summary = load_git_summary(&self.workspace_root);
                        self.toast(ToastKind::Info, "Explorer", "Workspace refreshed");
                    }
                    "terminal" => self.show_terminal = !self.show_terminal,
                    "theme" => self.set_theme(self.theme_preset.next()),
                    _ => {}
                }
            }
        }

        if let Some(f) = open_file_target {
            self.open_file(f);
        }
        self.cmd_palette_open = open && !close_after;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_explorer_nodes(
        ui: &mut egui::Ui,
        nodes: &[ExplorerNode],
        depth: usize,
        expanded_dirs: &mut HashSet<String>,
        active_path: Option<&std::path::Path>,
        git_statuses: &HashMap<String, char>,
        apex_line_coverage: &HashMap<String, crate::test_suite::ClassLineCoverage>,
        p: CobaltForgePalette,
        force_expand: bool,
        show_internal: bool,
        sf_busy: bool,
        sf_is_prod: bool,
        clicked_file: &mut Option<WorkspaceFile>,
        split_target: &mut Option<WorkspaceFile>,
        copy_target: &mut Option<String>,
        delete_target: &mut Option<WorkspaceFile>,
        sf_file_action: &mut Option<SfFileAction>,
        pin_to_ai_rel: &mut Option<String>,
    ) {
        let indent_step = 13.0_f32;
        let indent = (depth as f32) * indent_step;
        let guide_col = Color32::from_rgba_unmultiplied(p.outline_variant.r(), p.outline_variant.g(), p.outline_variant.b(), 145);

        for node in nodes {
            match node {
                ExplorerNode::Dir { name, rel_path, children } => {
                    if depth == 0 && !show_internal && !force_expand && name.starts_with('.') {
                        continue;
                    }
                    let is_open = force_expand || expanded_dirs.contains(rel_path);
                    let mut toggle_dir = false;
                    let mut guide_left_x: Option<f32> = None;
                    let row_frame = egui::Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(Margin::symmetric(4, 2))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 20.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    if !is_open && !children.is_empty() {
                                        let has_git = crate::workspace::dir_has_git_changes(children, git_statuses);
                                        if has_git {
                                            let (dot_r, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                                            ui.painter().circle_filled(dot_r.center(), 2.5, p.warning);
                                        }
                                        ui.monospace(RichText::new(format!("{}", children.len())).color(p.outline).size(9.5));
                                    }
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        if depth > 0 {
                                            let (g_rect, _) = ui.allocate_exact_size(egui::vec2(indent, 16.0), egui::Sense::hover());
                                            guide_left_x = Some(g_rect.left());
                                        }
                                        let (chev_r, chev_resp) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::click());
                                        paint_tree_chevron(ui.painter(), chev_r.center(), is_open, p.on_surface_variant);
                                        if chev_resp.clicked() {
                                            toggle_dir = true;
                                        }
                                        paint_folder_icon(ui, name, is_open, p);
                                        let lbl_col = if is_open { p.on_surface } else { p.on_surface_variant };
                                        if ui
                                            .add(
                                                egui::Label::new(RichText::new(name).color(lbl_col).strong().size(12.0))
                                                    .truncate()
                                                    .sense(egui::Sense::click()),
                                            )
                                            .on_hover_text(rel_path)
                                            .clicked()
                                        {
                                            toggle_dir = true;
                                        }
                                    });
                                },
                            );
                        });
                    if let Some(left_x) = guide_left_x {
                        let r = row_frame.response.rect;
                        for d in 1..=depth {
                            let gx = (left_x + ((d - 1) as f32) * indent_step + 6.0).round() + 0.5;
                            ui.painter().line_segment(
                                [egui::pos2(gx, r.top()), egui::pos2(gx, r.bottom())],
                                Stroke::new(1.0_f32, guide_col),
                            );
                        }
                    }
                    let row_resp = row_frame.response.interact(egui::Sense::click());
                    if row_resp.clicked() {
                        toggle_dir = true;
                    }
                    if toggle_dir {
                        if expanded_dirs.contains(rel_path) {
                            expanded_dirs.remove(rel_path);
                        } else {
                            expanded_dirs.insert(rel_path.clone());
                        }
                    }
                    if is_open {
                        Self::render_explorer_nodes(
                            ui,
                            children,
                            depth + 1,
                            expanded_dirs,
                            active_path,
                            git_statuses,
                            apex_line_coverage,
                            p,
                            force_expand,
                            show_internal,
                            sf_busy,
                            sf_is_prod,
                            clicked_file,
                            split_target,
                            copy_target,
                            delete_target,
                            sf_file_action,
                            pin_to_ai_rel,
                        );
                    }
                }
                ExplorerNode::File(file) => {
                    if depth == 0 && !show_internal && !force_expand && file.name.starts_with('.') {
                        continue;
                    }
                    let is_active = active_path.is_some_and(|ap| ap == file.abs_path);
                    let git_ch = git_statuses.get(&file.rel_path).copied();
                    let row_bg = if is_active { p.surface_high } else { Color32::TRANSPARENT };

                    let mut guide_left_x: Option<f32> = None;
                    let row_frame = egui::Frame::new()
                        .fill(row_bg)
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(Margin::symmetric(4, 3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if depth > 0 {
                                    let (g_rect, _) = ui.allocate_exact_size(egui::vec2(indent, 16.0), egui::Sense::hover());
                                    guide_left_x = Some(g_rect.left());
                                }
                                ui.add_space(4.0);
                                let badge_col = paint_file_type_badge(ui, &file.name, p);
                                let is_meta = crate::workspace::is_companion_meta_xml(&file.name);
                                let name_color = if is_active {
                                    p.on_surface
                                } else if is_meta {
                                    p.outline
                                } else if let Some(ch) = git_ch {
                                    if ch == 'A' || ch == '?' { p.success } else { p.warning }
                                } else {
                                    p.on_surface
                                };
                                let mut name_rt = RichText::new(&file.name).color(name_color).size(11.8);
                                if is_active {
                                    name_rt = name_rt.strong();
                                }
                                let resp = ui
                                    .add(
                                        egui::Label::new(name_rt)
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(&file.rel_path);
                                if resp.clicked() {
                                    *clicked_file = Some(file.clone());
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Open").clicked() {
                                        *clicked_file = Some(file.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("Open in Split").clicked() {
                                        *split_target = Some(file.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("Copy Relative Path").clicked() {
                                        *copy_target = Some(file.rel_path.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("Pin to AI (@file:)").clicked() {
                                        *pin_to_ai_rel = Some(file.rel_path.clone());
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.add_enabled(!sf_busy, egui::Button::new("SF: Validate (Dry-Run)")).clicked() {
                                        *sf_file_action = Some(SfFileAction::Validate(file.rel_path.clone()));
                                        ui.close_menu();
                                    }
                                    if ui.add_enabled(!sf_busy && !sf_is_prod, egui::Button::new("SF: Deploy File")).clicked() {
                                        *sf_file_action = Some(SfFileAction::Deploy(file.rel_path.clone()));
                                        ui.close_menu();
                                    }
                                    if ui.add_enabled(!sf_busy, egui::Button::new("SF: Retrieve File")).clicked() {
                                        *sf_file_action = Some(SfFileAction::Retrieve(file.rel_path.clone()));
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button(RichText::new("Delete File").color(p.error)).clicked() {
                                        *delete_target = Some(file.clone());
                                        ui.close_menu();
                                    }
                                });
                                let cov_pct = file
                                    .name
                                    .strip_suffix(".cls")
                                    .or_else(|| file.name.strip_suffix(".trigger"))
                                    .and_then(|cname| apex_line_coverage.get(cname))
                                    .map(|c| c.percent());
                                let row_hovered = resp.hovered();
                                if git_ch.is_some() || cov_pct.is_some() || is_active || row_hovered {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if let Some(ch) = git_ch {
                                            let ch_col = if ch == 'A' { p.success } else if ch == 'D' { p.error } else { p.warning };
                                            ui.monospace(RichText::new(ch.to_string()).color(ch_col).strong().size(10.0));
                                        } else if is_active {
                                            let (dot_r, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                                            ui.painter().circle_filled(dot_r.center(), 2.5, badge_col);
                                        }
                                        if let Some(pct) = cov_pct {
                                            let pct_col = if pct >= 75.0 { p.success } else { p.warning };
                                            ui.monospace(RichText::new(format!("{pct:.0}%")).color(pct_col).size(9.5));
                                        }
                                        if row_hovered
                                            && ui.small_button(RichText::new("@").color(p.secondary).size(9.5)).on_hover_text("Pin @file to AI Chat").clicked()
                                        {
                                            *pin_to_ai_rel = Some(file.rel_path.clone());
                                        }
                                    });
                                }
                            });
                        });
                    if let Some(left_x) = guide_left_x {
                        let r = row_frame.response.rect;
                        for d in 1..=depth {
                            let gx = (left_x + ((d - 1) as f32) * indent_step + 6.0).round() + 0.5;
                            ui.painter().line_segment(
                                [egui::pos2(gx, r.top()), egui::pos2(gx, r.bottom())],
                                Stroke::new(1.0_f32, guide_col),
                            );
                        }
                    }
                    if is_active {
                        let accent = egui::Rect::from_min_size(
                            row_frame.response.rect.left_top() + egui::vec2(1.0, 3.0),
                            egui::vec2(2.5, (row_frame.response.rect.height() - 6.0).max(8.0)),
                        );
                        ui.painter().rect_filled(accent, 1.5, p.primary);
                    }
                }
            }
        }
    }


}

/// Filters and ranks workspace files for the Command Palette without cloning
/// non-selected entries or allocating during sort comparisons.
pub(super) fn filter_command_palette_files(
    files: &[WorkspaceFile],
    inner_q: &str,
    recent: &[String],
) -> Vec<WorkspaceFile> {
    const MAX_FILES: usize = 35;
    let sf_query = inner_q.contains("sf");
    let mut list: Vec<(i32, usize, &WorkspaceFile)> = files
        .iter()
        .filter_map(|f| {
            let fscore = if inner_q.is_empty() {
                0
            } else {
                fuzzy_match_score(inner_q, &f.rel_path)?
            };
            let sf_boost = if sf_query && matches!(f.kind, SfFileKind::ApexClass | SfFileKind::FlowMetadata) {
                -10
            } else {
                0
            };
            let rec_idx = recent.iter().position(|r| r == &f.rel_path).unwrap_or(usize::MAX);
            Some((fscore + sf_boost, rec_idx, f))
        })
        .collect();

    let cmp_entries = |a: &(i32, usize, &WorkspaceFile), b: &(i32, usize, &WorkspaceFile)| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.rel_path.as_str().cmp(b.2.rel_path.as_str()))
    };

    if list.len() > MAX_FILES {
        list.select_nth_unstable_by(MAX_FILES - 1, cmp_entries);
        list.truncate(MAX_FILES);
    }
    list.sort_by(cmp_entries);
    list.into_iter().map(|(_, _, f)| f.clone()).collect()
}

/// Fuzzy subsequence matcher returning lower scores for better matches.
pub(super) fn fuzzy_match_score(query: &str, target: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    if query.is_ascii() && target.is_ascii() {
        let q = query.as_bytes();
        let t = target.as_bytes();
        if q.len() > t.len() {
            return None;
        }
        let mut qi = 0usize;
        let mut score: i32 = 0;
        let mut prev_match_idx: Option<usize> = None;

        for (ti, &tb) in t.iter().enumerate() {
            if tb.eq_ignore_ascii_case(&q[qi]) {
                if let Some(prev) = prev_match_idx {
                    if ti == prev + 1 {
                        score -= 8; // consecutive bonus
                    } else {
                        score += (ti - prev) as i32; // gap penalty
                    }
                } else {
                    score += ti as i32; // earlier first match is better
                }
                if ti == 0
                    || matches!(t[ti - 1], b'/' | b'\\' | b':' | b'_' | b'-' | b' ' | b'.')
                    || (tb.is_ascii_uppercase() && !t[ti - 1].is_ascii_uppercase())
                {
                    score -= 10; // word boundary / CamelCase bonus
                }
                prev_match_idx = Some(ti);
                qi += 1;
                if qi == q.len() {
                    return Some(score + (t.len() as i32 / 4));
                }
            }
        }
        return None;
    }

    let q_chars: Vec<char> = query.to_lowercase().chars().collect();
    let mut qi = 0usize;
    let mut score: i32 = 0;
    let mut prev_match_idx: Option<usize> = None;
    let mut prev_raw_char: Option<char> = None;
    let mut t_lower_len = 0usize;

    for raw_ch in target.chars() {
        for tc in raw_ch.to_lowercase() {
            let ti = t_lower_len;
            t_lower_len += 1;
            if qi < q_chars.len() && tc == q_chars[qi] {
                if let Some(prev) = prev_match_idx {
                    if ti == prev + 1 {
                        score -= 8; // consecutive bonus
                    } else {
                        score += (ti - prev) as i32; // gap penalty
                    }
                } else {
                    score += ti as i32; // earlier first match is better
                }
                let is_boundary = match prev_raw_char {
                    None => true,
                    Some(prev_ch) => {
                        matches!(prev_ch, '/' | '\\' | ':' | '_' | '-' | ' ' | '.')
                            || (raw_ch.is_uppercase() && !prev_ch.is_uppercase())
                    }
                };
                if is_boundary {
                    score -= 10; // word boundary / CamelCase bonus
                }
                prev_match_idx = Some(ti);
                qi += 1;
            }
        }
        prev_raw_char = Some(raw_ch);
    }

    if qi == q_chars.len() {
        Some(score + (t_lower_len as i32 / 4))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_command_palette_files, fuzzy_match_score};
    use crate::workspace::{SfFileKind, WorkspaceFile};
    use std::path::PathBuf;

    #[test]
    fn fuzzy_matcher_ranks_boundaries_higher_than_scattered() {
        let exact = fuzzy_match_score("split", "Editor: Toggle Split Pane").unwrap();
        let initials = fuzzy_match_score("etsp", "Editor: Toggle Split Pane").unwrap();
        assert!(exact < initials);
        assert!(fuzzy_match_score("xyz", "Editor: Toggle Split Pane").is_none());
    }

    #[test]
    fn fuzzy_matcher_handles_empty_length_short_circuit_and_unicode() {
        assert_eq!(fuzzy_match_score("", "anything"), Some(0));
        assert!(fuzzy_match_score("longer_than_target", "short").is_none());
        assert_eq!(
            fuzzy_match_score("SPLIT", "Editor: Toggle Split Pane"),
            fuzzy_match_score("split", "Editor: Toggle Split Pane")
        );
        assert!(fuzzy_match_score("æøå", "src/ÆØÅHelper.cls").is_some());
        assert!(fuzzy_match_score("æøz", "src/ÆØÅHelper.cls").is_none());
    }

    #[test]
    fn filter_command_palette_files_caps_at_35_and_prefers_recent_and_sf_boost() {
        let files: Vec<WorkspaceFile> = (0..50)
            .map(|i| WorkspaceFile {
                rel_path: format!("force-app/main/default/classes/Item{i:02}.cls"),
                abs_path: PathBuf::from(format!("Item{i:02}.cls")),
                name: format!("Item{i:02}.cls"),
                kind: SfFileKind::ApexClass,
            })
            .collect();
        let recent = vec!["force-app/main/default/classes/Item42.cls".to_string()];

        let top = filter_command_palette_files(&files, "", &recent);
        assert_eq!(top.len(), 35);
        assert_eq!(top[0].rel_path, "force-app/main/default/classes/Item42.cls");
        assert_eq!(top[1].rel_path, "force-app/main/default/classes/Item00.cls");

        let matched = filter_command_palette_files(&files, "item4", &recent);
        assert_eq!(matched[0].rel_path, "force-app/main/default/classes/Item42.cls");
        assert!(matched[..10].iter().all(|f| f.rel_path.contains("Item4")));
    }
}
