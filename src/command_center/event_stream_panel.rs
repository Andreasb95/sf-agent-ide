use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Input, InputEvent, InputState},
    label::Label,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::EventLevel;
use super::store::{HarnessStore, mock_harness_sequence};
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventFilter {
    All,
    Info,
    Warn,
    Error,
    Quarantine,
    Agent,
}

impl EventFilter {
    const ALL_FILTERS: &'static [Self] = &[
        Self::All,
        Self::Info,
        Self::Warn,
        Self::Error,
        Self::Quarantine,
        Self::Agent,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Info => "Info",
            Self::Warn => "Warn",
            Self::Error => "Error",
            Self::Quarantine => "Quarantine",
            Self::Agent => "Agent",
        }
    }

    fn matches(self, level: EventLevel) -> bool {
        match self {
            Self::All => true,
            Self::Info => level == EventLevel::Info,
            Self::Warn => level == EventLevel::Warn,
            Self::Error => level == EventLevel::Error,
            Self::Quarantine => level == EventLevel::Quarantine,
            Self::Agent => level == EventLevel::Agent,
        }
    }
}

/// Bottom Dock panel displaying the searchable, filterable live NDJSON Event Stream
/// and deterministic Replay controls.
pub struct EventStreamPanel {
    store: Entity<HarnessStore>,
    search_input: Entity<InputState>,
    filter: EventFilter,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventStreamPanel {
    pub fn new(
        store: Entity<HarnessStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter NDJSON events..."));
        let store_sub = cx.observe(&store, |_, _, cx| cx.notify());
        let input_sub = cx.subscribe_in(&search_input, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });

        Self {
            store,
            search_input,
            filter: EventFilter::All,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![store_sub, input_sub],
        }
    }
}

impl EventEmitter<PanelEvent> for EventStreamPanel {}

impl Focusable for EventStreamPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for EventStreamPanel {
    fn panel_name(&self) -> &'static str {
        "EventStreamPanel"
    }
}

impl Panel for EventStreamPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.store.read(cx).state.event_log.len();
        SharedString::from(format!("Event Stream ({count})"))
    }
}

