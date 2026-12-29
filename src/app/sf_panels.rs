use super::*;
use crate::harness_bridge::{
    spawn_sf_apex_test_target, spawn_sf_bulk_delete_logs, spawn_sf_cli_template,
    spawn_sf_create_trace_flag, spawn_sf_delete_file_from_org, spawn_sf_delete_trace_flag,
    spawn_sf_deploy_file_list, spawn_sf_diff_against_org, spawn_sf_list_org_metadata,
    spawn_sf_org_login, spawn_sf_org_logout, spawn_sf_org_open, spawn_sf_prettier_format,
    spawn_sf_query_users, spawn_sf_refresh_sobjects, spawn_sf_rest_request,
    spawn_sf_retrieve_metadata_batch, spawn_sf_set_default_org, spawn_sf_soql_query_with_api,
    spawn_sf_trace_flags_list,
};
use crate::sf_api::{global_sf_cancel, sf_api};
use std::path::Path;
use crate::sf_debug_center::{
    find_test_method_at_line, list_anon_apex_scripts, save_anon_apex_script,
    sync_breakpoints_to_checkpoints, DebugLevelPreset,
};
use crate::sf_deploy_list::{
    scan_working_tree_deploy_list, scan_workspace_deploy_list, DeployListMode,
};
use crate::sf_explorers::{
    publish_platform_event, save_soql_library, soql_result_to_csv, soql_result_to_json,
    SavedSoqlQuery, SF_CLI_TEMPLATES,
};
use crate::sf_lwc_apex::{
    create_lwc_css_boilerplate, enable_lwc_preview_in_scratch_def, find_lwc_and_apex_references,
    inspect_prettier_status, install_prettier_apex, launch_lwc_preview, list_lwc_companions,
    resolve_lwc_or_apex_definition, run_prettier_workspace, scaffold_lwc_mock_data,
    toggle_prettier_ast_server, write_recommended_prettier_configs,
};
use crate::sf_perm_builder::{
    create_new_permission_set, fetch_org_object_fields, import_git_changed_components,
    list_permission_files, PermCategory, PermissionDocument,
};

impl SfAgentIdeApp {
    pub(super) fn is_org_write_protected(&self, org: &str) -> bool {
        is_production_org(org, &self.orgs)
            || self
                .persisted_state
                .write_protected_orgs
                .iter()
                .any(|o| o.eq_ignore_ascii_case(org.trim()))
    }

    pub(super) fn toggle_org_write_protection(&mut self, org: &str) {
        let trimmed = org.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if let Some(pos) = self
            .persisted_state
            .write_protected_orgs
            .iter()
            .position(|o| o.eq_ignore_ascii_case(&trimmed))
        {
            self.persisted_state.write_protected_orgs.remove(pos);
            self.toast(
                ToastKind::Info,
                "Write Protection",
                format!("Disabled write-protection for `{trimmed}`."),
            );
        } else {
            self.persisted_state.write_protected_orgs.push(trimmed.clone());
            self.toast(
                ToastKind::Warning,
                "Write Protection",
                format!("Enabled write-protection for `{trimmed}`."),
            );
        }
        save_ide_state(&self.persisted_state);
    }

    pub(super) fn execute_protected_action(&mut self, action: ProtectedOrgAction) {
        match action {
            ProtectedOrgAction::DeployFile(rel) => {
                if let Ok(valid) = validate_sf_file_target(&self.workspace_root, &rel) {
                    self.busy_task = Some(format!("sf deploy {valid}"));
                    self.bottom_tab = BottomTab::Terminal;
                    self.show_terminal = true;
                    spawn_sf_deploy(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                        valid,
                        self.deploy_test_level.clone(),
                        false,
                        self.sf_cli_options.clone(),
                    );
                }
            }
            ProtectedOrgAction::DeployFileList(paths) => {
                self.busy_task = Some(format!("sf deploy {} file(s)", paths.len()));
                self.bottom_tab = BottomTab::Terminal;
                self.show_terminal = true;
                spawn_sf_deploy_file_list(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    paths,
                    false,
                    self.deploy_test_level.clone(),
                    self.sf_cli_options.clone(),
                );
            }
            ProtectedOrgAction::DeleteFile(rel) => {
                self.busy_task = Some(format!("sf delete {rel}"));
                self.bottom_tab = BottomTab::Terminal;
                self.show_terminal = true;
                spawn_sf_delete_file_from_org(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    rel,
                );
            }
            ProtectedOrgAction::DeployPermSet(rel) => {
                if let Ok(valid) = validate_sf_file_target(&self.workspace_root, &rel) {
                    self.busy_task = Some(format!("sf deploy {valid}"));
                    spawn_sf_deploy(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                        valid,
                        "NoTestRun".to_string(),
                        false,
                        self.sf_cli_options.clone(),
                    );
                }
            }
        }
    }

    pub(super) fn refresh_deploy_list(&mut self) {
        self.deploy_list_items = match self.deploy_list_mode {
            DeployListMode::WorkingTree => {
                scan_working_tree_deploy_list(&self.workspace_root, self.pre_select_untracked_deploy)
            }
            DeployListMode::WorkspaceFiles => scan_workspace_deploy_list(&self.workspace_root),
        };
    }

    pub(super) fn trigger_diff_against_org(&mut self, rel_path: String) {
        if self.busy_task.is_some() {
            return;
        }
        self.busy_task = Some(format!("Diff against org: {rel_path}"));
        spawn_sf_diff_against_org(
            self.tx.clone(),
            self.workspace_root.clone(),
            self.selected_org.clone(),
            rel_path,
        );
    }

    pub(super) fn trigger_delete_from_org(&mut self, rel_path: String) {
        if self.busy_task.is_some() {
            return;
        }
        if self.is_deploy_guarded(&self.selected_org) {
            self.protected_org_confirm = Some(ProtectedOrgConfirm {
                org: self.selected_org.clone(),
                reason: "Deleting metadata from a Production or write-protected org requires explicit confirmation.".to_string(),
                action: ProtectedOrgAction::DeleteFile(rel_path),
            });
            return;
        }
        self.execute_protected_action(ProtectedOrgAction::DeleteFile(rel_path));
    }

    pub(super) fn trigger_grant_access_modal(&mut self, component_rel_path: String) {
        self.perm_files = list_permission_files(&self.workspace_root);
        let available = self.perm_files.iter().map(|p| (p.clone(), false)).collect();
        self.grant_access_modal = Some(GrantAccessModalState {
            component_rel_path,
            available_perm_files: available,
        });
    }

    pub(super) fn trigger_lwc_companion_switcher(&mut self) {
        let Some(rel) = self.open_buffers.get(self.active_tab).map(|b| b.file.rel_path.clone()) else {
            return;
        };
        let list = list_lwc_companions(&self.workspace_root, &rel);
        if list.is_empty() {
            self.toast(
                ToastKind::Info,
                "LWC Companion Switcher",
                "Open an LWC file under `/lwc/` to switch companions.",
            );
            return;
        }
        self.lwc_companion_modal = Some(list);
    }

    pub(super) fn trigger_go_to_definition(&mut self) {
        let Some(buf) = self.open_buffers.get(self.active_tab) else {
            return;
        };
        let rel = buf.file.rel_path.clone();
        let line_idx = buf.cursor_line.saturating_sub(1);
        let line_text = buf
            .buf
            .text_cache
            .lines()
            .nth(line_idx)
            .unwrap_or("")
            .to_string();
        let (_, sym) = crate::editor::word_prefix_at(&buf.buf.text_cache, buf.cursor_char_idx);
        if let Some(target) = resolve_lwc_or_apex_definition(&self.workspace_root, &rel, &line_text, &sym) {
            self.open_rel_path_at_line(&target.rel_path, target.line);
            self.toast(ToastKind::Info, "Go to Definition", target.label);
        } else {
            self.toast(ToastKind::Info, "Go to Definition", "No LWC or Apex definition found.");
        }
    }

    pub(super) fn trigger_find_references(&mut self) {
        let Some(buf) = self.open_buffers.get(self.active_tab) else {
            return;
        };
        let (_, sym) = crate::editor::word_prefix_at(&buf.buf.text_cache, buf.cursor_char_idx);
        if sym.trim().is_empty() {
            return;
        }
        let refs = find_lwc_and_apex_references(&self.workspace_root, sym.trim());
        let count = refs.len();
        self.nav_references_results = refs;
        self.left_tab = LeftTab::Search;
        self.show_left_sidebar = true;
        self.toast(
            ToastKind::Info,
            "Find References",
            format!("Found {count} reference(s) for `{}`", sym.trim()),
        );
    }

    pub(super) fn open_rel_path_at_line(&mut self, rel_path: &str, line: usize) {
        if let Some(idx) = self.open_buffers.iter().position(|b| b.file.rel_path == rel_path) {
            self.active_tab = idx;
            self.pending_goto_line = Some(line.max(1));
            self.request_editor_focus = true;
            return;
        }
        let abs = self.workspace_root.join(rel_path);
        if abs.exists() {
            let wf = WorkspaceFile {
                name: abs
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(rel_path)
                    .to_string(),
                rel_path: rel_path.replace('\\', "/"),
                abs_path: abs,
                kind: SfFileKind::from_path(Path::new(rel_path)),
            };
            self.open_file(wf);
            self.pending_goto_line = Some(line.max(1));
        }
    }

