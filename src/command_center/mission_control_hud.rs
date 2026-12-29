use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    h_flex,
    label::Label,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::{HarnessCommand, PipelineStage};
use super::store::HarnessStore;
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

    let bg_col = if gate_active {
        hsla(38.0 / 360.0, 0.85, 0.16, 1.0)
    } else {
        theme.title_bar
    };
    let border_col = if gate_active {
        warning_col()
    } else {
        theme.border
    };

    let status_text = if active_state.status_message.is_empty() {
        active_state.stage.label().to_string()
    } else {
        active_state.status_message.clone()
    };

    let run_badge = active_state
        .active_run_id
        .as_deref()
        .unwrap_or("no-run")
        .to_string();

    let tokens_label = format!(
        "{} tok · ${:.4}",
        active_state.total_tokens, active_state.cost_usd
    );

    let store_for_abort = store.clone();
    let is_replaying = store_state.replay_cursor.is_some();

    h_flex()
        .w_full()
        .px_3()
        .py_1p5()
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
                .child(
                    Label::new("MISSION CONTROL")
                        .text_xs()
                        .font_semibold()
                        .text_color(if gate_active { warning_col() } else { teal() }),
                )
                .child(
                    Label::new(format!("[{run_badge}]"))
                        .text_xs()
                        .text_color(theme.muted_foreground),
                )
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
                    let prefix = if is_done { "✓ " } else if is_current { "● " } else { "" };
                    h_flex()
                        .px_2()
                        .py_0p5()
                        .rounded_sm()
                        .border_1()
                        .border_color(if is_current { col } else { theme.border })
                        .child(
                            Label::new(format!("{prefix}{label}"))
                                .text_xs()
                                .font_semibold()
                                .text_color(col),
                        )
                })),
        )
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .when(is_replaying, |el| {
                    el.child(
                        Label::new("REPLAY")
                            .text_xs()
                            .font_semibold()
                            .text_color(warning_col()),
                    )
                })
                .when(gate_active, |el| {
                    el.child(
                        Label::new("GATE REQUIRED")
                            .text_xs()
                            .font_semibold()
                            .text_color(warning_col()),
                    )
                })
                .when(quarantine_count > 0, |el| {
                    el.child(
                        Label::new(format!("QUARANTINE: {quarantine_count}"))
                            .text_xs()
                            .font_semibold()
                            .text_color(danger_col()),
                    )
                })
                .child(
                    Label::new(status_text)
                        .text_xs()
                        .text_color(theme.muted_foreground),
                )
                .child(
                    Label::new(tokens_label)
                        .text_xs()
                        .font_semibold()
                        .text_color(theme.foreground),
                )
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
