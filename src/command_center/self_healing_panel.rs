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

use super::protocol::HarnessCommand;
use super::store::HarnessStore;
use crate::gpui_app::theme::{success_col, teal, warning_col};

/// Right Dock panel displaying post-run Improvements & Self-Healing rule/constraint proposals
/// with KPI counts and 1-click Apply / Dismiss actions.
pub struct SelfHealingQueuePanel {
    store: Entity<HarnessStore>,
    focus_handle: FocusHandle,
    _sub: Subscription,
}

impl SelfHealingQueuePanel {
    pub fn new(store: Entity<HarnessStore>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            focus_handle: cx.focus_handle(),
            _sub: sub,
        }
    }
}

impl EventEmitter<PanelEvent> for SelfHealingQueuePanel {}

impl Focusable for SelfHealingQueuePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for SelfHealingQueuePanel {
    fn panel_name(&self) -> &'static str {
        "SelfHealingQueuePanel"
    }
}

impl Panel for SelfHealingQueuePanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pending = self
            .store
            .read(cx)
            .state
            .state_at_replay()
            .pending_self_healing_count();
        if pending > 0 {
            SharedString::from(format!("Improvements ({pending})"))
        } else {
            SharedString::from("Improvements")
        }
    }
}

impl Render for SelfHealingQueuePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active_state = self.store.read(cx).state.state_at_replay();
        let proposals = &active_state.self_healing;

        let pending_count = proposals.iter().filter(|p| p.resolved.is_none()).count();
        let applied_count = proposals.iter().filter(|p| p.resolved == Some(true)).count();
        let dismissed_count = proposals.iter().filter(|p| p.resolved == Some(false)).count();

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                v_flex()
                    .p_2p5()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                Label::new("IMPROVEMENTS & SELF-HEALING")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .child(
                                Label::new(format!("{} total", proposals.len()))
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Label::new("PENDING").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{pending_count}"))
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(warning_col()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Label::new("APPLIED").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{applied_count}"))
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(success_col()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_1p5()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Label::new("DISMISSED").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{dismissed_count}"))
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(theme.muted_foreground),
                                    ),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .p_2p5()
                    .gap_2()
                    .overflow_y_scrollbar()
                    .when(proposals.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .p_3()
                                .gap_1()
                                .rounded_sm()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .child(
                                    Label::new("No Improvements Queued")
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground),
                                )
                                .child(
                                    Label::new("Post-run rule proposals and harness improvements will appear here.")
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                    })
                    .children(proposals.into_iter().map(|item| {
                        let store_apply = self.store.clone();
                        let store_dismiss = self.store.clone();
                        let id_apply = item.id.clone();
                        let id_dismiss = item.id.clone();
                        let status_badge = match item.resolved {
                            Some(true) => Some(("APPLIED", success_col())),
                            Some(false) => Some(("DISMISSED", theme.muted_foreground)),
                            None => None,
                        };

                        v_flex()
                            .p_2p5()
                            .gap_1p5()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        Label::new(item.title.clone())
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(warning_col()),
                                    )
                                    .when_some(status_badge, |el, (txt, col)| {
                                        el.child(
                                            Label::new(txt)
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(col),
                                        )
                                    }),
                            )
                            .child(
                                Label::new(item.rationale.clone())
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            )
                            .when(!item.rule_diff.is_empty(), |el| {
                                el.child(
                                    v_flex()
                                        .p_2()
                                        .rounded_sm()
                                        .bg(theme.sidebar)
                                        .border_1()
                                        .border_color(theme.border)
                                        .children(item.rule_diff.lines().map(|line| {
                                            let (col, row_bg) = if line.starts_with('+') {
                                                (success_col(), hsla(145.0 / 360.0, 0.45, 0.12, 1.0))
                                            } else if line.starts_with('-') {
                                                (warning_col(), hsla(0.0, 0.5, 0.12, 1.0))
                                            } else {
                                                (theme.foreground, theme.sidebar)
                                            };
                                            div()
                                                .w_full()
                                                .px_1p5()
                                                .py_0p5()
                                                .bg(row_bg)
                                                .child(Label::new(line.to_string()).text_xs().text_color(col))
                                        })),
                                )
                            })
                            .when(item.resolved.is_none(), |el| {
                                el.child(
                                    h_flex()
                                        .gap_2()
                                        .justify_end()
                                        .child(
                                            Button::new(SharedString::from(format!("sh-dismiss-{}", item.id)))
                                                .xsmall()
                                                .ghost()
                                                .label("Dismiss")
                                                .on_click(move |_, _, cx| {
                                                    let _ = store_dismiss.read(cx).send_command(
                                                        HarnessCommand::ResolveSelfHealing {
                                                            id: id_dismiss.clone(),
                                                            apply: false,
                                                        },
                                                    );
                                                }),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!("sh-apply-{}", item.id)))
                                                .xsmall()
                                                .primary()
                                                .label("Apply Improvement")
                                                .on_click(move |_, _, cx| {
                                                    let _ = store_apply.read(cx).send_command(
                                                        HarnessCommand::ResolveSelfHealing {
                                                            id: id_apply.clone(),
                                                            apply: true,
                                                        },
                                                    );
                                                }),
                                        ),
                                )
                            })
                    })),
            )
    }
}
