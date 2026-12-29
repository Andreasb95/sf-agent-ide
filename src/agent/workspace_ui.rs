use crate::agent::session::AgentSession;
use crate::harness_bridge::HarnessCheckpointSummary;
use crate::theme::CobaltForgePalette;
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RightPanelTab {
    #[default]
    Chat,
    Workspace,
    Timeline,
    Memory,
}

#[derive(Default)]
pub struct WorkspaceUiActions {
    pub stop_run: bool,
    pub focus_gate: bool,
    pub resume_checkpoint: Option<(String, String)>,
    pub refresh_checkpoints: bool,
    pub clear_timeline: bool,
    pub export_timeline_json: bool,
}

pub fn render_agent_workspace(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    divider: egui::Color32,
    session: &AgentSession,
    busy: bool,
    pending_gate_title: Option<&str>,
    checkpoints: &[HarnessCheckpointSummary],
) -> WorkspaceUiActions {
    let mut actions = WorkspaceUiActions::default();

    egui::ScrollArea::vertical()
        .id_salt("agent_workspace_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 1. Execution Status & Controls
            egui::Frame::new()
                .fill(p.surface_low)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .stroke(Stroke::new(1.0_f32, divider))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (status_lbl, status_col) = if busy {
                            ("RUNNING", p.warning)
                        } else if !session.harness_packages.is_empty() {
                            ("IDLE / COMPLETED", p.success)
                        } else {
                            ("READY", p.on_surface_variant)
                        };
                        ui.label(RichText::new("●").color(status_col).size(11.0));
                        ui.label(
                            RichText::new(format!("HARNESS WORKSPACE — {status_lbl}"))
                                .color(p.secondary)
                                .strong()
                                .size(10.5),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if busy
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("⏹ Stop").color(p.on_primary).size(10.5),
                                        )
                                        .fill(p.error),
                                    )
                                    .clicked()
                            {
                                actions.stop_run = true;
                            }
                        });
                    });

                    if let Some((stage_idx, stage_msg)) = &session.harness_stage {
                        ui.add_space(6.0);
                        let stages = ["Plan", "Arch", "Dev", "Test", "Review"];
                        ui.horizontal_wrapped(|ui| {
                            for (idx, name) in stages.iter().enumerate() {
                                let i = idx as i32;
                                let (col, bg) = if i < *stage_idx {
                                    (p.success, p.surface_container)
                                } else if i == *stage_idx {
                                    (p.secondary, p.surface_high)
                                } else {
                                    (p.on_surface_variant, p.surface_container)
                                };
                                egui::Frame::new()
                                    .fill(bg)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(6, 2))
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if i == *stage_idx { p.secondary } else { divider },
                                    ))
                                    .show(ui, |ui| {
                                        let prefix = if i < *stage_idx {
                                            "✓ "
                                        } else if i == *stage_idx {
                                            "● "
                                        } else {
                                            ""
                                        };
                                        ui.label(
                                            RichText::new(format!("{prefix}{name}"))
                                                .color(col)
                                                .strong()
                                                .size(9.8),
                                        );
                                    });
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Stage {stage_idx}: {stage_msg}"))
                                .color(p.on_surface)
                                .size(11.2),
                        );
                    }
                    if let Some((cycle, max_cycles)) = session.harness_cycle {
                        ui.label(
                            RichText::new(format!("Cycle {cycle} / {max_cycles}"))
                                .color(p.accent_cyan)
                                .size(10.5),
                        );
                    }

                    if let Some(gate_title) = pending_gate_title {
                        ui.add_space(6.0);
                        egui::Frame::new()
                            .fill(p.surface_high)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 6))
                            .stroke(Stroke::new(1.0_f32, p.warning))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("⏸ Gate: {gate_title}"))
                                            .color(p.warning)
                                            .strong()
                                            .size(10.8),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Review Gate").clicked() {
                                                actions.focus_gate = true;
                                            }
                                        },
                                    );
                                });
                            });
                    }
                });

            ui.add_space(8.0);

            // 2. Token Usage, Cost & Context Window
            egui::Frame::new()
                .fill(p.surface_low)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .stroke(Stroke::new(1.0_f32, divider))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("TOKENS, COST & CONTEXT")
                            .color(p.secondary)
                            .strong()
                            .size(10.2),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Tokens: {}", session.total_tokens))
                                .color(p.on_surface)
                                .size(11.0),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("Cost: ${:.4}", session.harness_cost_usd))
                                .color(p.success)
                                .size(11.0),
                        );
                    });
                    if session.harness_context_max > 0 {
                        ui.add_space(4.0);
                        let frac = (session.harness_context_used as f32
                            / session.harness_context_max.max(1) as f32)
                            .clamp(0.0, 1.0);
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .text(format!(
                                    "Context: {} / {} tokens ({:.0}%)",
                                    session.harness_context_used,
                                    session.harness_context_max,
                                    frac * 100.0
                                ))
                                .desired_width(ui.available_width()),
                        );
                    }
                });

            ui.add_space(8.0);

            // 3. Active Agents & Model Routing
            if !session.harness_models.is_empty() {
                egui::Frame::new()
                    .fill(p.surface_low)
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .stroke(Stroke::new(1.0_f32, divider))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("AGENT MODEL ROUTING")
                                .color(p.secondary)
                                .strong()
                                .size(10.2),
                        );
                        ui.add_space(4.0);
                        let mut roles: Vec<_> = session.harness_models.iter().collect();
                        roles.sort_by(|a, b| a.0.cmp(b.0));
                        for (role, (model, tier)) in roles {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("[{role}]"))
                                        .color(p.accent_cyan)
                                        .strong()
                                        .size(10.5),
                                );
                                ui.label(RichText::new(model).color(p.on_surface).size(10.5));
                                ui.label(
                                    RichText::new(format!("({tier})"))
                                        .color(p.on_surface_variant)
                                        .size(10.0),
                                );
                            });
                        }
                    });
                ui.add_space(8.0);
            }

            // 4. Work Packages
            egui::Frame::new()
                .fill(p.surface_low)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .stroke(Stroke::new(1.0_f32, divider))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "WORK PACKAGES ({})",
                                session.harness_packages.len()
                            ))
                            .color(p.secondary)
                            .strong()
                            .size(10.2),
                        );
                        if !session.harness_packages.is_empty() {
                            let running = session.harness_packages.iter().filter(|pk| pk.status == "running").count();
                            let passed = session.harness_packages.iter().filter(|pk| pk.status == "passed").count();
                            let failed = session.harness_packages.iter().filter(|pk| pk.status == "failed").count();
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if failed > 0 {
                                    ui.label(RichText::new(format!("{failed} failed")).color(p.error).size(9.8));
                                }
                                if passed > 0 {
                                    ui.label(RichText::new(format!("{passed} passed")).color(p.success).size(9.8));
                                }
                                if running > 0 {
                                    ui.label(RichText::new(format!("{running} running")).color(p.warning).size(9.8));
                                }
                            });
                        }
                    });
                    ui.add_space(4.0);
                    if session.harness_packages.is_empty() {
                        ui.label(
                            RichText::new(
                                "Ingen aktive work packages endnu. Start Bille's Agent Harness i Chat for at se parallelle developer/tester-pakker her.",
                            )
                            .color(p.on_surface_variant)
                            .size(10.5),
                        );
                    } else {
                        for pkg in &session.harness_packages {
                            let status_col = match pkg.status.as_str() {
                                "passed" => p.success,
                                "failed" => p.error,
                                "running" => p.warning,
                                _ => p.on_surface_variant,
                            };
                            egui::Frame::new()
                                .fill(p.surface_container)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 6))
                                .stroke(Stroke::new(1.0_f32, divider))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("●").color(status_col).size(10.0));
                                        ui.label(
                                            RichText::new(&pkg.title)
                                                .color(p.on_surface)
                                                .strong()
                                                .size(10.8),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} • c{}",
                                                        pkg.kind, pkg.cycle
                                                    ))
                                                    .color(p.on_surface_variant)
                                                    .size(9.8),
                                                );
                                            },
                                        );
                                    });
                                    if let Some(spec) = &pkg.specialty {
                                        ui.label(
                                            RichText::new(format!("Specialty: {spec}"))
                                                .color(p.accent_cyan)
                                                .size(9.8),
                                        );
                                    }
                                    if let Some(err) = &pkg.error_summary
                                        && !err.trim().is_empty() {
                                            ui.label(
                                                RichText::new(err)
                                                    .color(p.error)
                                                    .size(10.0),
                                            );
                                        }
                                });
                            ui.add_space(4.0);
                        }
                    }
                });

            ui.add_space(8.0);

            // 5. Harness Time-Travel Checkpoints
            egui::Frame::new()
                .fill(p.surface_low)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .stroke(Stroke::new(1.0_f32, divider))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("HARNESS CHECKPOINTS ({})", checkpoints.len()))
                                .color(p.secondary)
                                .strong()
                                .size(10.2),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("↻ Refresh").clicked() {
                                actions.refresh_checkpoints = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                    if checkpoints.is_empty() {
                        ui.label(
                            RichText::new("Ingen checkpoints fundet i `.harness/checkpoints/`.")
                                .color(p.on_surface_variant)
                                .size(10.5),
                        );
                    } else {
                        for cp in checkpoints.iter().take(20) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&cp.label)
                                        .color(p.on_surface)
                                        .monospace()
                                        .size(10.2),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("▶ Resume").clicked() {
                                            actions.resume_checkpoint = Some((
                                                cp.spec_id.clone(),
                                                cp.checkpoint_id.clone(),
                                            ));
                                        }
                                    },
                                );
                            });
                        }
                    }
                });
        });

    actions
}

