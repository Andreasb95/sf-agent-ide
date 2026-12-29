use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Editor, EditorState, Input, InputState},
    label::Label,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::HarnessEvent;
use super::store::{HarnessStore, mock_harness_sequence};
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

/// Center Dock panel for reviewing, editing, approving, or rejecting Architect Human Gates,
/// plus a Command Center Readiness Cockpit when no gate is pending.
pub struct HumanGateStudioPanel {
    store: Entity<HarnessStore>,
    spec_editor: Entity<EditorState>,
    feedback_input: Entity<InputState>,
    loaded_gate_id: Option<String>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl HumanGateStudioPanel {
    pub fn new(
        store: Entity<HarnessStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let spec_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(true)
        });
        let feedback_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Optional feedback for Swarm or revision notes for Architect...")
        });

        let sub_ev = cx.subscribe_in(&store, window, |this, _, ev: &HarnessEvent, window, cx| {
            if let HarnessEvent::HumanGateRequired {
                gate_id,
                spec_markdown,
                ..
            } = ev
            {
                if this.loaded_gate_id.as_deref() != Some(gate_id) {
                    this.loaded_gate_id = Some(gate_id.clone());
                    let md = spec_markdown.clone();
                    this.spec_editor.update(cx, |ed, cx| {
                        ed.set_value(md, window, cx);
                    });
                }
            } else if matches!(ev, HarnessEvent::HumanGateResolved { .. }) {
                this.loaded_gate_id = None;
            }
            cx.notify();
        });

        let sub_obs = cx.observe(&store, |_, _, cx| cx.notify());

        Self {
            store,
            spec_editor,
            feedback_input,
            loaded_gate_id: None,
            focus_handle: cx.focus_handle(),
            _subs: vec![sub_ev, sub_obs],
        }
    }

    pub fn approve_current_gate(&self, cx: &App) -> Result<(), String> {
        let edited_spec = self.spec_editor.read(cx).value().to_string();
        let feedback = self.feedback_input.read(cx).value().to_string();
        let fb_opt = if feedback.trim().is_empty() {
            None
        } else {
            Some(feedback)
        };
        let spec_opt = if edited_spec.trim().is_empty() {
            None
        } else {
            Some(edited_spec)
        };
        self.store.read(cx).approve_active_gate(spec_opt, fb_opt)
    }

    pub fn reject_current_gate(&self, cx: &App) -> Result<(), String> {
        let feedback = self.feedback_input.read(cx).value().to_string();
        let msg = if feedback.trim().is_empty() {
            "Rejected at Human Gate Studio".to_string()
        } else {
            feedback
        };
        self.store.read(cx).reject_active_gate(msg)
    }
}

impl EventEmitter<PanelEvent> for HumanGateStudioPanel {}

impl Focusable for HumanGateStudioPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for HumanGateStudioPanel {
    fn panel_name(&self) -> &'static str {
        "HumanGateStudioPanel"
    }
}

impl Panel for HumanGateStudioPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_gate = self
            .store
            .read(cx)
            .state
            .state_at_replay()
            .active_gate
            .is_some();
        if has_gate {
            SharedString::from("Human Gate Studio ●")
        } else {
            SharedString::from("Human Gate Studio")
        }
    }
}

