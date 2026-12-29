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
                                .color(p.on_surface_variant)
                                .size(10.5),
                        );
                    }

                    // SDD 4-Stage Control Plane & Live Swarm Activity Card
                    ui.add_space(6.0);
                    let patch_count = session
                        .pending_changeset
                        .as_ref()
                        .map_or(0, |cs| cs.patches.len());
                    let active_sdd_stage: usize = if patch_count > 0
                        || session.harness_stage.as_ref().is_some_and(|(s, _)| *s >= 3)
                    {
                        3
                    } else if session.harness_stage.as_ref().is_some_and(|(s, _)| *s >= 2)
                        || !session.harness_packages.is_empty()
                    {
                        2
                    } else if pending_gate_title.is_some()
                        || session.harness_stage.as_ref().is_some_and(|(s, _)| *s >= 1)
                    {
                        1
                    } else {
                        0
                    };
                    let sdd_steps = [
                        "1. Spec",
                        "2. Architect + Gate",
                        "3. Parallel Tasks",
                        "4. Quarantine",
                    ];
                    ui.horizontal_wrapped(|ui| {
                        for (idx, lbl) in sdd_steps.iter().enumerate() {
                            let (col, bg) = if idx < active_sdd_stage {
                                (p.success, p.surface_container)
                            } else if idx == active_sdd_stage && (busy || pending_gate_title.is_some()) {
                                (p.primary, p.surface_high)
                            } else {
                                (p.on_surface_variant, p.surface_container)
                            };
                            egui::Frame::new()
                                .fill(bg)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(6, 2))
                                .stroke(Stroke::new(1.0_f32, col.gamma_multiply(0.4)))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(*lbl).color(col).size(9.5).strong());
                                });
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let running_tools = session
                            .tool_activities
                            .iter()
                            .filter(|t| t.status.eq_ignore_ascii_case("running"))
                            .count();
                        let failed_tools = session
                            .tool_activities
                            .iter()
                            .filter(|t| t.status.eq_ignore_ascii_case("error") || t.status.eq_ignore_ascii_case("failed"))
                            .count();
                        ui.monospace(
                            RichText::new(format!(
                                "Tools: {} ({} active, {} err) | Patches: {}",
                                session.tool_activities.len(),
                                running_tools,
                                failed_tools,
                                patch_count
                            ))
                            .color(p.on_surface_variant)
                            .size(9.8),
                        );
                        if !busy
                            && let Some(latest_cp) = checkpoints.first()
                            && ui
                                .small_button(format!("▶ Resume {}", latest_cp.checkpoint_id))
                                .on_hover_text("Resume from latest harness checkpoint")
                                .clicked()
                        {
                            actions.resume_checkpoint =
                                Some((latest_cp.spec_id.clone(), latest_cp.checkpoint_id.clone()));
                        }
                    });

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
                    } else if session.harness_context_used > 0 {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("Context: {} tokens", session.harness_context_used))
                                .color(p.on_surface_variant)
                                .size(10.5),
                        );
                    }
                    if let Some(bd) = &session.harness_context_breakdown {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if !bd.role.is_empty() {
                                ui.label(
                                    RichText::new(format!("Role: {}", bd.role))
                                        .color(p.accent_cyan)
                                        .size(10.0),
                                );
                            }
                            if let Some(model) = &bd.model {
                                ui.label(
                                    RichText::new(model)
                                        .color(p.on_surface_variant)
                                        .size(10.0),
                                );
                            }
                            let cal_label = if bd.calibrated { "calibrated" } else { "estimated" };
                            let cal_color = if bd.calibrated { p.success } else { p.on_surface_variant };
                            ui.label(RichText::new(format!("[{cal_label}]")).color(cal_color).size(9.5));
                        });
                        let segments = [
                            ("System", bd.system_tokens, p.accent_cyan),
                            ("Tools", bd.tools_tokens, p.secondary),
                            ("User", bd.user_tokens, p.success),
                            ("Assistant", bd.assistant_tokens, p.primary),
                            ("Tool Results", bd.tool_results_tokens, p.warning),
                        ];
                        let seg_total: u64 = segments.iter().map(|(_, t, _)| *t).sum();
                        if seg_total > 0 {
                            let avail_w = ui.available_width().max(40.0);
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(avail_w, 6.0),
                                egui::Sense::hover(),
                            );
                            let painter = ui.painter();
                            painter.rect_filled(rect, CornerRadius::same(3), p.surface_high);
                            let mut x = rect.min.x;
                            for (_, tokens, color) in segments {
                                if tokens == 0 {
                                    continue;
                                }
                                let w = (tokens as f32 / seg_total as f32) * rect.width();
                                let seg_rect = egui::Rect::from_min_max(
                                    egui::pos2(x, rect.min.y),
                                    egui::pos2((x + w).min(rect.max.x), rect.max.y),
                                );
                                painter.rect_filled(seg_rect, CornerRadius::same(2), color);
                                x += w;
                            }
                            ui.add_space(3.0);
                            ui.horizontal_wrapped(|ui| {
                                for (name, tokens, color) in segments {
                                    if tokens == 0 {
                                        continue;
                                    }
                                    ui.label(
                                        RichText::new(format!("■ {name}: {tokens}"))
                                            .color(color)
                                            .size(9.5),
                                    );
                                }
                            });
                        }
                    }
                });

            ui.add_space(8.0);

            // 3. Active Agents & Model Routing
            if !session.harness_routing_decisions.is_empty() || !session.harness_models.is_empty() {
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
                        if !session.harness_routing_decisions.is_empty() {
                            let mut roles: Vec<_> = session.harness_routing_decisions.iter().collect();
                            roles.sort_by(|a, b| a.0.cmp(b.0));
                            for (role, dec) in roles {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format!("[{role}]"))
                                            .color(p.accent_cyan)
                                            .strong()
                                            .size(10.5),
                                    );
                                    ui.label(RichText::new(&dec.model).color(p.on_surface).size(10.5));
                                    ui.label(
                                        RichText::new(format!("({})", dec.tier))
                                            .color(p.on_surface_variant)
                                            .size(10.0),
                                    );
                                    if dec.fallback_used {
                                        let fb_text = match &dec.fallback_from {
                                            Some(from) => format!("⚠ fallback from {from}"),
                                            None => "⚠ fallback".to_string(),
                                        };
                                        ui.label(RichText::new(fb_text).color(p.warning).size(9.8));
                                    }
                                });
                                let mut meta_parts = Vec::new();
                                if let Some(rule) = &dec.matched_rule {
                                    meta_parts.push(format!("rule: {rule}"));
                                }
                                if let Some(profile) = &dec.profile {
                                    meta_parts.push(format!("profile: {profile}"));
                                }
                                if let Some(effort) = &dec.reasoning_effort {
                                    meta_parts.push(format!("effort: {effort}"));
                                }
                                if let Some(budget) = dec.thinking_budget_tokens {
                                    meta_parts.push(format!("thinking: {budget}t"));
                                }
                                if let Some(attempt) = dec.attempt_number
                                    && attempt > 1
                                {
                                    meta_parts.push(format!("attempt #{attempt}"));
                                }
                                if let Some(reason) = &dec.escalation_reason {
                                    meta_parts.push(reason.clone());
                                }
                                if !meta_parts.is_empty() {
                                    ui.label(
                                        RichText::new(format!("  {}", meta_parts.join(" · ")))
                                            .color(p.on_surface_variant)
                                            .size(9.6),
                                    );
                                }
                            }
                        } else {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffReviewShortcut {
    Close,
    NextFile,
    PrevFile,
    AcceptCurrent,
    RejectCurrent,
    AcceptAll,
    ToggleView,
}

fn detect_diff_review_shortcut(ctx: &egui::Context) -> Option<DiffReviewShortcut> {
    if ctx.wants_keyboard_input() {
        return None;
    }
    ctx.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
            Some(DiffReviewShortcut::Close)
        } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter) {
            Some(DiffReviewShortcut::AcceptAll)
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::J)
        {
            Some(DiffReviewShortcut::NextFile)
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::K)
        {
            Some(DiffReviewShortcut::PrevFile)
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::A)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
        {
            Some(DiffReviewShortcut::AcceptCurrent)
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::R)
            || i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
        {
            Some(DiffReviewShortcut::RejectCurrent)
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::V) {
            Some(DiffReviewShortcut::ToggleView)
        } else {
            None
        }
    })
}

