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

use super::protocol::{AgentStatus, HarnessCommand};
use super::store::HarnessStore;
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

/// Left Dock panel showing Swarm KPI tiles, agent telemetry cards, and 1-click Pause/Abort.
pub struct SwarmCommandPanel {
    store: Entity<HarnessStore>,
    selected_agent_id: Option<String>,
    focus_handle: FocusHandle,
    _sub: Subscription,
}

impl SwarmCommandPanel {
    pub fn new(store: Entity<HarnessStore>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            selected_agent_id: None,
            focus_handle: cx.focus_handle(),
            _sub: sub,
        }
    }
}

impl EventEmitter<PanelEvent> for SwarmCommandPanel {}

impl Focusable for SwarmCommandPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for SwarmCommandPanel {
    fn panel_name(&self) -> &'static str {
        "SwarmCommandPanel"
    }
}

impl Panel for SwarmCommandPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.store.read(cx).state.state_at_replay().agents.len();
        SharedString::from(format!("Swarm ({count})"))
    }
}

fn status_color(status: AgentStatus, muted: Hsla) -> Hsla {
    match status {
        AgentStatus::Pending => muted,
        AgentStatus::Running => teal(),
        AgentStatus::Paused => warning_col(),
        AgentStatus::Passed => success_col(),
        AgentStatus::Failed | AgentStatus::Aborted => danger_col(),
    }
}

impl Render for SwarmCommandPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active_state = self.store.read(cx).state.state_at_replay();
        let agents = &active_state.agents;
        let running_count = agents
            .iter()
            .filter(|a| a.status == AgentStatus::Running)
            .count();
        let passed_count = agents
            .iter()
            .filter(|a| a.status == AgentStatus::Passed)
            .count();
        let agent_tokens: u64 = agents.iter().map(|a| a.tokens).sum();

        let selected = self
            .selected_agent_id
            .as_deref()
            .and_then(|id| agents.iter().find(|a| a.agent_id == id))
            .cloned();

        let store_for_pause = self.store.clone();
        let store_for_abort = self.store.clone();

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            // Header + 3 Tactical KPI Tiles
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
                                Label::new("SWARM TELEMETRY")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .child(
                                Label::new(format!("{} units", agents.len()))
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
                                    .child(Label::new("ACTIVE").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{running_count}"))
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(if running_count > 0 { teal() } else { theme.foreground }),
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
                                    .child(Label::new("PASSED").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{passed_count}"))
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
                                    .child(Label::new("TOKENS").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{agent_tokens}"))
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(theme.foreground),
                                    ),
                            ),
                    ),
            )
            // Agent list
            .child(
                v_flex()
                    .flex_1()
                    .p_2()
                    .gap_2()
                    .overflow_y_scrollbar()
                    .when(agents.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .p_3()
                                .gap_1p5()
                                .rounded_sm()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.background)
                                .child(
                                    Label::new("Swarm Idle")
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground),
                                )
                                .child(
                                    Label::new("Agents appear here once Architect spec is approved or during a Demo/Mock Run.")
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                    })
                    .children(agents.iter().map(|agent| {
                        let is_selected = self.selected_agent_id.as_deref() == Some(&agent.agent_id);
                        let badge_col = status_color(agent.status, theme.muted_foreground);
                        let agent_id = agent.agent_id.clone();
                        let model_label = if agent.model.is_empty() {
                            "default-model".to_string()
                        } else {
                            agent.model.clone()
                        };
                        let dur_label = if agent.duration_ms > 0 {
                            format!("{:.1}s", agent.duration_ms as f64 / 1000.0)
                        } else {
                            "0.0s".to_string()
                        };

                        div()
                            .id(SharedString::from(format!("swarm-row-{}", agent.agent_id)))
                            .rounded_sm()
                            .border_1()
                            .border_color(if is_selected { teal() } else { theme.border })
                            .bg(if is_selected {
                                hsla(175.0 / 360.0, 0.35, 0.13, 1.0)
                            } else {
                                theme.background
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected_agent_id = Some(agent_id.clone());
                                cx.notify();
                            }))
                            .child(
                                h_flex()
                                    .items_stretch()
                                    // Left accent bar
                                    .child(div().w(px(3.0)).bg(badge_col))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .p_2()
                                            .gap_1()
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .items_center()
                                                    .child(
                                                        Label::new(format!("{} · {}", agent.agent_id, agent.role))
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(theme.foreground),
                                                    )
                                                    .child(
                                                        div()
                                                            .px_1p5()
                                                            .py_0p5()
                                                            .rounded_sm()
                                                            .border_1()
                                                            .border_color(badge_col)
                                                            .child(
                                                                Label::new(agent.status.label())
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(badge_col),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                Label::new(agent.task.clone())
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground),
                                            )
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .child(
                                                        Label::new(model_label)
                                                            .text_xs()
                                                            .text_color(teal()),
                                                    )
                                                    .child(
                                                        Label::new(format!("{} tok · {dur_label}", agent.tokens))
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground),
                                                    ),
                                            ),
                                    ),
                            )
                    })),
            )
            .when_some(selected, |el, agent| {
                let id_pause = agent.agent_id.clone();
                let id_abort = agent.agent_id.clone();
                el.child(
                    v_flex()
                        .p_2p5()
                        .gap_1p5()
                        .border_t_1()
                        .border_color(teal())
                        .bg(theme.background)
                        .child(
                            Label::new(format!("UNIT CONTROL: {} ({})", agent.agent_id, agent.role))
                                .text_xs()
                                .font_semibold()
                                .text_color(teal()),
                        )
                        .child(
                            Label::new(agent.task)
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("swarm-pause-agent")
                                        .xsmall()
                                        .ghost()
                                        .label("Pause Agent")
                                        .on_click(move |_, _, cx| {
                                            let _ = store_for_pause.read(cx).send_command(
                                                HarnessCommand::PauseAgent {
                                                    agent_id: id_pause.clone(),
                                                },
                                            );
                                        }),
                                )
                                .child(
                                    Button::new("swarm-abort-agent")
                                        .xsmall()
                                        .danger()
                                        .label("Abort Agent")
                                        .on_click(move |_, _, cx| {
                                            let _ = store_for_abort.read(cx).send_command(
                                                HarnessCommand::AbortAgent {
                                                    agent_id: id_abort.clone(),
                                                },
                                            );
                                        }),
                                ),
                        ),
                )
            })
    }
}
