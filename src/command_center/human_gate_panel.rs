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
use super::store::HarnessStore;
use crate::gpui_app::theme::{success_col, teal, warning_col};

/// Center Dock panel for reviewing, editing, approving, or rejecting Architect Human Gates.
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
        let gate = active_state.active_gate;

        v_flex()
            .size_full()
            .bg(theme.background)
            .when_none(&gate, |el| {
                el.p_6().gap_2().child(
                    v_flex()
                        .p_4()
                        .rounded_md()
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.sidebar)
                        .gap_1p5()
                        .child(
                            Label::new("No Active Human Gate")
                                .text_sm()
                                .font_semibold()
                                .text_color(theme.foreground),
                        )
                        .child(
                            Label::new("When the Architect agent hits an approval gate, this studio automatically activates with spec preview, inline editor, planned files, and Approve/Reject controls (Ctrl+Shift+Enter).")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
            })
            .when_some(gate, |el, gate| {
                let spec_preview = gate.spec_markdown.clone();
                let planned_files = gate.planned_files.clone();

                el.child(
                    h_flex()
                        .px_4()
                        .py_2()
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
                            Label::new(format!("Gate ID: {}", gate.gate_id))
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .gap_3()
                        .p_3()
                        .child(
                            // Left pane: Markdown Preview + Planned Files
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
                                    Label::new("Spec Preview")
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
                                        .gap_1()
                                        .child(
                                            Label::new(format!(
                                                "Planned Files ({})",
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
                                            Label::new(format!("• {path}"))
                                                .text_xs()
                                                .text_color(theme.foreground)
                                        })),
                                ),
                        )
                        .child(
                            // Right pane: Inline Spec Editor
                            v_flex()
                                .flex_1()
                                .h_full()
                                .gap_1p5()
                                .child(
                                    Label::new("Inline Spec Editor (editable before launch)")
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
