use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Input, InputState},
    label::Label,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::jira::cli::{JiraCliStatus, detect_jira_cli};
use super::{ADDON_JIRA_CLI, AddonDescriptor, discover_addons};
use crate::gpui_app::theme::{cobalt, success_col, teal, warning_col};

pub struct AddonsPanel {
    pub workspace_root: PathBuf,
    pub addons: Vec<AddonDescriptor>,
    pub enabled_addons: HashMap<String, bool>,
    pub jira_status: JiraCliStatus,
    pub checking_jira: bool,
    pub search_input: Entity<InputState>,
    on_toggle: Rc<dyn Fn(&str, bool, &mut Window, &mut App)>,
    on_open_addon: Rc<dyn Fn(&str, &mut Window, &mut App)>,
    focus_handle: FocusHandle,
}

impl AddonsPanel {
    pub fn new(
        workspace_root: PathBuf,
        enabled_addons: HashMap<String, bool>,
        on_toggle: impl Fn(&str, bool, &mut Window, &mut App) + 'static,
        on_open_addon: impl Fn(&str, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter add-ons & capabilities..."));
        let addons = discover_addons(&workspace_root);
        let mut panel = Self {
            workspace_root,
            addons,
            enabled_addons,
            jira_status: JiraCliStatus {
                installed: false,
                binary_path: None,
                version: None,
                detail: "Checking jira CLI...".to_string(),
            },
            checking_jira: false,
            search_input,
            on_toggle: Rc::new(on_toggle),
            on_open_addon: Rc::new(on_open_addon),
            focus_handle: cx.focus_handle(),
        };
        panel.recheck_and_rescan(window, cx);
        panel
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled_addons.get(id).copied().unwrap_or(false)
    }

    pub fn is_setting_enabled(&self, key: &str, default_enabled: bool) -> bool {
        self.enabled_addons
            .get(key)
            .copied()
            .unwrap_or(default_enabled)
    }

    pub fn recheck_and_rescan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.addons = discover_addons(&self.workspace_root);
        if self.checking_jira {
            cx.notify();
            return;
        }
        self.checking_jira = true;
        cx.notify();

        let (tx, rx) = async_channel::unbounded::<JiraCliStatus>();
        std::thread::spawn(move || {
            let status = detect_jira_cli();
            let _ = tx.send_blocking(status);
        });

        cx.spawn_in(window, async move |weak_this, window| {
            if let Ok(status) = rx.recv().await {
                let _ = weak_this.update_in(window, |this, _, cx| {
                    this.jira_status = status;
                    this.checking_jira = false;
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl EventEmitter<PanelEvent> for AddonsPanel {}

impl Focusable for AddonsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for AddonsPanel {
    fn panel_name(&self) -> &'static str {
        "AddonsPanel"
    }
}

impl Panel for AddonsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Add-ons"
    }
}

impl Render for AddonsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let query = self.search_input.read(cx).value().trim().to_lowercase();
        let enabled_count = self
            .addons
            .iter()
            .filter(|a| self.is_enabled(&a.id))
            .count();

        let filtered: Vec<AddonDescriptor> = self
            .addons
            .iter()
            .filter(|a| {
                query.is_empty()
                    || a.name.to_lowercase().contains(&query)
                    || a.category.to_lowercase().contains(&query)
                    || a.description.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        v_flex()
            .size_full()
            .bg(theme.background)
            .p_4()
            .gap_4()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Icon::new(gpui_kit::assets::IconName::Blocks)
                                            .text_color(cobalt()),
                                    )
                                    .child(
                                        Label::new("Add-ons & Capabilities")
                                            .text_lg()
                                            .font_semibold(),
                                    ),
                            )
                            .child(
                                Label::new(format!(
                                    "Addons from src/addons & addons/*/addon.json ({enabled_count} enabled)"
                                ))
                                .text_xs()
                                .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(240.0)).child(Input::new(&self.search_input)))
                            .child(
                                Button::new("addons-recheck-cli")
                                    .small()
                                    .label(if self.checking_jira {
                                        "Scanning..."
                                    } else {
                                        "Rescan Add-ons"
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.recheck_and_rescan(window, cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div().flex_1().min_h_0().overflow_y_scrollbar().child(
                    h_flex().flex_wrap().gap_4().items_stretch().children(
                        filtered.into_iter().map(|addon| {
                            let id = addon.id.clone();
                            let enabled = self.is_enabled(&id);
                            let is_jira = id == ADDON_JIRA_CLI;
                            let on_toggle = self.on_toggle.clone();
                            let on_open_addon = self.on_open_addon.clone();

                            let border_col = if enabled {
                                cobalt().opacity(0.65)
                            } else {
                                theme.border
                            };

                            v_flex()
                                .w(px(380.0))
                                .p_4()
                                .gap_3()
                                .rounded_lg()
                                .bg(theme.secondary)
                                .border_1()
                                .border_color(border_col)
                                .justify_between()
                                .child(
                                    v_flex()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .child(
                                                    Label::new(addon.name.clone())
                                                        .text_sm()
                                                        .font_semibold(),
                                                )
                                                .child(
                                                    Label::new(addon.category.clone())
                                                        .text_xs()
                                                        .px_2()
                                                        .py_0p5()
                                                        .rounded_sm()
                                                        .bg(theme.background)
                                                        .text_color(teal()),
                                                ),
                                        )
                                        .child(
                                            Label::new(addon.description.clone())
                                                .text_xs()
                                                .text_color(theme.muted_foreground),
                                        )
                                        .child(
                                            Label::new(format!("Folder: {}", addon.source_dir))
                                                .text_xs()
                                                .text_color(theme.muted_foreground),
                                        )
                                        .when(is_jira, |this| {
                                            let cli_col = if self.jira_status.installed {
                                                success_col()
                                            } else {
                                                warning_col()
                                            };
                                            this.child(
                                                h_flex()
                                                    .gap_2()
                                                    .items_center()
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_sm()
                                                    .bg(theme.background)
                                                    .child(
                                                        Label::new(if self.jira_status.installed {
                                                            "● jira CLI detected"
                                                        } else {
                                                            "○ jira CLI not found"
                                                        })
                                                        .text_xs()
                                                        .text_color(cli_col),
                                                    )
                                                    .when_some(
                                                        self.jira_status.version.clone(),
                                                        |el, ver| {
                                                            el.child(
                                                                Label::new(ver)
                                                                    .text_xs()
                                                                    .text_color(
                                                                        theme.muted_foreground,
                                                                    ),
                                                            )
                                                        },
                                                    ),
                                            )
                                        })
                                        .when(!addon.settings.is_empty(), |this| {
                                            this.child(
                                                v_flex()
                                                    .mt_1()
                                                    .p_2()
                                                    .gap_1()
                                                    .rounded_sm()
                                                    .bg(theme.background)
                                                    .border_1()
                                                    .border_color(theme.border)
                                                    .child(
                                                        Label::new("Add-on Settings")
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(theme.muted_foreground),
                                                    )
                                                    .children(addon.settings.iter().map(|setting| {
                                                        let s_key = setting.key.clone();
                                                        let s_val = self.is_setting_enabled(
                                                            &s_key,
                                                            setting.default_enabled,
                                                        );
                                                        let on_toggle_setting =
                                                            self.on_toggle.clone();
                                                        Checkbox::new(SharedString::from(format!(
                                                            "addon-setting-{id}-{s_key}"
                                                        )))
                                                        .label(setting.label.clone())
                                                        .checked(s_val)
                                                        .on_click(cx.listener(
                                                            move |this, v: &bool, window, cx| {
                                                                let next = *v;
                                                                this.enabled_addons
                                                                    .insert(s_key.clone(), next);
                                                                on_toggle_setting(
                                                                    &s_key, next, window, cx,
                                                                );
                                                                cx.notify();
                                                            },
                                                        ))
                                                    })),
                                            )
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(theme.border)
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            Label::new(if enabled { "Enabled" } else { "Disabled" })
                                                .text_xs()
                                                .text_color(if enabled {
                                                    success_col()
                                                } else {
                                                    theme.muted_foreground
                                                }),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .when(enabled, |el| {
                                                    let open_id = id.clone();
                                                    let open_cb = on_open_addon.clone();
                                                    el.when_some(
                                                        addon.open_panel_label.clone(),
                                                        move |el, lbl| {
                                                            el.child(
                                                                Button::new(SharedString::from(
                                                                    format!(
                                                                        "addon-open-{open_id}"
                                                                    ),
                                                                ))
                                                                .small()
                                                                .primary()
                                                                .label(lbl)
                                                                .on_click(
                                                                    move |_, window, cx| {
                                                                        open_cb(
                                                                            &open_id, window, cx,
                                                                        );
                                                                    },
                                                                ),
                                                            )
                                                        },
                                                    )
                                                })
                                                .child({
                                                    let toggle_id = id.clone();
                                                    Button::new(SharedString::from(format!(
                                                        "addon-toggle-{id}"
                                                    )))
                                                    .small()
                                                    .when(!enabled && !is_jira, |b| b.primary())
                                                    .label(if enabled {
                                                        "Disable"
                                                    } else {
                                                        "Enable"
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            let next = !this.is_enabled(&toggle_id);
                                                            this.enabled_addons
                                                                .insert(toggle_id.clone(), next);
                                                            on_toggle(
                                                                &toggle_id, next, window, cx,
                                                            );
                                                            cx.notify();
                                                        },
                                                    ))
                                                }),
                                        ),
                                )
                        }),
                    ),
                ),
            )
    }
}