impl Render for HumanGateStudioPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active_state = self.store.read(cx).state.state_at_replay();
        let gate = active_state.active_gate.clone();
        let agent_count = active_state.agents.len();
        let q_count = active_state.unresolved_quarantine_count();
        let sh_count = active_state.pending_self_healing_count();
        let eval_passed = active_state.eval_passed_cases;
        let eval_total = active_state.eval_total_cases;
        let store_for_demo = self.store.clone();
        let store_for_gate_demo = self.store.clone();

        v_flex()
            .size_full()
            .bg(theme.background)
            .when_none(&gate, |el| {
                el.child(
                    v_flex()
                        .flex_1()
                        .p_5()
                        .gap_4()
                        .overflow_y_scrollbar()
                        .child(
                        // Command Center Readiness Hero
                        v_flex()
                            .p_4()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(teal())
                            .bg(hsla(185.0 / 360.0, 0.35, 0.10, 1.0))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(
                                        Label::new("AI COMMAND CENTER · OPERATIONS COCKPIT")
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(teal()),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .child(
                                                Button::new("hg-demo-gate")
                                                    .xsmall()
                                                    .ghost()
                                                    .label("Preview Active Gate")
                                                    .on_click(move |_, _, cx| {
                                                        store_for_gate_demo.update(cx, |s, cx| {
                                                            for ev in mock_harness_sequence().into_iter().take(4) {
                                                                s.apply_event(ev, cx);
                                                            }
                                                        });
                                                    }),
                                            )
                                            .child(
                                                Button::new("hg-demo-full")
                                                    .xsmall()
                                                    .primary()
                                                    .label("Simulate Full SDD Run")
                                                    .on_click(move |_, _, cx| {
                                                        store_for_demo.update(cx, |s, cx| {
                                                            for ev in mock_harness_sequence() {
                                                                s.apply_event(ev, cx);
                                                            }
                                                        });
                                                    }),
                                            ),
                                    ),
                            )
                            .child(
                                Label::new("Deterministic control plane over TypeScript agent-harness via NDJSON RPC. Press Ctrl+K to start a live Spec Run, or simulate an SDD run above.")
                                    .text_xs()
                                    .text_color(theme.foreground),
                            ),
                    )
                    .child(
                        // 3 Live Readiness Cards
                        h_flex()
                            .gap_3()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_3()
                                    .gap_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.sidebar)
                                    .child(Label::new("SWARM UNITS").text_xs().text_color(theme.muted_foreground))
                                    .child(Label::new(format!("{agent_count} active")).text_sm().font_semibold().text_color(teal()))
                                    .child(Label::new("Alt+1 to inspect").text_xs().text_color(theme.muted_foreground)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_3()
                                    .gap_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(if q_count > 0 { danger_col() } else { theme.border })
                                    .bg(theme.sidebar)
                                    .child(Label::new("QUARANTINE GUARDS").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{q_count} blocked"))
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(if q_count > 0 { danger_col() } else { success_col() }),
                                    )
                                    .child(Label::new("Alt+3 to inspect").text_xs().text_color(theme.muted_foreground)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_3()
                                    .gap_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.sidebar)
                                    .child(Label::new("IMPROVEMENTS").text_xs().text_color(theme.muted_foreground))
                                    .child(Label::new(format!("{sh_count} proposals")).text_sm().font_semibold().text_color(warning_col()))
                                    .child(Label::new("Alt+4 to review").text_xs().text_color(theme.muted_foreground)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .p_3()
                                    .gap_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.sidebar)
                                    .child(Label::new("EVAL SUITE").text_xs().text_color(theme.muted_foreground))
                                    .child(Label::new(format!("{eval_passed}/{eval_total} passed")).text_sm().font_semibold().text_color(teal()))
                                    .child(Label::new("Alt+5 to inspect").text_xs().text_color(theme.muted_foreground)),
                            ),
                    )
                    .child(
                        // Keyboard Shortcuts Matrix
                        v_flex()
                            .p_3()
                            .gap_2()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .child(
                                Label::new("KEYBOARD TRIAGE SHORTCUTS")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.foreground),
                            )
                            .child(
                                h_flex()
                                    .gap_4()
                                    .child(Label::new("Ctrl+K  Command Palette & Start Spec Run").text_xs().text_color(teal()))
                                    .child(Label::new("Ctrl+Shift+Enter  Approve Active Gate").text_xs().text_color(success_col()))
                                    .child(Label::new("Ctrl+Shift+Backspace  Global Abort").text_xs().text_color(danger_col()))
                                    .child(Label::new("Alt+1..5  Jump Panels").text_xs().text_color(theme.muted_foreground)),
                            ),
                    ),
                )
            })
            .when_some(gate, |el, gate| {
                let spec_preview = gate.spec_markdown.clone();
                let planned_files = gate.planned_files.clone();

                el.child(
                    h_flex()
                        .px_4()
                        .py_2p5()
                        .justify_between()
                        .items_center()
                        .bg(hsla(38.0 / 360.0, 0.85, 0.14, 1.0))
                        .border_b_1()
                        .border_color(warning_col())
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    Label::new(format!("APPROVAL GATE: {}", gate.title))
                                        .text_sm()
                                        .font_semibold()
                                        .text_color(warning_col()),
                                )
                                .child(
                                    Label::new(gate.description.clone())
                                        .text_xs()
                                        .text_color(theme.foreground),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .border_1()
                                .border_color(warning_col())
                                .child(
                                    Label::new(format!("GATE: {}", gate.gate_id))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(warning_col()),
                                ),
                        ),
                )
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
                                .gap_2()
                                .p_3()
                                .rounded_md()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.sidebar)
                                .overflow_y_scrollbar()
                                .child(
                                    Label::new("SPECIFICATION PREVIEW")
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(teal()),
                                )
                                .children(spec_preview.lines().map(|line| {
                                    let is_heading = line.trim_start().starts_with('#');
                                    Label::new(line.to_string())
                                        .text_xs()
                                        .when(is_heading, |l| l.font_semibold().text_color(teal()))
                                        .when(!is_heading, |l| l.text_color(theme.foreground))
                                }))
                                .child(
                                    v_flex()
                                        .mt_3()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(theme.border)
                                        .gap_1p5()
                                        .child(
                                            Label::new(format!(
                                                "PLANNED FILES ({})",
                                                planned_files.len()
                                            ))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(warning_col()),
                                        )
                                        .when(planned_files.is_empty(), |f| {
                                            f.child(
                                                Label::new("(none listed)")
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground),
                                            )
                                        })
                                        .children(planned_files.into_iter().map(|path| {
                                            div()
                                                .px_2()
                                                .py_1()
                                                .rounded_sm()
                                                .bg(theme.background)
                                                .border_1()
                                                .border_color(theme.border)
                                                .child(
                                                    Label::new(path)
                                                        .text_xs()
                                                        .text_color(theme.foreground),
                                                )
                                        })),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .h_full()
                                .gap_1p5()
                                .child(
                                    Label::new("INLINE SPEC EDITOR (editable before Swarm launch)")
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(teal()),
                                )
                                .child(div().flex_1().child(Editor::new(&self.spec_editor))),
                        ),
                )
                .child(
                    h_flex()
                        .px_4()
                        .py_2p5()
                        .gap_2()
                        .items_center()
                        .border_t_1()
                        .border_color(theme.border)
                        .bg(theme.sidebar)
                        .child(div().flex_1().child(Input::new(&self.feedback_input).xsmall()))
                        .child(
                            Button::new("gate-reject-btn")
                                .xsmall()
                                .danger()
                                .label("Reject to Architect")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let _ = this.reject_current_gate(cx);
                                })),
                        )
                        .child(
                            Button::new("gate-approve-btn")
                                .xsmall()
                                .primary()
                                .label("Approve & Launch Swarm (Ctrl+Shift+Enter)")
                                .text_color(success_col())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let _ = this.approve_current_gate(cx);
                                })),
                        ),
                )
            })
    }
}
