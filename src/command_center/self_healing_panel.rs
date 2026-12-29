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

/// Right Dock panel displaying post-run Self-Healing rule/constraint proposals
/// with 1-click Apply Rule / Dismiss actions.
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
            SharedString::from(format!("Self-Healing ({pending})"))
        } else {
            SharedString::from("Self-Healing")
        }
    }
}

impl Render for SelfHealingQueuePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active_state = self.store.read(cx).state.state_at_replay();
        let proposals = active_state.self_healing;

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Label::new("Self-Healing Queue")
                            .text_xs()
                            .font_semibold()
                            .text_color(theme.foreground),
                    )
                    .child(
                        Label::new(format!("{} proposals", proposals.len()))
                            .text_xs()
                            .text_color(teal()),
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
                            Label::new("No post-run rule proposals yet.")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        )
                    })
                    .children(proposals.into_iter().map(|item| {
                        let store_apply = self.store.clone();
                        let store_dismiss = self.store.clone();
                        let id_apply = item.id.clone();
                        let id_dismiss = item.id.clone();
                        let status_badge = match item.resolved {
                            Some(true) => Some(("Applied", success_col())),
                            Some(false) => Some(("Dismissed", theme.muted_foreground)),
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
                                            let col = if line.starts_with('+') {
                                                success_col()
                                            } else {
                                                theme.foreground
                                            };
                                            Label::new(line.to_string()).text_xs().text_color(col)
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
                                                .label("Apply Rule")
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
