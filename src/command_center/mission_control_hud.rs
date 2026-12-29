use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::harness_updater::HarnessUpdateStatus;
use super::protocol::{HarnessCommand, PipelineStage};
use super::store::{HarnessStore, StoreUiAction};
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

const PIPELINE_STEPS: &[(PipelineStage, &str)] = &[
    (PipelineStage::Architect, "1. Architect"),
    (PipelineStage::HumanGate, "2. Human Gate"),
    (PipelineStage::Swarm, "3. Swarm"),
    (PipelineStage::Validation, "4. Validation"),
    (PipelineStage::SelfHealing, "5. Self-Healing"),
];

fn stage_order(stage: PipelineStage) -> Option<usize> {
    match stage {
        PipelineStage::Architect => Some(0),
        PipelineStage::HumanGate => Some(1),
        PipelineStage::Swarm => Some(2),
        PipelineStage::Validation => Some(3),
        PipelineStage::SelfHealing => Some(4),
        PipelineStage::Completed => Some(5),
        _ => None,
    }
}

/// Renders the fixed top Mission Control HUD bar from `Entity<HarnessStore>`.
pub fn render_mission_control_hud(
    store: &Entity<HarnessStore>,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme().clone();
    let store_state = &store.read(cx).state;
    let active_state = store_state.state_at_replay();

    let gate_active = active_state.active_gate.is_some()
        || active_state.stage == PipelineStage::HumanGate;
    let quarantine_count = active_state.unresolved_quarantine_count();
    let current_order = stage_order(active_state.stage);
    let is_replaying = store_state.replay_cursor.is_some();
    let connected = store_state.sidecar_connected;

    let bg_col = if gate_active {
        hsla(38.0 / 360.0, 0.85, 0.14, 1.0)
    } else {
        hsla(220.0 / 360.0, 0.22, 0.09, 1.0)
    };
    let border_col = if gate_active {
        warning_col()
    } else {
        theme.border
    };

    let status_text = if active_state.status_message.is_empty() {
        "Standby — Press Ctrl+K to launch Spec Run".to_string()
    } else {
        active_state.status_message.clone()
    };

    let run_badge = active_state
        .active_run_id
        .as_deref()
        .unwrap_or("STANDBY")
        .to_string();

    let tokens_label = format!(
        "{} tok · ${:.4}",
        active_state.total_tokens, active_state.cost_usd
    );

    let update_available = match &store_state.updater.status {
        HarnessUpdateStatus::UpdateAvailable { latest, .. } => Some(latest.clone()),
        _ => None,
    };

    let store_for_abort = store.clone();
    let store_for_upd = store.clone();

    h_flex()
        .w_full()
        .px_3()
        .py_2()
        .gap_3()
        .items_center()
        .justify_between()
        .bg(bg_col)
        .border_b_1()
        .border_color(border_col)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                // Live Ops Beacon + Title
                .child(
                    h_flex()
                        .px_2()
                        .py_1()
                        .gap_1p5()
                        .items_center()
                        .rounded_sm()
                        .bg(if gate_active {
                            hsla(38.0 / 360.0, 0.9, 0.22, 1.0)
                        } else if connected {
                            hsla(160.0 / 360.0, 0.6, 0.15, 1.0)
                        } else {
                            hsla(180.0 / 360.0, 0.3, 0.14, 1.0)
                        })
                        .border_1()
                        .border_color(if gate_active {
                            warning_col()
                        } else if connected {
                            success_col()
                        } else {
                            teal()
                        })
                        .child(
                            div()
                                .size(px(7.0))
                                .rounded_full()
                                .bg(if gate_active {
                                    warning_col()
                                } else if connected {
                                    success_col()
                                } else {
                                    teal()
                                }),
                        )
                        .child(
                            Label::new("MISSION CONTROL")
                                .text_xs()
                                .font_semibold()
                                .text_color(if gate_active { warning_col() } else { teal() }),
                        ),
                )
                .child(
                    Label::new(run_badge)
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.muted_foreground),
                )
                // Connected Pipeline Stepper
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .children(PIPELINE_STEPS.iter().enumerate().map(|(idx, (step, label))| {
                            let is_current = active_state.stage == *step;
                            let is_done = current_order.is_some_and(|ord| ord > idx);
                            let col = if is_current {
                                if *step == PipelineStage::HumanGate {
                                    warning_col()
                                } else {
                                    teal()
                                }
                            } else if is_done {
                                success_col()
                            } else {
                                theme.muted_foreground
                            };
                            let pill_bg = if is_current {
                                hsla(175.0 / 360.0, 0.55, 0.16, 1.0)
                            } else if is_done {
                                hsla(145.0 / 360.0, 0.45, 0.13, 1.0)
                            } else {
                                theme.background
                            };
                            let prefix = if is_done {
                                "✓ "
                            } else if is_current {
                                "▶ "
                            } else {
                                ""
                            };

                            h_flex()
                                .gap_1()
                                .items_center()
                                .when(idx > 0, |el| {
                                    el.child(
                                        Label::new(if is_current { "──▶" } else { "→" })
                                            .text_xs()
                                            .text_color(if is_done || is_current {
                                                col
                                            } else {
                                                theme.border
                                            }),
                                    )
                                })
                                .child(
                                    h_flex()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(pill_bg)
                                        .border_1()
                                        .border_color(if is_current || is_done {
                                            col
                                        } else {
                                            theme.border
                                        })
                                        .child(
                                            Label::new(format!("{prefix}{label}"))
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(col),
                                        ),
                                )
                        })),
                ),
        )
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .when(is_replaying, |el| {
                    el.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(hsla(38.0 / 360.0, 0.85, 0.18, 1.0))
                            .border_1()
                            .border_color(warning_col())
                            .child(
                                Label::new("TIME-TRAVEL REPLAY")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(warning_col()),
                            ),
                    )
                })
                .when(gate_active, |el| {
                    el.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(hsla(38.0 / 360.0, 0.85, 0.20, 1.0))
                            .border_1()
                            .border_color(warning_col())
                            .child(
                                Label::new("GATE HOLD")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(warning_col()),
                            ),
                    )
                })
                .when(quarantine_count > 0, |el| {
                    el.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(hsla(0.0, 0.75, 0.18, 1.0))
                            .border_1()
                            .border_color(danger_col())
                            .child(
                                Label::new(format!("QUARANTINE: {quarantine_count}"))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(danger_col()),
                            ),
                    )
                })
                .child(
                    Label::new(status_text)
                        .text_xs()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    div()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            Label::new(tokens_label)
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.foreground),
                        ),
                )
                .when_some(update_available, |el, latest| {
                    el.child(
                        Button::new("hud-harness-update")
                            .xsmall()
                            .warning()
                            .label(format!("UPDATE v{latest}"))
                            .on_click(move |_, _, cx| {
                                store_for_upd.update(cx, |s, cx| {
                                    s.emit_ui_action(StoreUiAction::OpenConfigPanel, cx);
                                });
                            }),
                    )
                })
                .child(
                    Button::new("hud-abort-all")
                        .xsmall()
                        .danger()
                        .label("ABORT ALL")
                        .on_click(move |_, _, cx| {
                            let _ = store_for_abort
                                .read(cx)
                                .send_command(HarnessCommand::AbortAll);
                        }),
                ),
        )
}
