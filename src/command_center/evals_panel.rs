use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    label::Label,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::{EvalRunStatus, HarnessCommand};
use super::store::HarnessStore;
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

/// Center Dock panel for inspecting harness Evals: scenario matrix, pass rates,
/// live eval progress logs, and 1-click Run All / Run Scenario actions.
pub struct EvalsPanel {
    store: Entity<HarnessStore>,
    focus_handle: FocusHandle,
    _sub: Subscription,
}

impl EvalsPanel {
    pub fn new(store: Entity<HarnessStore>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            focus_handle: cx.focus_handle(),
            _sub: sub,
        }
    }
}

impl EventEmitter<PanelEvent> for EvalsPanel {}

impl Focusable for EvalsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for EvalsPanel {
    fn panel_name(&self) -> &'static str {
        "EvalsPanel"
    }
}

impl Panel for EvalsPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx).state.state_at_replay();
        if state.eval_total_cases > 0 {
            SharedString::from(format!(
                "Evals ({}/{})",
                state.eval_passed_cases, state.eval_total_cases
            ))
        } else {
            SharedString::from("Evals")
        }
    }
}

impl Render for EvalsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = self.store.read(cx).state.state_at_replay();

        let status_col = match state.eval_status {
            EvalRunStatus::Idle => theme.muted_foreground,
            EvalRunStatus::Running => teal(),
            EvalRunStatus::Passed => success_col(),
            EvalRunStatus::Failed => danger_col(),
        };
        let pass_rate_txt = state
            .eval_pass_rate
            .map(|r| format!("{:.1}%", r * 100.0))
            .unwrap_or_else(|| "-".to_string());
        let cases_txt = format!("{}/{}", state.eval_passed_cases, state.eval_total_cases);
        let provider_txt = state
            .eval_provider
            .clone()
            .unwrap_or_else(|| "auto".to_string());

        let store_run_all = self.store.clone();

        v_flex()
            .size_full()
            .bg(theme.background)
            // Top KPI Strip
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                v_flex()
                                    .px_3()
                                    .py_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(status_col)
                                    .child(Label::new("EVAL STATUS").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(state.eval_status.label())
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(status_col),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .px_3()
                                    .py_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Label::new("PASS RATE").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(pass_rate_txt)
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(teal()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .px_3()
                                    .py_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Label::new("CASES PASSED").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(cases_txt)
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(theme.foreground),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .px_3()
                                    .py_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Label::new("PROVIDER").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(provider_txt)
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(warning_col()),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("evals-run-all")
                            .xsmall()
                            .primary()
                            .label("Run All Evals")
                            .on_click(move |_, _, cx| {
                                let _ = store_run_all.read(cx).send_command(HarnessCommand::RunEvals {
                                    scenario_ids: None,
                                    provider: None,
                                });
                            }),
                    ),
            )
            // Body: Scenarios (Left) + Progress & Report (Right)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .p_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .p_3()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .overflow_y_scrollbar()
                            .child(
                                Label::new(format!("EVAL SCENARIOS ({})", state.eval_scenarios.len()))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .when(state.eval_scenarios.is_empty(), |el| {
                                el.child(
                                    Label::new("No eval scenarios loaded yet. Click 'Simulate Full SDD Run' in Human Gate Studio or connect the TS harness.")
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                )
                            })
                            .children(state.eval_scenarios.iter().map(|sc| {
                                let store_one = self.store.clone();
                                let sc_id = sc.id.clone();
                                let (badge_txt, badge_col) = match sc.last_passed {
                                    Some(true) => ("PASS", success_col()),
                                    Some(false) => ("FAIL", danger_col()),
                                    None => ("PENDING", theme.muted_foreground),
                                };
                                let score_txt = sc
                                    .last_score
                                    .map(|v| format!(" · {:.0}%", v * 100.0))
                                    .unwrap_or_default();

                                h_flex()
                                    .p_2p5()
                                    .gap_2()
                                    .items_center()
                                    .justify_between()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .child(
                                        v_flex()
                                            .gap_0p5()
                                            .child(
                                                h_flex()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        Label::new(sc.title.clone())
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(theme.foreground),
                                                    )
                                                    .when(!sc.domain.is_empty(), |el| {
                                                        el.child(
                                                            Label::new(format!("[{}]", sc.domain))
                                                                .text_xs()
                                                                .text_color(teal()),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                Label::new(sc.feature_request.clone())
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(
                                                Label::new(format!("{badge_txt}{score_txt}"))
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(badge_col),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!("run-eval-{}", sc.id)))
                                                    .xsmall()
                                                    .ghost()
                                                    .label("Run")
                                                    .on_click(move |_, _, cx| {
                                                        let _ = store_one.read(cx).send_command(
                                                            HarnessCommand::RunEvals {
                                                                scenario_ids: Some(vec![sc_id.clone()]),
                                                                provider: None,
                                                            },
                                                        );
                                                    }),
                                            ),
                                    )
                            })),
                    )
                    .child(
                        v_flex()
                            .flex_1().min_w(px(200.0)).max_w(px(380.0))
                            .h_full()
                            .p_3()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .overflow_y_scrollbar()
                            .child(
                                Label::new("EVAL PROGRESS & REPORT")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .when_some(state.eval_report_path.as_ref(), |el, path| {
                                el.child(
                                    div()
                                        .p_2()
                                        .rounded_sm()
                                        .bg(theme.background)
                                        .border_1()
                                        .border_color(success_col())
                                        .child(
                                            Label::new(format!("Report: {path}"))
                                                .text_xs()
                                                .text_color(success_col()),
                                        ),
                                )
                            })
                            .when_some(state.eval_error.as_ref(), |el, err| {
                                el.child(
                                    div()
                                        .p_2()
                                        .rounded_sm()
                                        .bg(theme.background)
                                        .border_1()
                                        .border_color(danger_col())
                                        .child(Label::new(err.clone()).text_xs().text_color(danger_col())),
                                )
                            })
                            .when(state.eval_progress_log.is_empty(), |el| {
                                el.child(
                                    Label::new("No eval run output yet.")
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                )
                            })
                            .children(state.eval_progress_log.iter().map(|line| {
                                Label::new(line.clone())
                                    .text_xs()
                                    .text_color(theme.foreground)
                            })),
                    ),
            )
    }
}