fn summarize_patch_statuses(
    patches: &[crate::agent::session::FilePatchProposal],
) -> (usize, usize, usize) {
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    let mut pending = 0usize;
    for patch in patches {
        match patch.accepted {
            Some(true) => accepted += 1,
            Some(false) => rejected += 1,
            None => pending += 1,
        }
    }
    (accepted, rejected, pending)
}

fn step_patch_index(current_idx: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let clamped = current_idx.min(len - 1) as isize;
    let next = (clamped + delta).clamp(0, (len - 1) as isize);
    next as usize
}

fn next_pending_patch_index(
    patches: &[crate::agent::session::FilePatchProposal],
    current_idx: usize,
) -> Option<usize> {
    let len = patches.len();
    if len <= 1 {
        return None;
    }
    for offset in 1..len {
        let idx = (current_idx + offset) % len;
        if patches[idx].accepted.is_none() {
            return Some(idx);
        }
    }
    None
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
    if let Some(shortcut) = detect_diff_review_shortcut(ctx) {
        match shortcut {
            DiffReviewShortcut::Close => is_open = false,
            DiffReviewShortcut::NextFile => {
                *selected_idx = step_patch_index(*selected_idx, cs.patches.len(), 1);
            }
            DiffReviewShortcut::PrevFile => {
                *selected_idx = step_patch_index(*selected_idx, cs.patches.len(), -1);
            }
            DiffReviewShortcut::ToggleView => *side_by_side = !*side_by_side,
            DiffReviewShortcut::AcceptAll => actions.accept_all = true,
            DiffReviewShortcut::AcceptCurrent => {
                if cs.patches[*selected_idx].accepted.is_none() {
                    actions.accept_idx = Some(*selected_idx);
                    if let Some(next) = next_pending_patch_index(&cs.patches, *selected_idx) {
                        *selected_idx = next;
                    }
                }
            }
            DiffReviewShortcut::RejectCurrent => {
                if cs.patches[*selected_idx].accepted.is_none() {
                    actions.reject_idx = Some(*selected_idx);
                    if let Some(next) = next_pending_patch_index(&cs.patches, *selected_idx) {
                        *selected_idx = next;
                    }
                }
            }
        }
    }

    let (accepted_cnt, rejected_cnt, pending_cnt) = summarize_patch_statuses(&cs.patches);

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
                    RichText::new(format!(
                        "{} file(s) · {} pending · {} accepted · {} rejected",
                        cs.patches.len(),
                        pending_cnt,
                        accepted_cnt,
                        rejected_cnt
                    ))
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
                        .on_hover_text("Accept all remaining patches (Ctrl+Enter)")
                        .clicked()
                    {
                        actions.accept_all = true;
                    }
                });
            });
            ui.separator();

            ui.columns(2, |cols| {
                // Left column: file list + conflict detection + quick actions
                cols[0].set_max_width(300.0);
                egui::ScrollArea::vertical()
                    .id_salt("diff_review_files")
                    .max_height(430.0)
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
                                    if patch.accepted.is_none() {
                                        if ui
                                            .small_button(RichText::new("✕").color(p.error))
                                            .on_hover_text("Quick reject file (R / Backspace)")
                                            .clicked()
                                        {
                                            actions.reject_idx = Some(idx);
                                            if let Some(next) =
                                                next_pending_patch_index(&cs.patches, idx)
                                            {
                                                *selected_idx = next;
                                            }
                                        }
                                        if ui
                                            .small_button(RichText::new("✓").color(p.success))
                                            .on_hover_text("Quick accept file (A / Enter)")
                                            .clicked()
                                        {
                                            actions.accept_idx = Some(idx);
                                            if let Some(next) =
                                                next_pending_patch_index(&cs.patches, idx)
                                            {
                                                *selected_idx = next;
                                            }
                                        }
                                    }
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
                            if ui
                                .button("Reject File")
                                .on_hover_text("Reject selected file (R / Backspace)")
                                .clicked()
                            {
                                actions.reject_idx = Some(*selected_idx);
                                if let Some(next) =
                                    next_pending_patch_index(&cs.patches, *selected_idx)
                                {
                                    *selected_idx = next;
                                }
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Accept File").color(p.on_primary),
                                    )
                                    .fill(p.success),
                                )
                                .on_hover_text("Accept selected file (A / Enter)")
                                .clicked()
                            {
                                actions.accept_idx = Some(*selected_idx);
                                if let Some(next) =
                                    next_pending_patch_index(&cs.patches, *selected_idx)
                                {
                                    *selected_idx = next;
                                }
                            }
                        }
                    });
                });
                cols[1].separator();
                if crate::sf_semantic_diff::is_semantic_metadata_path(&patch.file_path) {
                    let current = std::fs::read_to_string(workspace_root.join(&patch.file_path))
                        .unwrap_or_default();
                    if let Some(entries) = crate::sf_semantic_diff::compute_semantic_diff(
                        &patch.file_path,
                        &current,
                        &patch.proposed_text,
                    ) {
                        egui::Frame::new()
                            .fill(p.surface_low)
                            .stroke(Stroke::new(1.0_f32, p.accent_cyan.gamma_multiply(0.4)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(8))
                            .show(&mut cols[1], |ui| {
                                ui.label(
                                    RichText::new(format!("SEMANTIC METADATA DIFF ({})", entries.len()))
                                        .color(p.accent_cyan)
                                        .size(10.0)
                                        .strong(),
                                );
                                if entries.is_empty() {
                                    ui.weak("No semantic Flow/Permission changes detected.");
                                } else {
                                    egui::ScrollArea::vertical()
                                        .id_salt("semantic_diff_scroll")
                                        .max_height(100.0)
                                        .show(ui, |ui| {
                                            for entry in entries.iter().take(40) {
                                                let col = match entry.kind {
                                                    crate::sf_semantic_diff::SemanticDiffKind::Added => p.success,
                                                    crate::sf_semantic_diff::SemanticDiffKind::Removed => p.error,
                                                    crate::sf_semantic_diff::SemanticDiffKind::Modified => p.warning,
                                                };
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.monospace(RichText::new(entry.kind.symbol()).color(col).strong());
                                                    ui.label(RichText::new(&entry.category).color(p.on_surface_variant).size(10.0));
                                                    ui.monospace(RichText::new(&entry.target).color(p.on_surface).size(10.5).strong());
                                                    ui.label(RichText::new(&entry.detail).color(p.on_surface_variant).size(10.0));
                                                });
                                            }
                                        });
                                }
                            });
                        cols[1].add_space(4.0);
                    }
                }
                egui::ScrollArea::both()
                    .id_salt("diff_review_body")
                    .max_height(400.0)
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

            ui.separator();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        "↑/↓ or J/K Navigate  ·  A/Enter Accept  ·  R/Backspace Reject  ·  V Toggle View  ·  Ctrl+Enter Accept All  ·  Esc Close",
                    )
                    .color(p.on_surface_variant)
                    .size(10.0),
                );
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
    use super::{
        count_diff_stats, next_pending_patch_index, step_patch_index, summarize_patch_statuses,
    };
    use crate::agent::session::FilePatchProposal;

    fn sample_patch(path: &str, accepted: Option<bool>) -> FilePatchProposal {
        FilePatchProposal {
            file_path: path.to_string(),
            title: "edit".to_string(),
            unified_diff: String::new(),
            proposed_text: String::new(),
            accepted,
        }
    }

    #[test]
    fn counts_unified_diff_additions_and_deletions() {
        let diff = "--- a/foo.cls\n+++ b/foo.cls\n@@ -1,2 +1,3 @@\n-old\n+new1\n+new2\n ctx\n";
        assert_eq!(count_diff_stats(diff), (2, 1));
    }

    #[test]
    fn summarizes_patch_statuses_counts() {
        let patches = vec![
            sample_patch("a.cls", Some(true)),
            sample_patch("b.cls", Some(false)),
            sample_patch("c.cls", None),
            sample_patch("d.cls", None),
        ];
        assert_eq!(summarize_patch_statuses(&patches), (1, 1, 2));
    }

    #[test]
    fn steps_patch_index_with_clamping_and_empty_slice() {
        assert_eq!(step_patch_index(0, 0, 1), 0);
        assert_eq!(step_patch_index(0, 3, -1), 0);
        assert_eq!(step_patch_index(0, 3, 1), 1);
        assert_eq!(step_patch_index(2, 3, 1), 2);
        assert_eq!(step_patch_index(5, 3, -1), 1);
    }

    #[test]
    fn finds_next_pending_patch_wrapping_around() {
        let patches = vec![
            sample_patch("a.cls", None),
            sample_patch("b.cls", Some(true)),
            sample_patch("c.cls", None),
        ];
        assert_eq!(next_pending_patch_index(&patches, 0), Some(2));
        assert_eq!(next_pending_patch_index(&patches, 2), Some(0));
    }

    #[test]
    fn returns_none_when_no_other_pending_patch_exists() {
        let patches = vec![
            sample_patch("a.cls", Some(true)),
            sample_patch("b.cls", None),
            sample_patch("c.cls", Some(false)),
        ];
        assert_eq!(next_pending_patch_index(&patches, 1), None);
        assert_eq!(next_pending_patch_index(&patches[..1], 0), None);
    }
}