pub fn render_agent_timeline(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    divider: egui::Color32,
    session: &AgentSession,
    filter_query: &mut String,
    kind_filter: &mut String,
) -> WorkspaceUiActions {
    let mut actions = WorkspaceUiActions::default();

    egui::Frame::new()
        .fill(p.surface_low)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(8))
        .stroke(Stroke::new(1.0_f32, divider))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(filter_query)
                        .desired_width(140.0)
                        .hint_text("Filter timeline..."),
                );
                egui::ComboBox::from_id_salt("timeline_kind_filter")
                    .selected_text(if kind_filter.is_empty() {
                        "All".to_string()
                    } else {
                        kind_filter.clone()
                    })
                    .width(78.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(kind_filter, String::new(), "All");
                        ui.selectable_value(kind_filter, "tool".to_string(), "tool");
                        ui.selectable_value(kind_filter, "status".to_string(), "status");
                        ui.selectable_value(kind_filter, "model".to_string(), "model");
                        ui.selectable_value(kind_filter, "gate".to_string(), "gate");
                    });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Clear").clicked() {
                        actions.clear_timeline = true;
                    }
                    if ui.small_button("Export JSON").clicked() {
                        actions.export_timeline_json = true;
                    }
                });
            });
        });

    ui.add_space(6.0);

    let q = filter_query.trim().to_lowercase();
    let entries: Vec<_> = session
        .timeline_entries
        .iter()
        .rev()
        .filter(|e| {
            (kind_filter.is_empty() || e.kind == *kind_filter)
                && (q.is_empty()
                    || e.title.to_lowercase().contains(&q)
                    || e.role.to_lowercase().contains(&q)
                    || e.detail.to_lowercase().contains(&q))
        })
        .collect();

    if entries.is_empty() {
        ui.label(
            RichText::new("Ingen tidslinje-hændelser matcher filteret endnu.")
                .color(p.on_surface_variant)
                .size(11.0),
        );
        return actions;
    }

    egui::ScrollArea::vertical()
        .id_salt("agent_timeline_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for entry in entries {
                let status_col = match entry.status.as_str() {
                    "done" => p.success,
                    "error" => p.error,
                    "running" => p.warning,
                    _ => p.accent_cyan,
                };
                egui::Frame::new()
                    .fill(p.surface_container)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 6))
                    .stroke(Stroke::new(1.0_f32, divider))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("●").color(status_col).size(9.5));
                            ui.label(
                                RichText::new(&entry.role)
                                    .color(p.accent_cyan)
                                    .strong()
                                    .size(10.2),
                            );
                            ui.label(
                                RichText::new(&entry.title)
                                    .color(p.on_surface)
                                    .strong()
                                    .size(10.5),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if let Some(ms) = entry.duration_ms {
                                        ui.label(
                                            RichText::new(format!("{ms}ms"))
                                                .color(p.on_surface_variant)
                                                .size(9.5),
                                        );
                                    }
                                    if !entry.timestamp.is_empty() {
                                        ui.label(
                                            RichText::new(&entry.timestamp)
                                                .color(p.on_surface_variant)
                                                .size(9.5),
                                        );
                                    }
                                },
                            );
                        });
                        if !entry.detail.trim().is_empty() {
                            ui.label(
                                RichText::new(&entry.detail)
                                    .color(p.on_surface_variant)
                                    .size(10.0),
                            );
                        }
                    });
                ui.add_space(4.0);
            }
        });

    actions
}

