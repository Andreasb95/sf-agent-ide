use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Editor, EditorState},
    label::Label,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::QuarantineAction;
use super::store::HarnessStore;
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

/// Center Dock (Tab 2) panel for inspecting, discarding, patching, or force-applying quarantined files.
pub struct QuarantineInspectorPanel {
    store: Entity<HarnessStore>,
    selected_id: Option<String>,
    patch_editor: Entity<EditorState>,
    loaded_patch_id: Option<String>,
    focus_handle: FocusHandle,
    _sub: Subscription,
}

impl QuarantineInspectorPanel {
    pub fn new(
        store: Entity<HarnessStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let patch_editor = cx.new(|cx| EditorState::new(window, cx).language("diff").line_number(true));
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            selected_id: None,
            patch_editor,
            loaded_patch_id: None,
            focus_handle: cx.focus_handle(),
            _sub: sub,
        }
    }
}

impl EventEmitter<PanelEvent> for QuarantineInspectorPanel {}

impl Focusable for QuarantineInspectorPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for QuarantineInspectorPanel {
    fn panel_name(&self) -> &'static str {
        "QuarantineInspectorPanel"
    }
}

impl Panel for QuarantineInspectorPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let unresolved = self
            .store
            .read(cx)
            .state
            .state_at_replay()
            .unresolved_quarantine_count();
        if unresolved > 0 {
            SharedString::from(format!("Quarantine ({unresolved})"))
        } else {
            SharedString::from("Quarantine")
        }
    }
}