    pub(super) fn handle_sf_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl_alt = ctx.input(|i| i.modifiers.ctrl && i.modifiers.alt && !i.modifiers.shift);
        let ctrl_alt_shift = ctx.input(|i| i.modifiers.ctrl && i.modifiers.alt && i.modifiers.shift);

        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::Backspace)) {
            let stopped = global_sf_cancel().cancel_active();
            self.busy_task = None;
            self.toast(
                ToastKind::Warning,
                "SF Operation Cancelled",
                if stopped {
                    "Cancelled running Salesforce operation."
                } else {
                    "Cleared active Salesforce task."
                },
            );
            return;
        }

        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::N)) {
            self.open_scratchpad("anon_scratch", "apex", "// @targetOrg: \nSystem.debug('Hello from Bille\\'s IDE');\n");
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::A)) {
            let code = self
                .open_buffers
                .get(self.active_tab)
                .filter(|b| b.file.rel_path.ends_with(".apex"))
                .map(|b| b.buf.text_cache.clone())
                .unwrap_or_else(|| self.anon_apex_code.clone());
            self.busy_task = Some("sf apex run".to_string());
            spawn_sf_anon_apex(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                code,
            );
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::T))
            && let Some(buf) = self.open_buffers.get(self.active_tab)
                && buf.file.rel_path.to_ascii_lowercase().ends_with(".cls") {
                    let cls_name = buf.file.name.trim_end_matches(".cls").to_string();
                    let target = find_test_method_at_line(&buf.buf.text_cache, buf.cursor_line)
                        .map(|m| format!("{cls_name}.{m}"))
                        .unwrap_or(cls_name);
                    self.busy_task = Some(format!("Run Apex Test {target}"));
                    spawn_sf_apex_test_target(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                        target,
                    );
                }
        if ctrl_alt_shift && ctx.input(|i| i.key_pressed(egui::Key::Q)) {
            self.soql_use_tooling = true;
            self.busy_task = Some("Tooling SOQL".to_string());
            spawn_sf_soql_query_with_api(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                self.soql_query.clone(),
                true,
            );
        } else if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::Q)) {
            let query = self
                .open_buffers
                .get(self.active_tab)
                .filter(|b| b.file.rel_path.ends_with(".soql"))
                .map(|b| b.buf.text_cache.clone())
                .unwrap_or_else(|| self.soql_query.clone());
            self.busy_task = Some("SOQL Query".to_string());
            spawn_sf_soql_query_with_api(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                query,
                self.soql_use_tooling,
            );
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::L)) {
            self.show_org_manager = true;
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::O)) {
            self.trigger_lwc_companion_switcher();
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::E)) {
            self.left_tab = LeftTab::SfDevTools;
            self.sf_devtool_tab = SfDevToolTab::RestExplorer;
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::B)) {
            self.left_tab = LeftTab::SfDevTools;
            self.sf_devtool_tab = SfDevToolTab::PlatformEvents;
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::C)) {
            self.show_cli_launcher = !self.show_cli_launcher;
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::R)) {
            self.busy_task = Some("Refresh SObject index".to_string());
            spawn_sf_refresh_sobjects(self.tx.clone(), self.selected_org.clone());
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::H)) {
            self.busy_task = Some("Fetch Debug Logs".to_string());
            spawn_sf_debug_logs(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
            );
        }
        if ctrl_alt && ctx.input(|i| i.key_pressed(egui::Key::D)) {
            self.left_tab = LeftTab::SfDevTools;
            self.sf_devtool_tab = SfDevToolTab::DebugCenter;
        }
        if ctx.input(|i| i.modifiers.shift && i.key_pressed(egui::Key::F12)) {
            self.trigger_find_references();
        } else if ctx.input(|i| i.key_pressed(egui::Key::F12)) {
            self.trigger_go_to_definition();
        }
    }

    pub(super) fn render_sf_modals(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        // 1. Protected Org Safety Guard Modal
        if let Some(confirm) = self.protected_org_confirm.clone() {
            let mut close = false;
            let mut proceed = false;
            egui::Window::new("Protected Org Safety Guard")
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!("Target Org: {}", confirm.org))
                            .color(p.warning)
                            .strong(),
                    );
                    ui.label(&confirm.reason);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new("Confirm & Execute").fill(p.warning))
                            .clicked()
                        {
                            proceed = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            if proceed {
                self.execute_protected_action(confirm.action);
            }
            if close {
                self.protected_org_confirm = None;
            }
        }

        // 1b. Folder Deployment Guard Modal (matching deployGuardServer.ts)
        if let Some(guard) = self.folder_deploy_guard.clone() {
            let mut close = false;
            let mut proceed = false;
            egui::Window::new("Folder Deployment Guard")
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .default_width(460.0)
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "You are about to {} an entire directory to `{}`.",
                            guard.action_label, guard.org
                        ))
                        .color(p.warning)
                        .strong(),
                    );
                    ui.add_space(4.0);
                    ui.monospace(RichText::new(format!("Folder: {}", guard.folder_rel_path)).color(p.on_surface));
                    ui.monospace(
                        RichText::new(format!(
                            "Deployable components: {} (excluding -meta.xml companions)",
                            guard.component_count
                        ))
                        .color(p.accent_cyan),
                    );
                    if !guard.sample_files.is_empty() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Sample files:").color(p.on_surface_variant).size(10.5));
                        for s in guard.sample_files.iter().take(5) {
                            ui.monospace(RichText::new(format!("  • {s}")).size(10.5));
                        }
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("Cancel (Recommended)").strong()).fill(p.primary_container))
                            .clicked()
                        {
                            close = true;
                        }
                        if ui
                            .add(egui::Button::new(RichText::new(format!("{} Folder Anyway", guard.action_label)).color(p.surface_lowest)).fill(p.warning))
                            .clicked()
                        {
                            proceed = true;
                            close = true;
                        }
                    });
                });
            if proceed {
                self.execute_protected_action(guard.action);
            }
            if close {
                self.folder_deploy_guard = None;
            }
        }

        // 2. Salesforce Org Browser (matching orgManagerWebview.ts)
        if self.show_org_manager {
            let mut open = self.show_org_manager;
            let mut toggle_prot: Option<String> = None;
            let total_orgs = self.orgs.len();
            let sandbox_count = self.orgs.iter().filter(|o| o.org_type.eq_ignore_ascii_case("sandbox")).count();
            let scratch_count = self.orgs.iter().filter(|o| o.org_type.eq_ignore_ascii_case("scratch")).count();
            let protected_count = self.orgs.iter().filter(|o| self.is_org_write_protected(o.display_name())).count();

            egui::Window::new("Salesforce Org Browser")
                .open(&mut open)
                .default_size([760.0, 500.0])
                .order(egui::Order::Foreground)
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    // Stats chips row
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("Total: {total_orgs}")).strong().size(11.0));
                        ui.separator();
                        let active_lbl = if self.selected_org.is_empty() { "None" } else { self.selected_org.as_str() };
                        ui.label(RichText::new(format!("★ Active: {active_lbl}")).color(p.success).strong().size(11.0));
                        ui.separator();
                        ui.label(RichText::new(format!("Sandboxes: {sandbox_count}")).color(p.warning).size(11.0));
                        ui.separator();
                        ui.label(RichText::new(format!("Scratch: {scratch_count}")).color(p.secondary).size(11.0));
                        ui.separator();
                        ui.label(RichText::new(format!("🛡 Protected: {protected_count}")).color(p.accent_cyan).size(11.0));
                    });
                    ui.add_space(4.0);

                    // Search + filter pills + Refresh
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.org_browser_search)
                                .hint_text("Search alias or username...")
                                .desired_width(210.0),
                        );
                        for filt in ["All", "Prod", "Sandbox", "Scratch"] {
                            if ui.selectable_label(self.org_browser_filter == filt, filt).clicked() {
                                self.org_browser_filter = filt.to_string();
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("🔄 Refresh").clicked() {
                                spawn_sf_org_list(self.tx.clone());
                            }
                        });
                    });
                    ui.add_space(4.0);

                    // Add Org bar
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Alias:");
                        ui.add(egui::TextEdit::singleline(&mut self.org_login_alias).desired_width(110.0));
                        ui.label("URL:");
                        ui.add(egui::TextEdit::singleline(&mut self.org_login_url).desired_width(200.0));
                        if ui.button("🔑 Authorize (Browser)").clicked() {
                            spawn_sf_org_login(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.org_login_alias.clone(),
                                self.org_login_url.clone(),
                            );
                        }
                        if ui.small_button("+ Production").clicked() {
                            self.org_login_url = "https://login.salesforce.com".to_string();
                        }
                        if ui.small_button("+ Sandbox").clicked() {
                            self.org_login_url = "https://test.salesforce.com".to_string();
                        }
                    });
                    ui.separator();

                    let q = self.org_browser_search.to_lowercase();
                    egui::ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                        for org in self.orgs.clone() {
                            let name = org.display_name().to_string();
                            let is_sandbox = org.org_type.eq_ignore_ascii_case("sandbox");
                            let is_scratch = org.org_type.eq_ignore_ascii_case("scratch");
                            let is_prod = !is_sandbox && !is_scratch;
                            match self.org_browser_filter.as_str() {
                                "Prod" if !is_prod => continue,
                                "Sandbox" if !is_sandbox => continue,
                                "Scratch" if !is_scratch => continue,
                                _ => {}
                            }
                            if !q.is_empty()
                                && !name.to_lowercase().contains(&q)
                                && !org.username.to_lowercase().contains(&q)
                            {
                                continue;
                            }
                            let is_active = self.selected_org == name;
                            let protected = self.is_org_write_protected(&name);
                            let stripe_col = if is_active {
                                p.success
                            } else if is_scratch {
                                p.secondary
                            } else if is_sandbox {
                                p.warning
                            } else {
                                p.primary
                            };
                            egui::Frame::new()
                                .fill(if is_active { p.surface_high } else { p.surface })
                                .stroke(Stroke::new(1.0_f32, if is_active { p.success } else { p.outline_variant }))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (stripe_r, _) = ui.allocate_exact_size(egui::vec2(4.0, 26.0), egui::Sense::hover());
                                        ui.painter().rect_filled(stripe_r, 2.0, stripe_col);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.strong(&name);
                                                if is_active {
                                                    ui.label(RichText::new("★ Target Org").color(p.success).size(10.5));
                                                }
                                                if org.is_default_username {
                                                    ui.label(RichText::new("[CLI Default]").color(p.accent_cyan).size(9.8));
                                                }
                                                if protected {
                                                    ui.label(RichText::new("🛡 Protected").color(p.warning).size(10.5));
                                                }
                                                ui.weak(format!("[{}]", org.org_type));
                                            });
                                            let status_suffix = if org.connected_status.is_empty() {
                                                String::new()
                                            } else {
                                                format!(" · {}", org.connected_status)
                                            };
                                            ui.weak(format!("{}{status_suffix}", org.username));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("🗑").on_hover_text("Disconnect / Log Out Org").clicked() {
                                                spawn_sf_org_logout(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    name.clone(),
                                                );
                                            }
                                            if ui.small_button("💻 DevConsole").clicked() {
                                                spawn_sf_org_open(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    name.clone(),
                                                    Some("/_ui/common/apex/debug/ApexCSIPage".to_string()),
                                                );
                                            }
                                            if ui.small_button("⚙ Setup").clicked() {
                                                spawn_sf_org_open(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    name.clone(),
                                                    Some("/lightning/setup/SetupOneHome/home".to_string()),
                                                );
                                            }
                                            if ui.small_button("🌐 Open").clicked() {
                                                spawn_sf_org_open(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    name.clone(),
                                                    None,
                                                );
                                            }
                                            if ui
                                                .small_button(if protected { "🛡 Protected" } else { "Protect" })
                                                .clicked()
                                            {
                                                toggle_prot = Some(name.clone());
                                            }
                                            if ui.small_button("★ Set Default").clicked() {
                                                self.set_selected_org(name.clone());
                                                spawn_sf_set_default_org(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    name.clone(),
                                                );
                                            }
                                            if !is_active && ui.small_button("Use").clicked() {
                                                self.set_selected_org(name.clone());
                                            }
                                        });
                                    });
                                });
                            ui.add_space(4.0);
                        }
                    });
                });
            self.show_org_manager = open;
            if let Some(org) = toggle_prot {
                self.toggle_org_write_protection(&org);
            }
        }

        // 3. Diff Against Org Modal
        if let Some(diff_state) = self.org_diff_modal.clone() {
            let mut close = false;
            egui::Window::new(format!("Diff Against Org: {}", diff_state.rel_path))
                .default_size([820.0, 520.0])
                .order(egui::Order::Foreground)
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Org Modified By: {} · {}",
                            diff_state.org_modified_by, diff_state.org_modified_date
                        ))
                        .color(p.accent_cyan),
                    );
                    ui.separator();
                    ui.columns(2, |cols| {
                        cols[0].strong("Local Workspace");
                        egui::ScrollArea::vertical().id_salt("diff_local_scroll").max_height(380.0).show(&mut cols[0], |ui| {
                            ui.monospace(&diff_state.local_content);
                        });
                        cols[1].strong("Org Version");
                        egui::ScrollArea::vertical().id_salt("diff_org_scroll").max_height(380.0).show(&mut cols[1], |ui| {
                            ui.monospace(&diff_state.org_content);
                        });
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Insert Conflict Markers in Editor").clicked() {
                            let merged = crate::sf_deploy_list::format_conflict_markers(
                                &diff_state.local_content,
                                &diff_state.org_content,
                                &self.selected_org,
                            );
                            let abs = self.workspace_root.join(&diff_state.rel_path);
                            let _ = std::fs::write(&abs, &merged);
                            self.open_rel_path_at_line(&diff_state.rel_path, 1);
                            close = true;
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            if close {
                self.org_diff_modal = None;
            }
        }

        // 4. Grant Access in Permission Set / Profile Modal
        if let Some(mut modal) = self.grant_access_modal.take() {
            let mut close = false;
            let mut apply = false;
            egui::Window::new("Grant Access in Permission Set / Profile")
                .default_size([480.0, 360.0])
                .order(egui::Order::Foreground)
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    ui.label(format!("Component: {}", modal.component_rel_path));
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                        for (path, checked) in &mut modal.available_perm_files {
                            ui.checkbox(checked, path.as_str());
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Grant Access").clicked() {
                            apply = true;
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            if apply {
                let mut updated = 0usize;
                for (perm_rel, checked) in &modal.available_perm_files {
                    if *checked {
                        let abs = self.workspace_root.join(perm_rel);
                        if let Ok(xml) = std::fs::read_to_string(&abs) {
                            let mut doc = PermissionDocument::parse_xml(perm_rel, &xml);
                            if doc.grant_component(&modal.component_rel_path).is_ok() {
                                let _ = std::fs::write(&abs, doc.to_xml());
                                updated += 1;
                            }
                        }
                    }
                }
                self.toast(
                    ToastKind::Success,
                    "Permission Builder",
                    format!("Granted access in {updated} Permission Set/Profile file(s)."),
                );
            }
            if !close {
                self.grant_access_modal = Some(modal);
            }
        }

        // 5. LWC Companion Switcher Modal
        if let Some(list) = self.lwc_companion_modal.clone() {
            let mut close = false;
            egui::Window::new("LWC Companion Switcher")
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    for (label, rel, exists) in list {
                        ui.horizontal(|ui| {
                            if exists {
                                if ui.button(format!("Open {label}")).clicked() {
                                    self.open_rel_path_at_line(&rel, 1);
                                    close = true;
                                }
                            } else if label == "CSS" {
                                if ui.button("Create CSS (:host boilerplate)").clicked() {
                                    if let Ok(created) =
                                        create_lwc_css_boilerplate(&self.workspace_root, &rel)
                                    {
                                        self.open_rel_path_at_line(&created, 1);
                                    }
                                    close = true;
                                }
                            } else {
                                ui.weak(format!("{label} (missing)"));
                            }
                        });
                    }
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            if close {
                self.lwc_companion_modal = None;
            }
        }

        // 6. Salesforce CLI Commands Launcher Modal
        if self.show_cli_launcher {
            let mut open = self.show_cli_launcher;
            let mut run_args: Option<Vec<String>> = None;
            egui::Window::new("Salesforce CLI Commands Launcher")
                .open(&mut open)
                .default_size([520.0, 360.0])
                .order(egui::Order::Foreground)
                .frame(modal_window_frame(ctx, p))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Filter:");
                        ui.add(egui::TextEdit::singleline(&mut self.cli_launcher_filter).desired_width(320.0));
                    });
                    ui.separator();
                    let q = self.cli_launcher_filter.to_ascii_lowercase();
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for tpl in SF_CLI_TEMPLATES {
                            if !q.is_empty()
                                && !tpl.label.to_ascii_lowercase().contains(&q)
                                && !tpl.description.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                if ui.button(tpl.label).clicked() {
                                    run_args = Some(tpl.args.iter().map(|s| s.to_string()).collect());
                                }
                                ui.weak(tpl.description);
                            });
                        }
                    });
                });
            self.show_cli_launcher = open;
            if let Some(args) = run_args {
                self.show_cli_launcher = false;
                self.bottom_tab = BottomTab::Terminal;
                self.show_terminal = true;
                spawn_sf_cli_template(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    args,
                );
            }
        }
    }

    fn sf_tool_meta(tab: SfDevToolTab) -> (&'static str, &'static str) {
        match tab {
            SfDevToolTab::Soql => ("SOQL Query Workbench", "Query records, inspect results & export"),
            SfDevToolTab::Describe => ("Describe SObject", "Inspect fields, types & relationships"),
            SfDevToolTab::AnonApex => ("Anonymous Apex", "Execute Apex snippets & inspect debug output"),
            SfDevToolTab::DeployList => ("Deploy List", "Monitor recent org deployments & validations"),
            SfDevToolTab::RetrieveMetadata => ("Org Metadata", "Browse & retrieve metadata components"),
            SfDevToolTab::DebugCenter => ("Debug & TraceFlags", "Manage TraceFlags & read Apex debug logs"),
            SfDevToolTab::RestExplorer => ("REST Explorer", "Test Salesforce & custom Apex REST endpoints"),
            SfDevToolTab::PlatformEvents => ("Platform Events", "Subscribe to channels & publish test events"),
            SfDevToolTab::AsyncMonitor => ("Async Apex Monitor", "Inspect Queueables, Batches & Scheduled Jobs"),
            SfDevToolTab::OrgCompare => ("Org Compare", "Compare cached org schemas & metadata drift"),
            SfDevToolTab::BulkStudio => ("Bulk API 2.0 Studio", "CSV mapping & Bulk v2 ingest jobs"),
            SfDevToolTab::PermBuilder => ("PermSet Builder", "Edit Permission Sets & 2D field-level matrix"),
            SfDevToolTab::Generators => ("Apex & LWC Generators", "Scaffold classes, triggers & LWC bundles"),
            SfDevToolTab::PrettierHub => ("Prettier & LWC", "Format LWC/Apex & check Prettier status"),
        }
    }

    pub(super) fn render_sf_devtools_workspace(&mut self, ui: &mut egui::Ui, p: CobaltForgePalette) {
        let is_dark = self.theme_preset.is_dark();
        let divider = p.subtle_divider(is_dark);
        // Left: Flush Categorized Tool Rail using SidePanel
        egui::SidePanel::left("sf_devtools_rail")
            .resizable(false)
            .exact_width(196.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(10)),
            )
            .show_inside(ui, |ui| {
                let rail_r = ui.max_rect().expand2(egui::vec2(10.0, 10.0));
                ui.painter().line_segment(
                    [egui::pos2(rail_r.right(), rail_r.top()), egui::pos2(rail_r.right(), rail_r.bottom())],
                    Stroke::new(1.0_f32, divider),
                );
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("SF DevTools")
                            .strong()
                            .color(p.on_surface)
                            .size(12.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(p.surface_high)
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("10")
                                        .monospace()
                                        .color(p.secondary)
                                        .size(10.0),
                                );
                            });
                    });
                });
                ui.add_space(6.0);

                egui::TopBottomPanel::bottom("sf_devtools_rail_footer")
                    .resizable(false)
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| {
                        ui.separator();
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let org_name = if self.selected_org.is_empty() {
                                "DevSandbox"
                            } else {
                                self.selected_org.as_str()
                            };
                            let (dot_rect, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 3.2, p.success);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(org_name)
                                        .monospace()
                                        .color(p.on_surface_variant)
                                        .size(10.0),
                                )
                                .truncate(),
                            );
                        });
                    });

                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("sf_devtools_rail_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let categories: [(&str, &[(SfDevToolTab, &str)]); 4] = [
                                    (
                                        "DATA",
                                        &[
                                            (SfDevToolTab::Soql, "SOQL"),
                                            (SfDevToolTab::Describe, "Describe"),
                                            (SfDevToolTab::BulkStudio, "Bulk API 2.0"),
                                        ],
                                    ),
                                    (
                                        "CODE & DEBUG",
                                        &[
                                            (SfDevToolTab::AnonApex, "Anon Apex"),
                                            (SfDevToolTab::DebugCenter, "Debug & TraceFlags"),
                                            (SfDevToolTab::Generators, "Generators"),
                                            (SfDevToolTab::PrettierHub, "Prettier & LWC"),
                                        ],
                                    ),
                                    (
                                        "APIS & EVENTS",
                                        &[
                                            (SfDevToolTab::RestExplorer, "REST Explorer"),
                                            (SfDevToolTab::PlatformEvents, "Platform Events"),
                                            (SfDevToolTab::AsyncMonitor, "Async Jobs"),
                                        ],
                                    ),
                                    (
                                        "ORG & SECURITY",
                                        &[
                                            (SfDevToolTab::DeployList, "Deploy List"),
                                            (SfDevToolTab::RetrieveMetadata, "Org Metadata"),
                                            (SfDevToolTab::OrgCompare, "Org Compare"),
                                            (SfDevToolTab::PermBuilder, "PermSet Builder"),
                                        ],
                                    ),
                                ];

                                let pinned_tools: &[(SfDevToolTab, &str)] = &[
                                    (SfDevToolTab::Soql, "SOQL"),
                                    (SfDevToolTab::AnonApex, "Anon Apex"),
                                    (SfDevToolTab::DebugCenter, "Debug & TraceFlags"),
                                    (SfDevToolTab::DeployList, "Deploy List"),
                                ];
                                ui.label(
                                    RichText::new("PINNED")
                                        .color(p.outline)
                                        .size(9.5)
                                        .strong(),
                                );
                                ui.add_space(2.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                                    for (ptab, plabel) in pinned_tools {
                                        let active = self.sf_devtool_tab == *ptab;
                                        let btn = egui::Button::new(
                                            RichText::new(*plabel)
                                                .color(if active { p.primary } else { p.on_surface_variant })
                                                .size(10.0),
                                        )
                                        .fill(p.surface_high)
                                        .corner_radius(egui::CornerRadius::same(4))
                                        .stroke(Stroke::NONE)
                                        .small();
                                        if ui.add(btn).clicked() {
                                            self.sf_devtool_tab = *ptab;
                                        }
                                    }
                                });
                                ui.add_space(6.0);

                                for (ci, (cat, items)) in categories.iter().enumerate() {
                                    if ci > 0 {
                                        ui.add_space(8.0);
                                    }
                                    ui.label(
                                        RichText::new(*cat)
                                            .color(p.outline)
                                            .size(9.5)
                                            .strong(),
                                    );
                                    ui.add_space(3.0);
                                    let cat_accent = match *cat {
                                        "APIS & EVENTS" => p.secondary,
                                        "CODE & DEBUG" => p.primary,
                                        _ => p.accent_cyan,
                                    };
                                    for (tab, label) in *items {
                                        let active = self.sf_devtool_tab == *tab;
                                        let badge = match *tab {
                                            SfDevToolTab::Soql => {
                                                self.soql_result.as_ref().map(|r| r.total_size.to_string())
                                            }
                                            SfDevToolTab::Describe if !self.describe_fields.is_empty() => {
                                                Some(self.describe_fields.len().to_string())
                                            }
                                            SfDevToolTab::AsyncMonitor if !self.async_jobs.is_empty() => {
                                                Some(self.async_jobs.len().to_string())
                                            }
                                            SfDevToolTab::PlatformEvents if !self.pe_events.is_empty() => {
                                                Some(self.pe_events.len().to_string())
                                            }
                                            SfDevToolTab::PermBuilder if !self.perm_files.is_empty() => {
                                                Some(self.perm_files.len().to_string())
                                            }
                                            _ => None,
                                        };

                                        let row_w = ui.available_width();
                                        let (rect, resp) = ui.allocate_exact_size(
                                            egui::vec2(row_w, 25.0),
                                            egui::Sense::click(),
                                        );
                                        if active {
                                            ui.painter().rect_filled(rect, 4.0, p.surface_high);
                                            let accent = egui::Rect::from_min_size(
                                                rect.min,
                                                egui::vec2(2.5, rect.height()),
                                            );
                                            ui.painter().rect_filled(accent, 1.0, cat_accent);
                                        } else if resp.hovered() {
                                            ui.painter().rect_filled(rect, 4.0, p.surface_low);
                                        }

                                        let text_color =
                                            if active { p.on_surface } else { p.on_surface_variant };
                                        ui.painter().text(
                                            egui::pos2(rect.left() + 8.0, rect.center().y),
                                            egui::Align2::LEFT_CENTER,
                                            *label,
                                            egui::FontId::proportional(11.0),
                                            text_color,
                                        );
                                        if let Some(b) = badge {
                                            ui.painter().text(
                                                egui::pos2(rect.right() - 6.0, rect.center().y),
                                                egui::Align2::RIGHT_CENTER,
                                                b,
                                                egui::FontId::monospace(10.0),
                                                if active { cat_accent } else { p.outline },
                                            );
                                        }

                                        if resp.clicked() {
                                            self.sf_devtool_tab = *tab;
                                            if *tab == SfDevToolTab::DeployList
                                                && self.deploy_list_items.is_empty()
                                            {
                                                self.refresh_deploy_list();
                                            }
                                            if *tab == SfDevToolTab::PermBuilder {
                                                self.perm_files =
                                                    list_permission_files(&self.workspace_root);
                                            }
                                        }
                                    }
                                }
                            });
                    });
            });

        // Right: Workbench inside CentralPanel (flush tonal planes)
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(Margin::same(0)))
            .show_inside(ui, |ui| {
                let (title, subtitle) = Self::sf_tool_meta(self.sf_devtool_tab);
                let cat_prefix = match self.sf_devtool_tab {
                    SfDevToolTab::Soql | SfDevToolTab::Describe | SfDevToolTab::BulkStudio => "DATA",
                    SfDevToolTab::AnonApex
                    | SfDevToolTab::DebugCenter
                    | SfDevToolTab::Generators
                    | SfDevToolTab::PrettierHub => "CODE & DEBUG",
                    SfDevToolTab::RestExplorer
                    | SfDevToolTab::PlatformEvents
                    | SfDevToolTab::AsyncMonitor => "APIS & EVENTS",
                    SfDevToolTab::DeployList
                    | SfDevToolTab::RetrieveMetadata
                    | SfDevToolTab::OrgCompare
                    | SfDevToolTab::PermBuilder => "ORG & SECURITY",
                };
                let is_prod = crate::sf_devtools::is_production_org(&self.selected_org, &self.orgs)
                    || self.is_org_write_protected(&self.selected_org);

                // Unified Flush DevTool Header
                let header_resp = egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.monospace(
                                RichText::new(format!("{cat_prefix} /"))
                                    .color(p.on_surface_variant)
                                    .size(11.0),
                            );
                            ui.label(
                                RichText::new(title)
                                    .strong()
                                    .color(p.on_surface)
                                    .size(13.0),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let org_label = if self.selected_org.is_empty() {
                                    "DevSandbox"
                                } else {
                                    self.selected_org.as_str()
                                };
                                let org_col = if is_prod { p.error } else { p.accent_cyan };
                                egui::Frame::new()
                                    .fill(p.surface_high)
                                    .stroke(egui::Stroke::new(1.0_f32, org_col.gamma_multiply(0.5)))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(6, 2))
                                    .show(ui, |ui| {
                                        let pill = if is_prod {
                                            format!("PROD: {org_label}")
                                        } else {
                                            org_label.to_string()
                                        };
                                        ui.label(
                                            RichText::new(pill)
                                                .monospace()
                                                .color(org_col)
                                                .size(10.0),
                                        );
                                    });

                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Pin to AI")
                                                .color(p.secondary)
                                                .size(10.5)
                                                .strong(),
                                        )
                                        .stroke(egui::Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.5)))
                                        .small(),
                                    )
                                    .on_hover_text("Send current DevTool context to Agent Chat")
                                    .clicked()
                                {
                                    self.agent_prompt = match self.sf_devtool_tab {
                                        SfDevToolTab::Soql => format!(
                                            "Help with this SOQL query on @org:\n```sql\n{}\n```",
                                            self.soql_query
                                        ),
                                        SfDevToolTab::Describe => {
                                            let obj = if self.described_sobject_name.is_empty() {
                                                self.describe_sobject.clone()
                                            } else {
                                                self.described_sobject_name.clone()
                                            };
                                            self.toggle_pinned_sobject(&obj);
                                            format!("Use @SObject:{obj} on @org to help me with ")
                                        }
                                        SfDevToolTab::AnonApex => format!(
                                            "Review this Anonymous Apex + @Log:latest on @org:\n```apex\n{}\n```",
                                            self.anon_apex_code
                                        ),
                                        _ => format!("Assist with {title} on @org"),
                                    };
                                    self.show_right_panel = true;
                                    self.right_panel_tab = crate::app::RightPanelTab::Chat;
                                }

                                if let Some(task) = &self.busy_task {
                                    ui.label(
                                        RichText::new(format!("Running: {task}"))
                                            .monospace()
                                            .color(p.warning)
                                            .size(10.5),
                                    );
                                }
                            });
                        });
                        ui.label(
                            RichText::new(subtitle)
                                .color(p.on_surface_variant)
                                .size(10.5),
                        );
                    })
                    .response;
                ui.painter().line_segment(
                    [header_resp.rect.left_bottom(), header_resp.rect.right_bottom()],
                    Stroke::new(1.0_f32, divider),
                );

                // Tool Body Surface filling remaining height cleanly
                egui::Frame::new()
                    .fill(p.surface_lowest)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::ZERO)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("sf_devtools_workbench_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                self.render_sf_devtools_body(ui, p);
                            });
                    });
            });
    }

    pub(super) fn render_sf_devtools_body(&mut self, ui: &mut egui::Ui, p: CobaltForgePalette) {
        match self.sf_devtool_tab {
            SfDevToolTab::Soql => {
                let is_dark = self.theme_preset.is_dark();
                let divider = p.subtle_divider(is_dark);
                let avail_w = ui.available_width();
                let show_side = avail_w > 600.0;
                let side_w = if show_side { 224.0_f32 } else { 0.0_f32 };
                let editor_w = if show_side {
                    (avail_w - side_w - 24.0).max(240.0)
                } else {
                    avail_w
                };

                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(editor_w, 134.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(editor_w);
                            egui::Frame::new()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.0_f32, divider))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal_top(|ui| {
                                        let line_cnt = self.soql_query.lines().count().max(1);
                                        ui.vertical(|ui| {
                                            ui.set_min_width(18.0);
                                            for n in 1..=line_cnt.min(4) {
                                                ui.monospace(RichText::new(format!("{n}")).color(p.outline).size(11.5));
                                            }
                                        });
                                        let mut soql_layouter = |ui: &egui::Ui, text: &str, wrap_w: f32| {
                                            let mut job = egui::text::LayoutJob::default();
                                            job.wrap.max_width = wrap_w;
                                            let font_id = egui::FontId::monospace(12.5);
                                            for token in text.split_inclusive(|c: char| !c.is_alphanumeric() && c != '_') {
                                                let word = token.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_');
                                                let sep = &token[word.len()..];
                                                let kw = matches!(
                                                    word.to_ascii_uppercase().as_str(),
                                                    "SELECT" | "FROM" | "WHERE" | "AND" | "OR" | "NOT" | "IN" | "ORDER" | "BY" | "ASC" | "DESC" | "LIMIT" | "OFFSET" | "GROUP" | "HAVING" | "FIND" | "RETURNING"
                                                );
                                                let col = if kw {
                                                    p.primary
                                                } else if !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) {
                                                    p.warning
                                                } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                                                    p.secondary
                                                } else {
                                                    p.on_surface
                                                };
                                                if !word.is_empty() {
                                                    job.append(word, 0.0, egui::TextFormat::simple(font_id.clone(), col));
                                                }
                                                if !sep.is_empty() {
                                                    job.append(sep, 0.0, egui::TextFormat::simple(font_id.clone(), p.on_surface_variant));
                                                }
                                            }
                                            ui.fonts(|f| f.layout_job(job))
                                        };
                                        ui.add(
                                            egui::TextEdit::multiline(&mut self.soql_query)
                                                .frame(false)
                                                .layouter(&mut soql_layouter)
                                                .desired_rows(3)
                                                .desired_width((editor_w - 44.0).max(140.0)),
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                let run_btn = egui::Button::new(
                                    RichText::new("▶ Run Query").color(p.on_primary_container).strong().size(11.5),
                                )
                                .fill(p.primary_container)
                                .corner_radius(egui::CornerRadius::same(6))
                                .min_size(egui::vec2(0.0, 26.0))
                                .stroke(Stroke::NONE);
                                if ui.add_enabled(self.busy_task.is_none(), run_btn).clicked() {
                                    self.busy_task = Some("SOQL Query".to_string());
                                    spawn_sf_soql_query_with_api(
                                        self.tx.clone(),
                                        self.workspace_root.clone(),
                                        self.selected_org.clone(),
                                        self.soql_query.clone(),
                                        self.soql_use_tooling,
                                    );
                                }
                                ui.scope(|ui| {
                                    ui.visuals_mut().widgets.inactive.bg_fill = p.surface_high;
                                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.outline);
                                    ui.checkbox(&mut self.soql_use_tooling, "Tooling API");
                                });
                                if !self.schema_cache.sobjects.is_empty() {
                                    ui.menu_button("Insert SObject", |ui| {
                                        for name in self.schema_cache.cached_sobject_names() {
                                            if ui.button(&name).clicked() {
                                                self.soql_query = format!("SELECT Id, Name FROM {name} LIMIT 25");
                                                ui.close_menu();
                                            }
                                        }
                                    });
                                    let detected_obj = self
                                        .soql_query
                                        .split_whitespace()
                                        .skip_while(|w| !w.eq_ignore_ascii_case("FROM"))
                                        .nth(1)
                                        .unwrap_or(self.describe_sobject.as_str())
                                        .to_string();
                                    if let Some(schema) = self.schema_cache.get_case_insensitive(&detected_obj) {
                                        let field_names: Vec<String> =
                                            schema.fields.iter().take(40).map(|f| f.name.clone()).collect();
                                        ui.menu_button(format!("+ Field ({})", schema.name), |ui| {
                                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                                for fname in field_names {
                                                    if ui.button(&fname).clicked() {
                                                        if let Some(from_idx) = self.soql_query.to_ascii_uppercase().find(" FROM ") {
                                                            self.soql_query.insert_str(from_idx, &format!(", {fname}"));
                                                        } else {
                                                            self.soql_query.push_str(&format!(" {fname}"));
                                                        }
                                                        ui.close_menu();
                                                    }
                                                }
                                            });
                                        });
                                    }
                                }
                                if crate::ui::components::secondary_button(ui, "SOSL", p)
                                    .on_hover_text("Insert SOSL search template")
                                    .clicked()
                                {
                                    self.soql_query = "FIND {Acme*} IN ALL FIELDS RETURNING Account(Id, Name), Contact(Id, Email)".to_string();
                                }
                                egui::Frame::new()
                                    .fill(p.surface)
                                    .stroke(Stroke::new(1.0_f32, divider))
                                    .corner_radius(egui::CornerRadius::same(5))
                                    .inner_margin(Margin::symmetric(6, 3))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.soql_save_name)
                                                .frame(false)
                                                .hint_text("Save query name...")
                                                .desired_width(120.0),
                                        );
                                    });
                                if crate::ui::components::secondary_button(ui, "Save", p).clicked()
                                    && !self.soql_save_name.trim().is_empty()
                                {
                                    self.soql_library.push(SavedSoqlQuery {
                                        name: self.soql_save_name.trim().to_string(),
                                        soql: self.soql_query.clone(),
                                        use_tooling: self.soql_use_tooling,
                                    });
                                    let _ = save_soql_library(&self.workspace_root, &self.soql_library);
                                    self.soql_save_name.clear();
                                }
                            });
                            ui.add_space(6.0);
                            egui::Frame::new()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.0_f32, divider))
                                .corner_radius(egui::CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("AI Query").color(p.secondary).size(10.5).strong());
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.soql_nl_prompt)
                                                .frame(false)
                                                .hint_text("Describe query in plain language (uses cached org schema)...")
                                                .desired_width((editor_w - 220.0).max(120.0)),
                                        );
                                        let ask_btn = egui::Button::new(
                                            RichText::new("Ask Agent to write SOQL")
                                                .color(p.on_secondary_container)
                                                .size(10.5)
                                                .strong(),
                                        )
                                        .fill(p.secondary_container)
                                        .corner_radius(egui::CornerRadius::same(5))
                                        .stroke(Stroke::NONE);
                                        if ui
                                            .add_enabled(!self.soql_nl_prompt.trim().is_empty(), ask_btn)
                                            .clicked()
                                        {
                                            let nl = self.soql_nl_prompt.trim().to_string();
                                            let mut obj_tags = String::new();
                                            for sobj in self.agent_pinned_sobjects.iter().take(4) {
                                                obj_tags.push_str(&format!(" @SObject:{sobj}"));
                                            }
                                            self.agent_prompt = format!(
                                                "Write a valid Salesforce SOQL query for: {nl}. Use @org{obj_tags} and explain any fields/relationships."
                                            );
                                            self.show_right_panel = true;
                                            self.right_panel_tab = crate::app::RightPanelTab::Chat;
                                            self.dispatch_agent();
                                        }
                                    });
                                });
                        },
                    );

                    if show_side {
                        ui.add_space(4.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(side_w, 146.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                egui::Frame::new()
                                    .fill(p.surface)
                                    .stroke(Stroke::new(1.0_f32, divider))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_width((side_w - 24.0).max(120.0));
                                        ui.set_min_height(126.0);
                                        ui.label(
                                            RichText::new("SAVED QUERIES")
                                                .color(p.on_surface_variant)
                                                .size(9.5)
                                                .strong(),
                                        );
                                        ui.add_space(4.0);
                                        if self.soql_library.is_empty() {
                                            ui.label(
                                                RichText::new("No saved queries yet.")
                                                    .color(p.outline)
                                                    .size(10.5),
                                            );
                                        } else {
                                            egui::ScrollArea::vertical()
                                                .id_salt("soql_saved_sidebar")
                                                .max_height(82.0)
                                                .show(ui, |ui| {
                                                    for saved in self.soql_library.clone() {
                                                        let btn = egui::Button::new(
                                                            RichText::new(&saved.name)
                                                                .color(p.on_surface)
                                                                .size(10.5),
                                                        )
                                                        .fill(p.surface_high)
                                                        .min_size(egui::vec2(ui.available_width(), 22.0));
                                                        if ui.add(btn).clicked() {
                                                            self.soql_query = saved.soql;
                                                            self.soql_use_tooling = saved.use_tooling;
                                                        }
                                                    }
                                                });
                                        }
                                    });
                            },
                        );
                    }
                });

                if !show_side && !self.soql_library.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("Library:");
                        for saved in self.soql_library.clone() {
                            if ui.small_button(&saved.name).clicked() {
                                self.soql_query = saved.soql;
                                self.soql_use_tooling = saved.use_tooling;
                            }
                        }
                    });
                }

                if let Some(res) = &self.soql_result {
                    ui.add_space(8.0);
                    ui.separator();
                    let row_filter_lower = self.soql_result_filter.trim().to_ascii_lowercase();
                    let filtered_rows: Vec<usize> = res
                        .rows
                        .iter()
                        .enumerate()
                        .filter(|(_, row)| {
                            row_filter_lower.is_empty()
                                || row.iter().any(|c| c.to_ascii_lowercase().contains(&row_filter_lower))
                        })
                        .map(|(i, _)| i)
                        .collect();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Results")
                                .strong()
                                .color(p.on_surface)
                                .size(11.5),
                        );
                        ui.label(
                            RichText::new(format!("{} / {} rows", filtered_rows.len(), res.total_size))
                                .monospace()
                                .color(p.success)
                                .size(10.5),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.soql_result_filter)
                                .hint_text("Filter rows...")
                                .desired_width(140.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Export JSON").clicked() {
                                ui.ctx().copy_text(soql_result_to_json(&res.columns, &res.rows));
                            }
                            if ui.small_button("Export CSV").clicked() {
                                ui.ctx().copy_text(soql_result_to_csv(&res.columns, &res.rows));
                            }
                        });
                    });
                    egui::ScrollArea::horizontal()
                        .id_salt("soql_h_scroll")
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("soql_grid_scroll")
                                .max_height(320.0)
                                .show_rows(ui, 18.0, filtered_rows.len(), |ui, row_range| {
                                    egui::Grid::new("soql_result_grid")
                                        .striped(true)
                                        .show(ui, |ui| {
                                            for col in &res.columns {
                                                ui.strong(col);
                                            }
                                            ui.end_row();
                                            for &row_idx in &filtered_rows[row_range] {
                                                let row = &res.rows[row_idx];
                                                for (ci, cell) in row.iter().enumerate() {
                                                    let is_id = res.columns.get(ci).is_some_and(|c| c == "Id")
                                                        && (cell.len() == 15 || cell.len() == 18);
                                                    if is_id {
                                                        if ui.link(cell).clicked() {
                                                            spawn_sf_org_open(
                                                                self.tx.clone(),
                                                                self.workspace_root.clone(),
                                                                self.selected_org.clone(),
                                                                Some(format!("/{cell}")),
                                                            );
                                                        }
                                                    } else {
                                                        ui.monospace(cell);
                                                    }
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                        });
                } else {
                    ui.add_space(12.0);
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, divider))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(Margin::same(0))
                        .show(ui, |ui| {
                            let hdr_resp = egui::Frame::new()
                                .fill(p.surface_high)
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.columns(5, |cols| {
                                        for (idx, col) in ["Id", "Name", "Industry", "Type"].iter().enumerate() {
                                            cols[idx].monospace(RichText::new(*col).color(p.on_surface_variant).strong().size(11.0));
                                        }
                                        cols[4].horizontal(|ui| {
                                            ui.monospace(RichText::new("LastModifiedDate").color(p.on_surface_variant).strong().size(11.0));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(RichText::new("0 rows").color(p.outline).monospace().size(10.5));
                                            });
                                        });
                                    });
                                })
                                .response;
                            ui.painter().line_segment(
                                [hdr_resp.rect.left_bottom(), hdr_resp.rect.right_bottom()],
                                Stroke::new(1.0_f32, divider),
                            );
                            egui::Frame::new()
                                .fill(Color32::TRANSPARENT)
                                .inner_margin(Margin::symmetric(16, 40))
                                .show(ui, |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new("Run query to inspect live Salesforce records")
                                                .color(p.on_surface_variant)
                                                .size(12.0),
                                        );
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new("Results support instant filtering, CSV/JSON export, and clickable 18-char Record Id links.")
                                                .color(p.outline)
                                                .size(10.5),
                                        );
                                    });
                                });
                        });
                }
            }
            SfDevToolTab::Describe => {
                ui.horizontal(|ui| {
                    ui.label("SObject:");
                    ui.add(egui::TextEdit::singleline(&mut self.describe_sobject).desired_width(140.0));
                    if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Describe")).clicked() {
                        self.busy_task = Some(format!("describe {}", self.describe_sobject));
                        spawn_sf_describe_sobject(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            self.selected_org.clone(),
                            self.describe_sobject.clone(),
                        );
                    }
                    ui.label("Filter:");
                    ui.add(egui::TextEdit::singleline(&mut self.describe_filter).desired_width(160.0));
                    if ui.small_button("Refresh SObject Index (Ctrl+Alt+R)").clicked() {
                        spawn_sf_refresh_sobjects(self.tx.clone(), self.selected_org.clone());
                    }
                    let target_sobj = if self.described_sobject_name.is_empty() {
                        self.describe_sobject.clone()
                    } else {
                        self.described_sobject_name.clone()
                    };
                    let is_pinned = !target_sobj.is_empty()
                        && self
                            .agent_pinned_sobjects
                            .iter()
                            .any(|s| s.eq_ignore_ascii_case(&target_sobj));
                    let pin_lbl = if is_pinned { "Pinned to AI ✓" } else { "Pin to AI" };
                    if ui
                        .add_enabled(!target_sobj.is_empty(), egui::Button::new(pin_lbl).small())
                        .on_hover_text("Pin this SObject's cached schema contract to AI Context")
                        .clicked()
                    {
                        self.toggle_pinned_sobject(&target_sobj);
                    }
                    if !self.schema_cache.sobjects.is_empty() {
                        ui.small(format!("Cached: {}", self.schema_cache.sobjects.len()));
                    }
                });
                let filter_lower = self.describe_filter.to_lowercase();
                let filtered_indices: Vec<usize> = self
                    .describe_fields
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| {
                        filter_lower.is_empty()
                            || f.name.to_lowercase().contains(&filter_lower)
                            || f.label.to_lowercase().contains(&filter_lower)
                    })
                    .map(|(i, _)| i)
                    .collect();
                egui::ScrollArea::vertical()
                    .id_salt("describe_scroll")
                    .max_height(120.0)
                    .show_rows(ui, 18.0, filtered_indices.len(), |ui, range| {
                        for &idx in &filtered_indices[range] {
                            let f = &self.describe_fields[idx];
                            ui.monospace(format!(
                                "{} ({}) : {} [{}]",
                                f.name,
                                f.label,
                                f.field_type,
                                if f.custom { "custom" } else { "std" }
                            ));
                        }
                    });
            }
            SfDevToolTab::AnonApex => {
                let is_prod = crate::sf_devtools::is_production_org(&self.selected_org, &self.orgs)
                    || self.is_org_write_protected(&self.selected_org);
                if is_prod {
                    egui::Frame::new()
                        .fill(p.error.gamma_multiply(0.12))
                        .stroke(egui::Stroke::new(1.0_f32, p.error.gamma_multiply(0.5)))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "PROD GUARD: '{}' is write-protected. Unlock below to run Anonymous Apex.",
                                        self.selected_org
                                    ))
                                    .color(p.error)
                                    .size(10.5)
                                    .strong(),
                                );
                                ui.checkbox(&mut self.anon_prod_unlocked, "Unlock Prod Execution");
                            });
                        });
                    ui.add_space(4.0);
                }
                let can_exec = self.busy_task.is_none() && (!is_prod || self.anon_prod_unlocked);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.anon_apex_code)
                            .desired_rows(4)
                            .desired_width(440.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    ui.vertical(|ui| {
                        if ui.add_enabled(can_exec, egui::Button::new("Execute Apex")).clicked() {
                            self.busy_task = Some("sf apex run".to_string());
                            spawn_sf_anon_apex(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.selected_org.clone(),
                                self.anon_apex_code.clone(),
                            );
                        }
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.anon_script_name)
                                    .desired_width(90.0),
                            );
                            if ui.small_button("Save Script").clicked()
                                && save_anon_apex_script(
                                    &self.workspace_root,
                                    &self.anon_script_name,
                                    &self.anon_apex_code,
                                )
                                .is_ok()
                                {
                                    self.anon_saved_scripts =
                                        list_anon_apex_scripts(&self.workspace_root);
                                }
                        });
                        if !self.anon_saved_scripts.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for s in self.anon_saved_scripts.clone() {
                                    if ui.small_button(&s).clicked() {
                                        let p = self
                                            .workspace_root
                                            .join(".billes-ide")
                                            .join("apex-scripts")
                                            .join(&s);
                                        if let Ok(txt) = std::fs::read_to_string(p) {
                                            self.anon_apex_code = txt;
                                        }
                                    }
                                }
                            });
                        }
                    });
                });
                ui.horizontal(|ui| {
                    for f in ["All", "Tree", "Limits", "USER_DEBUG", "Exceptions"] {
                        if ui
                            .selectable_label(self.anon_log_filter == f, f)
                            .clicked()
                        {
                            self.anon_log_filter = f.to_string();
                        }
                    }
                    if let Some(parsed) = &self.anon_apex_parsed
                        && let Some(bn) = &parsed.top_bottleneck
                    {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Send bottleneck to Agent").clicked() {
                                self.agent_prompt = format!(
                                    "Analyze and optimize this Apex debug log bottleneck on @org:\n{bn}\n\n@Log:latest"
                                );
                                self.show_right_panel = true;
                                self.right_panel_tab = crate::app::RightPanelTab::Chat;
                            }
                        });
                    }
                });
                let mut send_node_prompt: Option<String> = None;
                egui::ScrollArea::vertical()
                    .id_salt("anon_apex_scroll")
                    .max_height(150.0)
                    .show(ui, |ui| {
                        if let Some(parsed) = &self.anon_apex_parsed {
                            match self.anon_log_filter.as_str() {
                                "Tree" => {
                                    if parsed.execution_tree.is_empty() {
                                        ui.weak("No execution tree frames found in log.");
                                    } else {
                                        let total_frames = parsed.execution_tree.len();
                                        if self.anon_replay_idx >= total_frames {
                                            self.anon_replay_idx = 0;
                                        }
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new("Replay:").color(p.secondary).size(10.0).strong());
                                            if ui.small_button("◀ Step").clicked() && self.anon_replay_idx > 0 {
                                                self.anon_replay_idx -= 1;
                                            }
                                            if ui.small_button("Step ▶").clicked() && self.anon_replay_idx + 1 < total_frames {
                                                self.anon_replay_idx += 1;
                                            }
                                            if ui.small_button("Next SOQL").clicked()
                                                && let Some(pos) = parsed.execution_tree[self.anon_replay_idx + 1..]
                                                    .iter()
                                                    .position(|n| n.kind == "SOQL")
                                            {
                                                self.anon_replay_idx += 1 + pos;
                                            }
                                            if ui.small_button("Next DML").clicked()
                                                && let Some(pos) = parsed.execution_tree[self.anon_replay_idx + 1..]
                                                    .iter()
                                                    .position(|n| n.kind == "DML")
                                            {
                                                self.anon_replay_idx += 1 + pos;
                                            }
                                            ui.monospace(RichText::new(format!("{}/{}", self.anon_replay_idx + 1, total_frames)).size(10.0));
                                        });
                                        for (n_idx, node) in parsed.execution_tree.iter().enumerate() {
                                            let is_replay_cur = n_idx == self.anon_replay_idx;
                                            let row_bg = if is_replay_cur {
                                                p.surface_high
                                            } else {
                                                egui::Color32::TRANSPARENT
                                            };
                                            egui::Frame::new().fill(row_bg).inner_margin(egui::Margin::symmetric(2, 1)).show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.add_space((node.depth.min(10) * 12) as f32);
                                                let badge_col = match node.kind.as_str() {
                                                    "SOQL" => p.warning,
                                                    "DML" => p.error,
                                                    "FLOW" => p.accent_cyan,
                                                    _ => p.primary,
                                                };
                                                ui.monospace(RichText::new(format!("[{}]", node.kind)).color(badge_col).size(10.0).strong());
                                                ui.monospace(RichText::new(&node.label).color(p.on_surface).size(10.5));
                                                if node.duration_ns > 0 {
                                                    ui.monospace(
                                                        RichText::new(format!("{:.1}ms", node.duration_ns as f64 / 1_000_000.0))
                                                            .color(if node.is_bottleneck { p.warning } else { p.on_surface_variant })
                                                            .size(10.0),
                                                    );
                                                }
                                                if node.is_bottleneck && ui.small_button("→ Agent").clicked() {
                                                    send_node_prompt = Some(format!(
                                                        "Inspect this {} node from Apex debug log (line {}, {:.1} ms): `{}`\n@Log:latest @org",
                                                        node.kind,
                                                        node.line_number,
                                                        node.duration_ns as f64 / 1_000_000.0,
                                                        node.label
                                                    ));
                                                }
                                            });
                                            });
                                        }
                                    }
                                }
                                "USER_DEBUG" => {
                                    for l in &parsed.user_debugs {
                                        ui.monospace(RichText::new(l).color(p.accent_cyan));
                                    }
                                }
                                "Limits" => {
                                    if !parsed.limit_bars.is_empty() {
                                        for bar in &parsed.limit_bars {
                                            let ratio = bar.ratio();
                                            let col = if ratio >= 0.8 {
                                                p.error
                                            } else if ratio >= 0.5 {
                                                p.warning
                                            } else {
                                                p.success
                                            };
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(&bar.name).size(10.5).color(p.on_surface));
                                                ui.add(
                                                    egui::ProgressBar::new(ratio)
                                                        .desired_width(140.0)
                                                        .fill(col)
                                                        .text(format!("{} / {}", bar.used, bar.max)),
                                                );
                                            });
                                        }
                                    }
                                    for l in &parsed.governor_limits {
                                        ui.monospace(RichText::new(l).color(p.secondary));
                                    }
                                }
                                "Exceptions" => {
                                    for l in &parsed.exceptions {
                                        ui.monospace(RichText::new(l).color(p.error));
                                    }
                                }
                                _ => {
                                    ui.monospace(&self.anon_apex_output);
                                }
                            }
                        } else if !self.anon_apex_output.is_empty() {
                            ui.monospace(&self.anon_apex_output);
                        }
                    });
                if let Some(prompt) = send_node_prompt {
                    self.agent_prompt = prompt;
                    self.show_right_panel = true;
                    self.right_panel_tab = crate::app::RightPanelTab::Chat;
                }
            }
            SfDevToolTab::DeployList => {
                // Dual-mode Cockpit Header (matching deployComponentsWebview.ts)
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::DeployList, "🚀 Deploy Mode");
                    ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::RetrieveMetadata, "⬇ Retrieve Mode");
                    ui.separator();
                    let org_lbl = if self.selected_org.is_empty() { "Not Connected" } else { self.selected_org.as_str() };
                    ui.monospace(RichText::new(format!("Target: {org_lbl}")).color(p.accent_cyan).size(10.8));
                });
                ui.separator();

                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(
                            self.deploy_list_mode == DeployListMode::WorkingTree,
                            "Working Tree (Git)",
                        )
                        .clicked()
                    {
                        self.deploy_list_mode = DeployListMode::WorkingTree;
                        self.refresh_deploy_list();
                    }
                    if ui
                        .selectable_label(
                            self.deploy_list_mode == DeployListMode::WorkspaceFiles,
                            "Workspace Files (No Git)",
                        )
                        .clicked()
                    {
                        self.deploy_list_mode = DeployListMode::WorkspaceFiles;
                        self.refresh_deploy_list();
                    }
                    if ui
                        .checkbox(&mut self.pre_select_untracked_deploy, "Pre-select untracked")
                        .changed()
                    {
                        self.persisted_state.pre_select_untracked_deploy =
                            Some(self.pre_select_untracked_deploy);
                        save_ide_state(&self.persisted_state);
                        self.refresh_deploy_list();
                    }
                    if ui.small_button("🔄 Scan").clicked() {
                        self.refresh_deploy_list();
                    }
                    if ui.checkbox(&mut self.sf_cli_options.deploy_guard_enabled, "Deploy Guard").changed() {
                        self.persist_sf_cli_options();
                    }
                    if ui.checkbox(&mut self.sf_cli_options.check_conflicts, "Check Conflicts").changed() {
                        self.persist_sf_cli_options();
                    }
                    if ui.small_button("CLI Options...").clicked() {
                        self.settings_open = true;
                        self.settings_tab = 4;
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.deploy_search_filter)
                            .hint_text("Search components...")
                            .desired_width(180.0),
                    );
                    if self.deploy_list_mode == DeployListMode::WorkingTree {
                        for f in ["All", "Git Tracked", "Untracked"] {
                            if ui.selectable_label(self.deploy_status_filter == f, f).clicked() {
                                self.deploy_status_filter = f.to_string();
                            }
                        }
                    }
                    if ui.small_button("Select All").clicked() {
                        for i in &mut self.deploy_list_items {
                            i.selected = true;
                        }
                    }
                    if ui.small_button("Deselect All").clicked() {
                        for i in &mut self.deploy_list_items {
                            i.selected = false;
                        }
                    }
                    let selected: Vec<String> = self
                        .deploy_list_items
                        .iter()
                        .filter(|i| i.selected)
                        .map(|i| i.rel_path.clone())
                        .collect();
                    if ui
                        .add_enabled(
                            !selected.is_empty() && self.busy_task.is_none(),
                            egui::Button::new(format!("Validate ({})", selected.len())),
                        )
                        .clicked()
                    {
                        self.busy_task = Some("Validate List".to_string());
                        spawn_sf_deploy_file_list(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            self.selected_org.clone(),
                            selected.clone(),
                            true,
                            self.deploy_test_level.clone(),
                            self.sf_cli_options.clone(),
                        );
                    }
                    if ui
                        .add_enabled(
                            !selected.is_empty() && self.busy_task.is_none(),
                            egui::Button::new(RichText::new(format!("🚀 Deploy ({})", selected.len())).strong()).fill(p.primary_container),
                        )
                        .clicked()
                    {
                        if self.is_deploy_guarded(&self.selected_org) {
                            self.protected_org_confirm = Some(ProtectedOrgConfirm {
                                org: self.selected_org.clone(),
                                reason: format!(
                                    "Deploying {} selected component(s) to protected org `{}`.",
                                    selected.len(),
                                    self.selected_org
                                ),
                                action: ProtectedOrgAction::DeployFileList(selected),
                            });
                        } else {
                            self.execute_protected_action(ProtectedOrgAction::DeployFileList(
                                selected,
                            ));
                        }
                    }
                });

                // Group by metadata_type with category-level checkbox & (selected/total)
                let q = self.deploy_search_filter.to_lowercase();
                let status_f = self.deploy_status_filter.as_str();
                let mut grouped: std::collections::BTreeMap<String, Vec<usize>> = std::collections::BTreeMap::new();
                for (idx, item) in self.deploy_list_items.iter().enumerate() {
                    if self.deploy_list_mode == DeployListMode::WorkingTree {
                        if status_f == "Git Tracked" && item.untracked {
                            continue;
                        }
                        if status_f == "Untracked" && !item.untracked {
                            continue;
                        }
                    }
                    if !q.is_empty()
                        && !item.rel_path.to_lowercase().contains(&q)
                        && !item.metadata_type.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    grouped.entry(item.metadata_type.clone()).or_default().push(idx);
                }

                let mut open_rel: Option<String> = None;
                let mut diff_rel: Option<String> = None;
                egui::ScrollArea::vertical()
                    .id_salt("deploy_list_scroll")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        if grouped.is_empty() {
                            ui.weak("No matching deployable components.");
                        }
                        for (cat, indices) in grouped {
                            let sel_n = indices.iter().filter(|&&i| self.deploy_list_items[i].selected).count();
                            let tot_n = indices.len();
                            let mut all_checked = tot_n > 0 && sel_n == tot_n;
                            egui::CollapsingHeader::new(
                                RichText::new(format!("{cat} ({sel_n}/{tot_n})"))
                                    .color(p.on_surface)
                                    .strong()
                                    .size(11.0),
                            )
                            .id_salt(format!("deploy_cat_{cat}"))
                            .default_open(true)
                            .show(ui, |ui| {
                                if ui.checkbox(&mut all_checked, "Toggle category").changed() {
                                    for &i in &indices {
                                        self.deploy_list_items[i].selected = all_checked;
                                    }
                                }
                                for &i in &indices {
                                    let item = &mut self.deploy_list_items[i];
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut item.selected, "");
                                        let badge_col = if item.untracked { p.accent_cyan } else { p.warning };
                                        ui.monospace(RichText::new(format!("[{}]", item.git_status)).color(badge_col).size(10.2));
                                        ui.monospace(RichText::new(&item.rel_path).size(10.8));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("👁 Diff").clicked() {
                                                diff_rel = Some(item.rel_path.clone());
                                            }
                                            if ui.small_button("📄 Open").clicked() {
                                                open_rel = Some(item.rel_path.clone());
                                            }
                                        });
                                    });
                                }
                            });
                        }
                    });
                if let Some(rel) = open_rel {
                    self.open_rel_path_at_line(&rel, 1);
                }
                if let Some(rel) = diff_rel {
                    self.trigger_diff_against_org(rel);
                }
            }
            SfDevToolTab::RetrieveMetadata => {
                // Dual-mode Cockpit Header
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::DeployList, "🚀 Deploy Mode");
                    ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::RetrieveMetadata, "⬇ Retrieve Mode");
                    ui.separator();
                    let org_lbl = if self.selected_org.is_empty() { "Not Connected" } else { self.selected_org.as_str() };
                    ui.monospace(RichText::new(format!("Target: {org_lbl}")).color(p.accent_cyan).size(10.8));
                });
                ui.separator();

                ui.horizontal_wrapped(|ui| {
                    ui.label("Type:");
                    egui::ComboBox::from_id_salt("retrieve_meta_type_combo")
                        .selected_text(&self.org_metadata_type)
                        .width(175.0)
                        .show_ui(ui, |ui| {
                            for mt in [
                                "ApexClass",
                                "ApexTrigger",
                                "LightningComponentBundle",
                                "Flow",
                                "CustomObject",
                                "CustomField",
                                "PermissionSet",
                                "Profile",
                                "Layout",
                                "FlexiPage",
                                "CustomTab",
                                "CustomLabels",
                            ] {
                                ui.selectable_value(&mut self.org_metadata_type, mt.to_string(), mt);
                            }
                        });
                    if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("🔄 List Org Metadata")).clicked() {
                        self.busy_task = Some(format!("List {}", self.org_metadata_type));
                        spawn_sf_list_org_metadata(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            self.selected_org.clone(),
                            self.org_metadata_type.clone(),
                        );
                    }
                    let specs: Vec<String> = self
                        .org_metadata_rows
                        .iter()
                        .filter(|r| r.selected)
                        .map(|r| format!("{}:{}", r.metadata_type, r.full_name))
                        .collect();
                    if ui
                        .add_enabled(
                            !specs.is_empty() && self.busy_task.is_none(),
                            egui::Button::new(RichText::new(format!("⬇ Retrieve Selected ({})", specs.len())).strong()).fill(p.primary_container),
                        )
                        .clicked()
                    {
                        self.busy_task = Some("Retrieve metadata".to_string());
                        spawn_sf_retrieve_metadata_batch(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            self.selected_org.clone(),
                            specs,
                            self.sf_cli_options.clone(),
                        );
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.retrieve_search_filter)
                            .hint_text("Search name or author...")
                            .desired_width(180.0),
                    );
                    for f in ["All", "Only Not in Branch ★", "Only In Branch"] {
                        if ui.selectable_label(self.retrieve_status_filter == f, f).clicked() {
                            self.retrieve_status_filter = f.to_string();
                        }
                    }
                    if ui.small_button("Select All").clicked() {
                        for r in &mut self.org_metadata_rows {
                            r.selected = true;
                        }
                    }
                    if ui.small_button("Deselect All").clicked() {
                        for r in &mut self.org_metadata_rows {
                            r.selected = false;
                        }
                    }
                });

                let q = self.retrieve_search_filter.to_lowercase();
                let sf = self.retrieve_status_filter.as_str();
                let mut open_local: Option<String> = None;
                let mut diff_local: Option<String> = None;
                let mut retrieve_one: Option<String> = None;

                egui::ScrollArea::vertical()
                    .id_salt("org_meta_grid_scroll")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        egui::Grid::new("org_meta_table")
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong("");
                                ui.strong("Component");
                                ui.strong("Branch Status");
                                ui.strong("Last Modified By");
                                ui.strong("Date");
                                ui.strong("Actions");
                                ui.end_row();

                                for row in &mut self.org_metadata_rows {
                                    if sf == "Only Not in Branch ★"
                                        && row.branch_status != crate::sf_deploy_list::OrgBranchStatus::NotInBranch
                                    {
                                        continue;
                                    }
                                    if sf == "Only In Branch"
                                        && row.branch_status == crate::sf_deploy_list::OrgBranchStatus::NotInBranch
                                    {
                                        continue;
                                    }
                                    if !q.is_empty()
                                        && !row.full_name.to_lowercase().contains(&q)
                                        && !row.last_modified_by.to_lowercase().contains(&q)
                                    {
                                        continue;
                                    }

                                    ui.checkbox(&mut row.selected, "");
                                    ui.monospace(RichText::new(&row.full_name).size(10.8));
                                    let st_col = match row.branch_status {
                                        crate::sf_deploy_list::OrgBranchStatus::InBranch => p.success,
                                        crate::sf_deploy_list::OrgBranchStatus::NotInBranch => p.accent_cyan,
                                        crate::sf_deploy_list::OrgBranchStatus::OrgNewer => p.warning,
                                    };
                                    ui.monospace(RichText::new(row.branch_status.badge()).color(st_col).size(10.2));
                                    ui.label(RichText::new(&row.last_modified_by).size(10.5));
                                    ui.monospace(RichText::new(&row.last_modified_date).color(p.on_surface_variant).size(10.0));
                                    ui.horizontal(|ui| {
                                        if row.branch_status != crate::sf_deploy_list::OrgBranchStatus::NotInBranch
                                            && !row.file_name.is_empty()
                                        {
                                            if ui.small_button("📄").on_hover_text("Open local file").clicked() {
                                                open_local = Some(row.file_name.clone());
                                            }
                                            if ui.small_button("👁").on_hover_text("Diff against org").clicked() {
                                                diff_local = Some(row.file_name.clone());
                                            }
                                        }
                                        if ui.small_button("⬇").on_hover_text("Retrieve component").clicked() {
                                            retrieve_one = Some(format!("{}:{}", row.metadata_type, row.full_name));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });

                if let Some(rel) = open_local {
                    self.open_rel_path_at_line(&rel, 1);
                }
                if let Some(rel) = diff_local {
                    self.trigger_diff_against_org(rel);
                }
                if let Some(spec) = retrieve_one && self.busy_task.is_none() {
                    self.busy_task = Some(format!("Retrieve {spec}"));
                    spawn_sf_retrieve_metadata_batch(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                        vec![spec],
                        self.sf_cli_options.clone(),
                    );
                }
            }
            SfDevToolTab::DebugCenter => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Preset:");
                    for preset in DebugLevelPreset::ALL {
                        if ui
                            .selectable_label(self.debug_preset == *preset, preset.label())
                            .clicked()
                        {
                            self.debug_preset = *preset;
                        }
                    }
                    ui.label("Mins:");
                    ui.add(egui::DragValue::new(&mut self.debug_duration_mins).range(15..=1440));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("🔴 Myself (TraceFlag)").clicked()
                        && let Ok(sess) = sf_api().get_session(&self.selected_org) {
                            spawn_sf_create_trace_flag(
                                self.tx.clone(),
                                self.selected_org.clone(),
                                sess.user_id,
                                "USER_DEBUG".to_string(),
                                self.debug_preset,
                                self.debug_duration_mins,
                            );
                        }
                    if let Some(buf) = self.open_buffers.get(self.active_tab)
                        && (buf.file.rel_path.ends_with(".cls") || buf.file.rel_path.ends_with(".trigger"))
                        && ui.small_button("⚡ Trace Active Class").clicked()
                        && let Ok(sess) = sf_api().get_session(&self.selected_org) {
                            spawn_sf_create_trace_flag(
                                self.tx.clone(),
                                self.selected_org.clone(),
                                sess.user_id,
                                "CLASS_TRACING".to_string(),
                                DebugLevelPreset::ClassTracingFocused,
                                self.debug_duration_mins,
                            );
                        }
                    if ui.small_button("🔄 Refresh TraceFlags").clicked() {
                        spawn_sf_trace_flags_list(self.tx.clone(), self.selected_org.clone());
                    }
                    if ui.small_button("Sync Breakpoints -> Checkpoints").clicked()
                        && let Some(buf) = self.open_buffers.get(self.active_tab) {
                            let rel = buf.file.rel_path.clone();
                            let lines: Vec<usize> = buf.buf.breakpoints.iter().copied().collect();
                            match sync_breakpoints_to_checkpoints(&self.selected_org, &rel, &lines) {
                                Ok(n) => self.toast(
                                    ToastKind::Success,
                                    "Checkpoints",
                                    format!("Synced {n} checkpoint(s)."),
                                ),
                                Err(e) => self.toast(ToastKind::Error, "Checkpoints", e),
                            }
                        }
                    if ui.small_button("Bulk Delete Logs").clicked() {
                        let ids: Vec<String> = self.sf_debug_logs.iter().map(|l| l.id.clone()).collect();
                        spawn_sf_bulk_delete_logs(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            self.selected_org.clone(),
                            ids,
                        );
                    }
                    ui.checkbox(&mut self.debug_tail_active, "Tail Logs");
                });
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.org_users_search)
                            .hint_text("Search org user...")
                            .desired_width(180.0),
                    );
                    if ui.small_button("Search Users").clicked() {
                        spawn_sf_query_users(
                            self.tx.clone(),
                            self.selected_org.clone(),
                            self.org_users_search.clone(),
                        );
                    }
                    for (uid, uname) in self.org_users_results.clone().into_iter().take(4) {
                        if ui.small_button(format!("Trace {uname}")).clicked() {
                            spawn_sf_create_trace_flag(
                                self.tx.clone(),
                                self.selected_org.clone(),
                                uid,
                                "USER_DEBUG".to_string(),
                                self.debug_preset,
                                self.debug_duration_mins,
                            );
                        }
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("trace_flags_scroll")
                    .max_height(80.0)
                    .show(ui, |ui| {
                        for tf in self.trace_flags.clone() {
                            ui.horizontal(|ui| {
                                ui.monospace(format!(
                                    "{} · {} · {} · exp {}",
                                    tf.traced_entity_id,
                                    tf.log_type,
                                    tf.debug_level_name,
                                    tf.expiration_date
                                ));
                                if ui.small_button("Stop").clicked() {
                                    spawn_sf_delete_trace_flag(
                                        self.tx.clone(),
                                        self.selected_org.clone(),
                                        tf.id,
                                    );
                                }
                            });
                        }
                    });
            }
            SfDevToolTab::RestExplorer => {
                // Auto-discover live SObjects, root resources & @RestResource endpoints on org change / first open
                if self.rest_discovered_org != self.selected_org && self.busy_task.is_none() {
                    self.rest_discovered_org = self.selected_org.clone();
                    self.busy_task = Some("Discover REST APIs".to_string());
                    crate::harness_bridge::spawn_sf_discover_rest_explorer(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                    );
                }

                let categories = crate::sf_explorers::build_standard_endpoints(
                    &self.rest_api_version,
                    &self.rest_sobject,
                    &self.rest_root_resources,
                    &self.rest_sobjects,
                );
                let std_total: usize = categories.iter().map(|(_, items)| items.len()).sum();
                let cust_total = self.rest_custom_endpoints.len();
                let hist_total = self.rest_history.len();

                // Top Header Bar (matching apiExplorerWebview.ts)
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.rest_top_tab, 0, format!("Standard API ({std_total})"));
                    ui.selectable_value(&mut self.rest_top_tab, 1, format!("Custom API (@RestResource) ({cust_total})"));
                    ui.selectable_value(&mut self.rest_top_tab, 2, format!("History ({hist_total})"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("🔄 Refresh")).clicked() {
                            self.busy_task = Some("Discover REST APIs".to_string());
                            crate::harness_bridge::spawn_sf_discover_rest_explorer(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.selected_org.clone(),
                            );
                        }
                        ui.add(egui::TextEdit::singleline(&mut self.rest_api_version).desired_width(52.0));
                        ui.weak("API:");
                    });
                });
                ui.separator();

                let avail_w = ui.available_width();
                let left_w = (avail_w * 0.34).clamp(240.0, 320.0);
                let right_w = (avail_w - left_w - 14.0).max(280.0);

                ui.horizontal_top(|ui| {
                    // LEFT SIDEBAR: Active SObject + Quick Pills + Search + Method Filters + 9 Categorized Accordions
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 430.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(left_w);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Active SObject Target").strong().size(10.5));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.weak(format!("{} Std · {} Custom", self.rest_sobjects.len(), cust_total));
                                });
                            });
                            egui::ComboBox::from_id_salt("rest_sobject_combo_v2")
                                .selected_text(&self.rest_sobject)
                                .width(left_w - 8.0)
                                .show_ui(ui, |ui| {
                                    if self.rest_sobjects.is_empty() {
                                        for obj in ["Account", "Contact", "Opportunity", "Lead", "Case", "Order", "Product2", "Task", "User"] {
                                            ui.selectable_value(&mut self.rest_sobject, obj.to_string(), obj);
                                        }
                                    } else {
                                        for s in self.rest_sobjects.iter().take(200) {
                                            ui.selectable_value(
                                                &mut self.rest_sobject,
                                                s.name.clone(),
                                                format!("{} — {}", s.name, s.label),
                                            );
                                        }
                                    }
                                });
                            ui.horizontal_wrapped(|ui| {
                                for obj in ["Account", "Contact", "Opportunity", "Lead", "Case", "Order", "Product2", "Task", "User"] {
                                    if ui.selectable_label(self.rest_sobject == obj, RichText::new(obj).size(10.0)).clicked() {
                                        self.rest_sobject = obj.to_string();
                                    }
                                }
                            });
                            ui.add(
                                egui::TextEdit::singleline(&mut self.rest_search)
                                    .hint_text("Search endpoints or any SObject...")
                                    .desired_width(left_w - 8.0),
                            );
                            ui.horizontal_wrapped(|ui| {
                                for mf in ["ALL", "GET", "POST", "PATCH", "PUT", "DELETE"] {
                                    if ui.selectable_label(self.rest_method_filter == mf, RichText::new(mf).size(9.8)).clicked() {
                                        self.rest_method_filter = mf.to_string();
                                    }
                                }
                            });
                            ui.separator();

                            let q = self.rest_search.to_lowercase();
                            let mf = self.rest_method_filter.as_str();
                            let mut open_custom_file: Option<(String, usize)> = None;

                            egui::ScrollArea::vertical()
                                .id_salt("rest_left_nav_scroll")
                                .max_height(290.0)
                                .show(ui, |ui| match self.rest_top_tab {
                                    0 => {
                                        for (idx, (cat_title, items)) in categories.iter().enumerate() {
                                            let filtered: Vec<&crate::sf_explorers::ApiEndpointItem> = items
                                                .iter()
                                                .filter(|it| {
                                                    (mf == "ALL" || it.method == mf)
                                                        && (q.is_empty()
                                                            || it.name.to_lowercase().contains(&q)
                                                            || it.path.to_lowercase().contains(&q))
                                                })
                                                .collect();
                                            if !q.is_empty() && filtered.is_empty() {
                                                continue;
                                            }
                                            egui::CollapsingHeader::new(
                                                RichText::new(format!("{cat_title} ({})", filtered.len()))
                                                    .color(p.on_surface)
                                                    .strong()
                                                    .size(10.2),
                                            )
                                            .id_salt(format!("rest_cat_{idx}"))
                                            .default_open(idx == 1 || !q.is_empty())
                                            .show(ui, |ui| {
                                                for ep in filtered.into_iter().take(120) {
                                                    let m_col = match ep.method.as_str() {
                                                        "GET" => p.success,
                                                        "POST" => p.primary,
                                                        "PATCH" | "PUT" => p.warning,
                                                        "DELETE" => p.error,
                                                        _ => p.on_surface_variant,
                                                    };
                                                    ui.horizontal(|ui| {
                                                        ui.monospace(RichText::new(format!("{:<6}", ep.method)).color(m_col).size(9.5));
                                                        let selected = self.rest_path == ep.path && self.rest_method == ep.method;
                                                        if ui.selectable_label(selected, RichText::new(&ep.name).size(10.2)).clicked() {
                                                            if ep.category == "directory"
                                                                && let Some(so) = &ep.sobject_name
                                                            {
                                                                self.rest_sobject = so.clone();
                                                            }
                                                            self.rest_method = ep.method.clone();
                                                            self.rest_path = ep.path.clone();
                                                            self.rest_selected_title = ep.name.clone();
                                                            self.rest_selected_desc = ep.description.clone();
                                                        }
                                                    });
                                                }
                                            });
                                        }
                                    }
                                    1 => {
                                        if self.rest_custom_endpoints.is_empty() {
                                            ui.weak("No @RestResource Apex classes found.");
                                        }
                                        for ep in &self.rest_custom_endpoints {
                                            if !q.is_empty()
                                                && !ep.name.to_lowercase().contains(&q)
                                                && !ep.path.to_lowercase().contains(&q)
                                            {
                                                continue;
                                            }
                                            ui.horizontal(|ui| {
                                                ui.monospace(RichText::new(&ep.method).color(p.primary).size(9.8));
                                                if ui.selectable_label(self.rest_path == ep.path, &ep.name).clicked() {
                                                    self.rest_method = ep.method.clone();
                                                    self.rest_path = ep.path.clone();
                                                    self.rest_selected_title = ep.name.clone();
                                                    self.rest_selected_desc = ep.description.clone();
                                                }
                                                if let (Some(fp), Some(ln)) = (&ep.file_path, ep.line_number)
                                                    && ui.small_button("📄").on_hover_text("Open Apex class").clicked()
                                                {
                                                    open_custom_file = Some((fp.clone(), ln));
                                                }
                                            });
                                        }
                                    }
                                    _ => {
                                        if self.rest_history.is_empty() {
                                            ui.weak("No requests sent yet.");
                                        }
                                        for (m, path, org) in self.rest_history.clone() {
                                            if ui.selectable_label(false, format!("[{m}] {path} ({org})")).clicked() {
                                                self.rest_method = m;
                                                self.rest_path = path;
                                            }
                                        }
                                    }
                                });
                            if let Some((fp, ln)) = open_custom_file {
                                self.open_rel_path_at_line(&fp, ln);
                            }
                        },
                    );

                    ui.add_space(6.0);

                    // RIGHT WORKBENCH: Endpoint Title + Method/URL/Send + Request Tabs + Response Tabs
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, 430.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(right_w);
                            ui.label(RichText::new(&self.rest_selected_title).strong().size(12.5));
                            ui.label(RichText::new(&self.rest_selected_desc).color(p.on_surface_variant).size(10.2));
                            ui.add_space(4.0);

                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt("rest_method_combo")
                                    .selected_text(&self.rest_method)
                                    .width(78.0)
                                    .show_ui(ui, |ui| {
                                        for m in ["GET", "POST", "PATCH", "PUT", "DELETE"] {
                                            ui.selectable_value(&mut self.rest_method, m.to_string(), m);
                                        }
                                    });
                                let url_w = (right_w - 205.0).max(140.0);
                                ui.add(egui::TextEdit::singleline(&mut self.rest_path).desired_width(url_w));
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("🚀 Send Request").color(p.surface_lowest).strong())
                                            .fill(p.primary),
                                    )
                                    .clicked()
                                {
                                    self.rest_history.insert(
                                        0,
                                        (
                                            self.rest_method.clone(),
                                            self.rest_path.clone(),
                                            self.selected_org.clone(),
                                        ),
                                    );
                                    if self.rest_history.len() > 20 {
                                        self.rest_history.truncate(20);
                                    }
                                    spawn_sf_rest_request(
                                        self.tx.clone(),
                                        self.selected_org.clone(),
                                        self.rest_method.clone(),
                                        self.rest_path.clone(),
                                        self.rest_body.clone(),
                                    );
                                }
                            });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.selectable_value(&mut self.rest_body_tab, 0, "Request Body (JSON)");
                                ui.selectable_value(&mut self.rest_body_tab, 1, "Query Parameters");
                                ui.selectable_value(&mut self.rest_body_tab, 2, "Headers");
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Clear").clicked() {
                                        self.rest_body.clear();
                                    }
                                    if ui.small_button("Format JSON").clicked()
                                        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&self.rest_body)
                                        && let Ok(pretty) = serde_json::to_string_pretty(&v)
                                    {
                                        self.rest_body = pretty;
                                    }
                                    if ui.small_button("⚡ Load Fields from SObject").clicked() && self.busy_task.is_none() {
                                        self.busy_task = Some(format!("Describe {}", self.rest_sobject));
                                        crate::harness_bridge::spawn_sf_load_sobject_sample(
                                            self.tx.clone(),
                                            self.selected_org.clone(),
                                            self.rest_sobject.clone(),
                                        );
                                    }
                                });
                            });
                            match self.rest_body_tab {
                                0 => {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.rest_body)
                                            .desired_rows(5)
                                            .desired_width(right_w - 8.0)
                                            .hint_text("{\n  // JSON Request Payload (for POST, PATCH, PUT)\n}")
                                            .font(egui::TextStyle::Monospace),
                                    );
                                }
                                1 => {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.rest_query_params)
                                            .desired_rows(5)
                                            .desired_width(right_w - 8.0)
                                            .hint_text("q=SELECT Id, Name FROM Account LIMIT 10")
                                            .font(egui::TextStyle::Monospace),
                                    );
                                }
                                _ => {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut self.rest_headers)
                                            .desired_rows(5)
                                            .desired_width(right_w - 8.0)
                                            .font(egui::TextStyle::Monospace),
                                    );
                                }
                            }

                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut self.rest_resp_tab, 0, "Response Body");
                                ui.selectable_value(&mut self.rest_resp_tab, 1, "Response Headers");
                                if !self.rest_status.is_empty() {
                                    ui.monospace(RichText::new(&self.rest_status).color(p.success).size(10.5));
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if !self.rest_response.is_empty() && ui.small_button("Open in Editor").clicked() {
                                        self.open_scratchpad("rest_response", "json", &self.rest_response.clone());
                                    }
                                    if !self.rest_response.is_empty() && ui.small_button("Copy").clicked() {
                                        ui.ctx().copy_text(self.rest_response.clone());
                                        self.toast(ToastKind::Success, "REST Explorer", "Copied response");
                                    }
                                });
                            });
                            egui::ScrollArea::vertical()
                                .id_salt("rest_resp_scroll")
                                .max_height(145.0)
                                .show(ui, |ui| {
                                    if self.rest_response.is_empty() {
                                        ui.weak("Click '🚀 Send Request' to execute the API call against your selected Salesforce org.");
                                    } else {
                                        ui.monospace(&self.rest_response);
                                    }
                                });
                        },
                    );
                });
            }
            SfDevToolTab::AsyncMonitor => {
                let is_prod = crate::sf_devtools::is_production_org(&self.selected_org, &self.orgs)
                    || self.is_org_write_protected(&self.selected_org);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(self.busy_task.is_none(), egui::Button::new("🔄 Refresh Async Jobs"))
                        .clicked()
                    {
                        self.busy_task = Some("AsyncApexJob".to_string());
                        crate::harness_bridge::spawn_sf_fetch_async_jobs(
                            self.tx.clone(),
                            self.selected_org.clone(),
                        );
                    }
                    for st in ["All", "Failed", "Processing", "Queued", "Completed"] {
                        if ui
                            .selectable_label(self.async_jobs_filter == st, st)
                            .clicked()
                        {
                            self.async_jobs_filter = st.to_string();
                        }
                    }
                    if is_prod {
                        ui.checkbox(&mut self.async_jobs_prod_unlocked, "Unlock Abort (Prod)");
                    }
                });
                ui.separator();
                if self.async_jobs.is_empty() {
                    ui.weak("No AsyncApexJob rows loaded yet. Click 'Refresh Async Jobs' to query the active org.");
                } else {
                    let mut abort_id: Option<String> = None;
                    let mut send_err_prompt: Option<String> = None;
                    egui::ScrollArea::vertical()
                        .id_salt("async_jobs_scroll")
                        .max_height(340.0)
                        .show(ui, |ui| {
                            for job in &self.async_jobs {
                                if self.async_jobs_filter != "All"
                                    && !job.status.eq_ignore_ascii_case(&self.async_jobs_filter)
                                {
                                    continue;
                                }
                                let st_col = match job.status.as_str() {
                                    "Failed" | "Aborted" => p.error,
                                    "Completed" => p.success,
                                    "Processing" | "Preparing" | "Queued" => p.warning,
                                    _ => p.on_surface_variant,
                                };
                                egui::Frame::new()
                                    .fill(p.surface)
                                    .stroke(egui::Stroke::new(1.0_f32, p.outline_variant))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.monospace(RichText::new(&job.status).color(st_col).strong().size(10.5));
                                            ui.label(RichText::new(&job.job_type).color(p.secondary).size(10.5));
                                            ui.monospace(RichText::new(&job.apex_class).color(p.on_surface).strong().size(11.0));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                let can_abort = matches!(job.status.as_str(), "Queued" | "Preparing" | "Processing" | "Holding")
                                                    && (!is_prod || self.async_jobs_prod_unlocked);
                                                if can_abort && ui.small_button("Abort").clicked() {
                                                    abort_id = Some(job.id.clone());
                                                }
                                                if !job.extended_status.trim().is_empty()
                                                    && ui.small_button("Send to Agent").clicked()
                                                {
                                                    send_err_prompt = Some(format!(
                                                        "Diagnose this failed Salesforce {} job (`{}` / `{}`) on @org:\nStatus: {}\nErrors: {}\nExtendedStatus: {}",
                                                        job.job_type,
                                                        job.apex_class,
                                                        job.id,
                                                        job.status,
                                                        job.number_of_errors,
                                                        job.extended_status
                                                    ));
                                                }
                                            });
                                        });
                                        if !job.extended_status.trim().is_empty() {
                                            ui.monospace(RichText::new(&job.extended_status).color(p.error).size(10.0));
                                        }
                                        ui.monospace(
                                            RichText::new(format!("{} | errors: {} | {}", job.id, job.number_of_errors, job.created_date))
                                                .color(p.on_surface_variant)
                                                .size(9.5),
                                        );
                                    });
                                ui.add_space(4.0);
                            }
                        });
                    if let Some(jid) = abort_id {
                        self.busy_task = Some(format!("Abort {jid}"));
                        crate::harness_bridge::spawn_sf_abort_async_job(
                            self.tx.clone(),
                            self.selected_org.clone(),
                            jid,
                        );
                    }
                    if let Some(prompt) = send_err_prompt {
                        self.agent_prompt = prompt;
                        self.show_right_panel = true;
                        self.right_panel_tab = crate::app::RightPanelTab::Chat;
                    }
                }
            }
            SfDevToolTab::PlatformEvents => {
                // Auto-discover all live Platform Events on org change / first open
                if self.pe_discovered_org != self.selected_org && self.busy_task.is_none() {
                    self.pe_discovered_org = self.selected_org.clone();
                    self.busy_task = Some("Discover Platform Events".to_string());
                    crate::harness_bridge::spawn_sf_discover_platform_events(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                    );
                }

                // Top Header Bar (matching platformEventsWebview.ts)
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.pe_top_tab, 0, format!("▶ Publish Event ({})", self.pe_events.len()));
                    ui.selectable_value(&mut self.pe_top_tab, 1, "📡 Subscribe (Live Stream)");
                    ui.selectable_value(&mut self.pe_top_tab, 2, format!("🕒 Publish History ({})", self.pe_publish_history.len()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("🔄 Refresh")).clicked() {
                            self.busy_task = Some("Discover Platform Events".to_string());
                            crate::harness_bridge::spawn_sf_discover_platform_events(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.selected_org.clone(),
                            );
                        }
                    });
                });
                ui.separator();

                let avail_w = ui.available_width();
                let left_w = (avail_w * 0.30).clamp(220.0, 290.0);
                let right_w = (avail_w - left_w - 14.0).max(280.0);

                ui.horizontal_top(|ui| {
                    // LEFT SIDEBAR: Search + ALL / CUSTOM (__e) / STANDARD + Live Event List
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, 430.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(left_w);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.pe_search)
                                    .hint_text("Search Platform Events (e.g. Order__e)...")
                                    .desired_width(left_w - 8.0),
                            );
                            ui.horizontal(|ui| {
                                for tf in ["ALL", "CUSTOM (__e)", "STANDARD"] {
                                    if ui.selectable_label(self.pe_type_filter == tf, RichText::new(tf).size(9.8)).clicked() {
                                        self.pe_type_filter = tf.to_string();
                                    }
                                }
                            });
                            ui.separator();

                            let pq = self.pe_search.to_lowercase();
                            let tf = self.pe_type_filter.as_str();
                            let mut select_event: Option<String> = None;

                            egui::ScrollArea::vertical()
                                .id_salt("pe_left_list_scroll")
                                .max_height(355.0)
                                .show(ui, |ui| {
                                    if self.pe_events.is_empty() {
                                        ui.weak("No Platform Events discovered yet.");
                                    }
                                    for ev in &self.pe_events {
                                        if tf == "CUSTOM (__e)" && !ev.custom {
                                            continue;
                                        }
                                        if tf == "STANDARD" && ev.custom {
                                            continue;
                                        }
                                        if !pq.is_empty()
                                            && !ev.name.to_lowercase().contains(&pq)
                                            && !ev.label.to_lowercase().contains(&pq)
                                        {
                                            continue;
                                        }
                                        let is_sel = self.platform_event_name == ev.name;
                                        let badge = if ev.custom { "CUSTOM" } else { "STD" };
                                        let b_col = if ev.custom { p.accent_cyan } else { p.primary };
                                        egui::Frame::new()
                                            .fill(if is_sel { p.surface_high } else { Color32::TRANSPARENT })
                                            .corner_radius(CornerRadius::same(4))
                                            .inner_margin(Margin::symmetric(5, 4))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.monospace(RichText::new(badge).color(b_col).strong().size(9.2));
                                                    if ui.selectable_label(is_sel, RichText::new(&ev.name).strong().size(10.5)).clicked() {
                                                        select_event = Some(ev.name.clone());
                                                    }
                                                });
                                                ui.label(RichText::new(&ev.description).color(p.on_surface_variant).size(9.5));
                                            });
                                    }
                                });

                            if let Some(ev_name) = select_event {
                                self.platform_event_name = ev_name.clone();
                                if !self.selected_org.is_empty() && self.busy_task.is_none() {
                                    self.busy_task = Some(format!("Describe {ev_name}"));
                                    crate::harness_bridge::spawn_sf_describe_platform_event(
                                        self.tx.clone(),
                                        self.selected_org.clone(),
                                        ev_name,
                                    );
                                }
                            }
                        },
                    );

                    ui.add_space(6.0);

                    // RIGHT WORKBENCH
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, 430.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(right_w);
                            let active_info = self
                                .pe_events
                                .iter()
                                .find(|e| e.name == self.platform_event_name)
                                .cloned();
                            let title = active_info
                                .as_ref()
                                .map(|e| format!("{} ({})", e.name, e.label))
                                .unwrap_or_else(|| self.platform_event_name.clone());
                            let channel = active_info
                                .as_ref()
                                .map(|e| e.channel.clone())
                                .unwrap_or_else(|| format!("/event/{}", self.platform_event_name));

                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(title).strong().size(12.0));
                                ui.monospace(RichText::new(format!("{} FIELDS", self.pe_fields.len())).color(p.accent_cyan).size(10.0));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new("▶ Play / Publish").color(p.surface_lowest).strong())
                                                .fill(p.success),
                                        )
                                        .clicked()
                                    {
                                        if self.pe_publish_via_apex {
                                            self.busy_task = Some("Publish Event (Apex)".to_string());
                                            spawn_sf_anon_apex(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                self.selected_org.clone(),
                                                self.pe_apex_payload.clone(),
                                            );
                                        } else {
                                            match publish_platform_event(
                                                &self.selected_org,
                                                &self.platform_event_name,
                                                &self.platform_event_payload,
                                            ) {
                                                Ok(res) => {
                                                    self.platform_event_status = res.clone();
                                                    self.pe_publish_history.insert(0, format!("✓ {} -> {}", self.platform_event_name, res));
                                                    if self.pe_publish_history.len() > 20 {
                                                        self.pe_publish_history.truncate(20);
                                                    }
                                                }
                                                Err(e) => {
                                                    self.platform_event_status = e.clone();
                                                    self.pe_publish_history.insert(0, format!("✕ {} -> {}", self.platform_event_name, e));
                                                }
                                            }
                                        }
                                    }
                                    if ui.small_button("Reset \"\"").clicked() {
                                        let mut obj = serde_json::Map::new();
                                        for f in &self.pe_fields {
                                            self.pe_field_values.insert(f.name.clone(), String::new());
                                            obj.insert(f.name.clone(), serde_json::Value::String(String::new()));
                                        }
                                        self.platform_event_payload = serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap_or_else(|_| "{}".to_string());
                                    }
                                    ui.selectable_value(&mut self.pe_publish_via_apex, true, "Apex EventBus");
                                    ui.selectable_value(&mut self.pe_publish_via_apex, false, "REST API");
                                });
                            });
                            ui.monospace(RichText::new(format!("Channel: {channel}  ·  POST /services/data/{}/sobjects/{}", self.rest_api_version, self.platform_event_name)).color(p.on_surface_variant).size(9.8));
                            ui.separator();

                            if self.pe_top_tab == 2 {
                                egui::ScrollArea::vertical().id_salt("pe_hist_tab_scroll").max_height(330.0).show(ui, |ui| {
                                    for h in &self.pe_publish_history {
                                        ui.monospace(RichText::new(h).size(10.5));
                                    }
                                });
                            } else {
                                ui.columns(2, |cols| {
                                    cols[0].vertical(|ui| {
                                        ui.label(RichText::new("Event Fields (Pre-filled with \"\" — Ready for Input)").strong().size(10.5));
                                        egui::ScrollArea::vertical()
                                            .id_salt("pe_fields_form_scroll")
                                            .max_height(200.0)
                                            .show(ui, |ui| {
                                                if self.pe_fields.is_empty() {
                                                    ui.weak(format!("No custom or editable fields found on {}.\nYou can still publish an empty event using ▶ Play / Publish.", self.platform_event_name));
                                                } else {
                                                    let mut changed = false;
                                                    for f in &self.pe_fields {
                                                        ui.horizontal(|ui| {
                                                            ui.label(RichText::new(&f.name).strong().size(10.5));
                                                            ui.weak(format!("({})", f.field_type));
                                                        });
                                                        let val = self.pe_field_values.entry(f.name.clone()).or_default();
                                                        if ui.add(egui::TextEdit::singleline(val).desired_width(f32::INFINITY)).changed() {
                                                            changed = true;
                                                        }
                                                    }
                                                    if changed {
                                                        let mut obj = serde_json::Map::new();
                                                        for f in &self.pe_fields {
                                                            let v = self.pe_field_values.get(&f.name).cloned().unwrap_or_default();
                                                            obj.insert(f.name.clone(), serde_json::Value::String(v));
                                                        }
                                                        self.platform_event_payload = serde_json::to_string_pretty(&serde_json::Value::Object(obj)).unwrap_or_else(|_| "{}".to_string());
                                                    }
                                                }
                                            });
                                    });
                                    cols[1].vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.selectable_value(&mut self.pe_payload_tab, 0, "JSON Payload (\"\")");
                                            ui.selectable_value(&mut self.pe_payload_tab, 1, "Apex EventBus.publish");
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button("Copy").clicked() {
                                                    let txt = if self.pe_payload_tab == 0 {
                                                        self.platform_event_payload.clone()
                                                    } else {
                                                        self.pe_apex_payload.clone()
                                                    };
                                                    ui.ctx().copy_text(txt);
                                                }
                                            });
                                        });
                                        if self.pe_payload_tab == 0 {
                                            ui.add(
                                                egui::TextEdit::multiline(&mut self.platform_event_payload)
                                                    .desired_rows(9)
                                                    .desired_width(f32::INFINITY)
                                                    .font(egui::TextStyle::Monospace),
                                            );
                                        } else {
                                            ui.add(
                                                egui::TextEdit::multiline(&mut self.pe_apex_payload)
                                                    .desired_rows(9)
                                                    .desired_width(f32::INFINITY)
                                                    .font(egui::TextStyle::Monospace),
                                            );
                                        }
                                    });
                                });

                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("⚡ Publish Execution Result").strong().size(10.5));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if !self.platform_event_status.is_empty() && ui.small_button("Open in Editor").clicked() {
                                            self.open_scratchpad("pe_result", "json", &self.platform_event_status.clone());
                                        }
                                        if !self.platform_event_status.is_empty() && ui.small_button("Copy").clicked() {
                                            ui.ctx().copy_text(self.platform_event_status.clone());
                                        }
                                    });
                                });
                                egui::ScrollArea::vertical()
                                    .id_salt("pe_result_scroll")
                                    .max_height(80.0)
                                    .show(ui, |ui| {
                                        if self.platform_event_status.is_empty() {
                                            ui.weak("Fill in the fields above and click '▶ Play / Publish' to publish the Platform Event.");
                                        } else {
                                            ui.monospace(&self.platform_event_status);
                                        }
                                    });
                            }
                        },
                    );
                });
            }
            SfDevToolTab::OrgCompare => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("Source: {}", self.selected_org)).color(p.accent_cyan).strong());
                    ui.label("vs Target:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.org_compare_target)
                            .hint_text("target org alias...")
                            .desired_width(150.0),
                    );
                    for o in &self.orgs {
                        let d = o.display_name().to_string();
                        if d != self.selected_org && ui.small_button(&d).clicked() {
                            self.org_compare_target = d;
                        }
                    }
                    if ui
                        .add_enabled(!self.org_compare_target.trim().is_empty(), egui::Button::new("Compare Cached Schemas"))
                        .clicked()
                    {
                        let tgt_cache = crate::sf_schema_cache::OrgSchemaCache::load_for_org(&self.org_compare_target);
                        self.org_compare_rows = crate::sf_org_compare::diff_org_schemas(&self.schema_cache, &tgt_cache);
                    }
                    if !self.org_compare_rows.is_empty() && ui.small_button("Explain Risk with Agent").clicked() {
                        let summary: String = self
                            .org_compare_rows
                            .iter()
                            .take(25)
                            .map(|r| format!("- {:?} `{}` {:?}: {}", r.kind, r.sobject, r.field, r.detail))
                            .collect::<Vec<_>>()
                            .join("\n");
                        self.agent_prompt = format!(
                            "Explain the deployment risk of this schema drift between `{}` and `{}`:\n{summary}",
                            self.selected_org, self.org_compare_target
                        );
                        self.show_right_panel = true;
                        self.right_panel_tab = crate::app::RightPanelTab::Chat;
                    }
                });
                ui.separator();
                if self.org_compare_rows.is_empty() {
                    ui.weak("Select a target org and click 'Compare Cached Schemas' (describe SObjects on both orgs first).");
                } else {
                    egui::ScrollArea::vertical().id_salt("org_compare_scroll").max_height(320.0).show(ui, |ui| {
                        for r in &self.org_compare_rows {
                            let col = match r.kind {
                                crate::sf_org_compare::SchemaDiffKind::OnlyInSource => p.success,
                                crate::sf_org_compare::SchemaDiffKind::OnlyInTarget => p.error,
                                crate::sf_org_compare::SchemaDiffKind::TypeChanged => p.warning,
                            };
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(format!("{:?}", r.kind)).color(col).size(10.0).strong());
                                let target_lbl = match &r.field {
                                    Some(f) => format!("{}.{}", r.sobject, f),
                                    None => r.sobject.clone(),
                                };
                                ui.monospace(RichText::new(target_lbl).color(p.on_surface).size(10.5));
                                ui.label(RichText::new(&r.detail).color(p.on_surface_variant).size(10.0));
                            });
                        }
                    });
                }
            }
            SfDevToolTab::BulkStudio => {
                let is_prod = crate::sf_devtools::is_production_org(&self.selected_org, &self.orgs)
                    || self.is_org_write_protected(&self.selected_org);
                ui.horizontal_wrapped(|ui| {
                    ui.label("SObject:");
                    ui.add(egui::TextEdit::singleline(&mut self.bulk_sobject).desired_width(120.0));
                    for op in [
                        crate::sf_bulk_api::BulkOperation::Insert,
                        crate::sf_bulk_api::BulkOperation::Update,
                        crate::sf_bulk_api::BulkOperation::Upsert,
                        crate::sf_bulk_api::BulkOperation::Delete,
                    ] {
                        ui.selectable_value(&mut self.bulk_op, op, op.api_str());
                    }
                    if self.bulk_op == crate::sf_bulk_api::BulkOperation::Upsert {
                        ui.label("Ext ID:");
                        ui.add(egui::TextEdit::singleline(&mut self.bulk_ext_id).desired_width(110.0));
                    }
                    if is_prod {
                        ui.checkbox(&mut self.bulk_prod_unlocked, "Unlock Prod Bulk Write");
                    }
                });
                ui.add(
                    egui::TextEdit::multiline(&mut self.bulk_csv_input)
                        .desired_rows(4)
                        .desired_width(ui.available_width() - 8.0)
                        .font(egui::TextStyle::Monospace),
                );
                let (headers, preview_rows) = crate::sf_bulk_api::parse_csv_headers_and_preview(&self.bulk_csv_input, 5);
                let schema_opt = self.schema_cache.get_case_insensitive(&self.bulk_sobject);
                let mappings = crate::sf_bulk_api::auto_map_csv_headers(&headers, schema_opt);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Auto-Map:").color(p.secondary).size(10.0).strong());
                    for m in &mappings {
                        let col = if m.sobject_field.is_some() { p.success } else { p.warning };
                        let tgt = m.sobject_field.as_deref().unwrap_or("unmapped");
                        ui.monospace(RichText::new(format!("{}→{}", m.csv_header, tgt)).color(col).size(10.0));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let can_run = crate::sf_devtools_bus::enforce_prod_guard(&self.selected_org, is_prod, self.bulk_prod_unlocked).is_ok();
                    if ui
                        .add_enabled(can_run && !headers.is_empty(), egui::Button::new("Create Bulk v2 Ingest Job"))
                        .clicked()
                    {
                        match crate::sf_bulk_api::create_bulk_ingest_job(
                            &self.selected_org,
                            &self.bulk_sobject,
                            self.bulk_op,
                            Some(&self.bulk_ext_id),
                        ) {
                            Ok(jid) => {
                                self.bulk_status_msg = format!("Created Bulk v2 job {jid} ({} preview rows)", preview_rows.len());
                            }
                            Err(err) => {
                                self.bulk_status_msg = format!("Error: {err}");
                            }
                        }
                    }
                    if ui.small_button("Ask Agent to validate/fix CSV").clicked() {
                        self.agent_prompt = format!(
                            "Validate and clean this Bulk API 2.0 CSV for `{}` ({:?}) on @org @SObject:{}:\n```csv\n{}\n```",
                            self.bulk_sobject, self.bulk_op, self.bulk_sobject, self.bulk_csv_input
                        );
                        self.show_right_panel = true;
                        self.right_panel_tab = crate::app::RightPanelTab::Chat;
                    }
                });
                if !self.bulk_status_msg.is_empty() {
                    ui.monospace(RichText::new(&self.bulk_status_msg).color(p.accent_cyan).size(10.5));
                }
            }
            SfDevToolTab::Generators => {
                ui.horizontal_wrapped(|ui| {
                    for kind in [
                        crate::sf_generators::GeneratorKind::ApexTriggerHandler,
                        crate::sf_generators::GeneratorKind::ApexService,
                        crate::sf_generators::GeneratorKind::ApexTestClass,
                        crate::sf_generators::GeneratorKind::LwcBundle,
                    ] {
                        ui.selectable_value(&mut self.gen_kind, kind, kind.label());
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Name:");
                    ui.add(egui::TextEdit::singleline(&mut self.gen_name).desired_width(170.0));
                    ui.label("SObject:");
                    ui.add(egui::TextEdit::singleline(&mut self.gen_sobject).desired_width(130.0));
                });
                let schema_opt = self.schema_cache.get_case_insensitive(&self.gen_sobject);
                let generated = crate::sf_generators::generate_salesforce_artifact(
                    self.gen_kind,
                    &self.gen_name,
                    &self.gen_sobject,
                    schema_opt,
                );
                ui.horizontal(|ui| {
                    if ui.button("Write to Workspace").clicked() {
                        let mut wrote = 0usize;
                        for (rel, body) in &generated {
                            let abs = self.workspace_root.join(rel);
                            if let Some(parent) = abs.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if std::fs::write(&abs, body).is_ok() {
                                wrote += 1;
                            }
                        }
                        let _ = self.tx.send(BridgeEvent::FilesChanged);
                        self.toast(ToastKind::Success, "Generator", format!("Wrote {wrote} file(s)"));
                    }
                    if ui.small_button("Customize with Agent").clicked() {
                        self.agent_prompt = format!(
                            "Extend this generated {:?} for `{}` (@SObject:{}):\n```\n{}\n```",
                            self.gen_kind,
                            self.gen_name,
                            self.gen_sobject,
                            generated.first().map(|(_, b)| b.as_str()).unwrap_or("")
                        );
                        self.show_right_panel = true;
                        self.right_panel_tab = crate::app::RightPanelTab::Chat;
                    }
                });
                egui::ScrollArea::vertical().id_salt("gen_preview_scroll").max_height(260.0).show(ui, |ui| {
                    for (rel, body) in &generated {
                        ui.monospace(RichText::new(rel).color(p.accent_cyan).strong().size(10.5));
                        ui.monospace(RichText::new(body).color(p.on_surface).size(10.0));
                        ui.add_space(6.0);
                    }
                });
            }
            SfDevToolTab::PermBuilder => {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_perm_api_name)
                            .hint_text("New PermSet API Name...")
                            .desired_width(145.0),
                    );
                    if ui.small_button("+ Create PermSet").clicked() {
                        match create_new_permission_set(
                            &self.workspace_root,
                            &self.new_perm_api_name,
                            &self.new_perm_label,
                        ) {
                            Ok(rel) => {
                                self.perm_files = list_permission_files(&self.workspace_root);
                                if let Ok(xml) = std::fs::read_to_string(self.workspace_root.join(&rel)) {
                                    self.active_perm_doc =
                                        Some(PermissionDocument::parse_xml(&rel, &xml));
                                }
                                self.new_perm_api_name.clear();
                                self.toast(ToastKind::Success, "Permission Builder", format!("Created {rel}"));
                            }
                            Err(e) => self.toast(ToastKind::Error, "Create PermSet", e),
                        }
                    }
                    if ui.small_button("🔄 Refresh").clicked() {
                        self.perm_files = list_permission_files(&self.workspace_root);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for pf in self.perm_files.clone() {
                        let name = Path::new(&pf)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&pf);
                        let active = self
                            .active_perm_doc
                            .as_ref()
                            .is_some_and(|d| d.rel_path == pf);
                        if ui.selectable_label(active, name).clicked()
                            && let Ok(xml) = std::fs::read_to_string(self.workspace_root.join(&pf)) {
                                self.active_perm_doc = Some(PermissionDocument::parse_xml(&pf, &xml));
                            }
                    }
                });
                if let Some(mut doc) = self.active_perm_doc.take() {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("2D Field Matrix SObject:").color(p.secondary).size(10.0).strong());
                        ui.add(egui::TextEdit::singleline(&mut self.perm_matrix_sobject).desired_width(120.0));
                        if ui.small_button("Grant Read All").clicked() {
                            doc.bulk_set_fields(Some(&self.perm_matrix_sobject), true, false);
                        }
                        if ui.small_button("Ask Agent (Least Privilege)").clicked() {
                            self.agent_prompt = format!(
                                "Review `{}` for least-privilege FLS on `{}` (@SObject:{}).",
                                doc.rel_path, self.perm_matrix_sobject, self.perm_matrix_sobject
                            );
                            self.show_right_panel = true;
                            self.right_panel_tab = crate::app::RightPanelTab::Chat;
                        }
                    });
                    if let Some(schema) = self.schema_cache.get_case_insensitive(&self.perm_matrix_sobject) {
                        egui::ScrollArea::vertical().id_salt("perm_2d_matrix").max_height(110.0).show(ui, |ui| {
                            for f in schema.fields.iter().take(25) {
                                let full_field = format!("{}.{}", schema.name, f.name);
                                let entry_idx = doc.field_perms.iter().position(|fp| fp.field.eq_ignore_ascii_case(&full_field));
                                let (mut r, mut e) = entry_idx
                                    .map(|idx| (doc.field_perms[idx].readable, doc.field_perms[idx].editable))
                                    .unwrap_or((false, false));
                                ui.horizontal(|ui| {
                                    ui.monospace(RichText::new(&f.name).size(10.0));
                                    let rc = ui.checkbox(&mut r, "R").changed();
                                    let ec = ui.checkbox(&mut e, "E").changed();
                                    if rc || ec {
                                        if let Some(idx) = entry_idx {
                                            doc.field_perms[idx].readable = r || e;
                                            doc.field_perms[idx].editable = e;
                                        } else {
                                            doc.field_perms.push(crate::sf_perm_builder::FieldPermEntry {
                                                field: full_field,
                                                readable: r || e,
                                                editable: e,
                                            });
                                        }
                                    }
                                });
                            }
                        });
                    }
                    ui.separator();
                    let dirty = doc.to_xml() != doc.original_xml;
                    ui.horizontal_wrapped(|ui| {
                        let badge = if doc.is_profile { "Profile" } else { "PermissionSet" };
                        ui.label(RichText::new(format!("[{badge}] {}", doc.rel_path)).color(p.accent_cyan).strong().size(11.0));
                        if dirty {
                            ui.label(RichText::new("● Unsaved").color(p.warning).size(10.5));
                        }
                        if ui.small_button("💾 Save XML").clicked() {
                            let xml = doc.to_xml();
                            let _ = std::fs::write(self.workspace_root.join(&doc.rel_path), &xml);
                            doc.original_xml = xml;
                            self.toast(ToastKind::Success, "PermSet Saved", doc.rel_path.clone());
                        }
                        if ui.small_button("👁 Preview XML").clicked() {
                            self.open_scratchpad("perm_preview", "xml", &doc.to_xml());
                        }
                        if ui.small_button("📥 Import Git Changes").clicked()
                            && let Ok(n) = import_git_changed_components(&self.workspace_root, &mut doc) {
                                self.toast(ToastKind::Info, "Git Import", format!("Imported {n} component(s)."));
                            }
                        if ui
                            .add(egui::Button::new(RichText::new("🚀 Deploy").strong()).fill(p.primary_container))
                            .clicked()
                        {
                            let xml = doc.to_xml();
                            let _ = std::fs::write(self.workspace_root.join(&doc.rel_path), &xml);
                            doc.original_xml = xml;
                            self.trigger_sf_deploy_file(doc.rel_path.clone(), false);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for cat in PermCategory::ALL {
                            let count = match cat {
                                PermCategory::Overview => None,
                                PermCategory::ObjectsAndFields => Some(doc.object_perms.len() + doc.field_perms.len()),
                                PermCategory::ApexClasses => Some(doc.class_accesses.len()),
                                PermCategory::Flows => Some(doc.flow_accesses.len()),
                                PermCategory::CustomPermissions => Some(doc.custom_permissions.len()),
                                PermCategory::Tabs => Some(doc.tab_settings.len()),
                                PermCategory::Applications => Some(doc.application_visibilities.len()),
                                PermCategory::RecordTypes => Some(doc.record_type_visibilities.len()),
                                PermCategory::VisualforcePages => Some(doc.page_accesses.len()),
                                PermCategory::CustomMetadataSettings => Some(doc.custom_metadata_accesses.len() + doc.custom_setting_accesses.len()),
                                PermCategory::UserPermissions => Some(doc.user_permissions.len()),
                            };
                            let lbl = match count {
                                Some(n) => format!("{} ({n})", cat.label()),
                                None => cat.label().to_string(),
                            };
                            if ui
                                .selectable_label(self.perm_category == *cat, lbl)
                                .clicked()
                            {
                                self.perm_category = *cat;
                            }
                        }
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.perm_search_filter)
                            .hint_text("Filter permissions in active category...")
                            .desired_width(240.0),
                    );
                    let pq = self.perm_search_filter.to_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt("perm_builder_scroll")
                        .max_height(260.0)
                        .show(ui, |ui| match self.perm_category {
                            PermCategory::Overview => {
                                ui.label(format!("File: {}", doc.rel_path));
                                ui.horizontal(|ui| {
                                    ui.label("Label:");
                                    ui.text_edit_singleline(&mut doc.label);
                                    ui.checkbox(&mut doc.has_activation_required, "Session Activation Required");
                                });
                            }
                            PermCategory::ObjectsAndFields => {
                                ui.horizontal_wrapped(|ui| {
                                    if ui.small_button("All Fields Read").clicked() {
                                        doc.bulk_set_fields(None, true, false);
                                    }
                                    if ui.small_button("All Fields Read + Edit").clicked() {
                                        doc.bulk_set_fields(None, true, true);
                                    }
                                    if ui.small_button("Clear Fields").clicked() {
                                        doc.bulk_set_fields(None, false, false);
                                    }
                                    ui.separator();
                                    ui.add(egui::TextEdit::singleline(&mut self.perm_fetch_sobject).desired_width(110.0));
                                    if ui.small_button("Fetch Org Fields").clicked()
                                        && let Ok(fields) = fetch_org_object_fields(&self.selected_org, self.perm_fetch_sobject.trim()) {
                                            for f in fields.into_iter().take(40) {
                                                if !doc.field_perms.iter().any(|x| x.field == f) {
                                                    doc.field_perms.push(crate::sf_perm_builder::FieldPermEntry {
                                                        field: f,
                                                        readable: false,
                                                        editable: false,
                                                    });
                                                }
                                            }
                                        }
                                });
                                ui.separator();
                                ui.strong("Object CRUD Matrix");
                                for o in &mut doc.object_perms {
                                    if !pq.is_empty() && !o.object.to_lowercase().contains(&pq) {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.monospace(RichText::new(format!("{:<24}", o.object)).size(10.8));
                                        ui.checkbox(&mut o.allow_read, "R");
                                        ui.checkbox(&mut o.allow_create, "C");
                                        ui.checkbox(&mut o.allow_edit, "E");
                                        ui.checkbox(&mut o.allow_delete, "D");
                                        ui.checkbox(&mut o.view_all_records, "ViewAll");
                                        ui.checkbox(&mut o.modify_all_records, "ModAll");
                                    });
                                }
                                ui.separator();
                                ui.strong("Field-Level Security");
                                for f in &mut doc.field_perms {
                                    if !pq.is_empty() && !f.field.to_lowercase().contains(&pq) {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.monospace(RichText::new(format!("{:<36}", f.field)).size(10.8));
                                        ui.checkbox(&mut f.readable, "Read");
                                        ui.checkbox(&mut f.editable, "Edit");
                                    });
                                }
                            }
                            PermCategory::ApexClasses => {
                                for c in &mut doc.class_accesses {
                                    if pq.is_empty() || c.name.to_lowercase().contains(&pq) {
                                        ui.checkbox(&mut c.enabled, &c.name);
                                    }
                                }
                            }
                            PermCategory::Flows => {
                                for fl in &mut doc.flow_accesses {
                                    if pq.is_empty() || fl.name.to_lowercase().contains(&pq) {
                                        ui.checkbox(&mut fl.enabled, &fl.name);
                                    }
                                }
                            }
                            PermCategory::CustomPermissions => {
                                for cp in &mut doc.custom_permissions {
                                    if pq.is_empty() || cp.name.to_lowercase().contains(&pq) {
                                        ui.checkbox(&mut cp.enabled, &cp.name);
                                    }
                                }
                            }
                            PermCategory::Tabs => {
                                for t in &mut doc.tab_settings {
                                    if pq.is_empty() || t.tab.to_lowercase().contains(&pq) {
                                        ui.horizontal(|ui| {
                                            ui.monospace(&t.tab);
                                            ui.text_edit_singleline(&mut t.visibility);
                                        });
                                    }
                                }
                            }
                            PermCategory::Applications => {
                                for a in &mut doc.application_visibilities {
                                    if pq.is_empty() || a.application.to_lowercase().contains(&pq) {
                                        ui.checkbox(&mut a.visible, &a.application);
                                    }
                                }
                            }
                            PermCategory::RecordTypes => {
                                for rt in &mut doc.record_type_visibilities {
                                    ui.checkbox(&mut rt.visible, &rt.record_type);
                                }
                            }
                            PermCategory::VisualforcePages => {
                                for pg in &mut doc.page_accesses {
                                    ui.checkbox(&mut pg.enabled, &pg.name);
                                }
                            }
                            PermCategory::CustomMetadataSettings => {
                                for cm in &mut doc.custom_metadata_accesses {
                                    ui.checkbox(&mut cm.enabled, format!("CMDT: {}", cm.name));
                                }
                                for cs in &mut doc.custom_setting_accesses {
                                    ui.checkbox(&mut cs.enabled, format!("CS: {}", cs.name));
                                }
                            }
                            PermCategory::UserPermissions => {
                                for u in &mut doc.user_permissions {
                                    ui.checkbox(&mut u.enabled, &u.name);
                                }
                            }
                        });
                    self.active_perm_doc = Some(doc);
                }
            }
            SfDevToolTab::PrettierHub => {
                let now = ui.input(|i| i.time);
                let cache_id = egui::Id::new("prettier_status_cache");
                let status = if let Some((last_t, cached)) =
                    ui.data(|d| d.get_temp::<(f64, crate::sf_lwc_apex::PrettierStatus)>(cache_id))
                    && (now - last_t) < 2.0
                {
                    cached
                } else {
                    let fresh = inspect_prettier_status(&self.workspace_root);
                    ui.data_mut(|d| d.insert_temp(cache_id, (now, fresh.clone())));
                    fresh
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "Prettier: {} | prettier-plugin-apex: {} | .prettierrc: {} | AST Server: {}",
                        if status.has_prettier { "OK" } else { "Missing" },
                        if status.has_prettier_apex { "OK" } else { "Missing" },
                        if status.has_prettierrc { "OK" } else { "None" },
                        if status.ast_server_running { "Running" } else { "Stopped" }
                    ));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Format Active Apex").clicked()
                        && let Some(buf) = self.open_buffers.get(self.active_tab) {
                            spawn_sf_prettier_format(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                buf.file.rel_path.clone(),
                                buf.buf.text_cache.clone(),
                            );
                        }
                    if ui.small_button("Install Prettier Apex (Dev)").clicked() {
                        match install_prettier_apex(&self.workspace_root, false) {
                            Ok(msg) | Err(msg) => self.prettier_output = msg,
                        }
                    }
                    if ui.small_button("Create .prettierrc").clicked() {
                        match write_recommended_prettier_configs(&self.workspace_root) {
                            Ok(msg) | Err(msg) => self.prettier_output = msg,
                        }
                    }
                    if ui.small_button("Workspace --check").clicked() {
                        match run_prettier_workspace(&self.workspace_root, false) {
                            Ok(msg) | Err(msg) => self.prettier_output = msg,
                        }
                    }
                    if ui.small_button("Format All Apex (--write)").clicked() {
                        match run_prettier_workspace(&self.workspace_root, true) {
                            Ok(msg) | Err(msg) => self.prettier_output = msg,
                        }
                    }
                    if ui.small_button("Toggle HTTP AST Server").clicked() {
                        match toggle_prettier_ast_server(&self.workspace_root) {
                            Ok(running) => {
                                self.prettier_output = format!(
                                    "HTTP AST Server {}",
                                    if running { "started" } else { "stopped" }
                                );
                            }
                            Err(e) => self.prettier_output = e,
                        }
                    }
                    if ui.small_button("LWC Preview").clicked()
                        && let Some(rel) = self.active_file_rel_path() {
                            let lwc_name = Path::new(&rel)
                                .parent()
                                .and_then(|d| d.file_name())
                                .and_then(|s| s.to_str())
                                .unwrap_or("app");
                            match launch_lwc_preview(&self.workspace_root, &self.selected_org, lwc_name) {
                                Ok(msg) | Err(msg) => self.prettier_output = msg,
                            }
                        }
                    if ui.small_button("Scaffold LWC mockData.json").clicked()
                        && let Some(rel) = self.active_file_rel_path() {
                            match scaffold_lwc_mock_data(&self.workspace_root, &rel) {
                                Ok(msg) | Err(msg) => self.prettier_output = msg,
                            }
                        }
                    if ui.small_button("Enable LWC Scratch Pref").clicked() {
                        match enable_lwc_preview_in_scratch_def(&self.workspace_root) {
                            Ok(msg) | Err(msg) => self.prettier_output = msg,
                        }
                    }
                });
                if !self.prettier_output.is_empty() {
                    ui.monospace(&self.prettier_output);
                }
            }
        }
    }

    pub(super) fn push_apex_execution_tab(
        &mut self,
        raw_output: String,
        parsed: Option<crate::sf_debug_center::ParsedApexExecutionLog>,
    ) {
        self.anon_apex_output = raw_output.clone();
        self.anon_apex_parsed = parsed.clone();

        let active_rel = self.open_buffers.get(self.active_tab).map(|b| b.file.rel_path.clone());
        let title = active_rel
            .as_deref()
            .and_then(|r| r.rsplit('/').next())
            .unwrap_or("Anon Apex")
            .to_string();
        let target_org = self
            .apex_exec_target_org
            .clone()
            .unwrap_or_else(|| self.selected_org.clone());

        let mut updated = false;
        if self.apex_exec_reuse_tab
            && let Some(tab) = self.apex_exec_tabs.iter_mut().find(|t| {
                !t.pinned
                    && t.kind == ApexExecutionTabKind::Apex
                    && (t.id == self.active_apex_exec_tab || t.source_rel_path == active_rel)
            }) {
                tab.title = title.clone();
                tab.target_org = target_org.clone();
                tab.raw_output = raw_output.clone();
                tab.parsed = parsed.clone();
                self.active_apex_exec_tab = tab.id.clone();
                updated = true;
            }
        if !updated {
            let run_num = self
                .apex_exec_tabs
                .iter()
                .filter(|t| t.kind == ApexExecutionTabKind::Apex)
                .count()
                + 1;
            let id = format!("apex-{run_num}-{}", (self.last_time * 1000.0) as u64);
            self.apex_exec_tabs.push(ApexExecutionTab {
                id: id.clone(),
                title: format!("{title} (#{run_num})"),
                kind: ApexExecutionTabKind::Apex,
                source_rel_path: active_rel,
                target_org,
                raw_output,
                parsed,
                log_id: None,
                pinned: false,
            });
            if self.apex_exec_tabs.len() > 20
                && let Some(pos) = self.apex_exec_tabs.iter().position(|t| !t.pinned) {
                    self.apex_exec_tabs.remove(pos);
                }
            self.active_apex_exec_tab = id;
        }
        self.bottom_tab = BottomTab::ApexExecution;
        self.show_terminal = true;
    }

    pub(super) fn render_bottom_apex_execution_panel(&mut self, ui: &mut egui::Ui, p: CobaltForgePalette) {
        // Auto-refresh 5s timer when viewing Debug Logs
        if self.apex_exec_auto_refresh_logs
            && self.active_apex_exec_tab == "debug-logs-list"
            && (self.last_time - self.apex_exec_last_refresh_time) >= 5.0
            && self.busy_task.is_none()
        {
            self.apex_exec_last_refresh_time = self.last_time;
            let target_org = self
                .apex_exec_logs_target_org
                .clone()
                .unwrap_or_else(|| self.selected_org.clone());
            spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), target_org);
        }

        // Toolbar row (matching executionPanelProvider.ts)
        ui.horizontal_wrapped(|ui| {
            let org_display = self
                .apex_exec_target_org
                .as_deref()
                .unwrap_or("Follow Active");
            egui::ComboBox::from_id_salt("apex_exec_org_combo")
                .selected_text(format!("☁ {org_display}"))
                .width(135.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.apex_exec_target_org.is_none(), "Follow Active Org")
                        .clicked()
                    {
                        self.apex_exec_target_org = None;
                    }
                    for org in &self.orgs {
                        let name = org.display_name().to_string();
                        if ui
                            .selectable_label(self.apex_exec_target_org.as_deref() == Some(name.as_str()), &name)
                            .clicked()
                        {
                            self.apex_exec_target_org = Some(name);
                        }
                    }
                });

            ui.checkbox(&mut self.apex_exec_show_only_user_debug, "Only USER_DEBUG");
            ui.checkbox(&mut self.apex_exec_reuse_tab, "Reuse Tab");
            if self.apex_exec_tabs.len() >= 2 {
                ui.toggle_value(&mut self.apex_exec_split, "◫ Split");
            }
            if ui.small_button("+ Scratchpad").clicked() {
                self.open_scratchpad("anon_scratch", "apex", "// @targetOrg: \nSystem.debug('Hello from Bille\\'s IDE');\n");
            }
            if ui.small_button("📜 Org Logs").clicked() && self.busy_task.is_none() {
                let target_org = self
                    .apex_exec_logs_target_org
                    .clone()
                    .unwrap_or_else(|| self.selected_org.clone());
                self.busy_task = Some("Fetch Debug Logs".to_string());
                spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), target_org);
            }
            if ui.small_button("Clear Tabs").clicked() {
                self.apex_exec_tabs.retain(|t| t.pinned);
                self.active_apex_exec_tab = self
                    .apex_exec_tabs
                    .first()
                    .map(|t| t.id.clone())
                    .unwrap_or_default();
                self.apex_exec_split = false;
            }
        });

        // Sub-tabs bar
        if !self.apex_exec_tabs.is_empty() {
            let mut close_id: Option<String> = None;
            let mut toggle_pin_id: Option<String> = None;
            egui::ScrollArea::horizontal()
                .id_salt("apex_exec_tabs_scroll")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for tab in &self.apex_exec_tabs {
                            let is_active = tab.id == self.active_apex_exec_tab;
                            let pin_mark = if tab.pinned { "📌 " } else { "" };
                            let label = format!("{pin_mark}{} [{}]", tab.title, tab.target_org);
                            let resp = ui.selectable_label(is_active, RichText::new(label).size(11.0));
                            if resp.clicked() {
                                self.active_apex_exec_tab = tab.id.clone();
                            }
                            resp.context_menu(|ui| {
                                if ui.button(if tab.pinned { "Unpin Tab" } else { "Pin Tab" }).clicked() {
                                    toggle_pin_id = Some(tab.id.clone());
                                    ui.close_menu();
                                }
                                if ui.button("Close Tab").clicked() {
                                    close_id = Some(tab.id.clone());
                                    ui.close_menu();
                                }
                            });
                            if ui.small_button("×").clicked() {
                                close_id = Some(tab.id.clone());
                            }
                        }
                    });
                });
            if let Some(pid) = toggle_pin_id
                && let Some(t) = self.apex_exec_tabs.iter_mut().find(|t| t.id == pid)
            {
                t.pinned = !t.pinned;
            }
            if let Some(cid) = close_id {
                self.apex_exec_tabs.retain(|t| t.id != cid);
                if self.active_apex_exec_tab == cid {
                    self.active_apex_exec_tab = self
                        .apex_exec_tabs
                        .first()
                        .map(|t| t.id.clone())
                        .unwrap_or_default();
                }
                if self.apex_exec_tabs.len() < 2 {
                    self.apex_exec_split = false;
                }
            }
        }

        ui.separator();

        if self.apex_exec_tabs.is_empty() {
            ui.label(
                RichText::new("Run Anonymous Apex (Ctrl+Alt+A / Ctrl+Enter) or click '📜 Org Logs' to inspect results here.")
                    .color(p.on_surface_variant)
                    .size(11.5),
            );
            return;
        }

        let active_tab = self
            .apex_exec_tabs
            .iter()
            .find(|t| t.id == self.active_apex_exec_tab)
            .cloned()
            .unwrap_or_else(|| self.apex_exec_tabs[0].clone());

        if self.apex_exec_split && self.apex_exec_tabs.len() >= 2 {
            let compare_tab = self
                .apex_exec_tabs
                .iter()
                .find(|t| t.id != active_tab.id)
                .cloned()
                .unwrap_or_else(|| active_tab.clone());
            ui.columns(2, |cols| {
                self.render_apex_exec_tab_body(&mut cols[0], &active_tab, p, "left");
                self.render_apex_exec_tab_body(&mut cols[1], &compare_tab, p, "right");
            });
        } else {
            self.render_apex_exec_tab_body(ui, &active_tab, p, "single");
        }
    }

    fn render_apex_exec_tab_body(
        &mut self,
        ui: &mut egui::Ui,
        tab: &ApexExecutionTab,
        p: CobaltForgePalette,
        salt: &str,
    ) {
        if tab.kind == ApexExecutionTabKind::LogsList {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.apex_exec_log_filter)
                        .hint_text("Filter logs by operation, status, user...")
                        .desired_width(220.0),
                );
                ui.checkbox(&mut self.apex_exec_auto_refresh_logs, "Auto-Refresh (5s)");
                if ui.small_button("Refresh Now").clicked() && self.busy_task.is_none() {
                    let target_org = self
                        .apex_exec_logs_target_org
                        .clone()
                        .unwrap_or_else(|| self.selected_org.clone());
                    self.busy_task = Some("Fetch Debug Logs".to_string());
                    spawn_sf_debug_logs(self.tx.clone(), self.workspace_root.clone(), target_org);
                }
            });
            let q = self.apex_exec_log_filter.to_lowercase();
            let logs_snapshot = self.sf_debug_logs.clone();
            let target_org = tab.target_org.clone();
            egui::ScrollArea::vertical()
                .id_salt(format!("exec_logs_list_{salt}"))
                .max_height(155.0)
                .show(ui, |ui| {
                    if logs_snapshot.is_empty() {
                        ui.weak("No debug logs found.");
                    }
                    for log in logs_snapshot {
                        let summary = format!(
                            "{} · {} · {} ms · {} B · {}",
                            log.operation, log.status, log.duration_ms, log.log_length, log.start_time
                        );
                        if !q.is_empty() && !summary.to_lowercase().contains(&q) && !log.id.to_lowercase().contains(&q) {
                            continue;
                        }
                        ui.horizontal(|ui| {
                            let col = if log.status.eq_ignore_ascii_case("Success") { p.success } else { p.warning };
                            ui.colored_label(col, "●");
                            ui.monospace(RichText::new(&log.id).color(p.accent_cyan).size(10.5));
                            ui.monospace(RichText::new(summary).color(p.on_surface).size(10.8));
                            if ui.small_button("Open in Org").clicked() {
                                spawn_sf_org_open(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    target_org.clone(),
                                    Some(format!("/{}", log.id)),
                                );
                            }
                        });
                    }
                });
            return;
        }

        let show_only_debug = self.apex_exec_show_only_user_debug;
        egui::ScrollArea::vertical()
            .id_salt(format!("exec_body_{salt}"))
            .max_height(165.0)
            .show(ui, |ui| {
                if let Some(parsed) = &tab.parsed {
                    if !parsed.exceptions.is_empty() {
                        ui.label(RichText::new("Exceptions / Errors").color(p.error).strong().size(11.0));
                        for ex in &parsed.exceptions {
                            ui.monospace(RichText::new(ex).color(p.error).size(10.8));
                        }
                        ui.add_space(4.0);
                    }
                    if show_only_debug {
                        if parsed.user_debugs.is_empty() {
                            ui.weak("No USER_DEBUG lines in output (uncheck 'Only USER_DEBUG' to see raw log).");
                        } else {
                            for line in &parsed.user_debugs {
                                ui.monospace(RichText::new(line).color(p.accent_cyan).size(11.0));
                            }
                        }
                    } else {
                        ui.monospace(RichText::new(&tab.raw_output).color(p.on_surface).size(10.8));
                    }
                    if !parsed.governor_limits.is_empty() {
                        ui.add_space(6.0);
                        egui::CollapsingHeader::new(
                            RichText::new(format!("Governor Limits ({})", parsed.governor_limits.len()))
                                .color(p.secondary)
                                .strong()
                                .size(11.0),
                        )
                        .default_open(false)
                        .show(ui, |ui| {
                            for lim in &parsed.governor_limits {
                                ui.monospace(RichText::new(lim).color(p.on_surface_variant).size(10.5));
                            }
                        });
                    }
                } else {
                    ui.monospace(RichText::new(&tab.raw_output).color(p.on_surface).size(10.8));
                }
            });
    }

    pub(super) fn render_bottom_soql_panel(&mut self, ui: &mut egui::Ui, p: CobaltForgePalette) {
        ui.horizontal_wrapped(|ui| {
            let org_display = self.soql_target_org.as_deref().unwrap_or("Follow Active");
            egui::ComboBox::from_id_salt("soql_panel_org_combo")
                .selected_text(format!("☁ {org_display}"))
                .width(135.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(self.soql_target_org.is_none(), "Follow Active Org")
                        .clicked()
                    {
                        self.soql_target_org = None;
                    }
                    for org in &self.orgs {
                        let name = org.display_name().to_string();
                        if ui
                            .selectable_label(self.soql_target_org.as_deref() == Some(name.as_str()), &name)
                            .clicked()
                        {
                            self.soql_target_org = Some(name);
                        }
                    }
                });

            ui.checkbox(&mut self.soql_use_tooling, "Tooling API");
            ui.checkbox(&mut self.soql_reuse_tab, "Reuse Tab");
            if self.soql_result_tabs.len() >= 2 {
                ui.toggle_value(&mut self.soql_split_view, "◫ Split");
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.soql_result_search)
                    .hint_text("Filter rows...")
                    .desired_width(140.0),
            );
            if ui.small_button("+ Scratchpad").clicked() {
                self.open_scratchpad("soql_scratch", "soql", "SELECT Id, Name FROM Account LIMIT 10\n");
            }
            if ui.small_button("Clear Tabs").clicked() {
                self.soql_result_tabs.retain(|t| t.pinned);
                self.active_soql_tab = self
                    .soql_result_tabs
                    .first()
                    .map(|t| t.id.clone())
                    .unwrap_or_default();
                self.soql_split_view = false;
            }
        });

        if !self.soql_result_tabs.is_empty() {
            let mut close_id: Option<String> = None;
            let mut toggle_pin_id: Option<String> = None;
            egui::ScrollArea::horizontal()
                .id_salt("soql_tabs_scroll")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for tab in &self.soql_result_tabs {
                            let is_active = tab.id == self.active_soql_tab;
                            let pin_mark = if tab.pinned { "📌 " } else { "" };
                            let rows_txt = tab
                                .result
                                .as_ref()
                                .map(|r| format!("{} rows", r.total_size))
                                .unwrap_or_else(|| "Ready".to_string());
                            let tooling_txt = if tab.is_tooling { " [Tooling]" } else { "" };
                            let label = format!("{pin_mark}{} ({rows_txt}{tooling_txt})", tab.title);
                            let resp = ui.selectable_label(is_active, RichText::new(label).size(11.0));
                            if resp.clicked() {
                                self.active_soql_tab = tab.id.clone();
                            }
                            resp.context_menu(|ui| {
                                if ui.button(if tab.pinned { "Unpin Tab" } else { "Pin Tab" }).clicked() {
                                    toggle_pin_id = Some(tab.id.clone());
                                    ui.close_menu();
                                }
                                if ui.button("Close Tab").clicked() {
                                    close_id = Some(tab.id.clone());
                                    ui.close_menu();
                                }
                            });
                            if ui.small_button("×").clicked() {
                                close_id = Some(tab.id.clone());
                            }
                        }
                    });
                });
            if let Some(pid) = toggle_pin_id
                && let Some(t) = self.soql_result_tabs.iter_mut().find(|t| t.id == pid)
            {
                t.pinned = !t.pinned;
            }
            if let Some(cid) = close_id {
                self.soql_result_tabs.retain(|t| t.id != cid);
                if self.active_soql_tab == cid {
                    self.active_soql_tab = self
                        .soql_result_tabs
                        .first()
                        .map(|t| t.id.clone())
                        .unwrap_or_default();
                }
                if self.soql_result_tabs.len() < 2 {
                    self.soql_split_view = false;
                }
            }
        }

        ui.separator();

        if self.soql_result_tabs.is_empty() {
            ui.label(
                RichText::new("Execute a SOQL query (Ctrl+Alt+Q / Ctrl+Enter) in a .soql scratchpad to view results here.")
                    .color(p.on_surface_variant)
                    .size(11.5),
            );
            return;
        }

        let active_tab = self
            .soql_result_tabs
            .iter()
            .find(|t| t.id == self.active_soql_tab)
            .cloned()
            .unwrap_or_else(|| self.soql_result_tabs[0].clone());

        if self.soql_split_view && self.soql_result_tabs.len() >= 2 {
            let compare_tab = self
                .soql_result_tabs
                .iter()
                .find(|t| t.id != active_tab.id)
                .cloned()
                .unwrap_or_else(|| active_tab.clone());
            ui.columns(2, |cols| {
                self.render_soql_tab_body(&mut cols[0], &active_tab, p, "left");
                self.render_soql_tab_body(&mut cols[1], &compare_tab, p, "right");
            });
        } else {
            self.render_soql_tab_body(ui, &active_tab, p, "single");
        }
    }

    fn render_soql_tab_body(
        &mut self,
        ui: &mut egui::Ui,
        tab: &SoqlResultTab,
        p: CobaltForgePalette,
        salt: &str,
    ) {
        let Some(res) = &tab.result else {
            ui.weak("No query results yet.");
            return;
        };

        ui.horizontal(|ui| {
            ui.monospace(
                RichText::new(format!("[{}] {} row(s)", tab.target_org, res.total_size))
                    .color(p.success)
                    .size(10.8),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Copy JSON").clicked() {
                    ui.ctx().copy_text(soql_result_to_json(&res.columns, &res.rows));
                    self.toast(ToastKind::Success, "SOQL", "Copied JSON to clipboard");
                }
                if ui.small_button("Copy CSV").clicked() {
                    ui.ctx().copy_text(soql_result_to_csv(&res.columns, &res.rows));
                    self.toast(ToastKind::Success, "SOQL", "Copied CSV to clipboard");
                }
            });
        });

        let q = self.soql_result_search.to_lowercase();
        let mut filtered_rows: Vec<&Vec<String>> = res
            .rows
            .iter()
            .filter(|r| q.is_empty() || r.iter().any(|c| c.to_lowercase().contains(&q)))
            .collect();
        if let Some(col_idx) = self.soql_sort_col {
            let asc = self.soql_sort_asc;
            filtered_rows.sort_by(|a, b| {
                let va = a.get(col_idx).map(|s| s.as_str()).unwrap_or("");
                let vb = b.get(col_idx).map(|s| s.as_str()).unwrap_or("");
                if asc { va.cmp(vb) } else { vb.cmp(va) }
            });
        }

        egui::ScrollArea::horizontal()
            .id_salt(format!("soql_bottom_h_{salt}"))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(format!("soql_bottom_v_{salt}"))
                    .max_height(145.0)
                    .show_rows(ui, 18.0, filtered_rows.len(), |ui, row_range| {
                        egui::Grid::new(format!("soql_bottom_grid_{salt}"))
                            .striped(true)
                            .show(ui, |ui| {
                                for (ci, col) in res.columns.iter().enumerate() {
                                    let arrow = if self.soql_sort_col == Some(ci) {
                                        if self.soql_sort_asc { " ▲" } else { " ▼" }
                                    } else {
                                        ""
                                    };
                                    if ui
                                        .button(RichText::new(format!("{col}{arrow}")).strong().size(11.0))
                                        .clicked()
                                    {
                                        if self.soql_sort_col == Some(ci) {
                                            self.soql_sort_asc = !self.soql_sort_asc;
                                        } else {
                                            self.soql_sort_col = Some(ci);
                                            self.soql_sort_asc = true;
                                        }
                                    }
                                }
                                ui.end_row();
                                for row in &filtered_rows[row_range] {
                                    for (ci, cell) in row.iter().enumerate() {
                                        let is_id = res.columns.get(ci).is_some_and(|c| c == "Id")
                                            && (cell.len() == 15 || cell.len() == 18);
                                        if is_id {
                                            if ui.link(cell).on_hover_text("Open record in Salesforce").clicked() {
                                                spawn_sf_org_open(
                                                    self.tx.clone(),
                                                    self.workspace_root.clone(),
                                                    tab.target_org.clone(),
                                                    Some(format!("/{cell}")),
                                                );
                                            }
                                        } else {
                                            ui.monospace(RichText::new(cell).size(11.0));
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
    }
}