#[derive(Default)]
pub struct DiffReviewModalActions {
    pub accept_idx: Option<usize>,
    pub reject_idx: Option<usize>,
    pub accept_all: bool,
    pub reject_all: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn render_batch_diff_review_modal(
    ctx: &egui::Context,
    p: CobaltForgePalette,
    _divider: egui::Color32,
    session: &AgentSession,
    workspace_root: &std::path::Path,
    selected_idx: &mut usize,
    side_by_side: &mut bool,
    open: &mut bool,
) -> DiffReviewModalActions {
    let mut actions = DiffReviewModalActions::default();
    let Some(cs) = &session.pending_changeset else {
        *open = false;
        return actions;
    };
    if cs.patches.is_empty() {
        *open = false;
        return actions;
    }
    if *selected_idx >= cs.patches.len() {
        *selected_idx = 0;
    }

    let mut is_open = *open;
    egui::Window::new(format!("Agent Diff Review — {}", cs.title))
        .open(&mut is_open)
        .collapsible(false)
        .resizable(true)
        .default_size([920.0, 560.0])
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(crate::ui_widgets::modal_window_frame(ctx, p))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} file(s) proposed", cs.patches.len()))
                        .color(p.on_surface_variant)
                        .size(11.0),
                );
                ui.separator();
                ui.selectable_value(side_by_side, false, "Unified");
                ui.selectable_value(side_by_side, true, "Side-by-Side");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Reject All").clicked() {
                        actions.reject_all = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("✓ Accept All").color(p.on_primary).strong(),
                            )
                            .fill(p.success),
                        )
                        .clicked()
                    {
                        actions.accept_all = true;
                    }
                });
            });
            ui.separator();

            ui.columns(2, |cols| {
                // Left column: file list + conflict detection
                cols[0].set_max_width(280.0);
                egui::ScrollArea::vertical()
                    .id_salt("diff_review_files")
                    .max_height(460.0)
                    .show(&mut cols[0], |ui| {
                        for (idx, patch) in cs.patches.iter().enumerate() {
                            let is_sel = idx == *selected_idx;
                            let status_lbl = match patch.accepted {
                                Some(true) => ("✓", p.success),
                                Some(false) => ("✕", p.error),
                                None => ("●", p.warning),
                            };
                            let has_conflict = check_patch_conflict(workspace_root, patch);
                            let (adds, dels) = count_diff_stats(&patch.unified_diff);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(status_lbl.0).color(status_lbl.1));
                                if ui
                                    .selectable_label(
                                        is_sel,
                                        RichText::new(&patch.file_path).monospace().size(10.8),
                                    )
                                    .clicked()
                                {
                                    *selected_idx = idx;
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if has_conflict {
                                        ui.label(
                                            RichText::new("⚠")
                                                .color(p.warning)
                                                .strong(),
                                        )
                                        .on_hover_text("File on disk may have diverged from patch context");
                                    }
                                    ui.monospace(RichText::new(format!("-{dels}")).color(p.error).size(9.5));
                                    ui.monospace(RichText::new(format!("+{adds}")).color(p.success).size(9.5));
                                });
                            });
                        }
                    });

                // Right column: diff viewer + per-file actions
                let patch = &cs.patches[*selected_idx];
                let has_conflict = check_patch_conflict(workspace_root, patch);
                cols[1].horizontal(|ui| {
                    ui.label(
                        RichText::new(&patch.file_path)
                            .color(p.primary)
                            .strong()
                            .monospace()
                            .size(11.5),
                    );
                    if has_conflict {
                        ui.label(
                            RichText::new("⚠ Disk conflict check warning")
                                .color(p.warning)
                                .size(10.5),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if patch.accepted.is_none() {
                            if ui.button("Reject File").clicked() {
                                actions.reject_idx = Some(*selected_idx);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Accept File").color(p.on_primary),
                                    )
                                    .fill(p.success),
                                )
                                .clicked()
                            {
                                actions.accept_idx = Some(*selected_idx);
                            }
                        }
                    });
                });
                cols[1].separator();
                egui::ScrollArea::both()
                    .id_salt("diff_review_body")
                    .max_height(430.0)
                    .show(&mut cols[1], |ui| {
                        if *side_by_side {
                            let current = std::fs::read_to_string(workspace_root.join(&patch.file_path))
                                .unwrap_or_default();
                            ui.columns(2, |sc| {
                                sc[0].label(RichText::new("CURRENT (DISK)").color(p.error).size(10.0));
                                for (i, line) in current.lines().take(250).enumerate() {
                                    sc[0].monospace(
                                        RichText::new(format!("{:>4} | {line}", i + 1))
                                            .color(p.on_surface_variant)
                                            .size(10.0),
                                    );
                                }
                                sc[1].label(RichText::new("PROPOSED (AGENT)").color(p.success).size(10.0));
                                for (i, line) in patch.proposed_text.lines().take(250).enumerate() {
                                    sc[1].monospace(
                                        RichText::new(format!("{:>4} | {line}", i + 1))
                                            .color(p.on_surface)
                                            .size(10.0),
                                    );
                                }
                            });
                        } else {
                            for line in patch.unified_diff.lines() {
                                let col = if line.starts_with('+') && !line.starts_with("+++") {
                                    p.success
                                } else if line.starts_with('-') && !line.starts_with("---") {
                                    p.error
                                } else if line.starts_with("@@") {
                                    p.accent_cyan
                                } else {
                                    p.on_surface_variant
                                };
                                ui.monospace(RichText::new(line).color(col).size(10.5));
                            }
                        }
                    });
            });
        });

    *open = is_open;
    actions
}

fn check_patch_conflict(
    workspace_root: &std::path::Path,
    patch: &crate::agent::session::FilePatchProposal,
) -> bool {
    let abs = workspace_root.join(&patch.file_path);
    let Ok(disk) = std::fs::read_to_string(&abs) else {
        return false;
    };
    for line in patch.unified_diff.lines() {
        if let Some(removed) = line.strip_prefix('-')
            && !line.starts_with("---") && !removed.trim().is_empty() && !disk.contains(removed.trim()) {
                return true;
            }
    }
    false
}

fn count_diff_stats(unified_diff: &str) -> (usize, usize) {
    let mut adds = 0usize;
    let mut dels = 0usize;
    for line in unified_diff.lines() {
        if line.starts_with('+') && !line.starts_with("+++") {
            adds += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            dels += 1;
        }
    }
    (adds, dels)
}

#[cfg(test)]
mod tests {
    use super::count_diff_stats;

    #[test]
    fn counts_unified_diff_additions_and_deletions() {
        let diff = "--- a/foo.cls\n+++ b/foo.cls\n@@ -1,2 +1,3 @@\n-old\n+new1\n+new2\n ctx\n";
        assert_eq!(count_diff_stats(diff), (2, 1));
    }
}

