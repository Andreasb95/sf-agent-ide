use super::*;
use crate::git_cockpit::{
    compute_branch_salesforce_delta, load_commit_graph, load_file_history, load_reflog,
    load_worktrees,
};

impl SfAgentIdeApp {
    pub(super) fn refresh_git_cockpit(&mut self) {
        self.git_graph_nodes = load_commit_graph(&self.workspace_root, 120).unwrap_or_default();
        self.git_worktrees = load_worktrees(&self.workspace_root).unwrap_or_default();
        self.git_reflog = load_reflog(&self.workspace_root, 40).unwrap_or_default();
        if let Some(buf) = self.open_buffers.get(self.active_tab) {
            self.git_file_history =
                load_file_history(&self.workspace_root, &buf.file.rel_path, 40).unwrap_or_default();
        }
        if self.git_delta_base.is_empty() {
            self.git_delta_base = if self.git_summary.branches.iter().any(|b| b == "main") {
                "main".to_string()
            } else {
                "master".to_string()
            };
        }
        if self.git_delta_target.is_empty() {
            self.git_delta_target = self.git_summary.branch.clone();
        }
    }

    pub(super) fn render_git_cockpit(&mut self, ui: &mut egui::Ui, p: CobaltForgePalette) {
        let divider = p.subtle_divider(self.theme_preset.is_dark());
        let lane_palette = [
            p.primary,
            p.accent_cyan,
            p.secondary,
            p.success,
            p.warning,
            p.error,
        ];

        // Header Bar
        let hdr_resp = egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::ZERO)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("GIT COCKPIT")
                            .color(p.on_surface)
                            .strong()
                            .size(12.5),
                    );
                    ui.monospace(
                        RichText::new(format!("({})", self.git_summary.branch))
                            .color(p.secondary)
                            .size(11.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if crate::ui::components::secondary_button(ui, "Close Cockpit", p).clicked() {
                            self.show_git_cockpit = false;
                        }
                        if crate::ui::components::secondary_button(ui, "↻ Refresh", p).clicked() {
                            self.refresh_git_cockpit();
                        }
                        if crate::ui::components::secondary_button(ui, "Undo Last Git (Reflog)", p)
                            .on_hover_text("Soft reset to HEAD@{1}")
                            .clicked()
                            && self.busy_task.is_none()
                        {
                            self.busy_task = Some("git reset --soft HEAD@{1}".to_string());
                            spawn_git_command(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                vec!["reset".into(), "--soft".into(), "HEAD@{1}".into()],
                            );
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(14.0, 4.0);
                    for (idx, lbl) in [
                        (0usize, "Commit Graph"),
                        (1usize, "Branch Delta -> SF"),
                        (2usize, "Worktrees & Reflog"),
                        (3usize, "File History"),
                    ] {
                        if crate::ui_widgets::render_underline_tab(
                            ui,
                            lbl,
                            None,
                            self.git_cockpit_tab == idx,
                            p,
                        )
                        .clicked()
                        {
                            self.git_cockpit_tab = idx;
                            self.refresh_git_cockpit();
                        }
                    }
                });
            })
            .response;
        ui.painter().line_segment(
            [hdr_resp.rect.left_bottom(), hdr_resp.rect.right_bottom()],
            Stroke::new(1.0_f32, divider),
        );

        ui.add_space(6.0);

        match self.git_cockpit_tab {
            0 => {
                // GPU-Accelerated Commit Graph + Selected Commit Inspector
                if self.git_graph_nodes.is_empty() {
                    self.refresh_git_cockpit();
                }
                let row_h = 26.0_f32;
                let avail_h = (ui.available_height() - 130.0).max(200.0);
                egui::Frame::new()
                    .fill(p.surface_lowest)
                    .stroke(Stroke::new(1.0_f32, divider))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("git_commit_graph_scroll")
                            .max_height(avail_h)
                            .show_rows(ui, row_h, self.git_graph_nodes.len(), |ui, range| {
                                for idx in range {
                                    let node = &self.git_graph_nodes[idx];
                                    let is_sel = self
                                        .git_selected_commit
                                        .as_deref()
                                        == Some(node.hash.as_str());
                                    let row_w = ui.available_width();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(row_w, row_h),
                                        egui::Sense::click(),
                                    );
                                    if is_sel {
                                        ui.painter().rect_filled(rect, 4.0, p.surface_high);
                                    } else if resp.hovered() {
                                        ui.painter().rect_filled(rect, 4.0, p.surface_low);
                                    }

                                    let lane_w = 16.0_f32;
                                    let cx = rect.left() + 14.0 + (node.lane.min(7) as f32) * lane_w;
                                    let cy = rect.center().y;
                                    let col = lane_palette[node.color_idx % lane_palette.len()];

                                    // Vertical/parent connector line
                                    ui.painter().line_segment(
                                        [egui::pos2(cx, rect.top()), egui::pos2(cx, rect.bottom())],
                                        Stroke::new(1.5_f32, col.gamma_multiply(0.55)),
                                    );
                                    // Merge/branch bezier to extra parent lanes
                                    if node.parents.len() > 1 {
                                        let px = cx + lane_w;
                                        let p0 = egui::pos2(cx, cy);
                                        let p1 = egui::pos2(cx, rect.bottom());
                                        let p2 = egui::pos2(px, cy);
                                        let p3 = egui::pos2(px, rect.bottom());
                                        let bez = egui::epaint::CubicBezierShape::from_points_stroke(
                                            [p0, p1, p2, p3],
                                            false,
                                            Color32::TRANSPARENT,
                                            Stroke::new(1.5_f32, p.secondary.gamma_multiply(0.75)),
                                        );
                                        ui.painter().add(bez);
                                    }
                                    // Commit dot
                                    ui.painter().circle_filled(egui::pos2(cx, cy), 4.5, col);
                                    ui.painter().circle_stroke(
                                        egui::pos2(cx, cy),
                                        4.5,
                                        Stroke::new(1.0_f32, p.surface_lowest),
                                    );

                                    let mut text_x = rect.left() + 56.0;
                                    // Ref pills
                                    for r in node.refs.iter().take(2) {
                                        let pill_col = if r.contains("HEAD") {
                                            p.accent_cyan
                                        } else {
                                            p.primary
                                        };
                                        let r_disp: String = if r.chars().count() > 16 {
                                            format!("{}…", r.chars().take(15).collect::<String>())
                                        } else {
                                            r.clone()
                                        };
                                        let pill_w = (r_disp.len() as f32 * 6.2 + 12.0).min(118.0);
                                        let pill_rect = egui::Rect::from_center_size(
                                            egui::pos2(text_x + pill_w * 0.5, cy),
                                            egui::vec2(pill_w, 16.0),
                                        );
                                        ui.painter().rect_filled(
                                            pill_rect,
                                            4.0,
                                            pill_col.gamma_multiply(0.18),
                                        );
                                        ui.painter().with_clip_rect(pill_rect).text(
                                            pill_rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            &r_disp,
                                            egui::FontId::monospace(9.5),
                                            pill_col,
                                        );
                                        text_x += pill_w + 6.0;
                                    }

                                    let meta = format!("{} · {}", node.short_hash, node.relative_date);
                                    let meta_reserve = (meta.len() as f32 * 6.2 + 18.0).min(170.0);
                                    let subj_clip = egui::Rect::from_min_max(
                                        egui::pos2(text_x, rect.top()),
                                        egui::pos2((rect.right() - meta_reserve).max(text_x + 30.0), rect.bottom()),
                                    );
                                    ui.painter().with_clip_rect(subj_clip).text(
                                        egui::pos2(text_x, cy),
                                        egui::Align2::LEFT_CENTER,
                                        &node.subject,
                                        egui::FontId::proportional(11.5),
                                        p.on_surface,
                                    );
                                    ui.painter().text(
                                        egui::pos2(rect.right() - 8.0, cy),
                                        egui::Align2::RIGHT_CENTER,
                                        meta,
                                        egui::FontId::monospace(10.0),
                                        p.on_surface_variant,
                                    );

                                    if resp.clicked() {
                                        self.git_selected_commit = Some(node.hash.clone());
                                    }
                                }
                            });
                    });

                if let Some(sel_hash) = self.git_selected_commit.clone()
                    && let Some(node) = self.git_graph_nodes.iter().find(|n| n.hash == sel_hash).cloned()
                {
                    ui.add_space(6.0);
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, p.primary.gamma_multiply(0.4)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.monospace(RichText::new(&node.short_hash).color(p.primary).strong());
                                ui.label(RichText::new(&node.subject).color(p.on_surface).strong());
                                ui.label(RichText::new(format!("({} · {})", node.author, node.relative_date)).color(p.on_surface_variant).size(10.5));
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Checkout")).clicked() {
                                    self.busy_task = Some(format!("git checkout {}", node.short_hash));
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["checkout".into(), node.hash.clone()]);
                                }
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Cherry-Pick")).clicked() {
                                    self.busy_task = Some(format!("git cherry-pick {}", node.short_hash));
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["cherry-pick".into(), node.hash.clone()]);
                                }
                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Revert")).clicked() {
                                    self.busy_task = Some(format!("git revert {}", node.short_hash));
                                    spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["revert".into(), "--no-edit".into(), node.hash.clone()]);
                                }
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("Explain Commit with AI").color(p.secondary).strong())
                                            .stroke(Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.5))),
                                    )
                                    .clicked()
                                {
                                    self.agent_prompt = format!(
                                        "Explain commit `{}` (\"{}\") by {} ({}). Summarize its intent, risk, and any Salesforce metadata impact.",
                                        node.short_hash, node.subject, node.author, node.relative_date
                                    );
                                    self.show_right_panel = true;
                                    self.right_panel_tab = RightPanelTab::Chat;
                                }
                                if ui.small_button("Deploy Commit Delta to SF").clicked() {
                                    self.git_cockpit_tab = 1;
                                    self.git_delta_base = format!("{}~1", node.short_hash);
                                    self.git_delta_target = node.short_hash;
                                    self.git_delta_files = compute_branch_salesforce_delta(
                                        &self.workspace_root,
                                        &self.git_delta_base,
                                        &self.git_delta_target,
                                    )
                                    .unwrap_or_default();
                                }
                            });
                        });
                }
            }
            1 => {
                // Branch / Commit Delta -> Salesforce Deploy
                ui.horizontal_wrapped(|ui| {
                    ui.label("Base:");
                    ui.add(egui::TextEdit::singleline(&mut self.git_delta_base).desired_width(130.0));
                    ui.label("Target:");
                    ui.add(egui::TextEdit::singleline(&mut self.git_delta_target).desired_width(130.0));
                    if ui.button("Compute SF Delta").clicked() {
                        self.git_delta_files = compute_branch_salesforce_delta(
                            &self.workspace_root,
                            &self.git_delta_base,
                            &self.git_delta_target,
                        )
                        .unwrap_or_default();
                    }
                    if !self.git_delta_files.is_empty()
                        && ui.button("Open in Deploy Wizard").clicked()
                    {
                        self.deploy_workflow.open = true;
                    }
                });
                ui.separator();
                if self.git_delta_files.is_empty() {
                    ui.weak("No Salesforce metadata delta computed yet. Click 'Compute SF Delta'.");
                } else {
                    egui::ScrollArea::vertical().id_salt("git_delta_scroll").max_height(320.0).show(ui, |ui| {
                        for f in &self.git_delta_files {
                            ui.monospace(RichText::new(f).color(p.accent_cyan).size(11.0));
                        }
                    });
                }
            }
            2 => {
                // Worktrees & Reflog Time Machine
                ui.columns(2, |cols| {
                    cols[0].label(RichText::new("ACTIVE WORKTREES").color(p.secondary).strong().size(10.5));
                    egui::ScrollArea::vertical().id_salt("wt_scroll").max_height(340.0).show(&mut cols[0], |ui| {
                        for wt in &self.git_worktrees {
                            egui::Frame::new()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.0_f32, divider))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.monospace(RichText::new(&wt.branch).color(p.accent_cyan).strong());
                                        ui.monospace(RichText::new(&wt.head).color(p.on_surface_variant).size(10.0));
                                    });
                                    ui.monospace(RichText::new(&wt.path).color(p.on_surface).size(10.0));
                                });
                            ui.add_space(4.0);
                        }
                    });

                    cols[1].label(RichText::new("REFLOG TIME MACHINE").color(p.primary).strong().size(10.5));
                    let mut reset_target: Option<String> = None;
                    egui::ScrollArea::vertical().id_salt("reflog_scroll").max_height(340.0).show(&mut cols[1], |ui| {
                        for rl in &self.git_reflog {
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(&rl.selector).color(p.primary).size(10.0));
                                ui.monospace(RichText::new(&rl.short_hash).color(p.on_surface_variant).size(10.0));
                                ui.label(RichText::new(&rl.message).color(p.on_surface).size(10.5));
                                if ui.small_button("Reset --soft").clicked() {
                                    reset_target = Some(rl.selector.clone());
                                }
                            });
                        }
                    });
                    if let Some(sel) = reset_target
                        && self.busy_task.is_none()
                    {
                        self.busy_task = Some(format!("git reset --soft {sel}"));
                        spawn_git_command(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            vec!["reset".into(), "--soft".into(), sel],
                        );
                    }
                });
            }
            _ => {
                // File History
                if self.git_file_history.is_empty() {
                    ui.weak("Open a file in the editor and click Refresh to inspect its Git history.");
                } else {
                    egui::ScrollArea::vertical().id_salt("file_hist_scroll").max_height(340.0).show(ui, |ui| {
                        for fh in &self.git_file_history {
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(&fh.short_hash).color(p.primary).size(10.5));
                                ui.label(RichText::new(&fh.subject).color(p.on_surface).size(11.0));
                                ui.label(RichText::new(format!("{} · {}", fh.author, fh.relative_date)).color(p.on_surface_variant).size(10.0));
                            });
                        }
                    });
                }
            }
        }
    }
}