impl Render for EventStreamPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let query = self.search_input.read(cx).value().to_lowercase();
        let store_state = &self.store.read(cx).state;
        let active_state = store_state.state_at_replay();

        let total_events = store_state.event_log.len();
        let replay_cursor = store_state.replay_cursor;
        let connected = store_state.sidecar_connected;
        let stage_label = active_state.stage.label();

        let filtered: Vec<_> = active_state
            .event_log
            .iter()
            .filter(|entry| self.filter.matches(entry.level))
            .filter(|entry| {
                query.is_empty()
                    || entry.summary.to_lowercase().contains(&query)
                    || entry.level.label().contains(&query)
            })
            .rev()
            .take(250)
            .collect();

        let store_for_mock = self.store.clone();
        let store_for_clear = self.store.clone();
        let store_for_prev = self.store.clone();
        let store_for_next = self.store.clone();
        let store_for_live = self.store.clone();

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_1p5()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Label::new(if connected { "RPC: LIVE" } else { "RPC: IDLE" })
                            .text_xs()
                            .font_semibold()
                            .text_color(if connected { success_col() } else { theme.muted_foreground }),
                    )
                    .child(
                        Label::new(format!("Stage: {stage_label}"))
                            .text_xs()
                            .text_color(teal()),
                    )
                    .child(div().flex_1().min_w(px(140.0)).max_w(px(280.0)).child(Input::new(&self.search_input).xsmall()))
                    .children(EventFilter::ALL_FILTERS.iter().copied().map(|f| {
                        let active = self.filter == f;
                        let mut btn = Button::new(SharedString::from(format!("ev-filter-{}", f.label())))
                            .xsmall()
                            .label(f.label());
                        btn = if active { btn.primary() } else { btn.ghost() };
                        btn.on_click(cx.listener(move |this, _, _, cx| {
                            this.filter = f;
                            cx.notify();
                        }))
                    }))
                    .child(div().flex_1())
                    .when(total_events > 0, |el| {
                        let replay_label = match replay_cursor {
                            Some(idx) => format!("Replay {}/{}", idx + 1, total_events),
                            None => format!("Live ({total_events})"),
                        };
                        el.child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(
                                    Button::new("replay-prev")
                                        .xsmall()
                                        .ghost()
                                        .label("<")
                                        .on_click(move |_, _, cx| {
                                            store_for_prev.update(cx, |s, cx| {
                                                let len = s.state.event_log.len();
                                                if len == 0 {
                                                    return;
                                                }
                                                let next = match s.state.replay_cursor {
                                                    Some(c) => c.saturating_sub(1),
                                                    None => len.saturating_sub(1),
                                                };
                                                s.set_replay_cursor(Some(next), cx);
                                            });
                                        }),
                                )
                                .child(
                                    Label::new(replay_label)
                                        .text_xs()
                                        .text_color(if replay_cursor.is_some() {
                                            warning_col()
                                        } else {
                                            theme.muted_foreground
                                        }),
                                )
                                .child(
                                    Button::new("replay-next")
                                        .xsmall()
                                        .ghost()
                                        .label(">")
                                        .on_click(move |_, _, cx| {
                                            store_for_next.update(cx, |s, cx| {
                                                let len = s.state.event_log.len();
                                                if let Some(c) = s.state.replay_cursor {
                                                    if c + 1 >= len {
                                                        s.set_replay_cursor(None, cx);
                                                    } else {
                                                        s.set_replay_cursor(Some(c + 1), cx);
                                                    }
                                                }
                                            });
                                        }),
                                )
                                .when(replay_cursor.is_some(), |el| {
                                    el.child(
                                        Button::new("replay-live")
                                            .xsmall()
                                            .primary()
                                            .label("Live")
                                            .on_click(move |_, _, cx| {
                                                store_for_live.update(cx, |s, cx| {
                                                    s.set_replay_cursor(None, cx);
                                                });
                                            }),
                                    )
                                }),
                        )
                    })
                    .child(
                        Button::new("mock-harness-run")
                            .xsmall()
                            .ghost()
                            .label("Mock Run")
                            .on_click(move |_, _, cx| {
                                store_for_mock.update(cx, |s, cx| {
                                    for ev in mock_harness_sequence() {
                                        s.apply_event(ev, cx);
                                    }
                                });
                            }),
                    )
                    .child(
                        Button::new("clear-event-log")
                            .xsmall()
                            .ghost()
                            .label("Clear")
                            .on_click(move |_, _, cx| {
                                store_for_clear.update(cx, |s, cx| s.clear_log(cx));
                            }),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .p_2()
                    .gap_1()
                    .overflow_y_scrollbar()
                    .when(filtered.is_empty(), |el| {
                        el.child(
                            Label::new("No NDJSON events yet. Click 'Mock Run' or start a harness session.")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        )
                    })
                    .children(filtered.into_iter().map(|entry| {
                        let (color, pill_bg) = match entry.level {
                            EventLevel::Info => (theme.foreground, theme.background),
                            EventLevel::Warn => (warning_col(), hsla(38.0 / 360.0, 0.7, 0.14, 1.0)),
                            EventLevel::Error | EventLevel::Quarantine => {
                                (danger_col(), hsla(0.0, 0.7, 0.15, 1.0))
                            }
                            EventLevel::Agent => (teal(), hsla(175.0 / 360.0, 0.5, 0.13, 1.0)),
                        };
                        h_flex()
                            .px_2()
                            .py_0p5()
                            .gap_2()
                            .items_center()
                            .rounded_sm()
                            .bg(theme.background)
                            .child(
                                Label::new(format!("#{:03}", entry.seq + 1))
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .rounded_sm()
                                    .bg(pill_bg)
                                    .border_1()
                                    .border_color(color)
                                    .child(
                                        Label::new(entry.level.label().to_uppercase())
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(color),
                                    ),
                            )
                            .child(Label::new(entry.summary.clone()).text_xs().text_color(color))
                    })),
            )
    }
}
