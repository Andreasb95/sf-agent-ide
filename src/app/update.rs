use super::*;

impl eframe::App for SfAgentIdeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_t0 = std::time::Instant::now();
        self.last_time = ctx.input(|i| i.time);
        self.drain_bridge_events(ctx);
        self.poll_lsp(ctx);
        self.poll_dap(ctx);
        let theme_key = (self.theme_preset, self.reduced_motion);
        let p = if self.applied_theme_state == Some(theme_key) {
            CobaltForgePalette::for_preset(self.theme_preset)
        } else {
            self.applied_theme_state = Some(theme_key);
            apply_theme_visuals_with_motion(ctx, self.theme_preset, self.reduced_motion)
        };
        let divider = p.subtle_divider(self.theme_preset.is_dark());
        self.handle_shortcuts(ctx);
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft)) {
            self.jump_back();
        }
        if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight)) {
            self.jump_forward();
        }
        let t_pre = frame_t0.elapsed().as_secs_f32() * 1000.0;

        let t_bars_start = std::time::Instant::now();
        if !self.zen_mode {
            self.render_top_bar(ctx, p);
        }
        self.render_status_bar(ctx, p);
        self.render_activity_bar(ctx, p);
        let t_bars = t_bars_start.elapsed().as_secs_f32() * 1000.0;
        let t_left_start = std::time::Instant::now();

        // Left Sidebar: Precision Futurism 268px Explorer / Search / Git / Salesforce / Outline
        if !self.zen_mode && self.show_left_sidebar && self.left_tab != LeftTab::SfDevTools {
            egui::SidePanel::left("explorer_sidebar_v2")
                .resizable(true)
                .default_width(268.0)
                .min_width(220.0)
                .max_width(400.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(p.surface_low)
                        .outer_margin(Margin::same(0))
                        .inner_margin(Margin::same(0))
                        .corner_radius(CornerRadius::ZERO)
                        .stroke(Stroke::NONE),
                )
                .show(ctx, |ui| {
                    let panel_r = ui.max_rect();
                    ui.painter().line_segment(
                        [egui::pos2(panel_r.right(), panel_r.top()), egui::pos2(panel_r.right(), panel_r.bottom())],
                        Stroke::new(1.0_f32, divider),
                    );
                    let header_title = match self.left_tab {
                        LeftTab::Explorer => "EXPLORER",
                        LeftTab::Search => "SEARCH & REPLACE",
                        LeftTab::Git => "SOURCE CONTROL",
                        LeftTab::Salesforce => "SALESFORCE",
                        LeftTab::SfDevTools => "SF DEVTOOLS",
                        LeftTab::Outline => "OUTLINE & BOOKMARKS",
                    };
                    let ws_name = self
                        .workspace_root
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace")
                        .to_string();
                    egui::Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(Margin::symmetric(12, 10))
                        .stroke(Stroke::NONE)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(header_title).color(if self.left_tab == LeftTab::Salesforce { p.accent_cyan } else { p.on_surface_variant }).strong().size(11.0));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if self.left_tab == LeftTab::Explorer {
                                        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                                        ui.visuals_mut().widgets.inactive.bg_fill = Color32::TRANSPARENT;
                                        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                        let all_collapsed = self.expanded_dirs.is_empty();
                                        if crate::ui::components::icon_button(
                                            ui,
                                            crate::ui::icons::UiIcon::Layers,
                                            all_collapsed,
                                            if all_collapsed {
                                                "Expand All Folders"
                                            } else {
                                                "Collapse All Folders"
                                            },
                                            p,
                                        )
                                        .clicked()
                                        {
                                            if all_collapsed {
                                                self.expanded_dirs = crate::workspace::collect_all_dir_paths(&self.explorer_tree);
                                            } else {
                                                self.expanded_dirs.clear();
                                            }
                                        }
                                        let filter_active = self.explorer_show_filter || !self.file_filter.trim().is_empty();
                                        if crate::ui::components::icon_button(
                                            ui,
                                            crate::ui::icons::UiIcon::Eye,
                                            self.explorer_show_internal,
                                            "Toggle hidden dotfiles & internal folders (.vscode, .agent, ...)",
                                            p,
                                        )
                                        .clicked()
                                        {
                                            self.explorer_show_internal = !self.explorer_show_internal;
                                        }
                                        if crate::ui::components::icon_button(
                                            ui,
                                            if self.explorer_sf_mode {
                                                crate::ui::icons::UiIcon::Cloud
                                            } else {
                                                crate::ui::icons::UiIcon::File
                                            },
                                            self.explorer_sf_mode,
                                            if self.explorer_sf_mode {
                                                "Salesforce Metadata View (click for Files)"
                                            } else {
                                                "Files View (click for Salesforce Metadata)"
                                            },
                                            p,
                                        )
                                        .clicked()
                                        {
                                            self.explorer_sf_mode = !self.explorer_sf_mode;
                                            self.explorer_tree = crate::workspace::build_explorer_tree_with_options(
                                                &self.files,
                                                &self.file_filter,
                                                &self.git_summary.statuses,
                                                self.explorer_sf_mode,
                                                !self.explorer_sf_mode,
                                            );
                                            self.expanded_dirs = default_expanded_dirs(&self.explorer_tree);
                                        }
                                        if crate::ui::components::icon_button(
                                            ui,
                                            crate::ui::icons::UiIcon::Search,
                                            filter_active,
                                            "Toggle File Filter",
                                            p,
                                        )
                                        .clicked()
                                        {
                                            self.explorer_show_filter = !self.explorer_show_filter;
                                        }
                                        ui.menu_button(
                                            RichText::new("+").color(p.on_surface).strong().size(13.0),
                                            |ui| {
                                                if ui.button("New File...").clicked() {
                                                    self.explorer_create_kind = Some("file");
                                                    ui.close_menu();
                                                }
                                                if ui.button("New Folder...").clicked() {
                                                    self.explorer_create_kind = Some("dir");
                                                    ui.close_menu();
                                                }
                                                if ui.button("New Scratchpad (Ctrl+N)").clicked() {
                                                    self.open_scratchpad("scratch", "cls", "// Quick Apex scratchpad\n");
                                                    ui.close_menu();
                                                }
                                                if self.is_sfdx {
                                                    ui.separator();
                                                    if ui.button("New Apex Class...").clicked() {
                                                        self.explorer_create_kind = Some("apex-class");
                                                        ui.close_menu();
                                                    }
                                                    if ui.button("New Apex Trigger...").clicked() {
                                                        self.explorer_create_kind = Some("apex-trigger");
                                                        ui.close_menu();
                                                    }
                                                    if ui.button("New LWC Component...").clicked() {
                                                        self.explorer_create_kind = Some("lwc");
                                                        ui.close_menu();
                                                    }
                                                }
                                            },
                                        );
                                    } else {
                                        ui.monospace(RichText::new(ws_name).color(p.outline).size(10.5));
                                    }
                                });
                            });
                        });

                    egui::Frame::new()
                        .fill(p.surface_low)
                        .inner_margin(Margin::symmetric(8, 8))
                        .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.set_min_height(ui.available_height());
                    match self.left_tab {
                        LeftTab::Explorer => {
                            if let Some(create_kind) = self.explorer_create_kind {
                                let hint = match create_kind {
                                    "file" => "Relative file path (e.g. src/Foo.cls)...",
                                    "dir" => "New folder path...",
                                    "apex-class" => "Apex Class name...",
                                    "apex-trigger" => "Apex Trigger name...",
                                    "lwc" => "LWC component name...",
                                    _ => "Name...",
                                };
                                let mut submit = false;
                                let mut cancel = false;
                                egui::Frame::new()
                                    .fill(p.surface_low)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(ui.available_width(), 24.0),
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("×").on_hover_text("Cancel (Esc)").clicked() {
                                                    cancel = true;
                                                }
                                                if ui.small_button("✓").on_hover_text("Create (Enter)").clicked() {
                                                    submit = true;
                                                }
                                                let w = ui.available_width().max(60.0);
                                                let resp = ui.add_sized(
                                                    [w, 20.0],
                                                    egui::TextEdit::singleline(&mut self.new_item_name)
                                                        .hint_text(hint),
                                                );
                                                resp.request_focus();
                                                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                    submit = true;
                                                }
                                                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                                    cancel = true;
                                                }
                                            },
                                        );
                                    });
                                ui.add_space(4.0);
                                if cancel {
                                    self.explorer_create_kind = None;
                                    self.new_item_name.clear();
                                } else if submit && !self.new_item_name.trim().is_empty() {
                                    let name = self.new_item_name.trim().to_string();
                                    match create_kind {
                                        "file" => {
                                            let target = self.workspace_root.join(&name);
                                            if let Some(parent) = target.parent() {
                                                let _ = fs::create_dir_all(parent);
                                            }
                                            if fs::write(&target, "").is_ok() {
                                                self.files = scan_workspace_files(&self.workspace_root, 600);
                                                self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                                                self.toast(ToastKind::Success, "File Created", &name);
                                            }
                                        }
                                        "dir" => {
                                            let target = self.workspace_root.join(&name);
                                            if fs::create_dir_all(target).is_ok() {
                                                self.files = scan_workspace_files(&self.workspace_root, 600);
                                                self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                                            }
                                        }
                                        kind => {
                                            match scaffold_salesforce_component(&self.workspace_root, kind, &name, Some("Account")) {
                                                Ok(rel_created) => {
                                                    self.logs.push(format!("[sf-scaffold] Created {rel_created}"));
                                                    self.toast(ToastKind::Success, "Scaffolded", &rel_created);
                                                    self.files = scan_workspace_files(&self.workspace_root, 600);
                                                    self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                                                    if let Some(entry) = self.files.iter().find(|f| f.rel_path == rel_created).cloned() {
                                                        self.open_file(entry);
                                                    }
                                                }
                                                Err(e) => {
                                                    self.logs.push(format!("[sf-scaffold] Error: {e}"));
                                                    self.toast(ToastKind::Error, "Scaffold Failed", e);
                                                }
                                            }
                                        }
                                    }
                                    self.new_item_name.clear();
                                    self.explorer_create_kind = None;
                                }
                            }
                            if self.explorer_show_filter || !self.file_filter.trim().is_empty() {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(ui.available_width(), 24.0),
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("×").on_hover_text("Clear & hide filter").clicked() {
                                            self.file_filter.clear();
                                            self.explorer_show_filter = false;
                                            self.explorer_tree = crate::workspace::build_explorer_tree_with_options(
                                                &self.files,
                                                "",
                                                &self.git_summary.statuses,
                                                self.explorer_sf_mode,
                                                !self.explorer_sf_mode,
                                            );
                                        }
                                        let w = ui.available_width().max(60.0);
                                        let filter_resp = ui
                                            .add_sized(
                                                [w, 20.0],
                                                egui::TextEdit::singleline(&mut self.file_filter)
                                                    .hint_text("Filter files..."),
                                            )
                                            .on_hover_text("Smart filters: type:apex, type:lwc, type:flow, type:perm, git:changed");
                                        if filter_resp.changed() {
                                            self.explorer_tree = crate::workspace::build_explorer_tree_with_options(
                                                &self.files,
                                                &self.file_filter,
                                                &self.git_summary.statuses,
                                                self.explorer_sf_mode,
                                                !self.explorer_sf_mode,
                                            );
                                        }
                                    },
                                );
                                ui.add_space(4.0);
                            }

                            let mut clicked_file: Option<WorkspaceFile> = None;
                            let mut split_target: Option<WorkspaceFile> = None;
                            let mut copy_target: Option<String> = None;
                            let mut delete_target: Option<WorkspaceFile> = None;
                            let mut sf_file_action: Option<SfFileAction> = None;
                            let mut pin_to_ai_rel: Option<String> = None;
                            let sf_busy = self.busy_task.is_some();
                            let sf_is_prod = self.is_deploy_guarded(&self.selected_org);
                            let active_path = self.open_buffers.get(self.active_tab).map(|b| b.file.abs_path.clone());
                            let force_expand = !self.file_filter.trim().is_empty();

                            if self.explorer_tree.is_empty() && !self.file_filter.trim().is_empty() {
                                ui.add_space(16.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(RichText::new("No matching files").color(p.on_surface_variant).size(11.5));
                                    ui.add_space(4.0);
                                    if ui.small_button("Clear Filter (Esc)").clicked() {
                                        self.file_filter.clear();
                                        self.explorer_show_filter = false;
                                        self.explorer_tree = crate::workspace::build_explorer_tree_with_options(
                                            &self.files,
                                            "",
                                            &self.git_summary.statuses,
                                            self.explorer_sf_mode,
                                            !self.explorer_sf_mode,
                                        );
                                    }
                                });
                            } else {
                                egui::ScrollArea::vertical().id_salt("explorer_scroll").show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    Self::render_explorer_nodes(
                                        ui,
                                        &self.explorer_tree,
                                        0,
                                        &mut self.expanded_dirs,
                                        active_path.as_deref(),
                                        &self.git_summary.statuses,
                                        &self.apex_line_coverage,
                                        p,
                                        force_expand,
                                        self.explorer_show_internal,
                                        sf_busy,
                                        sf_is_prod,
                                        &mut clicked_file,
                                        &mut split_target,
                                        &mut copy_target,
                                        &mut delete_target,
                                        &mut sf_file_action,
                                        &mut pin_to_ai_rel,
                                    );
                                });
                            }

                            if let Some(rel) = pin_to_ai_rel {
                                crate::agent::context::toggle_context_mention(
                                    &mut self.agent_prompt,
                                    &format!("@file:{rel}"),
                                );
                                self.show_right_panel = true;
                                self.right_panel_tab = RightPanelTab::Chat;
                                self.toast(ToastKind::Info, "AI Context", format!("Toggled @file:{rel}"));
                            }

                            if let Some(action) = sf_file_action {
                                match action {
                                    SfFileAction::Validate(rel) => self.trigger_sf_deploy_file(rel, true),
                                    SfFileAction::Deploy(rel) => self.trigger_sf_deploy_file(rel, false),
                                    SfFileAction::Retrieve(rel) => self.trigger_sf_retrieve_file(rel),
                                }
                            }

                            if let Some(del) = delete_target
                                && fs::remove_file(&del.abs_path).is_ok() {
                                    self.logs.push(format!("[explorer] Deleted {}", del.rel_path));
                                    self.toast(ToastKind::Warning, "Deleted", del.name);
                                    self.files = scan_workspace_files(&self.workspace_root, 600);
                                    self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                                }
                            if let Some(rel) = copy_target {
                                ctx.copy_text(rel.clone());
                                self.toast(ToastKind::Success, "Copied", rel);
                            }
                            if let Some(sf) = split_target {
                                self.open_in_split(sf);
                            }
                            if let Some(f) = clicked_file {
                                self.open_file(f);
                            }
                        }
                        LeftTab::Search => {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.global_query)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Search across workspace..."),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.global_replace_query)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Replace with..."),
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(&mut self.global_regex, "Regex");
                                ui.checkbox(&mut self.global_case, "Case");
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Search")).clicked() {
                                    self.busy_task = Some("global search".to_string());
                                    spawn_project_search(
                                        self.tx.clone(),
                                        self.workspace_root.clone(),
                                        self.global_query.clone(),
                                        self.global_regex,
                                        self.global_case,
                                    );
                                }
                                if ui
                                    .add_enabled(self.busy_task.is_none() && !self.global_query.is_empty(), egui::Button::new("Replace All"))
                                    .on_hover_text("Replace all occurrences across .gitignore-respecting workspace files")
                                    .clicked()
                                {
                                    match replace_across_project(
                                        &self.workspace_root,
                                        &self.global_query,
                                        &self.global_replace_query,
                                        self.global_regex,
                                        self.global_case,
                                    ) {
                                        Ok((files_n, reps_n)) => {
                                            self.toast(
                                                ToastKind::Success,
                                                "Project Replace",
                                                format!("Replaced {reps_n} occurrence(s) in {files_n} file(s)"),
                                            );
                                            self.git_summary = load_git_summary(&self.workspace_root);
                                            self.busy_task = Some("global search".to_string());
                                            spawn_project_search(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                self.global_query.clone(),
                                                self.global_regex,
                                                self.global_case,
                                            );
                                        }
                                        Err(e) => self.toast(ToastKind::Error, "Replace Failed", e),
                                    }
                                }
                            });
                            ui.separator();
                            let results = self.global_results.clone();
                            ui.label(RichText::new(format!("{} result(s)", results.len())).color(p.on_surface_variant).size(11.0));
                            egui::ScrollArea::vertical().id_salt("search_scroll").show(ui, |ui| {
                                for m in results {
                                    let file_name = m.rel_path.rsplit('/').next().unwrap_or(&m.rel_path).to_string();
                                    let kind = SfFileKind::from_path(&m.abs_path);
                                    let label = format!("{file_name}:{}  {}", m.line, m.preview);
                                    egui::Frame::new()
                                        .fill(p.surface_container)
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(6, 4))
                                        .show(ui, |ui| {
                                            if ui.selectable_label(false, RichText::new(label).monospace().size(10.8)).on_hover_text(&m.rel_path).clicked() {
                                                self.open_file_at_line(
                                                    WorkspaceFile {
                                                        name: file_name,
                                                        rel_path: m.rel_path,
                                                        abs_path: m.abs_path,
                                                        kind,
                                                    },
                                                    m.line,
                                                );
                                            }
                                        });
                                    ui.add_space(2.0);
                                }
                            });
                        }
                        LeftTab::Git => {
                            if !self.git_summary.is_repo {
                                egui::Frame::new()
                                    .fill(p.surface_container)
                                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("No Git Repository").color(p.warning).strong().size(12.5));
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new("Initialize Git in this workspace to track changes, commit, and push to remotes.")
                                                .color(p.on_surface_variant)
                                                .size(11.0),
                                        );
                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("Default Branch:").size(11.0));
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.git_init_branch)
                                                    .desired_width(90.0)
                                                    .hint_text("main"),
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(".gitignore:").size(11.0));
                                            egui::ComboBox::from_id_salt("git_init_gi_combo")
                                                .selected_text(self.git_init_gitignore.label())
                                                .show_ui(ui, |ui| {
                                                    for preset in GitignorePreset::ALL {
                                                        ui.selectable_value(
                                                            &mut self.git_init_gitignore,
                                                            *preset,
                                                            preset.label(),
                                                        );
                                                    }
                                                });
                                        });
                                        ui.add_space(8.0);
                                        if ui
                                            .add_enabled(
                                                self.busy_task.is_none(),
                                                egui::Button::new(
                                                    RichText::new("Initialize Git Repository")
                                                        .color(p.on_primary)
                                                        .strong(),
                                                )
                                                .fill(p.primary),
                                            )
                                            .clicked()
                                        {
                                            self.busy_task = Some("git init".to_string());
                                            spawn_git_init(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                self.git_init_branch.clone(),
                                                self.git_init_gitignore,
                                            );
                                        }
                                        ui.add_space(4.0);
                                        if ui.button("Clone Existing Repository...").clicked() {
                                            self.open_clone_modal();
                                        }
                                    });
                                ui.add_space(8.0);
                            } else {
                            let identity_missing = self.git_summary.user_name.trim().is_empty()
                                || self.git_summary.user_email.trim().is_empty();
                            if identity_missing {
                                egui::Frame::new()
                                    .fill(p.surface_container)
                                    .stroke(Stroke::new(1.0_f32, p.warning))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new("Git Identity Needed for Commits").color(p.warning).strong().size(11.2));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.git_identity_name)
                                                .desired_width(f32::INFINITY)
                                                .hint_text("Your Name (user.name)"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.git_identity_email)
                                                .desired_width(f32::INFINITY)
                                                .hint_text("you@example.com (user.email)"),
                                        );
                                        ui.horizontal(|ui| {
                                            ui.checkbox(&mut self.git_identity_global, "Global");
                                            if ui
                                                .add_enabled(
                                                    self.busy_task.is_none()
                                                        && !self.git_identity_name.trim().is_empty()
                                                        && !self.git_identity_email.trim().is_empty(),
                                                    egui::Button::new("Save Identity").small(),
                                                )
                                                .clicked()
                                            {
                                                self.busy_task = Some("git config identity".to_string());
                                                spawn_git_set_identity(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    self.git_identity_name.clone(),
                                                    self.git_identity_email.clone(),
                                                    self.git_identity_global,
                                                );
                                            }
                                        });
                                    });
                                ui.add_space(4.0);
                            }

                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Branch:").color(p.on_surface_variant).size(11.5));
                                let mut target_branch = self.git_summary.branch.clone();
                                egui::ComboBox::from_id_salt("git_branch_select")
                                    .selected_text(&self.git_summary.branch)
                                    .show_ui(ui, |ui| {
                                        for br in &self.git_summary.branches {
                                            ui.selectable_value(&mut target_branch, br.clone(), br);
                                        }
                                    });
                                if target_branch != self.git_summary.branch && self.busy_task.is_none() {
                                    self.busy_task = Some(format!("git checkout {target_branch}"));
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["checkout".into(), target_branch]);
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.add(egui::TextEdit::singleline(&mut self.new_branch_name).desired_width(135.0).hint_text("New branch..."));
                                if ui
                                    .add_enabled(self.busy_task.is_none() && !self.new_branch_name.trim().is_empty(), egui::Button::new("Create"))
                                    .clicked()
                                {
                                    let br = self.new_branch_name.trim().to_string();
                                    self.new_branch_name.clear();
                                    self.busy_task = Some(format!("git checkout -b {br}"));
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["checkout".into(), "-b".into(), br]);
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Fetch")).clicked() {
                                    self.busy_task = Some("git fetch".to_string());
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["fetch".into(), "--all".into(), "--prune".into()]);
                                }
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Pull")).clicked() {
                                    self.busy_task = Some("git pull".to_string());
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["pull".into()]);
                                }
                                let push_label = if !self.git_summary.has_upstream && !self.git_summary.remotes.is_empty() {
                                    "Publish"
                                } else {
                                    "Push"
                                };
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new(push_label)).clicked() {
                                    if !self.git_summary.has_upstream {
                                        if let Some(first_remote) = self.git_summary.remotes.first().and_then(|r| r.split_whitespace().next()) {
                                            let br = self.git_summary.branch.clone();
                                            self.busy_task = Some(format!("git push -u {first_remote} {br}"));
                                            spawn_git_command(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                vec!["push".into(), "-u".into(), first_remote.to_string(), br],
                                            );
                                        } else {
                                            self.toast(ToastKind::Warning, "Git Push", "Add a remote (e.g. origin) in Remotes below first.");
                                        }
                                    } else {
                                        self.busy_task = Some("git push".to_string());
                                        spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["push".into()]);
                                    }
                                }
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Stage All")).clicked() {
                                    self.busy_task = Some("git add -A".to_string());
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["add".into(), "-A".into()]);
                                }
                            });
                            ui.add_space(6.0);
                            ui.add(
                                egui::TextEdit::multiline(&mut self.commit_message)
                                    .desired_rows(2)
                                    .desired_width(f32::INFINITY)
                                    .hint_text("Commit message..."),
                            );
                            ui.add_space(4.0);
                            let can_commit = self.busy_task.is_none() && !self.commit_message.trim().is_empty();
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        can_commit,
                                        egui::Button::new(RichText::new("Commit Staged").color(p.on_primary).strong()).fill(p.primary_container),
                                    )
                                    .clicked()
                                {
                                    let msg = self.commit_message.trim().to_string();
                                    self.commit_message.clear();
                                    self.busy_task = Some("git commit".to_string());
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["commit".into(), "-m".into(), msg]);
                                }
                                if ui
                                    .small_button("AI Commit Msg")
                                    .on_hover_text("Generate Conventional Commit message from staged files")
                                    .clicked()
                                {
                                    let staged: Vec<String> = self
                                        .git_summary
                                        .changes
                                        .iter()
                                        .filter(|c| c.staged)
                                        .map(|c| c.path.clone())
                                        .collect();
                                    self.commit_message = crate::git_cockpit::suggest_conventional_commit(
                                        &staged,
                                        &self.git_summary.branch,
                                    );
                                }
                                if ui
                                    .small_button("Open Git Cockpit")
                                    .on_hover_text("Open GPU Commit Graph, Branch Delta Deploy, Worktrees & Reflog")
                                    .clicked()
                                {
                                    self.show_git_cockpit = true;
                                    self.refresh_git_cockpit();
                                }
                            });
                            ui.separator();

                            let changes = self.git_summary.changes.clone();
                            let staged_changes: Vec<_> = changes.iter().filter(|c| c.staged).cloned().collect();
                            let unstaged_changes: Vec<_> = changes.iter().filter(|c| !c.staged).cloned().collect();

                            egui::ScrollArea::vertical().id_salt("git_scroll").show(ui, |ui| {
                                egui::CollapsingHeader::new(
                                    RichText::new(format!("Staged Changes ({})", staged_changes.len())).color(p.success).strong().size(11.0),
                                )
                                .default_open(!staged_changes.is_empty())
                                .show(ui, |ui| {
                                    if staged_changes.is_empty() {
                                        ui.weak("No staged changes.");
                                    }
                                    for ch in &staged_changes {
                                        ui.horizontal(|ui| {
                                            ui.monospace(RichText::new(ch.status.to_string()).color(p.success).strong().size(11.0));
                                            let short = ch.path.rsplit('/').next().unwrap_or(&ch.path);
                                            if ui.selectable_label(false, RichText::new(short).monospace().size(11.2)).on_hover_text(&ch.path).clicked()
                                                && self.busy_task.is_none()
                                            {
                                                self.active_diff_staged = true;
                                                self.active_blame = None;
                                                self.busy_task = Some("git diff".to_string());
                                                spawn_git_diff(self.tx.clone(), self.workspace_root.clone(), ch.path.clone(), true);
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                if ui.small_button("−").on_hover_text("Unstage").clicked() && self.busy_task.is_none() {
                                                    self.busy_task = Some("git unstage".to_string());
                                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["reset".into(), "HEAD".into(), "--".into(), ch.path.clone()]);
                                                }
                                            });
                                        });
                                    }
                                });

                                egui::CollapsingHeader::new(
                                    RichText::new(format!("Changes ({})", unstaged_changes.len())).color(p.warning).strong().size(11.0),
                                )
                                .default_open(true)
                                .show(ui, |ui| {
                                    if unstaged_changes.is_empty() {
                                        ui.weak("Working tree clean.");
                                    }
                                    for ch in &unstaged_changes {
                                        ui.horizontal(|ui| {
                                            let badge_col = if ch.status == 'A' { p.success } else if ch.status == 'D' { p.error } else { p.warning };
                                            ui.monospace(RichText::new(ch.status.to_string()).color(badge_col).strong().size(11.0));
                                            let short = ch.path.rsplit('/').next().unwrap_or(&ch.path);
                                            if ui.selectable_label(false, RichText::new(short).monospace().size(11.2)).on_hover_text(&ch.path).clicked()
                                                && self.busy_task.is_none()
                                            {
                                                self.active_diff_staged = false;
                                                self.active_blame = None;
                                                self.busy_task = Some("git diff".to_string());
                                                spawn_git_diff(self.tx.clone(), self.workspace_root.clone(), ch.path.clone(), false);
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                if ui.small_button("×").on_hover_text("Discard changes").clicked() && self.busy_task.is_none() {
                                                    self.busy_task = Some("git discard".to_string());
                                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["checkout".into(), "--".into(), ch.path.clone()]);
                                                }
                                                if ui.small_button("+").on_hover_text("Stage").clicked() && self.busy_task.is_none() {
                                                    self.busy_task = Some("git stage".to_string());
                                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["add".into(), "--".into(), ch.path.clone()]);
                                                }
                                            });
                                        });
                                    }
                                });

                                egui::CollapsingHeader::new(
                                    RichText::new(format!("Remotes ({})", self.git_summary.remotes.len())).color(p.on_surface_variant).strong().size(10.8),
                                )
                                .default_open(self.git_summary.remotes.is_empty())
                                .show(ui, |ui| {
                                    if self.git_summary.remotes.is_empty() {
                                        ui.weak("No remotes configured.");
                                    }
                                    for r in &self.git_summary.remotes.clone() {
                                        let r_name = r.split_whitespace().next().unwrap_or("").to_string();
                                        ui.horizontal(|ui| {
                                            ui.monospace(RichText::new(r).color(p.on_surface_variant).size(10.0));
                                            if !r_name.is_empty()
                                                && ui.small_button("×").on_hover_text("Remove remote").clicked()
                                                && self.busy_task.is_none()
                                            {
                                                self.busy_task = Some(format!("git remote remove {r_name}"));
                                                spawn_git_command(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    vec!["remote".into(), "remove".into(), r_name],
                                                );
                                            }
                                        });
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.git_remote_name)
                                                .desired_width(54.0)
                                                .hint_text("origin"),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.git_remote_url)
                                                .desired_width(130.0)
                                                .hint_text("https://github.com/...git"),
                                        );
                                    });
                                    if ui
                                        .add_enabled(
                                            self.busy_task.is_none()
                                                && !self.git_remote_name.trim().is_empty()
                                                && !self.git_remote_url.trim().is_empty(),
                                            egui::Button::new("Add Remote").small(),
                                        )
                                        .clicked()
                                    {
                                        let name = self.git_remote_name.trim().to_string();
                                        let url = self.git_remote_url.trim().to_string();
                                        self.git_remote_url.clear();
                                        self.busy_task = Some(format!("git remote add {name}"));
                                        spawn_git_command(
                                            self.tx.clone(),
                                            self.workspace_root.clone(),
                                            vec!["remote".into(), "add".into(), name, url],
                                        );
                                    }
                                });

                                egui::CollapsingHeader::new(
                                    RichText::new("Git Setup & Identity").color(p.on_surface_variant).strong().size(10.8),
                                )
                                .default_open(false)
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "Active: {} <{}>",
                                            if self.git_summary.user_name.is_empty() { "<unset>" } else { &self.git_summary.user_name },
                                            if self.git_summary.user_email.is_empty() { "<unset>" } else { &self.git_summary.user_email }
                                        ))
                                        .color(p.on_surface_variant)
                                        .size(10.2),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.git_identity_name)
                                            .desired_width(f32::INFINITY)
                                            .hint_text("user.name"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.git_identity_email)
                                            .desired_width(f32::INFINITY)
                                            .hint_text("user.email"),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut self.git_identity_global, "Global");
                                        if ui
                                            .add_enabled(
                                                self.busy_task.is_none()
                                                    && (!self.git_identity_name.trim().is_empty()
                                                        || !self.git_identity_email.trim().is_empty()),
                                                egui::Button::new("Save").small(),
                                            )
                                            .clicked()
                                        {
                                            self.busy_task = Some("git config identity".to_string());
                                            spawn_git_set_identity(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                self.git_identity_name.clone(),
                                                self.git_identity_email.clone(),
                                                self.git_identity_global,
                                            );
                                        }
                                        if !self.workspace_root.join(".gitignore").exists()
                                            && ui.small_button("Create .gitignore").clicked()
                                        {
                                            match crate::project_templates::write_gitignore_if_missing(
                                                &self.workspace_root,
                                                GitignorePreset::Auto,
                                            ) {
                                                Ok(true) => {
                                                    self.toast(ToastKind::Success, "Git", "Created .gitignore");
                                                    let _ = self.tx.send(BridgeEvent::FilesChanged);
                                                }
                                                Ok(false) => {}
                                                Err(e) => self.toast(ToastKind::Error, "Git", e),
                                            }
                                        }
                                    });
                                });

                                egui::CollapsingHeader::new(
                                    RichText::new(format!("Stashes ({})", self.git_summary.stashes.len())).color(p.on_surface_variant).strong().size(10.8),
                                )
                                .default_open(false)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Stash Push").small()).clicked() {
                                            self.busy_task = Some("git stash push".to_string());
                                            spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["stash".into(), "push".into()]);
                                        }
                                        if ui.add_enabled(self.busy_task.is_none() && !self.git_summary.stashes.is_empty(), egui::Button::new("Pop").small()).clicked() {
                                            self.busy_task = Some("git stash pop".to_string());
                                            spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["stash".into(), "pop".into()]);
                                        }
                                        if ui.add_enabled(self.busy_task.is_none() && !self.git_summary.stashes.is_empty(), egui::Button::new("Drop").small()).clicked() {
                                            self.busy_task = Some("git stash drop".to_string());
                                            spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["stash".into(), "drop".into()]);
                                        }
                                    });
                                    for s in &self.git_summary.stashes {
                                        ui.monospace(RichText::new(s).color(p.on_surface_variant).size(10.0));
                                    }
                                });

                                egui::CollapsingHeader::new(
                                    RichText::new(format!("Commit History ({})", self.git_summary.commits.len())).color(p.primary).strong().size(10.8),
                                )
                                .default_open(true)
                                .show(ui, |ui| {
                                    for c in self.git_summary.commits.iter().take(12) {
                                        ui.horizontal(|ui| {
                                            ui.monospace(RichText::new(&c.hash).color(p.accent_cyan).size(10.2));
                                            ui.add(egui::Label::new(RichText::new(&c.message).color(p.on_surface).size(10.8)).truncate());
                                        });
                                        ui.add(egui::Label::new(RichText::new(format!("  {} · {}", c.author, c.when)).color(p.on_surface_variant).monospace().size(9.6)).truncate());
                                    }
                                });
                            });
                            }
                        }
                        LeftTab::Salesforce => {
                            let mut open_sf_file: Option<WorkspaceFile> = None;
                            let mut reopen_deploy: Option<crate::deploy_workflow::DeploymentRecord> = None;
                            egui::ScrollArea::vertical().id_salt("sf_sidebar_scroll").show(ui, |ui| {
                                // 0. Quick Actions (matching quickActionsProvider.ts)
                                egui::CollapsingHeader::new(RichText::new("⚡ Quick Actions").color(p.primary).strong().size(11.5))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        let quick_actions: [(&str, &str, &str); 14] = [
                                            ("⚡ Open Anonymous Apex", "Ctrl+Alt+N", "anon_apex"),
                                            ("🔍 Open SOQL Scratchpad", "Ctrl+Alt+Q", "soql"),
                                            ("🌐 REST API Explorer", "Ctrl+Alt+E", "rest"),
                                            ("📡 Platform Events Explorer", "Ctrl+Alt+B", "events"),
                                            ("👁 LWC Live Preview", "Preview", "lwc"),
                                            ("🎨 Prettier Apex Setup", "Formatter", "prettier"),
                                            ("⌨ Salesforce CLI Commands", "Ctrl+Alt+C", "cli"),
                                            ("🚀 Deploy List of Components", "Deploy List", "deploy_list"),
                                            ("⬇ Retrieve Org Metadata", "Retrieve", "retrieve_meta"),
                                            ("🔴 Debug Session & TraceFlags", "Ctrl+Alt+D", "debug_center"),
                                            ("📜 Search Debug Logs", "Ctrl+Alt+H", "debug_logs"),
                                            ("🛡 Permission Set & Profile Builder", "Permissions", "perm_builder"),
                                            ("📋 Open Org Browser", "Manage Orgs", "org_browser"),
                                            ("🔄 Refresh SObject Definitions", "Ctrl+Alt+R", "refresh_sobj"),
                                        ];
                                        for (lbl, hint, act_id) in quick_actions {
                                            ui.horizontal(|ui| {
                                                if ui.selectable_label(false, RichText::new(lbl).color(p.on_surface).size(10.8)).clicked() {
                                                    match act_id {
                                                        "anon_apex" => self.open_scratchpad("anon_scratch", "apex", "// @targetOrg: \nSystem.debug('Hello from Bille\\'s IDE');\n"),
                                                        "soql" => self.open_scratchpad("soql_scratch", "soql", "SELECT Id, Name FROM Account LIMIT 10\n"),
                                                        "rest" => { self.left_tab = LeftTab::SfDevTools; self.sf_devtool_tab = SfDevToolTab::RestExplorer; }
                                                        "events" => { self.left_tab = LeftTab::SfDevTools; self.sf_devtool_tab = SfDevToolTab::PlatformEvents; }
                                                        "lwc" | "prettier" => { self.left_tab = LeftTab::SfDevTools; self.sf_devtool_tab = SfDevToolTab::PrettierHub; }
                                                        "cli" => { self.show_cli_launcher = true; }
                                                        "deploy_list" => {
                                                            self.left_tab = LeftTab::SfDevTools;
                                                            self.sf_devtool_tab = SfDevToolTab::DeployList;
                                                            self.refresh_deploy_list();
                                                        }
                                                        "retrieve_meta" => { self.left_tab = LeftTab::SfDevTools; self.sf_devtool_tab = SfDevToolTab::RetrieveMetadata; }
                                                        "debug_center" => { self.left_tab = LeftTab::SfDevTools; self.sf_devtool_tab = SfDevToolTab::DebugCenter; }
                                                        "debug_logs" => if self.busy_task.is_none() {
                                                            self.busy_task = Some("Fetch Debug Logs".to_string());
                                                            spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                                                        }
                                                        "perm_builder" => { self.left_tab = LeftTab::SfDevTools; self.sf_devtool_tab = SfDevToolTab::PermBuilder; }
                                                        "org_browser" => { self.show_org_manager = true; }
                                                        "refresh_sobj" if self.busy_task.is_none() => {
                                                            self.busy_task = Some("Refresh SObject index".to_string());
                                                            crate::harness_bridge::spawn_sf_refresh_sobjects(self.tx.clone(), self.selected_org.clone());
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                    ui.monospace(RichText::new(hint).color(p.outline).size(9.5));
                                                });
                                            });
                                        }
                                    });

                                // 1. Salesforce Orgs (matching orgListWebviewProvider.ts)
                                egui::CollapsingHeader::new(RichText::new("☁ Salesforce Orgs").color(p.accent_cyan).strong().size(11.5))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.add(
                                                egui::TextEdit::singleline(&mut self.org_sidebar_search)
                                                    .hint_text("Filter orgs...")
                                                    .desired_width(115.0),
                                            );
                                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("🔄").small()).on_hover_text("Refresh Orgs").clicked() {
                                                self.busy_task = Some("sf org list".to_string());
                                                spawn_sf_org_list(self.tx.clone());
                                            }
                                            if ui.small_button("Browser").on_hover_text("Open Salesforce Org Browser").clicked() {
                                                self.show_org_manager = true;
                                            }
                                        });
                                        if self.orgs.is_empty() {
                                            ui.weak("No orgs loaded yet. Click 🔄.");
                                        } else {
                                            let q = self.org_sidebar_search.to_lowercase();
                                            for (grp_label, matcher) in [
                                                ("Production & Dev", true),
                                                ("Sandboxes & Scratch", false),
                                            ] {
                                                let matching: Vec<_> = self
                                                    .orgs
                                                    .iter()
                                                    .filter(|o| is_production_org(o.display_name(), &self.orgs) == matcher)
                                                    .filter(|o| q.is_empty() || o.display_name().to_lowercase().contains(&q) || o.username.to_lowercase().contains(&q))
                                                    .cloned()
                                                    .collect();
                                                if !matching.is_empty() {
                                                    ui.label(RichText::new(format!("{grp_label} ({})", matching.len())).color(if matcher { p.warning } else { p.on_surface_variant }).strong().size(10.0));
                                                    for org in matching {
                                                        let name = org.display_name().to_string();
                                                        let is_sel = self.selected_org == name;
                                                        let is_prot = self.is_org_write_protected(&name);
                                                        let stripe_col = if is_sel { p.success } else if matcher { p.primary } else { p.warning };
                                                        egui::Frame::new()
                                                            .fill(if is_sel { p.surface_high } else { p.surface_low })
                                                            .stroke(Stroke::new(1.0_f32, if is_sel { p.success } else { p.outline_variant }))
                                                            .corner_radius(CornerRadius::same(4))
                                                            .inner_margin(Margin::symmetric(6, 4))
                                                            .show(ui, |ui| {
                                                                ui.horizontal(|ui| {
                                                                    let (sr, _) = ui.allocate_exact_size(egui::vec2(3.0, 20.0), egui::Sense::hover());
                                                                    ui.painter().rect_filled(sr, 1.5, stripe_col);
                                                                    if ui.selectable_label(is_sel, RichText::new(&name).color(p.on_surface).strong().size(10.8)).on_hover_text(&org.username).clicked() {
                                                                        self.set_selected_org(name.clone());
                                                                    }
                                                                    if is_prot {
                                                                        ui.label(RichText::new("🛡").size(10.0)).on_hover_text("Write Protection Enabled");
                                                                    }
                                                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                                                        if ui.small_button("🌐").on_hover_text("Open Org in Browser").clicked() {
                                                                            crate::harness_bridge::spawn_sf_org_open(self.tx.clone(), self.workspace_root.clone(), name.clone(), None);
                                                                        }
                                                                        if ui.small_button("⚙").on_hover_text("Open Setup").clicked() {
                                                                            crate::harness_bridge::spawn_sf_org_open(self.tx.clone(), self.workspace_root.clone(), name.clone(), Some("/lightning/setup/SetupOneHome/home".to_string()));
                                                                        }
                                                                        if !is_sel && ui.small_button("★").on_hover_text("Set Target Org").clicked() {
                                                                            self.set_selected_org(name.clone());
                                                                            crate::harness_bridge::spawn_sf_set_default_org(self.tx.clone(), self.workspace_root.clone(), name.clone());
                                                                        }
                                                                    });
                                                                });
                                                            });
                                                        ui.add_space(2.0);
                                                    }
                                                }
                                            }
                                        }
                                    });

                                // 2. Metadata
                                let grouped = classify_salesforce_metadata(&self.files);
                                egui::CollapsingHeader::new(RichText::new("Metadata").color(p.primary).strong().size(11.5))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        for (cat, items) in grouped {
                                            egui::CollapsingHeader::new(
                                                RichText::new(format!("{} ({})", cat.label(), items.len())).size(10.8),
                                            )
                                            .default_open(false)
                                            .show(ui, |ui| {
                                                if items.is_empty() {
                                                    ui.weak("None found.");
                                                }
                                                for f in items.iter().take(40) {
                                                    if ui.selectable_label(false, RichText::new(&f.name).monospace().size(10.8)).on_hover_text(&f.rel_path).clicked() {
                                                        open_sf_file = Some(f.clone());
                                                    }
                                                }
                                            });
                                        }
                                    });

                                // 3. Development
                                egui::CollapsingHeader::new(RichText::new("Development").color(p.secondary).strong().size(11.5))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Apex Tests").small()).clicked() {
                                                self.busy_task = Some("sf apex run test".to_string());
                                                spawn_sf_apex_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                                            }
                                            if ui.small_button("Test Explorer").clicked() {
                                                self.bottom_tab = BottomTab::Tests;
                                                self.show_terminal = true;
                                            }
                                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Debug Logs").small()).clicked() {
                                                self.busy_task = Some("sf apex list log".to_string());
                                                spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                                            }
                                            if ui.small_button("SF DevTools").clicked() {
                                                self.left_tab = LeftTab::SfDevTools;
                                            }
                                        });
                                        if !self.sf_debug_logs.is_empty() {
                                            ui.add_space(4.0);
                                            for log in self.sf_debug_logs.iter().take(6) {
                                                let tip = format!("{} · {} · {} bytes", log.id, log.start_time, log.log_length);
                                                ui.monospace(
                                                    RichText::new(format!("{} · {} ({}ms)", log.operation, log.status, log.duration_ms))
                                                        .color(p.on_surface_variant)
                                                        .size(9.8),
                                                )
                                                .on_hover_text(tip);
                                            }
                                        }
                                    });

                                // 4. Deployment
                                egui::CollapsingHeader::new(RichText::new("Deployment").color(p.accent_cyan).strong().size(11.5))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        let changed_sf = self.git_summary.changes.iter().filter(|c| c.path.contains("force-app") || c.path.ends_with(".cls") || c.path.ends_with(".xml")).count();
                                        ui.monospace(RichText::new(format!("Changed SF files: {changed_sf}")).color(p.on_surface_variant).size(10.5));
                                        if ui
                                            .add(egui::Button::new(RichText::new("Open Deployment Wizard (4-Step)").color(p.on_primary_container).strong()).fill(p.primary_container))
                                            .clicked()
                                        {
                                            self.deploy_workflow.open = true;
                                        }
                                        if !self.persisted_state.deployment_history.is_empty() {
                                            ui.add_space(4.0);
                                            ui.label(RichText::new("History").color(p.on_surface_variant).strong().size(10.2));
                                            for rec in self.persisted_state.deployment_history.iter().take(6) {
                                                let col = if rec.succeeded { p.success } else { p.error };
                                                let lbl = format!("{} {} ({})", if rec.succeeded { "✓" } else { "✕" }, rec.target_org, rec.timestamp_label);
                                                if ui.selectable_label(false, RichText::new(lbl).color(col).monospace().size(10.5)).clicked() {
                                                    reopen_deploy = Some(rec.clone());
                                                }
                                            }
                                        }
                                    });
                            });
                            if let Some(f) = open_sf_file {
                                self.open_file(f);
                            }
                            if let Some(rec) = reopen_deploy {
                                self.deploy_workflow.active_result = Some(rec);
                                self.deploy_workflow.step = DeployStep::Result;
                                self.deploy_workflow.open = true;
                            }
                        }
                        LeftTab::SfDevTools => {}
                        LeftTab::Outline => {
                            let mut jump_target: Option<(usize, usize)> = None;
                            ui.label(RichText::new("ACTIVE FILE SYMBOLS").color(p.on_surface_variant).strong().size(10.5));
                            egui::ScrollArea::vertical().id_salt("outline_syms_scroll").max_height(260.0).show(ui, |ui| {
                                if let Some(buf) = self.open_buffers.get(self.active_tab) {
                                    if buf.symbols.is_empty() {
                                        ui.weak("No symbols extracted for this file.");
                                    }
                                    for sym in &buf.symbols {
                                        let kind_col = match sym.kind {
                                            "class" | "struct" | "trait" | "enum" => p.accent_cyan,
                                            "method" | "fn" => p.primary,
                                            "flow" => p.accent_purple,
                                            "heading" => p.secondary,
                                            _ => p.on_surface_variant,
                                        };
                                        ui.horizontal(|ui| {
                                            ui.monospace(RichText::new(format!("{:<7}", sym.kind)).color(kind_col).size(10.0));
                                            if ui
                                                .selectable_label(false, RichText::new(format!("L{} {}", sym.line, sym.label)).monospace().size(11.0))
                                                .clicked()
                                            {
                                                jump_target = Some((self.active_tab, sym.line));
                                            }
                                        });
                                    }
                                } else {
                                    ui.weak("Open a file to inspect symbols.");
                                }
                            });

                            ui.separator();
                            if let Some(buf) = self.open_buffers.get(self.active_tab) {
                                let related = self.code_index.related_files(&buf.file.rel_path);
                                if !related.is_empty() {
                                    ui.label(
                                        RichText::new("RELATED / DEPENDENCIES")
                                            .color(p.secondary)
                                            .strong()
                                            .size(10.5),
                                    );
                                    for rel in related.iter().take(8) {
                                        if ui
                                            .selectable_label(false, RichText::new(rel).monospace().size(10.5))
                                            .clicked()
                                            && let Some(f) = self.files.iter().find(|f| &f.rel_path == rel).cloned() {
                                                self.open_file(f);
                                            }
                                    }
                                    ui.separator();
                                }
                            }
                            ui.label(RichText::new("WORKSPACE BOOKMARKS").color(p.accent_cyan).strong().size(10.5));
                            egui::ScrollArea::vertical().id_salt("outline_bm_scroll").show(ui, |ui| {
                                let mut any_bm = false;
                                for (b_idx, buf) in self.open_buffers.iter().enumerate() {
                                    let mut bms: Vec<usize> = buf.buf.bookmarks.iter().copied().collect();
                                    bms.sort();
                                    for ln in bms {
                                        any_bm = true;
                                        let preview = buf.buf.text_cache.lines().nth(ln.saturating_sub(1)).unwrap_or("").trim();
                                        let label = format!("◆ {}:{}  {}", buf.file.name, ln, preview.chars().take(26).collect::<String>());
                                        if ui.selectable_label(false, RichText::new(label).monospace().color(p.accent_cyan).size(10.8)).clicked() {
                                            jump_target = Some((b_idx, ln));
                                        }
                                    }
                                }
                                if !any_bm {
                                    ui.weak("No bookmarks yet (press F2 or click a line number).");
                                }
                            });
                            if let Some((b_idx, ln)) = jump_target {
                                self.active_diff = None;
                                self.active_tab = b_idx;
                                self.pending_goto_line = Some(ln);
                            }
                        }
                    }
                    });
                });
        }

        let t_left = t_left_start.elapsed().as_secs_f32() * 1000.0;
        let t_right_start = std::time::Instant::now();

        // Right Drawer: Precision Futurism Bille's AI Studio
        if !self.zen_mode && self.show_right_panel {
            let context_budget = self.cached_context_budget();
            let diags_count = self.total_problem_count();
            let git_changes_count = self.git_summary.changes.len();
            let active_symbols: Vec<CodeSymbol> = self
                .open_buffers
                .get(self.active_tab)
                .map(|b| b.symbols.clone())
                .unwrap_or_default();
            let mut ai_actions = Default::default();
            let pending_gate_title = self
                .active_harness_gate
                .as_ref()
                .map(|g| g.req.title.clone());
            egui::SidePanel::right("agent_sidebar_v2")
                .resizable(true)
                .default_width(340.0)
                .min_width(280.0)
                .max_width(480.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(p.surface_low)
                        .outer_margin(Margin::same(0))
                        .inner_margin(Margin::same(0))
                        .corner_radius(CornerRadius::ZERO)
                        .stroke(Stroke::NONE),
                )
                .show(ctx, |ui| {
                    let panel_r = ui.max_rect();
                    ui.painter().line_segment(
                        [egui::pos2(panel_r.left(), panel_r.top()), egui::pos2(panel_r.left(), panel_r.bottom())],
                        Stroke::new(1.0_f32, divider),
                    );
                    // Top RightPanel crisp underline tabs: Chat | Workspace | Timeline | Memory
                    let tab_strip_resp = egui::Frame::new()
                        .fill(p.surface_low)
                        .inner_margin(Margin::symmetric(12, 6))
                        .stroke(Stroke::NONE)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 14.0;
                                let sess = self.agent_sessions.active();
                                let pkg_str = sess.harness_packages.len().to_string();
                                let pkg_badge = if sess.harness_packages.is_empty() {
                                    None
                                } else {
                                    Some((pkg_str.as_str(), p.secondary, Color32::from_rgba_unmultiplied(p.secondary.r(), p.secondary.g(), p.secondary.b(), 32)))
                                };
                                let tl_str = sess.timeline_entries.len().to_string();
                                let tl_badge = if sess.timeline_entries.is_empty() {
                                    None
                                } else {
                                    Some((tl_str.as_str(), p.on_surface_variant, p.surface_high))
                                };
                                if render_underline_tab(ui, "Chat", None, self.right_panel_tab == RightPanelTab::Chat, p).clicked() {
                                    self.right_panel_tab = RightPanelTab::Chat;
                                }
                                if render_underline_tab(ui, "Workspace", pkg_badge, self.right_panel_tab == RightPanelTab::Workspace, p).clicked() {
                                    self.right_panel_tab = RightPanelTab::Workspace;
                                }
                                if render_underline_tab(ui, "Timeline", tl_badge, self.right_panel_tab == RightPanelTab::Timeline, p).clicked() {
                                    self.right_panel_tab = RightPanelTab::Timeline;
                                }
                                if render_underline_tab(ui, "Memory", None, self.right_panel_tab == RightPanelTab::Memory, p).clicked() {
                                    self.right_panel_tab = RightPanelTab::Memory;
                                }
                            });
                        })
                        .response;
                    ui.painter().line_segment(
                        [tab_strip_resp.rect.left_bottom(), tab_strip_resp.rect.right_bottom()],
                        Stroke::new(1.0_f32, divider),
                    );

                    match self.right_panel_tab {
                        RightPanelTab::Chat => {
                            ai_actions = render_ai_panel(
                                ui,
                                AiPanelViewState {
                                    p,
                                    divider,
                                    store: &mut self.agent_sessions,
                                    prompt: &mut self.agent_prompt,
                                    attach_active_file: &mut self.agent_attach_active_file,
                                    attach_diagnostics: &mut self.agent_attach_diagnostics,
                                    attach_git_diff: &mut self.agent_attach_git_diff,
                                    attach_org: &mut self.agent_attach_org,
                                    pinned_sobjects: &mut self.agent_pinned_sobjects,
                                    schema_cache: &self.schema_cache,
                                    diags_count,
                                    git_changes_count,
                                    selected_org: &self.selected_org,
                                    budget: &context_budget,
                                    busy: self.busy_task.is_some(),
                                    paused: self.ai_agent_paused,
                                    routing_config: self.routing_config.as_ref(),
                                    selected_profile: &mut self.selected_profile,
                                    files: &self.files,
                                    active_symbols: &active_symbols,
                                    ai_config: &mut self.ai_config,
                                    ai_require_approval: &mut self.ai_require_approval,
                                    selected_flow: &mut self.selected_flow,
                                    harness_role: &mut self.harness_role,
                                    harness_resume_spec: &mut self.harness_resume_spec,
                                    harness_skip_tests: &mut self.harness_skip_tests,
                                    harness_specs: &self.harness_specs,
                                    pending_harness_gate_title: pending_gate_title.as_deref(),
                                    renaming_thread: &mut self.agent_renaming_thread,
                                    rename_draft: &mut self.agent_rename_draft,
                                    file_picker_open: &mut self.agent_file_picker_open,
                                    file_picker_query: &mut self.agent_file_picker_query,
                                },
                            );
                        }
                        RightPanelTab::Workspace => {
                            let ws_actions = render_agent_workspace(
                                ui,
                                p,
                                divider,
                                self.agent_sessions.active(),
                                self.busy_task.is_some(),
                                pending_gate_title.as_deref(),
                                &self.harness_checkpoints,
                            );
                            if ws_actions.stop_run {
                                ai_actions.stop_agent = true;
                            }
                            if ws_actions.focus_gate {
                                ai_actions.focus_harness_gate = true;
                            }
                            if ws_actions.refresh_checkpoints {
                                self.harness_checkpoints =
                                    list_harness_checkpoints_local(&self.workspace_root);
                            }
                            if let Some((spec_id, cp_id)) = ws_actions.resume_checkpoint {
                                self.agent_sessions.active_mut().mode = AgentMode::Harness;
                                self.harness_resume_spec = spec_id;
                                self.harness_resume_from = cp_id;
                                self.right_panel_tab = RightPanelTab::Chat;
                                ai_actions.dispatch = true;
                            }
                        }
                        RightPanelTab::Timeline => {
                            let tl_actions = render_agent_timeline(
                                ui,
                                p,
                                divider,
                                self.agent_sessions.active(),
                                &mut self.timeline_filter,
                                &mut self.timeline_kind_filter,
                            );
                            if tl_actions.clear_timeline {
                                self.agent_sessions.active_mut().timeline_entries.clear();
                            }
                            if tl_actions.export_timeline_json
                                && let Ok(json) = serde_json::to_string_pretty(
                                    &self.agent_sessions.active().timeline_entries,
                                ) {
                                    ctx.copy_text(json);
                                    self.toast(
                                        ToastKind::Success,
                                        "Timeline Exported",
                                        "Timeline JSON copied to clipboard.".to_string(),
                                    );
                                }
                        }
                        RightPanelTab::Memory => {
                            let mem_changed = render_memory_inspector(
                                ui,
                                p,
                                divider,
                                &mut self.agent_memory,
                                &mut self.memory_draft_layer,
                                &mut self.memory_draft_title,
                                &mut self.memory_draft_content,
                                &mut self.memory_filter,
                            );
                            if mem_changed {
                                self.agent_memory.save_for_workspace(&self.workspace_root);
                            }
                        }
                    }
                });

            if ai_actions.dispatch {
                self.dispatch_agent();
            }
            if ai_actions.open_diff_review {
                self.agent_diff_review_open = true;
                self.agent_diff_review_idx = 0;
            }
            if ai_actions.stop_agent {
                self.pending_queued_dispatch_session = None;
                if let Some(h) = &self.active_agent_handle {
                    h.cancel();
                }
                self.busy_task = None;
                self.toast(ToastKind::Info, "Agent Chat", "Stopped active agent turn");
            }
            if let Some(q) = ai_actions.queue_prompt {
                self.agent_sessions.active_mut().enqueue_prompt(q);
            }
            if let Some(idx) = ai_actions.remove_queued_idx {
                self.agent_sessions.active_mut().remove_queued_prompt(idx);
            }
            if let Some(idx) = ai_actions.edit_queued_idx
                && let Some(q) = self.agent_sessions.active_mut().remove_queued_prompt(idx)
            {
                self.agent_prompt = q;
            }
            if let Some(idx) = ai_actions.promote_queued_idx {
                self.agent_sessions.active_mut().promote_queued_prompt(idx);
            }
            if ai_actions.clear_queued {
                self.agent_sessions.active_mut().clear_queued_prompts();
            }
            if ai_actions.run_next_queued
                && self.busy_task.is_none()
                && let Some(next_prompt) = self.agent_sessions.active_mut().dequeue_next_prompt()
            {
                let saved_draft = std::mem::take(&mut self.agent_prompt);
                self.agent_prompt = next_prompt;
                self.dispatch_agent();
                self.agent_prompt = saved_draft;
            }
            if ai_actions.toggle_pause {
                self.ai_agent_paused = !self.ai_agent_paused;
                if let Some(h) = &self.active_agent_handle {
                    h.set_paused(self.ai_agent_paused);
                }
            }
            if ai_actions.new_thread {
                let mode = self.agent_sessions.active().mode;
                self.agent_sessions.create_new_session(mode);
                self.agent_sessions.save_for_workspace(&self.workspace_root);
            }
            if let Some(idx) = ai_actions.switch_thread_idx {
                self.agent_sessions.active_idx = idx;
                self.agent_sessions.save_for_workspace(&self.workspace_root);
            }
            if let Some(new_title) = ai_actions.rename_thread {
                self.agent_sessions.rename_active_session(new_title);
                self.agent_sessions.save_for_workspace(&self.workspace_root);
            }
            if ai_actions.clear_thread {
                self.agent_sessions.clear_active_session();
                self.agent_sessions.save_for_workspace(&self.workspace_root);
            }
            if ai_actions.delete_thread {
                self.agent_sessions.delete_active_session();
                self.agent_sessions.save_for_workspace(&self.workspace_root);
            }
            if ai_actions.rollback_checkpoint {
                self.rollback_last_checkpoint();
            }
            if let Some((call_id, approved)) = ai_actions.tool_approval {
                if let Some(h) = &self.active_agent_handle {
                    h.resolve_tool_approval(call_id, approved);
                }
                self.agent_sessions.active_mut().pending_tool_approval = None;
            }
            self.render_merge_resolver_modal(ctx, p);
            if self.agent_diff_review_open {
                let dr = render_batch_diff_review_modal(
                    ctx,
                    p,
                    divider,
                    self.agent_sessions.active(),
                    &self.workspace_root,
                    &mut self.agent_diff_review_idx,
                    &mut self.agent_diff_side_by_side,
                    &mut self.agent_diff_review_open,
                );
                if dr.accept_idx.is_some() {
                    ai_actions.accept_patch_idx = dr.accept_idx;
                }
                if dr.reject_idx.is_some() {
                    ai_actions.reject_patch_idx = dr.reject_idx;
                }
                if dr.accept_all {
                    ai_actions.accept_all_patches = true;
                    self.agent_diff_review_open = false;
                }
                if dr.reject_all {
                    ai_actions.reject_all_patches = true;
                    self.agent_diff_review_open = false;
                }
            }
            if let Some(idx) = ai_actions.accept_patch_idx {
                self.apply_changeset(Some(idx));
            }
            if let Some(idx) = ai_actions.reject_patch_idx {
                let sess = self.agent_sessions.active_mut();
                if let Some(cs) = &mut sess.pending_changeset {
                    if let Some(patch) = cs.patches.get_mut(idx) {
                        patch.accepted = Some(false);
                    }
                    if cs.patches.iter().all(|p| p.accepted.is_some()) {
                        sess.pending_changeset = None;
                    }
                }
                self.agent_sessions.save_for_workspace(&self.workspace_root);
            }
            if ai_actions.accept_all_patches {
                self.apply_changeset(None);
            }
            if ai_actions.reject_all_patches {
                self.agent_sessions.active_mut().pending_changeset = None;
                self.agent_sessions.save_for_workspace(&self.workspace_root);
                self.toast(ToastKind::Info, "Rejected", "Discarded proposed agent changeset");
            }
            if let Some(prof) = ai_actions.selected_profile_changed {
                self.persisted_state.selected_profile = Some(prof);
                save_ide_state(&self.persisted_state);
            }
            if ai_actions.send_last_ask_to_agent {
                if self.agent_prompt.trim().is_empty()
                    && let Some((_, last_user)) = self
                        .agent_sessions
                        .active()
                        .messages
                        .iter()
                        .rev()
                        .find(|(r, _)| r == "User")
                    {
                        self.agent_prompt = last_user.clone();
                    }
                self.agent_sessions.active_mut().mode = AgentMode::Agent;
                self.dispatch_agent();
            }
            if let Some(text) = ai_actions.copy_text {
                ctx.copy_text(text);
                self.toast(ToastKind::Info, "Agent Chat", "Copied to clipboard");
            }
            if let Some(code) = ai_actions.insert_code_to_editor {
                if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                    let prev = buf.buf.text_cache.clone();
                    let char_len = buf.buf.rope.len_chars();
                    let idx = buf.cursor_char_idx.min(char_len);
                    let byte_idx = buf.buf.rope.char_to_byte(idx);
                    buf.buf.text_cache.insert_str(byte_idx, &code);
                    buf.buf.apply_edit(prev);
                    buf.cursor_char_idx = idx + code.chars().count();
                    buf.dirty = true;
                    self.toast(ToastKind::Success, "Agent Chat", "Inserted code at cursor");
                } else {
                    self.toast(ToastKind::Warning, "Agent Chat", "No active editor tab open");
                }
            }
            if let Some(soql) = ai_actions.run_soql_code {
                self.soql_query = soql;
                self.left_tab = LeftTab::SfDevTools;
                self.sf_devtool_tab = SfDevToolTab::Soql;
            }
            if let Some(apex) = ai_actions.run_anon_apex_code {
                self.anon_apex_code = apex;
                self.left_tab = LeftTab::SfDevTools;
                self.sf_devtool_tab = SfDevToolTab::AnonApex;
            }
            if let Some(cmd) = ai_actions.run_terminal_cmd {
                self.bottom_tab = BottomTab::Terminal;
                self.show_terminal = true;
                if let Some(sess) = self.pty_sessions.get(self.active_pty) {
                    sess.send_line(cmd.trim());
                }
            }
            if let Some(idx) = ai_actions.fork_at_idx {
                let msgs: Vec<(String, String)> = self
                    .agent_sessions
                    .active()
                    .messages
                    .iter()
                    .take(idx + 1)
                    .cloned()
                    .collect();
                let mode = self.agent_sessions.active().mode;
                self.agent_sessions.create_new_session(mode);
                self.agent_sessions.active_mut().title = "Forked Thread".to_string();
                self.agent_sessions.active_mut().messages = msgs;
                self.toast(ToastKind::Info, "Thread Forked", "Created branched thread from reply");
            }
            if ai_actions.compact_thread {
                let sess = self.agent_sessions.active_mut();
                if sess.messages.len() > 4 {
                    let keep_from = sess.messages.len() - 4;
                    let compacted_count = keep_from;
                    let tail = sess.messages.split_off(keep_from);
                    sess.messages = vec![(
                        "System".to_string(),
                        format!("[Compacted {compacted_count} earlier messages to preserve context budget]"),
                    )];
                    sess.messages.extend(tail);
                    self.cached_context_budget = None;
                    self.toast(ToastKind::Success, "Compacted", format!("Compacted {compacted_count} older message(s)"));
                }
            }
            if ai_actions.regenerate_last {
                let sess = self.agent_sessions.active_mut();
                if sess.messages.last().is_some_and(|(r, _)| r != "User") {
                    sess.messages.pop();
                }
                if let Some((_, last_user)) = sess.messages.iter().rev().find(|(r, _)| r == "User") {
                    self.agent_prompt = last_user.clone();
                    sess.messages.pop();
                    self.dispatch_agent();
                }
            }
            if let Some(idx) = ai_actions.edit_and_resend_idx {
                let sess = self.agent_sessions.active_mut();
                if let Some((role, text)) = sess.messages.get(idx).cloned()
                    && role == "User" {
                        self.agent_prompt = text;
                        sess.messages.truncate(idx);
                        self.agent_sessions.save_for_workspace(&self.workspace_root);
                    }
            }
            if let Some(prov) = ai_actions.provider_changed {
                self.ai_config.model = prov.default_model().to_string();
                self.ai_config.base_url = prov.default_base_url().to_string();
                self.ai_config.api_key_env = prov.default_key_env().to_string();
                self.persisted_state.ai_provider = Some(prov.as_str().to_string());
                self.persisted_state.ai_model = Some(self.ai_config.model.clone());
                self.persisted_state.ai_base_url = Some(self.ai_config.base_url.clone());
                self.persisted_state.ai_api_key_env = Some(self.ai_config.api_key_env.clone());
                save_ide_state(&self.persisted_state);
            } else if ai_actions.model_changed {
                self.persisted_state.ai_model = Some(self.ai_config.model.clone());
                save_ide_state(&self.persisted_state);
            }
            if ai_actions.require_approval_changed {
                self.persisted_state.ai_require_approval = Some(self.ai_require_approval);
                save_ide_state(&self.persisted_state);
            }
            if ai_actions.refresh_harness_specs {
                spawn_harness_list_specs(self.tx.clone(), self.workspace_root.clone());
            }
            if ai_actions.focus_harness_gate {
                if let Some(gate) = self.active_harness_gate.as_mut() {
                    gate.minimized = false;
                } else {
                    self.toast(ToastKind::Info, "Harness Gate", "No active Harness Gate to open.");
                }
            }
            if let Some(rel) = ai_actions.open_file_rel
                && let Some(wf) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
                    self.open_file(wf);
                }
        }

        let t_right = t_right_start.elapsed().as_secs_f32() * 1000.0;
        let t_center_start = std::time::Instant::now();

        // Center Pane: Bottom Dock + Find/Replace + Diff Viewer / Tabs+Breadcrumbs+Editor+Minimap / Welcome Dashboard
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.surface_lowest).inner_margin(Margin::same(0)))
            .show(ctx, |ui| {
                // Bottom PTY / Problems / Tests / Debugger / SF DevTools (Precision Futurism 240px)
                if !self.zen_mode && self.show_terminal {
                    egui::TopBottomPanel::bottom("center_pty_panel")
                        .resizable(true)
                        .default_height(ForgeDesignTokens::BOTTOM_PANEL_DEFAULT_H)
                        .show_separator_line(false)
                        .frame(
                            egui::Frame::new()
                                .fill(p.surface_low)
                                .outer_margin(Margin::same(0))
                                .inner_margin(Margin::symmetric(12, 8))
                                .corner_radius(CornerRadius::ZERO)
                                .stroke(Stroke::NONE),
                        )
                        .show_inside(ui, |ui| {
                            let dock_r = ui.max_rect().expand2(egui::vec2(12.0, 8.0));
                            ui.painter().line_segment(
                                [egui::pos2(dock_r.left(), dock_r.top()), egui::pos2(dock_r.right(), dock_r.top())],
                                Stroke::new(1.0_f32, divider),
                            );
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 24.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.add(egui::Button::new(RichText::new("×").color(p.on_surface_variant)).frame(false)).on_hover_text("Hide panel (Ctrl+J)").clicked() {
                                        self.show_terminal = false;
                                    }
                                    if let Some(task) = &self.busy_task {
                                        ui.spinner();
                                        ui.monospace(RichText::new(task).color(p.secondary).size(11.0));
                                    } else if self.bottom_tab == BottomTab::Tests
                                        && ui.small_button("Run Local Apex").clicked()
                                        && self.busy_task.is_none()
                                    {
                                        self.busy_task = Some("sf apex run test".to_string());
                                        spawn_sf_apex_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                                    }

                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        egui::ScrollArea::horizontal()
                                            .id_salt("bottom_dock_tabs_scroll")
                                            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 12.0;
                                                    let probs = self.total_problem_count();
                                                    let prob_badge_str = probs.to_string();
                                                    let total_discovered: usize = self.test_suites.iter().map(|s| s.tests.len()).sum();
                                                    let failed_discovered: usize = self
                                                        .test_suites
                                                        .iter()
                                                        .flat_map(|s| s.tests.iter())
                                                        .filter(|t| t.status == TestStatus::Failed)
                                                        .count();
                                                    let test_badge_str = if failed_discovered > 0 {
                                                        format!("{failed_discovered}!")
                                                    } else {
                                                        total_discovered.to_string()
                                                    };

                                                    if render_underline_tab(ui, "PTY Terminal", None, self.bottom_tab == BottomTab::Terminal, p).clicked() {
                                                        self.bottom_tab = BottomTab::Terminal;
                                                    }
                                                    let p_badge = if probs > 0 {
                                                        Some((
                                                            prob_badge_str.as_str(),
                                                            Color32::from_rgba_unmultiplied(p.warning.r(), p.warning.g(), p.warning.b(), 32),
                                                            p.warning,
                                                        ))
                                                    } else {
                                                        None
                                                    };
                                                    if render_underline_tab(ui, "Problems", p_badge, self.bottom_tab == BottomTab::Problems, p).clicked() {
                                                        self.bottom_tab = BottomTab::Problems;
                                                    }
                                                    let t_badge = if total_discovered > 0 {
                                                        Some((
                                                            test_badge_str.as_str(),
                                                            if failed_discovered > 0 {
                                                                Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 32)
                                                            } else {
                                                                p.surface_high
                                                            },
                                                            if failed_discovered > 0 { p.error } else { p.on_surface_variant },
                                                        ))
                                                    } else {
                                                        None
                                                    };
                                                    if render_underline_tab(ui, "Test Suite", t_badge, self.bottom_tab == BottomTab::Tests, p).clicked() {
                                                        self.bottom_tab = BottomTab::Tests;
                                                    }
                                                    let ref_badge_str = self.references_results.len().to_string();
                                                    let ref_badge = if !self.references_results.is_empty() {
                                                        Some((ref_badge_str.as_str(), p.surface_highest, p.on_surface_variant))
                                                    } else {
                                                        None
                                                    };
                                                    if render_underline_tab(ui, "References", ref_badge, self.bottom_tab == BottomTab::References, p).clicked() {
                                                        self.bottom_tab = BottomTab::References;
                                                    }
                                                    if render_underline_tab(ui, "Debugger (DAP)", None, self.bottom_tab == BottomTab::Debugger, p).clicked() {
                                                        self.bottom_tab = BottomTab::Debugger;
                                                    }
                                                    let exec_badge_str = self.apex_exec_tabs.len().to_string();
                                                    let exec_badge = if !self.apex_exec_tabs.is_empty() {
                                                        Some((exec_badge_str.as_str(), p.surface_highest, p.accent_cyan))
                                                    } else {
                                                        None
                                                    };
                                                    if render_underline_tab(ui, "Apex Execution", exec_badge, self.bottom_tab == BottomTab::ApexExecution, p).clicked() {
                                                        self.bottom_tab = BottomTab::ApexExecution;
                                                    }
                                                    let soql_badge_str = self.soql_result_tabs.len().to_string();
                                                    let soql_badge = if !self.soql_result_tabs.is_empty() {
                                                        Some((soql_badge_str.as_str(), p.surface_highest, p.primary))
                                                    } else {
                                                        None
                                                    };
                                                    if render_underline_tab(ui, "Apex SOQL", soql_badge, self.bottom_tab == BottomTab::ApexSoql, p).clicked() {
                                                        self.bottom_tab = BottomTab::ApexSoql;
                                                    }
                                                });
                                            });
                                    });
                                },
                            );
                            ui.add_space(4.0);

                            match self.bottom_tab {
                                BottomTab::Terminal => {
                                    if !self.pty_sessions.is_empty() {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            for (idx, sess) in self.pty_sessions.iter().enumerate() {
                                                let active_sess = idx == self.active_pty;
                                                let sess_btn = egui::Button::new(
                                                    RichText::new(&sess.title)
                                                        .color(if active_sess { p.on_surface } else { p.on_surface_variant })
                                                        .size(11.0),
                                                )
                                                .fill(if active_sess { p.surface_high } else { Color32::TRANSPARENT })
                                                .stroke(Stroke::NONE)
                                                .corner_radius(CornerRadius::same(5));
                                                if ui.add(sess_btn).clicked() {
                                                    self.active_pty = idx;
                                                }
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                let pty_tail_opt = self
                                                    .pty_sessions
                                                    .get(self.active_pty)
                                                    .and_then(|s| s.output.lock().ok().map(|g| g.clone()));
                                                if let Some(tail) = &pty_tail_opt {
                                                    let lower = tail.to_ascii_lowercase();
                                                    let has_err = lower.contains("error")
                                                        || lower.contains("failed")
                                                        || lower.contains("exception")
                                                        || lower.contains("exit code");
                                                    let btn_lbl = if has_err {
                                                        "Send Error to Agent"
                                                    } else {
                                                        "Send Tail to Agent"
                                                    };
                                                    let btn_col = if has_err { p.error } else { p.secondary };
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(btn_lbl).color(btn_col).size(10.5).strong(),
                                                            )
                                                            .fill(Color32::from_rgba_unmultiplied(btn_col.r(), btn_col.g(), btn_col.b(), 22))
                                                            .stroke(Stroke::NONE)
                                                            .corner_radius(CornerRadius::same(5)),
                                                        )
                                                        .on_hover_text("Attach recent terminal output to Agent Chat")
                                                        .clicked()
                                                    {
                                                        let recent: Vec<&str> = tail.lines().rev().take(35).collect();
                                                        let snippet: String = recent.into_iter().rev().collect::<Vec<_>>().join("\n");
                                                        self.agent_prompt = format!(
                                                            "Diagnose and fix this terminal output (@terminal):\n```\n{snippet}\n```"
                                                        );
                                                        self.show_right_panel = true;
                                                        self.right_panel_tab = RightPanelTab::Chat;
                                                    }
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(RichText::new("Ctrl+C").color(p.on_surface_variant).size(10.8))
                                                            .fill(p.surface_high)
                                                            .stroke(Stroke::new(1.0_f32, divider))
                                                            .min_size(egui::vec2(0.0, 22.0))
                                                            .corner_radius(CornerRadius::same(5)),
                                                    )
                                                    .on_hover_text("Send Ctrl+C to active shell")
                                                    .clicked()
                                                    && let Some(s) = self.pty_sessions.get(self.active_pty) {
                                                        s.send_ctrl_c();
                                                    }
                                                if ui
                                                    .add(
                                                        egui::Button::new(RichText::new("+ Shell").color(p.on_surface_variant).size(10.8))
                                                            .fill(p.surface_high)
                                                            .stroke(Stroke::new(1.0_f32, divider))
                                                            .min_size(egui::vec2(0.0, 22.0))
                                                            .corner_radius(CornerRadius::same(5)),
                                                    )
                                                    .clicked()
                                                {
                                                    let idx = self.pty_sessions.len() + 1;
                                                    if let Ok(pty) = PtyTerminalSession::spawn(format!("pwsh-{idx}"), &self.workspace_root) {
                                                        self.pty_sessions.push(pty);
                                                        self.active_pty = self.pty_sessions.len() - 1;
                                                    }
                                                }
                                            });
                                        });
                                        if let Some(sess) = self.pty_sessions.get(self.active_pty) {
                                            let text = sess.output.lock().map(|g| g.clone()).unwrap_or_default();
                                            egui::ScrollArea::vertical().id_salt("pty_scroll").max_height(96.0).stick_to_bottom(true).show(ui, |ui| {
                                                if text.trim().is_empty() {
                                                    ui.add_space(6.0);
                                                    ui.horizontal(|ui| {
                                                        ui.monospace(RichText::new("PS >").color(p.secondary).size(11.5).strong());
                                                        ui.monospace(RichText::new("Shell ready — type a command below and press Enter").color(p.outline).size(11.0));
                                                    });
                                                } else {
                                                    ui.monospace(RichText::new(text).color(p.on_surface).size(11.5));
                                                }
                                            });
                                            egui::Frame::new()
                                                .fill(p.surface)
                                                .stroke(Stroke::new(1.0_f32, divider))
                                                .corner_radius(CornerRadius::same(ForgeDesignTokens::RADIUS_MD))
                                                .inner_margin(Margin::symmetric(8, 3))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.monospace(RichText::new("›").color(p.secondary).strong().size(13.0));
                                                        let resp = ui.add(
                                                            egui::TextEdit::singleline(&mut self.pty_input)
                                                                .frame(false)
                                                                .desired_width((ui.available_width() - 56.0).max(120.0))
                                                                .hint_text("Run shell command..."),
                                                        );
                                                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                        if enter || crate::ui::components::ghost_button(ui, "Run", p).clicked() {
                                                            let cmd = self.pty_input.trim().to_string();
                                                            if !cmd.is_empty() {
                                                                sess.send_line(&cmd);
                                                                self.pty_input.clear();
                                                            }
                                                            resp.request_focus();
                                                        }
                                                    });
                                                });
                                        }
                                    } else {
                                        egui::ScrollArea::vertical().id_salt("logs_scroll").stick_to_bottom(true).show(ui, |ui| {
                                            for line in &self.logs {
                                                ui.monospace(RichText::new(line).color(p.on_surface).size(11.5));
                                            }
                                        });
                                    }
                                }
                                BottomTab::Problems => {
                                    let mut fix_req: Option<(usize, usize)> = None;
                                    let mut jump_req: Option<(usize, usize)> = None;
                                    egui::ScrollArea::vertical().id_salt("problems_scroll").show(ui, |ui| {
                                        let mut any = false;
                                        for (b_idx, buf) in self.open_buffers.iter().enumerate() {
                                            for (d_idx, d) in buf.diagnostics.iter().enumerate() {
                                                any = true;
                                                let col = if d.severity == "error" { p.error } else { p.warning };
                                                let fixable = d.message.contains("missing explicit `with sharing`")
                                                    || d.message.contains("Unescaped '&'")
                                                    || d.message.contains("Missing companion metadata file");
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .selectable_label(
                                                            false,
                                                            RichText::new(format!("[{}] {}:{} — {}", d.severity, d.file, d.line, d.message))
                                                                .color(col)
                                                                .monospace()
                                                                .size(11.2),
                                                        )
                                                        .clicked()
                                                    {
                                                        jump_req = Some((b_idx, d.line));
                                                    }
                                                    if fixable && ui.small_button("Quick Fix").clicked() {
                                                        fix_req = Some((b_idx, d_idx));
                                                    }
                                                });
                                            }
                                        }
                                        if !any {
                                            ui.monospace(RichText::new("No problems detected in open buffers.").color(p.success).size(12.0));
                                        }
                                    });
                                    if let Some((b_idx, ln)) = jump_req {
                                        self.active_diff = None;
                                        self.active_tab = b_idx;
                                        self.pending_goto_line = Some(ln);
                                    }
                                    if let Some((b_idx, d_idx)) = fix_req {
                                        self.apply_quick_fix_at(b_idx, d_idx);
                                    }
                                }
                                BottomTab::Tests => {
                                    let all_tests: Vec<_> = self.test_suites.iter().flat_map(|s| s.tests.iter()).collect();
                                    let passed_n = all_tests.iter().filter(|t| t.status == TestStatus::Passed).count();
                                    let failed_n = all_tests.iter().filter(|t| t.status == TestStatus::Failed).count();
                                    let pending_n = all_tests.iter().filter(|t| t.status == TestStatus::Pending).count();

                                    ui.horizontal(|ui| {
                                        if ui.small_button("Discover").clicked() {
                                            self.test_suites = discover_workspace_tests(&self.workspace_root, &self.files);
                                        }
                                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Run All").small()).clicked() {
                                            let fw = self
                                                .test_suites
                                                .first()
                                                .map(|s| s.framework)
                                                .unwrap_or(if self.is_sfdx { TestFramework::Apex } else { TestFramework::VitestJest });
                                            for s in &mut self.test_suites {
                                                if s.framework == fw {
                                                    for t in &mut s.tests {
                                                        t.status = TestStatus::Running;
                                                    }
                                                }
                                            }
                                            self.busy_task = Some(format!("Run {} tests", fw.label()));
                                            spawn_run_unit_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone(), fw, None);
                                        }
                                        if ui.add_enabled(self.busy_task.is_none() && failed_n > 0, egui::Button::new("Run Failed").small()).clicked()
                                            && let Some(failed_suite) = self.test_suites.iter().find(|s| s.tests.iter().any(|t| t.status == TestStatus::Failed)) {
                                                let fw = failed_suite.framework;
                                                let filter = if fw == TestFramework::Apex {
                                                    Some(failed_suite.name.clone())
                                                } else {
                                                    Some(failed_suite.rel_path.clone())
                                                };
                                                self.busy_task = Some(format!("Re-run {}", failed_suite.name));
                                                spawn_run_unit_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone(), fw, filter);
                                            }
                                        ui.separator();
                                        ui.label(RichText::new(format!("✓ {passed_n}")).color(p.success).size(11.5));
                                        ui.label(RichText::new(format!("✕ {failed_n}")).color(if failed_n > 0 { p.error } else { p.on_surface_variant }).size(11.5));
                                        ui.label(RichText::new(format!("○ {pending_n}")).color(p.on_surface_variant).size(11.5));
                                        ui.separator();
                                        ui.selectable_value(&mut self.test_status_filter, None, "All");
                                        ui.selectable_value(&mut self.test_status_filter, Some(TestStatus::Failed), "Failed");
                                        ui.selectable_value(&mut self.test_status_filter, Some(TestStatus::Passed), "Passed");
                                        ui.add(egui::TextEdit::singleline(&mut self.test_filter_text).hint_text("Filter tests...").desired_width(140.0));
                                    });
                                    ui.separator();

                                    let mut jump_to: Option<(String, usize)> = None;
                                    let mut run_target: Option<(TestFramework, String, String)> = None;
                                    let mut debug_target: Option<(String, usize, String)> = None;
                                    let filter_q = self.test_filter_text.to_lowercase();

                                    ui.columns(2, |cols| {
                                        cols[0].vertical(|ui| {
                                            egui::ScrollArea::vertical().id_salt("test_tree_scroll").max_height(140.0).show(ui, |ui| {
                                                if self.test_suites.is_empty() {
                                                    ui.monospace(RichText::new("No unit tests found (@isTest, *.test.ts/js, #[test]).").color(p.on_surface_variant).size(11.5));
                                                }
                                                for suite in &self.test_suites {
                                                    let (sp, sf, st) = suite.counts();
                                                    let header = format!("[{}] {} ({}/{})", suite.framework.label(), suite.name, sp, st);
                                                    let suite_col = if sf > 0 { p.error } else if sp == st && st > 0 { p.success } else { p.on_surface };
                                                    ui.horizontal(|ui| {
                                                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("▶").small()).clicked() {
                                                            let target = if matches!(suite.framework, TestFramework::Apex | TestFramework::Cargo) {
                                                                suite.name.clone()
                                                            } else {
                                                                suite.rel_path.clone()
                                                            };
                                                            run_target = Some((suite.framework, target, suite.name.clone()));
                                                        }
                                                        egui::CollapsingHeader::new(RichText::new(header).color(suite_col).strong().size(11.5))
                                                            .id_salt(format!("suite_{}", suite.rel_path))
                                                            .default_open(sf > 0 || self.test_suites.len() <= 8)
                                                            .show(ui, |ui| {
                                                                for t in &suite.tests {
                                                                    if let Some(st_filter) = self.test_status_filter
                                                                        && t.status != st_filter {
                                                                            continue;
                                                                        }
                                                                    if !filter_q.is_empty() && !t.name.to_lowercase().contains(&filter_q) {
                                                                        continue;
                                                                    }
                                                                    let t_col = match t.status {
                                                                        TestStatus::Passed => p.success,
                                                                        TestStatus::Failed => p.error,
                                                                        TestStatus::Running => p.secondary,
                                                                        TestStatus::Skipped | TestStatus::Pending => p.on_surface_variant,
                                                                    };
                                                                    ui.horizontal(|ui| {
                                                                        if t.framework == TestFramework::Apex
                                                                            && ui.add_enabled(self.busy_task.is_none(), egui::Button::new("▶").small()).clicked()
                                                                        {
                                                                            run_target = Some((t.framework, format!("{}.{}", suite.name, t.name), t.id.clone()));
                                                                        }
                                                                        if !t.rel_path.is_empty()
                                                                            && ui.small_button("Dbg").on_hover_text("Debug test at line").clicked()
                                                                        {
                                                                            debug_target = Some((t.rel_path.clone(), t.line, t.name.clone()));
                                                                        }
                                                                        let selected = self.selected_test_id.as_deref() == Some(t.id.as_str());
                                                                        let dur = if t.duration_ms > 0 { format!(" ({} ms)", t.duration_ms) } else { String::new() };
                                                                        let lbl = format!("{} {}{}", t.status.icon(), t.name, dur);
                                                                        if ui.selectable_label(selected, RichText::new(lbl).color(t_col).size(11.5)).clicked() {
                                                                            self.selected_test_id = Some(t.id.clone());
                                                                            if !t.rel_path.is_empty() {
                                                                                jump_to = Some((t.rel_path.clone(), t.line));
                                                                            }
                                                                        }
                                                                    });
                                                                }
                                                            });
                                                    });
                                                }
                                            });
                                        });
                                        cols[1].vertical(|ui| {
                                            egui::ScrollArea::vertical().id_salt("test_detail_scroll").max_height(140.0).show(ui, |ui| {
                                                if let Some(sel_id) = &self.selected_test_id {
                                                    if let Some(node) = self.test_suites.iter().flat_map(|s| s.tests.iter()).find(|t| &t.id == sel_id) {
                                                        ui.strong(format!("{} :: {}", node.suite_name, node.name));
                                                        ui.monospace(RichText::new(format!("Status: {:?}  |  {}:{}", node.status, node.rel_path, node.line)).size(11.0));
                                                        if !node.message.is_empty() {
                                                            ui.monospace(RichText::new(&node.message).color(p.error).size(11.0));
                                                        }
                                                        if !node.stack_trace.is_empty() {
                                                            ui.monospace(RichText::new(&node.stack_trace).color(p.on_surface_variant).size(10.5));
                                                        }
                                                    }
                                                } else {
                                                    ui.label(RichText::new("Select a test to view details/stacktrace or jump to source.").color(p.on_surface_variant).size(11.5));
                                                }
                                                if !self.test_coverage.is_empty() {
                                                    ui.separator();
                                                    ui.strong("Apex Code Coverage");
                                                    for cov in &self.test_coverage {
                                                        let col = if cov.percent >= 75.0 { p.success } else { p.error };
                                                        ui.monospace(
                                                            RichText::new(format!("{:<26} {:>5.1}% ({}/{})", cov.name, cov.percent, cov.covered_lines, cov.covered_lines + cov.uncovered_lines))
                                                                .color(col)
                                                                .size(11.0),
                                                        );
                                                    }
                                                }
                                            });
                                        });
                                    });

                                    if let Some((fw, target, label)) = run_target {
                                        self.busy_task = Some(format!("Test {label}"));
                                        spawn_run_unit_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone(), fw, Some(target));
                                    }
                                    if let Some((rel, line)) = jump_to
                                        && let Some(entry) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
                                            self.open_file_at_line(entry, line);
                                        }
                                    if let Some((rel, line, test_name)) = debug_target
                                        && let Some(entry) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
                                            self.open_file_at_line(entry, line);
                                            if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                                                buf.buf.breakpoints.insert(line);
                                            }
                                            self.start_debugging_active_file();
                                            self.toast(ToastKind::Info, "Debugger", format!("Debugging {test_name}:{line}"));
                                        }
                                }
                                BottomTab::References => {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(if self.references_query.is_empty() {
                                                "Press Shift+F12 on any symbol to find references.".to_string()
                                            } else {
                                                format!("References for `{}` ({})", self.references_query, self.references_results.len())
                                            })
                                            .color(p.on_surface_variant)
                                            .size(11.0),
                                        );
                                    });
                                    ui.separator();
                                    let mut jump_ref: Option<(String, usize)> = None;
                                    egui::ScrollArea::vertical().id_salt("refs_scroll").max_height(150.0).show(ui, |ui| {
                                        for r in &self.references_results {
                                            ui.horizontal(|ui| {
                                                if ui.selectable_label(false, RichText::new(format!("{}:{}", r.from_rel_path, r.line)).color(p.accent_cyan).monospace().size(10.8)).clicked() {
                                                    jump_ref = Some((r.from_rel_path.clone(), r.line));
                                                }
                                                ui.monospace(RichText::new(&r.snippet).color(p.on_surface_variant).size(10.5));
                                            });
                                        }
                                    });
                                    if let Some((rel, ln)) = jump_ref
                                        && let Some(file) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
                                            self.open_file_at_line(file, ln);
                                        }
                                }
                                BottomTab::Debugger => {
                                    let mut jump_target: Option<(String, usize)> = None;
                                    let mut remove_bp: Option<(usize, usize)> = None;
                                    let mut start_req = false;
                                    let mut continue_req = false;
                                    let mut step_over_req = false;
                                    let mut step_in_req = false;
                                    let mut step_out_req = false;
                                    let mut pause_req = false;
                                    let mut stop_req = false;

                                    ui.horizontal_wrapped(|ui| {
                                        egui::ComboBox::from_id_salt("dap_adapter_select")
                                            .selected_text(self.dap_state.adapter_kind.label())
                                            .width(195.0)
                                            .show_ui(ui, |ui| {
                                                for &kind in DapAdapterKind::ALL {
                                                    ui.selectable_value(&mut self.dap_state.adapter_kind, kind, kind.label());
                                                }
                                            });
                                        if !self.dap_state.active {
                                            if ui.small_button("▶ Start (F5)").clicked() {
                                                start_req = true;
                                            }
                                        } else if ui.small_button("▶ Continue (F5)").clicked() {
                                            continue_req = true;
                                        }
                                        if ui.add_enabled(self.dap_state.active && !self.dap_state.paused, egui::Button::new("⏸ Pause").small()).clicked() {
                                            pause_req = true;
                                        }
                                        if ui.add_enabled(self.dap_state.active, egui::Button::new("⤵ Step Over (F10)").small()).clicked() {
                                            step_over_req = true;
                                        }
                                        if ui.add_enabled(self.dap_state.active, egui::Button::new("↓ Step Into (F11)").small()).clicked() {
                                            step_in_req = true;
                                        }
                                        if ui.add_enabled(self.dap_state.active, egui::Button::new("↑ Step Out").small()).clicked() {
                                            step_out_req = true;
                                        }
                                        if ui.add_enabled(self.dap_state.active, egui::Button::new("■ Stop").small()).clicked() {
                                            stop_req = true;
                                        }
                                        ui.separator();
                                        ui.monospace(RichText::new(&self.dap_state.status).color(p.primary).size(11.5));
                                    });
                                    ui.separator();

                                    ui.columns(3, |cols| {
                                        cols[0].vertical(|ui| {
                                            ui.label(RichText::new("CALL STACK & CHECKPOINTS").color(p.on_surface_variant).strong().size(10.5));
                                            if !self.dap_state.stack_frames.is_empty() {
                                                for frame in &self.dap_state.stack_frames {
                                                    let lbl = format!("{}  ({}:{})", frame.name, frame.file, frame.line);
                                                    if ui.link(RichText::new(lbl).color(p.accent_cyan).monospace().size(11.0)).clicked() {
                                                        jump_target = Some((frame.file.clone(), frame.line));
                                                    }
                                                }
                                                ui.separator();
                                            }
                                            let mut total_bps = 0usize;
                                            for (buf_idx, buf) in self.open_buffers.iter().enumerate() {
                                                let mut bps: Vec<usize> = buf.buf.breakpoints.iter().copied().collect();
                                                bps.sort();
                                                for ln in bps {
                                                    total_bps += 1;
                                                    ui.horizontal(|ui| {
                                                        if ui.link(RichText::new(format!("● {}:{}", buf.file.rel_path, ln)).color(p.error).monospace().size(11.0)).clicked() {
                                                            jump_target = Some((buf.file.rel_path.clone(), ln));
                                                        }
                                                        if ui.small_button("×").on_hover_text("Remove checkpoint").clicked() {
                                                            remove_bp = Some((buf_idx, ln));
                                                        }
                                                    });
                                                }
                                            }
                                            if total_bps == 0 {
                                                ui.weak("No checkpoints set (click editor gutter or press F9).");
                                            }
                                        });

                                        cols[1].vertical(|ui| {
                                            ui.label(RichText::new("VARIABLES & WATCH").color(p.on_surface_variant).strong().size(10.5));
                                            ui.horizontal(|ui| {
                                                let resp = ui.add(
                                                    egui::TextEdit::singleline(&mut self.dap_state.watch_input)
                                                        .hint_text("Watch expression...")
                                                        .desired_width(140.0),
                                                );
                                                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                if (ui.small_button("+").clicked() || enter) && !self.dap_state.watch_input.trim().is_empty() {
                                                    let expr = self.dap_state.watch_input.trim().to_string();
                                                    self.dap_state.watch_input.clear();
                                                    let frame_id = self.dap_state.stack_frames.first().map(|f| f.id);
                                                    let local_val = self
                                                        .dap_state
                                                        .variables
                                                        .iter()
                                                        .find(|v| v.name == expr)
                                                        .map(|v| v.value.clone())
                                                        .unwrap_or_else(|| "<pending>".to_string());
                                                    self.dap_state.watch_expressions.push((expr.clone(), local_val));
                                                    if let Some(c) = &mut self.dap_state.client {
                                                        c.evaluate(&expr, frame_id);
                                                    }
                                                }
                                            });
                                            for (expr, val) in &self.dap_state.watch_expressions {
                                                ui.monospace(RichText::new(format!("👁 {expr} = {val}")).color(p.secondary).size(11.0));
                                            }
                                            if self.dap_state.variables.is_empty() {
                                                ui.weak("Press F5 or click Start to inspect variables.");
                                            } else {
                                                for var in &self.dap_state.variables {
                                                    let ty = if var.type_name.is_empty() { String::new() } else { format!(" : {}", var.type_name) };
                                                    ui.monospace(RichText::new(format!("{}{} = {}", var.name, ty, var.value)).size(11.0));
                                                }
                                            }
                                        });

                                        cols[2].vertical(|ui| {
                                            ui.label(RichText::new("DEBUG CONSOLE").color(p.on_surface_variant).strong().size(10.5));
                                            egui::ScrollArea::vertical()
                                                .id_salt("dap_console_scroll")
                                                .max_height(130.0)
                                                .stick_to_bottom(true)
                                                .show(ui, |ui| {
                                                    for entry in &self.dap_state.console_output {
                                                        let col = match entry.category.as_str() {
                                                            "stderr" => p.error,
                                                            "console" => p.accent_cyan,
                                                            _ => p.on_surface,
                                                        };
                                                        ui.monospace(RichText::new(&entry.text).color(col).size(10.8));
                                                    }
                                                });
                                            ui.horizontal(|ui| {
                                                let resp = ui.add(
                                                    egui::TextEdit::singleline(&mut self.dap_state.console_input)
                                                        .hint_text("Evaluate expression...")
                                                        .desired_width(180.0),
                                                );
                                                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                if (ui.small_button("Eval").clicked() || enter) && !self.dap_state.console_input.trim().is_empty() {
                                                    let expr = self.dap_state.console_input.trim().to_string();
                                                    self.dap_state.console_input.clear();
                                                    let frame_id = self.dap_state.stack_frames.first().map(|f| f.id);
                                                    if let Some(c) = &mut self.dap_state.client {
                                                        c.evaluate(&expr, frame_id);
                                                    } else {
                                                        let val = self
                                                            .dap_state
                                                            .variables
                                                            .iter()
                                                            .find(|v| v.name == expr)
                                                            .map(|v| v.value.clone())
                                                            .unwrap_or_else(|| "No active DAP session".to_string());
                                                        self.dap_state.console_output.push(DapConsoleEntry {
                                                            category: "console".to_string(),
                                                            text: format!("> {expr} => {val}"),
                                                        });
                                                    }
                                                }
                                            });
                                        });
                                    });

                                    if start_req {
                                        self.start_debugging_active_file();
                                    } else if continue_req {
                                        let bps = self
                                            .open_buffers
                                            .get(self.active_tab)
                                            .map(|b| b.buf.breakpoints.clone())
                                            .unwrap_or_default();
                                        self.dap_state.continue_exec(&bps);
                                        if let Some(line) = self.dap_state.current_line {
                                            self.pending_goto_line = Some(line);
                                        }
                                    } else if pause_req {
                                        self.dap_state.pause_exec();
                                    } else if step_over_req {
                                        self.dap_state.step_next();
                                        if let Some(line) = self.dap_state.current_line {
                                            self.pending_goto_line = Some(line);
                                        }
                                    } else if step_in_req {
                                        self.dap_state.step_in();
                                        if let Some(line) = self.dap_state.current_line {
                                            self.pending_goto_line = Some(line);
                                        }
                                    } else if step_out_req {
                                        self.dap_state.step_out();
                                        if let Some(line) = self.dap_state.current_line {
                                            self.pending_goto_line = Some(line);
                                        }
                                    } else if stop_req {
                                        self.dap_state.stop();
                                    }

                                    if let Some((buf_idx, ln)) = remove_bp {
                                        if let Some(buf) = self.open_buffers.get_mut(buf_idx) {
                                            buf.buf.toggle_breakpoint(ln);
                                        }
                                        self.sync_active_breakpoints_to_dap();
                                    }
                                        if let Some((rel, ln)) = jump_target
                                            && let Some(file) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
                                                self.open_file_at_line(file, ln);
                                            }
                                    }
                                BottomTab::ApexExecution => {
                                    self.render_bottom_apex_execution_panel(ui, p);
                                }
                                BottomTab::ApexSoql => {
                                    self.render_bottom_soql_panel(ui, p);
                                }
                                }
                            });
                    }

                // Main Editor Surface (flush tonal canvas, zero floating card borders)
                egui::CentralPanel::default()
                    .frame(
                        egui::Frame::new()
                            .fill(p.surface_lowest)
                            .outer_margin(Margin::same(0))
                            .inner_margin(Margin::same(0))
                            .corner_radius(CornerRadius::ZERO)
                            .stroke(Stroke::NONE),
                    )
                    .show_inside(ui, |ui| {

                if self.left_tab == LeftTab::SfDevTools {
                    self.render_sf_devtools_workspace(ui, p);
                    return;
                }

                // Find & Replace Bar (Ctrl+F / Ctrl+H) with Next/Prev & Single Replace
                if self.find_open {
                    let matches = self
                        .open_buffers
                        .get(self.active_tab)
                        .map(|b| find_all_match_offsets(&b.buf.text_cache, &self.find_query, self.find_regex, self.find_case))
                        .unwrap_or_default();
                    let total_m = matches.len();
                    if total_m > 0 && self.find_match_idx >= total_m {
                        self.find_match_idx = 0;
                    }

                    egui::Frame::new()
                        .fill(p.surface_container)
                        .inner_margin(Margin::symmetric(10, 6))
                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                let find_resp = ui.add(egui::TextEdit::singleline(&mut self.find_query).desired_width(160.0).hint_text("Find..."));
                                if self.find_focus_requested {
                                    find_resp.request_focus();
                                    self.find_focus_requested = false;
                                }
                                if find_resp.changed() {
                                    self.find_match_idx = 0;
                                }
                                let enter_next = find_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if total_m > 0 {
                                    ui.monospace(RichText::new(format!("{}/{}", self.find_match_idx + 1, total_m)).color(p.secondary).size(11.0));
                                } else if !self.find_query.is_empty() {
                                    ui.monospace(RichText::new("0/0").color(p.error).size(11.0));
                                }
                                if ui.add_enabled(total_m > 0, egui::Button::new("↑").small()).on_hover_text("Previous match").clicked() {
                                    self.find_match_idx = self.find_match_idx.checked_sub(1).unwrap_or(total_m - 1);
                                    if let Some(&(ln, s, e)) = matches.get(self.find_match_idx) {
                                        self.pending_goto_line = Some(ln);
                                        self.pending_select_range = Some((s, e));
                                    }
                                }
                                if (ui.add_enabled(total_m > 0, egui::Button::new("↓").small()).on_hover_text("Next match (Enter)").clicked() || enter_next) && total_m > 0 {
                                    if !enter_next {
                                        self.find_match_idx = (self.find_match_idx + 1) % total_m;
                                    }
                                    if let Some(&(ln, s, e)) = matches.get(self.find_match_idx) {
                                        self.pending_goto_line = Some(ln);
                                        self.pending_select_range = Some((s, e));
                                    }
                                }
                                let replace_resp = ui.add(egui::TextEdit::singleline(&mut self.replace_query).desired_width(150.0).hint_text("Replace..."));
                                if self.replace_focus_requested {
                                    replace_resp.request_focus();
                                    self.replace_focus_requested = false;
                                }
                                ui.checkbox(&mut self.find_regex, "Regex");
                                ui.checkbox(&mut self.find_case, "Case");
                                if ui.add_enabled(total_m > 0, egui::Button::new("Replace").small()).clicked()
                                    && let (Some(buf), Some(&(_, s_c, e_c))) = (self.open_buffers.get_mut(self.active_tab), matches.get(self.find_match_idx)) {
                                        let chars: Vec<char> = buf.buf.text_cache.chars().collect();
                                        let s_b: usize = chars[..s_c].iter().map(|c| c.len_utf8()).sum();
                                        let e_b: usize = chars[..e_c].iter().map(|c| c.len_utf8()).sum();
                                        let prev = buf.buf.text_cache.clone();
                                        buf.buf.text_cache.replace_range(s_b..e_b, &self.replace_query);
                                        buf.buf.apply_edit(prev);
                                        buf.dirty = true;
                                        let next_end = s_c + self.replace_query.chars().count();
                                        self.pending_select_range = Some((s_c, next_end));
                                    }
                                if ui.button("Replace All").clicked()
                                    && let Some(buf) = self.open_buffers.get_mut(self.active_tab)
                                        && let Ok((next, count)) = replace_all_in_text(
                                            &buf.buf.text_cache,
                                            &self.find_query,
                                            &self.replace_query,
                                            self.find_regex,
                                            self.find_case,
                                        ) {
                                            if count > 0 {
                                                let prev = buf.buf.text_cache.clone();
                                                buf.buf.text_cache = next;
                                                buf.buf.apply_edit(prev);
                                                buf.dirty = true;
                                            }
                                            self.toast(ToastKind::Success, "Replace", format!("Replaced {count} occurrence(s)"));
                                        }
                                if ui.small_button("Close").clicked() {
                                    self.find_open = false;
                                    self.request_editor_focus = true;
                                }
                            });
                        });
                }

                // Side-by-Side / Unified / Blame Git Diff Viewer with Hunk Staging
                if let Some((diff_path, diff_text)) = self.active_diff.clone() {
                    let blame_slice = self
                        .active_blame
                        .as_ref()
                        .filter(|(p_str, _)| p_str == &diff_path)
                        .map(|(_, lines)| lines.as_slice());
                    match render_diff_viewer(
                        ui,
                        &diff_path,
                        &diff_text,
                        self.active_diff_staged,
                        blame_slice,
                        &mut self.diff_view_mode,
                        p,
                    ) {
                        DiffAction::Close => {
                            self.active_diff = None;
                            self.active_blame = None;
                        }
                        DiffAction::OpenFile => {
                            let abs = self.workspace_root.join(&diff_path);
                            let name = diff_path.rsplit('/').next().unwrap_or(&diff_path).to_string();
                            let kind = SfFileKind::from_path(&abs);
                            self.open_file(WorkspaceFile { name, rel_path: diff_path, abs_path: abs, kind });
                        }
                        DiffAction::StageHunk(patch) => {
                            if self.busy_task.is_none() {
                                self.busy_task = Some("git stage hunk".to_string());
                                spawn_git_apply_patch(self.tx.clone(), self.workspace_root.clone(), patch, false);
                                spawn_git_diff(self.tx.clone(), self.workspace_root.clone(), diff_path, false);
                            }
                        }
                        DiffAction::UnstageHunk(patch) => {
                            if self.busy_task.is_none() {
                                self.busy_task = Some("git unstage hunk".to_string());
                                spawn_git_apply_patch(self.tx.clone(), self.workspace_root.clone(), patch, true);
                                spawn_git_diff(self.tx.clone(), self.workspace_root.clone(), diff_path, true);
                            }
                        }
                        DiffAction::RequestBlame => {
                            if self.busy_task.is_none() {
                                self.busy_task = Some("git blame".to_string());
                                spawn_git_blame(self.tx.clone(), self.workspace_root.clone(), diff_path);
                            }
                        }
                        DiffAction::None => {}
                    }
                    return;
                }

                if self.show_git_cockpit {
                    self.render_git_cockpit(ui, p);
                    return;
                }

                // Welcome Studio Dashboard when no tabs are open (Screen 1)
                if self.open_buffers.is_empty() {
                    let ws_name = self.workspace_root.file_name().and_then(|n| n.to_str()).unwrap_or("workspace");
                    let apex_n = self.files.iter().filter(|f| matches!(f.kind, SfFileKind::ApexClass | SfFileKind::ApexTrigger)).count();
                    let lwc_n = self.files.iter().filter(|f| f.kind == SfFileKind::LwcComponent).count();
                    let rust_n = self.files.iter().filter(|f| f.kind == SfFileKind::RustSource).count();
                    let test_n: usize = self.test_suites.iter().map(|s| s.tests.len()).sum();
                    let org_summaries: Vec<(String, String, bool)> = self
                        .orgs
                        .iter()
                        .map(|o| {
                            let name = o.display_name().to_string();
                            let is_p = is_production_org(&name, &self.orgs);
                            (name, o.org_type.clone(), is_p)
                        })
                        .collect();
                    let mut clone_url_copy = self.welcome_clone_url.clone();
                    let act = render_welcome_dashboard(
                        ui,
                        ws_name,
                        &self.git_summary.branch,
                        self.files.len(),
                        apex_n,
                        lwc_n,
                        rust_n,
                        test_n,
                        &self.persisted_state.recent_files.clone(),
                        &self.persisted_state.recent_workspaces.clone(),
                        &self.persisted_state.pinned_workspaces.clone(),
                        &org_summaries,
                        &mut clone_url_copy,
                        p,
                    );
                    self.welcome_clone_url = clone_url_copy;
                    match act {
                        WelcomeAction::NewProject => self.open_new_project_modal(),
                        WelcomeAction::OpenPalette => self.open_palette_with(""),
                        WelcomeAction::OpenFolder => {
                            if self.busy_task.is_none() {
                                self.busy_task = Some("folder picker".to_string());
                                spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
                            }
                        }
                        WelcomeAction::CloneRepo(url) => {
                            if self.busy_task.is_none() {
                                let parent = self
                                    .workspace_root
                                    .parent()
                                    .map(|pp| pp.to_path_buf())
                                    .unwrap_or_else(|| self.workspace_root.clone());
                                self.busy_task = Some("git clone".to_string());
                                spawn_git_clone(self.tx.clone(), parent, url);
                            }
                        }
                        WelcomeAction::NewScratchpad => self.open_scratchpad("scratch", "cls", "// New Scratchpad\n"),
                        WelcomeAction::GlobalSearch => {
                            self.left_tab = LeftTab::Search;
                            self.show_left_sidebar = true;
                        }
                        WelcomeAction::OpenDeployWizard => {
                            self.deploy_workflow.open = true;
                        }
                        WelcomeAction::RunTests => {
                            self.bottom_tab = BottomTab::Tests;
                            self.show_terminal = true;
                        }
                        WelcomeAction::DispatchAgent => {
                            self.show_right_panel = true;
                            self.dispatch_agent();
                        }
                        WelcomeAction::OpenRecent(rel) => {
                            let abs = self.workspace_root.join(&rel);
                            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                            let kind = SfFileKind::from_path(&abs);
                            self.open_file(WorkspaceFile { name, rel_path: rel, abs_path: abs, kind });
                        }
                        WelcomeAction::OpenWorkspace(ws) => {
                            let path = PathBuf::from(&ws);
                            if path.exists() {
                                self.switch_workspace(path);
                            } else {
                                self.toast(ToastKind::Warning, "Missing Folder", ws);
                            }
                        }
                        WelcomeAction::TogglePinWorkspace(ws) => {
                            if self.persisted_state.pinned_workspaces.contains(&ws) {
                                self.persisted_state.pinned_workspaces.retain(|w| w != &ws);
                            } else {
                                self.persisted_state.pinned_workspaces.push(ws);
                            }
                            save_ide_state(&self.persisted_state);
                        }
                        WelcomeAction::RemoveWorkspace(ws) => {
                            self.persisted_state.recent_workspaces.retain(|w| w != &ws);
                            self.persisted_state.pinned_workspaces.retain(|w| w != &ws);
                            save_ide_state(&self.persisted_state);
                        }
                        WelcomeAction::SelectOrg(alias) => {
                            self.set_selected_org(alias.clone());
                            self.toast(ToastKind::Info, "Target Org", format!("Selected {alias}"));
                        }
                        WelcomeAction::RefreshOrgs => {
                            if self.busy_task.is_none() {
                                self.busy_task = Some("sf org list".to_string());
                                spawn_sf_org_list(self.tx.clone());
                            }
                        }
                        WelcomeAction::None => {}
                    }
                    return;
                }

                // Modern Connected Editor Tab Bar (Zed/Cursor style)
                let mut tab_close: Option<usize> = None;
                let mut tab_close_others: Option<usize> = None;
                let mut tab_close_saved = false;
                let mut tab_close_all = false;
                let mut tab_pin_toggle: Option<usize> = None;
                let mut tab_split_target: Option<usize> = None;
                let mut tab_copy_path: Option<String> = None;

                let tab_bar_resp = egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::symmetric(4, 0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_height(32.0);
                            ui.spacing_mut().item_spacing.x = 2.0;
                            egui::ScrollArea::horizontal().id_salt("tab_bar_scroll").max_width((ui.available_width() - 150.0).max(120.0)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for (idx, buf) in self.open_buffers.iter().enumerate() {
                                        let active = idx == self.active_tab;
                                        let bg = if active { p.surface_lowest } else { Color32::TRANSPARENT };
                                        let mut close_clicked = false;
                                        let mut activate_clicked = false;
                                        let mut ctx_anchor_resp: Option<egui::Response> = None;
                                        let tab_resp = egui::Frame::new()
                                            .fill(bg)
                                            .corner_radius(CornerRadius::ZERO)
                                            .inner_margin(Margin::symmetric(12, 7))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 6.0;
                                                    if buf.pinned {
                                                        if ui
                                                            .add(egui::Label::new(RichText::new("P").color(p.accent_cyan).strong().size(10.0)).sense(egui::Sense::click()))
                                                            .clicked()
                                                        {
                                                            activate_clicked = true;
                                                        }
                                                    } else {
                                                        paint_file_type_badge(ui, &buf.file.name, p);
                                                    }
                                                    let txt = RichText::new(&buf.file.name)
                                                        .monospace()
                                                        .size(11.5)
                                                        .color(if active { p.on_surface } else { p.on_surface_variant });
                                                    let title_resp = ui
                                                        .add(egui::Button::new(txt).frame(false))
                                                        .on_hover_text(&buf.file.rel_path);
                                                    if title_resp.clicked() {
                                                        activate_clicked = true;
                                                    }
                                                    if title_resp.middle_clicked() && !buf.pinned {
                                                        tab_close = Some(idx);
                                                        close_clicked = true;
                                                    }
                                                    ctx_anchor_resp = Some(title_resp);
                                                    if buf.dirty {
                                                        let (d_r, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                                                        ui.painter().circle_filled(d_r.center(), 3.0, p.warning);
                                                    }
                                                    if !buf.pinned
                                                        && ui.add(egui::Button::new(RichText::new("×").color(p.outline).size(11.5)).frame(false)).clicked()
                                                    {
                                                        tab_close = Some(idx);
                                                        close_clicked = true;
                                                    }
                                                });
                                            })
                                            .response;
                                        if activate_clicked
                                            || (!close_clicked
                                                && !ui.memory(|m| m.any_popup_open())
                                                && tab_resp.contains_pointer()
                                                && ui.input(|i| i.pointer.primary_clicked()))
                                        {
                                            self.active_tab = idx;
                                        }
                                        if active {
                                            let top_bar = egui::Rect::from_min_size(
                                                egui::pos2(tab_resp.rect.left(), tab_resp.rect.top()),
                                                egui::vec2(tab_resp.rect.width(), 2.0),
                                            );
                                            ui.painter().rect_filled(top_bar, 0.0, p.primary);
                                        } else {
                                            let sep_x = tab_resp.rect.right();
                                            ui.painter().line_segment(
                                                [egui::pos2(sep_x, tab_resp.rect.top() + 7.0), egui::pos2(sep_x, tab_resp.rect.bottom() - 7.0)],
                                                Stroke::new(1.0_f32, divider),
                                            );
                                        }
                                        if let Some(title_resp) = ctx_anchor_resp {
                                            title_resp.context_menu(|ui| {
                                                if ui.button(if buf.pinned { "Unpin Tab" } else { "Pin Tab" }).clicked() {
                                                    tab_pin_toggle = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui.button("Open in Split").clicked() {
                                                    tab_split_target = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui.button("Copy Relative Path").clicked() {
                                                    tab_copy_path = Some(buf.file.rel_path.clone());
                                                    ui.close_menu();
                                                }
                                                ui.separator();
                                                if ui.button("Close").clicked() {
                                                    tab_close = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui.button("Close Others").clicked() {
                                                    tab_close_others = Some(idx);
                                                    ui.close_menu();
                                                }
                                                if ui.button("Close Saved").clicked() {
                                                    tab_close_saved = true;
                                                    ui.close_menu();
                                                }
                                                if ui.button("Close All").clicked() {
                                                    tab_close_all = true;
                                                    ui.close_menu();
                                                }
                                            });
                                        }
                                    }
                                    ui.add_space(4.0);
                                    if crate::ui::components::icon_button(
                                        ui,
                                        crate::ui::icons::UiIcon::Plus,
                                        false,
                                        "New Scratchpad (Ctrl+N)",
                                        p,
                                    )
                                    .clicked()
                                    {
                                        self.open_scratchpad("scratch", "cls", "// Scratchpad\n");
                                    }
                                });
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(6.0);
                                let split_lbl = if self.split_tab.is_some() { "1-Pane" } else { "Split" };
                                if crate::ui::components::icon_text_button(
                                    ui,
                                    crate::ui::icons::UiIcon::Split,
                                    split_lbl,
                                    self.split_tab.is_some(),
                                    p,
                                )
                                .on_hover_text("Toggle split editor (Ctrl+\\)")
                                .clicked()
                                {
                                    if self.split_tab.is_some() {
                                        self.split_tab = None;
                                    } else if self.open_buffers.len() > 1 {
                                        self.split_tab = Some(if self.active_tab == 0 { 1 } else { 0 });
                                    }
                                }
                            });
                        });
                    })
                    .response;
                ui.painter().line_segment(
                    [tab_bar_resp.rect.left_bottom(), tab_bar_resp.rect.right_bottom()],
                    Stroke::new(1.0_f32, divider),
                );

                if let Some(idx) = tab_pin_toggle
                    && let Some(buf) = self.open_buffers.get_mut(idx) {
                        buf.pinned = !buf.pinned;
                    }
                if let Some(idx) = tab_split_target
                    && self.open_buffers.len() > 1 && idx != self.active_tab {
                        self.split_tab = Some(idx);
                    }
                if let Some(rel) = tab_copy_path {
                    ctx.copy_text(rel.clone());
                    self.toast(ToastKind::Success, "Copied", rel);
                }
                if let Some(keep_idx) = tab_close_others {
                    let keep_path = self.open_buffers.get(keep_idx).map(|b| b.file.abs_path.clone());
                    self.open_buffers.retain(|b| b.pinned || Some(&b.file.abs_path) == keep_path.as_ref());
                    self.active_tab = self.active_tab.min(self.open_buffers.len().saturating_sub(1));
                    self.split_tab = None;
                    return;
                }
                if tab_close_saved {
                    self.open_buffers.retain(|b| b.pinned || b.dirty);
                    self.active_tab = self.active_tab.min(self.open_buffers.len().saturating_sub(1));
                    self.split_tab = None;
                    return;
                }
                if tab_close_all {
                    self.open_buffers.retain(|b| b.pinned);
                    self.active_tab = 0;
                    self.split_tab = None;
                    return;
                }
                if let Some(idx) = tab_close {
                    self.close_tab(idx);
                    return;
                }

                // Active Editor (single or split)
                let ws_root = self.workspace_root.clone();
                let theme_preset = self.theme_preset;
                let font_size = self.editor_font_size;
                let word_wrap = self.word_wrap;
                let show_minimap = self.show_minimap;
                let show_codelens = self.show_codelens;
                let show_ai_suggestions = self.show_ai_suggestions;
                let dismissed_file = self.dismissed_ai_suggestion_file.clone();
                let test_cov_snapshot = self.test_coverage.clone();
                let files_snapshot = self.files.clone();

                let apex_meta_for = |buf: &OpenBuffer| -> (usize, Option<f32>) {
                    if !matches!(buf.file.kind, SfFileKind::ApexClass | SfFileKind::ApexTrigger) {
                        return (0, None);
                    }
                    let cls_name = buf
                        .file
                        .name
                        .trim_end_matches(".cls")
                        .trim_end_matches(".trigger");
                    let refs = compute_apex_references(&files_snapshot, &ws_root, cls_name);
                    let cov = test_cov_snapshot
                        .iter()
                        .find(|c| c.name.eq_ignore_ascii_case(cls_name))
                        .map(|c| c.percent);
                    (refs, cov)
                };

                if let Some(split_idx) = self.split_tab.filter(|&i| i < self.open_buffers.len() && i != self.active_tab) {
                    let active_idx = self.active_tab;
                    let (left_refs, left_cov) = apex_meta_for(&self.open_buffers[active_idx]);
                    let (right_refs, right_cov) = apex_meta_for(&self.open_buffers[split_idx]);
                    let left_ai = show_ai_suggestions && dismissed_file.as_deref() != Some(self.open_buffers[active_idx].file.rel_path.as_str());
                    let right_ai = show_ai_suggestions && dismissed_file.as_deref() != Some(self.open_buffers[split_idx].file.rel_path.as_str());
                    let mut left_act = BufferPaneActions::default();
                    let mut right_act = BufferPaneActions::default();
                    let req_focus = std::mem::take(&mut self.request_editor_focus);
                    let left_cov_lines = self.apex_line_coverage.get(
                        self.open_buffers[active_idx]
                            .file
                            .name
                            .strip_suffix(".cls")
                            .or_else(|| self.open_buffers[active_idx].file.name.strip_suffix(".trigger"))
                            .unwrap_or(&self.open_buffers[active_idx].file.name),
                    );
                    let right_cov_lines = self.apex_line_coverage.get(
                        self.open_buffers[split_idx]
                            .file
                            .name
                            .strip_suffix(".cls")
                            .or_else(|| self.open_buffers[split_idx].file.name.strip_suffix(".trigger"))
                            .unwrap_or(&self.open_buffers[split_idx].file.name),
                    );
                    ui.columns(2, |cols| {
                        left_act = Self::render_buffer_pane(
                            &mut cols[0],
                            0,
                            &mut self.open_buffers[active_idx],
                            &ws_root,
                            theme_preset,
                            p,
                            font_size,
                            word_wrap,
                            show_minimap,
                            show_codelens,
                            left_ai,
                            left_refs,
                            left_cov,
                            left_cov_lines,
                            self.find_open,
                            &self.find_query,
                            self.find_regex,
                            self.find_case,
                            self.find_match_idx,
                            self.autocomplete_open,
                            &mut self.pending_goto_line,
                            &mut self.pending_select_range,
                            req_focus,
                            &mut self.dap_state,
                            &mut self.logs,
                            Some(&mut self.inline_ai),
                            &self.tx,
                            &self.ai_config,
                            self.ghost_suggestion.as_ref(),
                        );
                        right_act = Self::render_buffer_pane(
                            &mut cols[1],
                            1,
                            &mut self.open_buffers[split_idx],
                            &ws_root,
                            theme_preset,
                            p,
                            font_size,
                            word_wrap,
                            show_minimap,
                            show_codelens,
                            right_ai,
                            right_refs,
                            right_cov,
                            right_cov_lines,
                            self.find_open,
                            &self.find_query,
                            self.find_regex,
                            self.find_case,
                            self.find_match_idx,
                            self.autocomplete_open,
                            &mut None,
                            &mut None,
                            false,
                            &mut self.dap_state,
                            &mut self.logs,
                            None,
                            &self.tx,
                            &self.ai_config,
                            None,
                        );
                    });
                    self.apply_pane_actions(ctx, active_idx, left_act);
                    self.apply_pane_actions(ctx, split_idx, right_act);
                } else if let Some(buf) = self.open_buffers.get(self.active_tab) {
                    let active_idx = self.active_tab;
                    let (apex_refs, apex_cov) = apex_meta_for(buf);
                    let show_ai_here = show_ai_suggestions && dismissed_file.as_deref() != Some(buf.file.rel_path.as_str());
                    let flow_preview_source: Option<(String, Option<WorkspaceFile>, Vec<FlowNodeSummary>)> = if self.show_flow_panel && !self.zen_mode {
                        if buf.file.kind == SfFileKind::FlowMetadata && !buf.flow_nodes.is_empty() {
                            let title = buf.file.name.trim_end_matches(".flow-meta.xml").to_string();
                            Some((title, Some(buf.file.clone()), buf.flow_nodes.clone()))
                        } else if let Some(flow_file) = self.files.iter().find(|f| f.kind == SfFileKind::FlowMetadata).cloned() {
                            let nodes = read_text_file(&flow_file.abs_path).ok().map(|s| parse_flow_nodes(&s)).unwrap_or_default();
                            let title = flow_file.name.trim_end_matches(".flow-meta.xml").to_string();
                            Some((title, Some(flow_file), nodes))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    let mut flow_jump_target: Option<(WorkspaceFile, usize)> = None;
                    let mut act = BufferPaneActions::default();

                    if let Some((flow_title, flow_file_opt, nodes)) = flow_preview_source {
                        egui::SidePanel::right("inline_flow_preview_panel")
                            .exact_width(240.0)
                            .resizable(false)
                            .frame(
                                egui::Frame::new()
                                    .fill(p.surface_low)
                                    .inner_margin(Margin::same(10))
                                    .stroke(Stroke::new(1.0_f32, p.outline_variant)),
                            )
                            .show_inside(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("FLOW PREVIEW").color(p.on_surface_variant).strong().size(10.5));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                        ui.monospace(RichText::new(&flow_title).color(p.secondary).size(10.5));
                                    });
                                });
                                ui.separator();
                                egui::ScrollArea::vertical().id_salt("vertical_flow_scroll").show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        if nodes.is_empty() {
                                            ui.weak("No flow elements found.");
                                        }
                                        for (i, node) in nodes.iter().enumerate() {
                                            let node_col = match node.tag.as_str() {
                                                "start" => p.success,
                                                "decisions" => p.warning,
                                                "recordUpdates" | "recordCreates" => p.secondary,
                                                "actionCalls" | "recordLookups" => p.primary,
                                                _ => p.outline_variant,
                                            };
                                            let resp = egui::Frame::new()
                                                .fill(p.surface_container)
                                                .stroke(Stroke::new(1.0_f32, node_col))
                                                .corner_radius(CornerRadius::same(4))
                                                .inner_margin(Margin::symmetric(8, 7))
                                                .show(ui, |ui| {
                                                    ui.set_min_width(ui.available_width());
                                                    ui.vertical_centered(|ui| {
                                                        ui.label(
                                                            RichText::new(format!("{}: {}", node.tag, node.label))
                                                                .color(p.on_surface)
                                                                .size(11.0)
                                                                .strong(),
                                                        );
                                                        ui.monospace(RichText::new(format!("Ln {} · {}", node.line, node.name)).color(p.outline).size(9.8));
                                                    });
                                                })
                                                .response
                                                .interact(egui::Sense::click());
                                            if resp.on_hover_text("Click to jump to XML line").clicked()
                                                && let Some(ff) = flow_file_opt.clone() {
                                                    flow_jump_target = Some((ff, node.line));
                                                }
                                            if i + 1 < nodes.len() {
                                                paint_down_arrow(ui, p.outline);
                                            }
                                        }
                                    });
                                });
                            });
                    }

                    let req_focus = std::mem::take(&mut self.request_editor_focus);
                    let single_cov_lines = self.open_buffers.get(active_idx).and_then(|b| {
                        let cname = b
                            .file
                            .name
                            .strip_suffix(".cls")
                            .or_else(|| b.file.name.strip_suffix(".trigger"))
                            .unwrap_or(&b.file.name);
                        self.apex_line_coverage.get(cname)
                    });
                    if let Some(buf_mut) = self.open_buffers.get_mut(active_idx) {
                        act = Self::render_buffer_pane(
                            ui,
                            0,
                            buf_mut,
                            &ws_root,
                            theme_preset,
                            p,
                            font_size,
                            word_wrap,
                            show_minimap,
                            show_codelens,
                            show_ai_here,
                            apex_refs,
                            apex_cov,
                            single_cov_lines,
                            self.find_open,
                            &self.find_query,
                            self.find_regex,
                            self.find_case,
                            self.find_match_idx,
                            self.autocomplete_open,
                            &mut self.pending_goto_line,
                            &mut self.pending_select_range,
                            req_focus,
                            &mut self.dap_state,
                            &mut self.logs,
                            Some(&mut self.inline_ai),
                            &self.tx,
                            &self.ai_config,
                            self.ghost_suggestion.as_ref(),
                        );
                    }
                    self.apply_pane_actions(ctx, active_idx, act);
                    if let Some((ff, ln)) = flow_jump_target {
                        self.open_file_at_line(ff, ln);
                    }
                }
                    });
            });

        let t_center = t_center_start.elapsed().as_secs_f32() * 1000.0;
        let t_modals_start = std::time::Instant::now();
        self.render_autocomplete_popup(ctx, p);
        self.render_command_palette(ctx, p);
        self.render_settings_window(ctx, p);
        self.render_new_project_modal(ctx, p);
        self.render_clone_modal(ctx, p);
        self.render_update_modal(ctx, p);
        self.render_sf_modals(ctx, p);
        self.render_deploy_workflow_window(ctx, p);
        self.render_harness_gate_window(ctx, p);
        self.toasts.render(ctx, p);
        let t_modals = t_modals_start.elapsed().as_secs_f32() * 1000.0;
        self.last_update_ms = frame_t0.elapsed().as_secs_f32() * 1000.0;
        self.last_frame_breakdown = format!(
            "pre:{t_pre:.1} bars:{t_bars:.1} left:{t_left:.1} right:{t_right:.1} center:{t_center:.1} modals:{t_modals:.1} ms"
        );

        if let Some(out_path) = self.screenshot_out.clone() {
            let captured = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(img) = captured {
                if let Some(parent) = out_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let bytes = encode_rgba_png(&img);
                let _ = std::fs::write(&out_path, bytes);
                self.screenshot_out = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.screenshot_frames += 1;
                ctx.request_repaint();
                if self.screenshot_frames == 20 && !self.screenshot_requested {
                    self.screenshot_requested = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                }
            }
        }
    }
}

fn encode_rgba_png(img: &egui::ColorImage) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }
    fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    let w = img.size[0] as u32;
    let h = img.size[1] as u32;
    let row_bytes = (w as usize) * 4 + 1;
    let mut raw = Vec::with_capacity(row_bytes * (h as usize));
    for y in 0..h as usize {
        raw.push(0); // filter: None
        let row = &img.pixels[y * (w as usize)..(y + 1) * (w as usize)];
        for px in row {
            raw.extend_from_slice(&px.to_array());
        }
    }

    // Zlib stored-blocks wrapper (RFC 1950 + RFC 1951)
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_final = pos + chunk_len == raw.len();
        zlib.push(u8::from(is_final));
        let len_u16 = chunk_len as u16;
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in &raw {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    zlib.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    png
}