impl Render for QuarantineInspectorPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active_state = self.store.read(cx).state.state_at_replay();
        let items = active_state.quarantine;

        let selected = self
            .selected_id
            .as_deref()
            .and_then(|id| items.iter().find(|q| q.id == id))
            .or_else(|| items.first())
            .cloned();

        if let Some(ref item) = selected {
            if self.loaded_patch_id.as_deref() != Some(&item.id) {
                self.loaded_patch_id = Some(item.id.clone());
                let diff = item.diff.clone();
                self.patch_editor.update(cx, |ed, cx| {
                    ed.set_value(diff, window, cx);
                });
            }
        }

        let store_for_discard = self.store.clone();
        let store_for_patch = self.store.clone();
        let store_for_force = self.store.clone();

        h_flex()
            .size_full()
            .bg(theme.background)
            .child(
                // Left list of quarantined items
                v_flex()
                    .w(px(300.0))
                    .h_full()
                    .border_r_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .child(
                        h_flex()
                            .px_3()
                            .py_2()
                            .justify_between()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(
                                Label::new("Quarantine Queue")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.foreground),
                            )
                            .child(
                                Label::new(format!("{} items", items.len()))
                                    .text_xs()
                                    .text_color(danger_col()),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .p_2()
                            .gap_1p5()
                            .overflow_y_scrollbar()
                            .when(items.is_empty(), |el| {
                                el.child(
                                    Label::new("No quarantined files. Deterministic file-write guards are clear.")
                                        .text_xs()
                                        .text_color(success_col()),
                                )
                            })
                            .children(items.iter().map(|item| {
                                let is_sel = selected.as_ref().is_some_and(|s| s.id == item.id);
                                let item_id = item.id.clone();
                                let status_col = if item.resolution.is_some() {
                                    success_col()
                                } else {
                                    danger_col()
                                };
                                div()
                                    .id(SharedString::from(format!("q-item-{}", item.id)))
                                    .p_2()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(if is_sel { danger_col() } else { theme.border })
                                    .bg(theme.background)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.selected_id = Some(item_id.clone());
                                        this.loaded_patch_id = None;
                                        let _ = window;
                                        cx.notify();
                                    }))
                                    .child(
                                        v_flex()
                                            .gap_1()
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .child(
                                                        Label::new(item.guard_rule.clone())
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(status_col),
                                                    )
                                                    .child(
                                                        Label::new(
                                                            item.resolution
                                                                .map(|r| format!("{r:?}"))
                                                                .unwrap_or_else(|| "Blocked".to_string()),
                                                        )
                                                        .text_xs()
                                                        .text_color(status_col),
                                                    ),
                                            )
                                            .child(
                                                Label::new(item.file_path.clone())
                                                    .text_xs()
                                                    .text_color(theme.foreground),
                                            )
                                            .child(
                                                Label::new(item.reason.clone())
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground),
                                            ),
                                    )
                            })),
                    ),
            )
            .child(
                // Right inspector: diff view + inline patch editor + actions
                v_flex()
                    .flex_1()
                    .h_full()
                    .when_none(&selected, |el| {
                        el.p_6().child(
                            Label::new("Select a quarantined file on the left to inspect its guard rule, diff, and remediation options.")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        )
                    })
                    .when_some(selected, |el, item| {
                        let id_discard = item.id.clone();
                        let id_patch = item.id.clone();
                        let id_force = item.id.clone();
                        let patch_editor = self.patch_editor.clone();

                        el.child(
                            h_flex()
                                .px_4()
                                .py_2()
                                .justify_between()
                                .items_center()
                                .border_b_1()
                                .border_color(theme.border)
                                .bg(theme.sidebar)
                                .child(
                                    v_flex()
                                        .gap_0p5()
                                        .child(
                                            Label::new(format!("[{}] {}", item.guard_rule, item.file_path))
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(danger_col()),
                                        )
                                        .child(
                                            Label::new(item.reason.clone())
                                                .text_xs()
                                                .text_color(theme.muted_foreground),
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
                                        .p_2()
                                        .gap_1()
                                        .rounded_sm()
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.sidebar)
                                        .overflow_y_scrollbar()
                                        .child(
                                            Label::new("Colorized Guard Diff")
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(teal()),
                                        )
                                        .children(item.diff.lines().map(|line| {
                                            let (col, row_bg) = if line.starts_with('+') && !line.starts_with("+++") {
                                                (success_col(), hsla(145.0 / 360.0, 0.5, 0.12, 1.0))
                                            } else if line.starts_with('-') && !line.starts_with("---") {
                                                (danger_col(), hsla(0.0, 0.6, 0.13, 1.0))
                                            } else if line.starts_with("@@") {
                                                (teal(), hsla(180.0 / 360.0, 0.4, 0.11, 1.0))
                                            } else {
                                                (theme.foreground, theme.sidebar)
                                            };
                                            div()
                                                .w_full()
                                                .px_2()
                                                .py_0p5()
                                                .bg(row_bg)
                                                .child(Label::new(line.to_string()).text_xs().text_color(col))
                                        })),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .h_full()
                                        .gap_1()
                                        .child(
                                            Label::new("Inline Patch Editor")
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(warning_col()),
                                        )
                                        .child(div().flex_1().child(Editor::new(&self.patch_editor))),
                                ),
                        )
                        .child(
                            h_flex()
                                .px_4()
                                .py_2()
                                .gap_2()
                                .justify_end()
                                .border_t_1()
                                .border_color(theme.border)
                                .bg(theme.sidebar)
                                .child(
                                    Button::new("q-discard-btn")
                                        .xsmall()
                                        .ghost()
                                        .label("Discard")
                                        .on_click(move |_, _, cx| {
                                            let _ = store_for_discard.read(cx).resolve_quarantine(
                                                id_discard.clone(),
                                                QuarantineAction::Discard,
                                                None,
                                            );
                                        }),
                                )
                                .child(
                                    Button::new("q-patch-btn")
                                        .xsmall()
                                        .primary()
                                        .label("Send Patch")
                                        .on_click(move |_, _, cx| {
                                            let content = patch_editor.read(cx).value().to_string();
                                            let _ = store_for_patch.read(cx).resolve_quarantine(
                                                id_patch.clone(),
                                                QuarantineAction::Patch,
                                                Some(content),
                                            );
                                        }),
                                )
                                .child(
                                    Button::new("q-force-btn")
                                        .xsmall()
                                        .danger()
                                        .label("Force-Apply")
                                        .on_click(move |_, _, cx| {
                                            let _ = store_for_force.read(cx).resolve_quarantine(
                                                id_force.clone(),
                                                QuarantineAction::ForceApply,
                                                None,
                                            );
                                        }),
                                ),
                        )
                    }),
            )
    }
}
