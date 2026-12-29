use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Input, InputEvent, InputState},
    label::Label,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::HarnessCommand;
use super::store::HarnessStore;
use crate::gpui_app::theme::{success_col, teal, warning_col};

const DEFAULT_PROVIDERS: &[&str] = &["auto", "gemini", "anthropic", "openai", "copilot"];
const DEFAULT_MODELS: &[&str] = &[
    "gemini-2.5-pro",
    "gemini-2.5-flash",
    "claude-sonnet-4",
    "gpt-4o",
];

/// Center Dock panel for configuring Harness Sandbox, Models, Routing Profiles, and Quality Config.
pub struct ConfigSandboxPanel {
    store: Entity<HarnessStore>,
    model_input: Entity<InputState>,
    org_input: Entity<InputState>,
    branch_input: Entity<InputState>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl ConfigSandboxPanel {
    pub fn new(
        store: Entity<HarnessStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_cfg = store.read(cx).state.config.clone();

        let model_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder("Model override (leave empty for routing default)...");
            if let Some(m) = initial_cfg.model_override {
                st.set_value(m, window, cx);
            }
            st
        });
        let org_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx)
                .placeholder("Target Salesforce Dev / Sandbox Org...");
            if let Some(o) = initial_cfg.dev_org {
                st.set_value(o, window, cx);
            }
            st
        });
        let branch_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Base branch (e.g. main)...");
            if let Some(b) = initial_cfg.base_branch {
                st.set_value(b, window, cx);
            }
            st
        });

        let sub_store = cx.observe(&store, |_, _, cx| cx.notify());

        let store_m = store.clone();
        let sub_m = cx.subscribe_in(&model_input, window, move |_, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = input.read(cx).value().trim().to_string();
                store_m.update(cx, |s, cx| {
                    s.update_config(
                        |c| c.model_override = if val.is_empty() { None } else { Some(val) },
                        cx,
                    );
                });
            }
        });

        let store_o = store.clone();
        let sub_o = cx.subscribe_in(&org_input, window, move |_, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = input.read(cx).value().trim().to_string();
                store_o.update(cx, |s, cx| {
                    s.update_config(
                        |c| c.dev_org = if val.is_empty() { None } else { Some(val) },
                        cx,
                    );
                });
            }
        });

        let store_b = store.clone();
        let sub_b = cx.subscribe_in(&branch_input, window, move |_, input, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let val = input.read(cx).value().trim().to_string();
                store_b.update(cx, |s, cx| {
                    s.update_config(
                        |c| c.base_branch = if val.is_empty() { None } else { Some(val) },
                        cx,
                    );
                });
            }
        });

        Self {
            store,
            model_input,
            org_input,
            branch_input,
            focus_handle: cx.focus_handle(),
            _subs: vec![sub_store, sub_m, sub_o, sub_b],
        }
    }
}

impl EventEmitter<PanelEvent> for ConfigSandboxPanel {}

impl Focusable for ConfigSandboxPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for ConfigSandboxPanel {
    fn panel_name(&self) -> &'static str {
        "ConfigSandboxPanel"
    }
}

impl Panel for ConfigSandboxPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        SharedString::from("Config & Sandbox")
    }
}

impl Render for ConfigSandboxPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = self.store.read(cx).state.clone();
        let cfg = state.config.clone();

        let mut providers: Vec<String> = DEFAULT_PROVIDERS.iter().map(|s| (*s).to_string()).collect();
        for p in &state.available_providers {
            if !providers.contains(p) {
                providers.push(p.clone());
            }
        }

        let mut models: Vec<String> = DEFAULT_MODELS.iter().map(|s| (*s).to_string()).collect();
        for m in &state.available_models {
            if !models.contains(m) {
                models.push(m.clone());
            }
        }

        let active_provider = cfg
            .provider_override
            .clone()
            .unwrap_or_else(|| "auto".to_string());

        let routing_profiles: Vec<(String, String, Vec<(String, String)>)> = state
            .routing_summary
            .as_ref()
            .map(|rs| {
                let mut list: Vec<_> = rs
                    .profiles
                    .iter()
                    .map(|(name, prof)| {
                        let mut roles: Vec<_> = prof
                            .role_defaults
                            .iter()
                            .map(|(r, m)| (r.clone(), m.clone()))
                            .collect();
                        roles.sort_by(|a, b| a.0.cmp(&b.0));
                        (name.clone(), prof.global_default.clone(), roles)
                    })
                    .collect();
                list.sort_by(|a, b| a.0.cmp(&b.0));
                list
            })
            .unwrap_or_default();

        let active_profile_name = cfg.routing_profile.clone().or_else(|| {
            state
                .routing_summary
                .as_ref()
                .map(|r| r.default_profile.clone())
        });

        let store_sync = self.store.clone();
        let store_wt = self.store.clone();
        let store_auto = self.store.clone();
        let store_skip = self.store.clone();
        let store_pr = self.store.clone();

        v_flex()
            .size_full()
            .bg(theme.background)
            // Top Header
            .child(
                h_flex()
                    .px_4()
                    .py_2p5()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Label::new("HARNESS CONFIG & SANDBOX")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .child(
                                Label::new(format!(
                                    "Provider: {active_provider} · Worktrees: {}",
                                    if cfg.use_worktrees { "ON" } else { "OFF" }
                                ))
                                .text_xs()
                                .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        Button::new("cfg-sync-btn")
                            .xsmall()
                            .primary()
                            .label("Sync from Harness (/api/config)")
                            .on_click(move |_, _, cx| {
                                let _ = store_sync
                                    .read(cx)
                                    .send_command(HarnessCommand::FetchConfig);
                            }),
                    ),
            )
            // Two-column configuration body
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .p_3()
                    // Left Column: Models & Routing
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .p_3()
                            .gap_3()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .overflow_y_scrollbar()
                            .child(
                                Label::new("MODELS & ROUTING")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .child(
                                v_flex()
                                    .gap_1p5()
                                    .child(Label::new("Provider Override").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        h_flex()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .children(providers.into_iter().map(|prov| {
                                                let is_active = active_provider == prov;
                                                let store_p = self.store.clone();
                                                let prov_val = prov.clone();
                                                let mut btn = Button::new(SharedString::from(format!("cfg-prov-{prov}")))
                                                    .xsmall()
                                                    .label(prov);
                                                btn = if is_active { btn.primary() } else { btn.ghost() };
                                                btn.on_click(move |_, _, cx| {
                                                    store_p.update(cx, |s, cx| {
                                                        s.update_config(
                                                            |c| {
                                                                c.provider_override = if prov_val == "auto" {
                                                                    None
                                                                } else {
                                                                    Some(prov_val.clone())
                                                                };
                                                            },
                                                            cx,
                                                        );
                                                    });
                                                })
                                            })),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_1p5()
                                    .child(Label::new("Model Override").text_xs().text_color(theme.muted_foreground))
                                    .child(Input::new(&self.model_input).xsmall())
                                    .child(
                                        h_flex()
                                            .flex_wrap()
                                            .gap_1p5()
                                            .children(models.into_iter().map(|m| {
                                                let is_active = cfg.model_override.as_deref() == Some(&m);
                                                let store_m = self.store.clone();
                                                let model_in = self.model_input.clone();
                                                let m_val = m.clone();
                                                let mut btn = Button::new(SharedString::from(format!("cfg-model-{m}")))
                                                    .xsmall()
                                                    .label(m);
                                                btn = if is_active { btn.primary() } else { btn.ghost() };
                                                btn.on_click(move |_, window, cx| {
                                                    model_in.update(cx, |i, cx| {
                                                        i.set_value(m_val.clone(), window, cx);
                                                    });
                                                    store_m.update(cx, |s, cx| {
                                                        s.update_config(
                                                            |c| c.model_override = Some(m_val.clone()),
                                                            cx,
                                                        );
                                                    });
                                                })
                                            })),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_1p5()
                                    .child(Label::new("Routing Profiles (model-routing.config.json)").text_xs().text_color(theme.muted_foreground))
                                    .when(routing_profiles.is_empty(), |el| {
                                        el.child(
                                            Label::new("No model-routing.config.json found in workspace.")
                                                .text_xs()
                                                .text_color(theme.muted_foreground),
                                        )
                                    })
                                    .children(routing_profiles.into_iter().map(|(name, global_def, roles)| {
                                        let is_sel = active_profile_name.as_deref() == Some(&name);
                                        let store_rp = self.store.clone();
                                        let name_clone = name.clone();
                                        v_flex()
                                            .p_2()
                                            .gap_1()
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(if is_sel { teal() } else { theme.border })
                                            .bg(theme.background)
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .items_center()
                                                    .child(
                                                        Label::new(format!("{name} (default: {global_def})"))
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(if is_sel { teal() } else { theme.foreground }),
                                                    )
                                                    .child(
                                                        Button::new(SharedString::from(format!("cfg-rp-{name}")))
                                                            .xsmall()
                                                            .ghost()
                                                            .label(if is_sel { "Active" } else { "Select" })
                                                            .on_click(move |_, _, cx| {
                                                                store_rp.update(cx, |s, cx| {
                                                                    s.update_config(
                                                                        |c| c.routing_profile = Some(name_clone.clone()),
                                                                        cx,
                                                                    );
                                                                });
                                                            }),
                                                    ),
                                            )
                                            .children(roles.into_iter().map(|(role, model)| {
                                                Label::new(format!("  • {role}: {model}"))
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                            }))
                                    })),
                            ),
                    )
                    // Right Column: Sandbox & Guardrails
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .p_3()
                            .gap_3()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .overflow_y_scrollbar()
                            .child(
                                Label::new("SANDBOX & EXECUTION ISOLATION")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(warning_col()),
                            )
                            .child(
                                v_flex()
                                    .p_2p5()
                                    .gap_2()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .child(
                                        Checkbox::new("cfg-use-worktrees")
                                            .label("Use Isolated Git Worktrees (use_worktrees)")
                                            .checked(cfg.use_worktrees)
                                            .on_click(move |checked, _, cx| {
                                                store_wt.update(cx, |s, cx| {
                                                    s.update_config(|c| c.use_worktrees = *checked, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Checkbox::new("cfg-auto-approve")
                                            .label("Auto-Approve Architect Spec (skip Human Gate)")
                                            .checked(cfg.auto_approve_spec)
                                            .on_click(move |checked, _, cx| {
                                                store_auto.update(cx, |s, cx| {
                                                    s.update_config(|c| c.auto_approve_spec = *checked, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Checkbox::new("cfg-skip-tests")
                                            .label("Skip Automated Tests (skip_tests)")
                                            .checked(cfg.skip_tests)
                                            .on_click(move |checked, _, cx| {
                                                store_skip.update(cx, |s, cx| {
                                                    s.update_config(|c| c.skip_tests = *checked, cx);
                                                });
                                            }),
                                    )
                                    .child(
                                        Checkbox::new("cfg-force-pr")
                                            .label("Force Spec to PR (force_spec_to_pr)")
                                            .checked(cfg.force_spec_to_pr)
                                            .on_click(move |checked, _, cx| {
                                                store_pr.update(cx, |s, cx| {
                                                    s.update_config(|c| c.force_spec_to_pr = *checked, cx);
                                                });
                                            }),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_2()
                                    .child(Label::new("Target Salesforce Sandbox / Dev Org").text_xs().text_color(theme.muted_foreground))
                                    .child(Input::new(&self.org_input).xsmall())
                                    .child(Label::new("Git Base Branch").text_xs().text_color(theme.muted_foreground))
                                    .child(Input::new(&self.branch_input).xsmall()),
                            )
                            .child(
                                v_flex()
                                    .p_2p5()
                                    .gap_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.background)
                                    .child(
                                        Label::new("QUALITY CONFIG & ROLE POLICIES")
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(success_col()),
                                    )
                                    .child(
                                        Label::new(
                                            state
                                                .quality_config
                                                .as_ref()
                                                .and_then(|v| serde_json::to_string_pretty(v).ok())
                                                .unwrap_or_else(|| "Click 'Sync from Harness' to inspect live qualityConfig.".to_string()),
                                        )
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                    ),
                            ),
                    ),
            )
    }
}
