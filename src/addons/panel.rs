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
use super::{
    ADDON_JIRA_CLI, AddonCommandResult, AddonDescriptor, discover_addons, run_addon_command,
};
use crate::gpui_app::theme::{cobalt, danger_col, success_col, teal, warning_col};
use crate::secrets::{
    OpCliStatus, SecretBinding, SecretsConfig, clear_secret_cache, count_op_bindings,
    detect_op_cli, dotenv_status, load_secrets_config,
};
use crate::security::{EnterprisePolicy, is_workspace_trusted, load_enterprise_policy};

pub struct AddonsPanel {
    pub workspace_root: PathBuf,
    pub addons: Vec<AddonDescriptor>,
    pub enabled_addons: HashMap<String, bool>,
    pub jira_status: JiraCliStatus,
    pub checking_jira: bool,
    pub secrets_config: SecretsConfig,
    pub policy: EnterprisePolicy,
    pub workspace_trusted: bool,
    pub op_status: OpCliStatus,
    pub checking_op: bool,
    pub running_addon: Option<String>,
    pub last_run_outputs: HashMap<String, Result<AddonCommandResult, String>>,
    pub search_input: Entity<InputState>,
    on_toggle: Rc<dyn Fn(&str, bool, &mut Window, &mut App)>,
    on_open_addon: Rc<dyn Fn(&str, &mut Window, &mut App)>,
    on_open_secrets_config: Rc<dyn Fn(&mut Window, &mut App)>,
    on_open_policy_config: Rc<dyn Fn(&mut Window, &mut App)>,
    on_toggle_trust: Rc<dyn Fn(bool, &mut Window, &mut App)>,
    focus_handle: FocusHandle,
}

impl AddonsPanel {
    pub fn new(
        workspace_root: PathBuf,
        enabled_addons: HashMap<String, bool>,
        on_toggle: impl Fn(&str, bool, &mut Window, &mut App) + 'static,
        on_open_addon: impl Fn(&str, &mut Window, &mut App) + 'static,
        on_open_secrets_config: impl Fn(&mut Window, &mut App) + 'static,
        on_open_policy_config: impl Fn(&mut Window, &mut App) + 'static,
        on_toggle_trust: impl Fn(bool, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter add-ons & capabilities..."));
        let addons = discover_addons(&workspace_root);
        let secrets_config = load_secrets_config(&workspace_root);
        let policy = load_enterprise_policy();
        let workspace_trusted = is_workspace_trusted(&workspace_root);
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
            secrets_config,
            policy,
            workspace_trusted,
            op_status: OpCliStatus {
                installed: false,
                binary_path: None,
                version: None,
                detail: "Checking 1Password CLI...".to_string(),
            },
            checking_op: false,
            running_addon: None,
            last_run_outputs: HashMap::new(),
            search_input,
            on_toggle: Rc::new(on_toggle),
            on_open_addon: Rc::new(on_open_addon),
            on_open_secrets_config: Rc::new(on_open_secrets_config),
            on_open_policy_config: Rc::new(on_open_policy_config),
            on_toggle_trust: Rc::new(on_toggle_trust),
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
        self.policy = load_enterprise_policy();
        self.workspace_trusted = is_workspace_trusted(&self.workspace_root);
        self.secrets_config = load_secrets_config(&self.workspace_root);

        if !self.checking_jira {
            self.checking_jira = true;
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

        if !self.checking_op {
            self.checking_op = true;
            let custom_op = self.secrets_config.onepassword.cli_path.clone();
            let (tx, rx) = async_channel::unbounded::<OpCliStatus>();
            std::thread::spawn(move || {
                let status = detect_op_cli(custom_op.as_deref());
                let _ = tx.send_blocking(status);
            });
            cx.spawn_in(window, async move |weak_this, window| {
                if let Ok(status) = rx.recv().await {
                    let _ = weak_this.update_in(window, |this, _, cx| {
                        this.op_status = status;
                        this.checking_op = false;
                        cx.notify();
                    });
                }
            })
            .detach();
        }

        cx.notify();
    }

    pub fn run_addon(&mut self, addon: AddonDescriptor, window: &mut Window, cx: &mut Context<Self>) {
        if self.running_addon.is_some() {
            return;
        }
        let id = addon.id.clone();
        self.running_addon = Some(id.clone());
        cx.notify();

        let ws_root = self.workspace_root.clone();
        let (tx, rx) = async_channel::unbounded::<Result<AddonCommandResult, String>>();
        std::thread::spawn(move || {
            let res = run_addon_command(&ws_root, &addon);
            let _ = tx.send_blocking(res);
        });

        cx.spawn_in(window, async move |weak_this, window| {
            if let Ok(res) = rx.recv().await {
                let _ = weak_this.update_in(window, |this, _, cx| {
                    this.running_addon = None;
                    this.last_run_outputs.insert(id, res);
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
            .child({
                let op_col = if self.op_status.installed {
                    success_col()
                } else {
                    warning_col()
                };
                let cfg_bindings = count_op_bindings(&self.secrets_config);
                let manifest_bindings: usize = self
                    .addons
                    .iter()
                    .map(|a| a.secrets.len())
                    .sum();
                let total_bindings = cfg_bindings + manifest_bindings;
                let on_open_secrets = self.on_open_secrets_config.clone();
                let on_open_policy = self.on_open_policy_config.clone();
                let on_toggle_trust = self.on_toggle_trust.clone();
                let trusted = self.workspace_trusted;
                let trust_col = if trusted { success_col() } else { warning_col() };
                let vault_scope = if self.policy.allowed_vaults.is_empty() {
                    "all".to_string()
                } else {
                    self.policy.allowed_vaults.len().to_string()
                };
                let (dotenv_count, dotenv_gitignored) =
                    dotenv_status(&self.workspace_root, &self.secrets_config.env_files);
                let dotenv_label = if dotenv_count == 0 {
                    ".env: none".to_string()
                } else if !self.policy.allow_dotenv || !trusted {
                    format!(".env: {dotenv_count} (blocked)")
                } else if dotenv_gitignored {
                    format!(".env: {dotenv_count} (gitignored)")
                } else {
                    format!(".env: {dotenv_count} (WARNING: not in .gitignore!)")
                };

                h_flex()
                    .w_full()
                    .p_3()
                    .rounded_lg()
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(if trusted { theme.border } else { warning_col() })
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
                                        Label::new("1Password Secrets (op) & Enterprise Security")
                                            .text_sm()
                                            .font_semibold(),
                                    )
                                    .child(
                                        Label::new(if self.op_status.installed {
                                            "● op CLI ready"
                                        } else {
                                            "○ op CLI not found"
                                        })
                                        .text_xs()
                                        .text_color(op_col),
                                    )
                                    .when_some(self.op_status.version.clone(), |el, ver| {
                                        el.child(
                                            Label::new(format!("v{ver}"))
                                                .text_xs()
                                                .text_color(theme.muted_foreground),
                                        )
                                    })
                                    .child(
                                        Label::new(if trusted {
                                            "● Workspace Trusted"
                                        } else {
                                            "○ Untrusted Workspace (secrets/addons blocked)"
                                        })
                                        .text_xs()
                                        .text_color(trust_col),
                                    ),
                            )
                            .child(
                                Label::new(format!(
                                    "{total_bindings} op:// | {dotenv_label} | TTL: {}s | Vaults: {vault_scope} | Audit: {}",
                                    self.policy.secret_cache_ttl_seconds,
                                    if self.policy.audit_logging { "on" } else { "off" }
                                ))
                                .text_xs()
                                .text_color(if dotenv_count > 0 && !dotenv_gitignored {
                                    warning_col()
                                } else {
                                    theme.muted_foreground
                                }),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Button::new("addons-toggle-trust")
                                    .small()
                                    .when(!trusted, |b| b.primary())
                                    .label(if trusted {
                                        "Revoke Trust"
                                    } else {
                                        "Trust Workspace"
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let next = !this.workspace_trusted;
                                        on_toggle_trust(next, window, cx);
                                        this.workspace_trusted = next;
                                        this.recheck_and_rescan(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("addons-clear-secret-cache")
                                    .small()
                                    .label("Clear Secret Cache")
                                    .on_click(cx.listener(|_this, _, _, cx| {
                                        clear_secret_cache();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("addons-open-policy-json")
                                    .small()
                                    .label("Policy")
                                    .on_click(move |_, window, cx| {
                                        on_open_policy(window, cx);
                                    }),
                            )
                            .child(
                                Button::new("addons-open-secrets-json")
                                    .small()
                                    .primary()
                                    .label("Configure secrets.json")
                                    .on_click(move |_, window, cx| {
                                        on_open_secrets(window, cx);
                                    }),
                            ),
                    )
            })
            .child(
                div().flex_1().min_h_0().overflow_y_scrollbar().child(
                    h_flex().flex_wrap().gap_4().items_stretch().children(
                        filtered.into_iter().map(|addon| {
                            let id = addon.id.clone();
                            let enabled = self.is_enabled(&id);
                            let is_jira = id == ADDON_JIRA_CLI;
                            let on_toggle = self.on_toggle.clone();
                            let on_open_addon = self.on_open_addon.clone();
                            let mut merged_secrets: Vec<(String, SecretBinding)> = addon
                                .secrets
                                .iter()
                                .map(|(k, v)| (k.clone(), v.clone()))
                                .collect();
                            if let Some(cfg_map) = self.secrets_config.addons.get(&id) {
                                for (k, v) in cfg_map {
                                    if let Some(existing) =
                                        merged_secrets.iter_mut().find(|(ek, _)| ek == k)
                                    {
                                        existing.1 = v.clone();
                                    } else {
                                        merged_secrets.push((k.clone(), v.clone()));
                                    }
                                }
                            }
                            merged_secrets.sort_by(|a, b| a.0.cmp(&b.0));
                            let last_run = self.last_run_outputs.get(&id).cloned();
                            let is_running = self.running_addon.as_deref() == Some(id.as_str());
                            let has_command = addon
                                .command
                                .as_deref()
                                .map(|s| !s.trim().is_empty())
                                .unwrap_or(false);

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
                                        })
                                        .when(!merged_secrets.is_empty(), |this| {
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
                                                        Label::new("1Password Secrets")
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(teal()),
                                                    )
                                                    .children(merged_secrets.iter().map(
                                                        |(env_k, binding)| {
                                                            Label::new(format!(
                                                                "{env_k} → {}",
                                                                binding.reference()
                                                            ))
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                        },
                                                    )),
                                            )
                                        })
                                        .when_some(last_run, |this, run_res| {
                                            let (summary, col) = match run_res {
                                                Ok(out) => {
                                                    let preview = if !out.stdout.trim().is_empty() {
                                                        out.stdout
                                                            .lines()
                                                            .next()
                                                            .unwrap_or("")
                                                            .trim()
                                                            .to_string()
                                                    } else if !out.stderr.trim().is_empty() {
                                                        out.stderr
                                                            .lines()
                                                            .next()
                                                            .unwrap_or("")
                                                            .trim()
                                                            .to_string()
                                                    } else {
                                                        "ok".to_string()
                                                    };
                                                    (
                                                        format!(
                                                            "Exit {} ({} env): {}",
                                                            out.exit_code,
                                                            out.injected_vars,
                                                            preview
                                                        ),
                                                        if out.exit_code == 0 {
                                                            success_col()
                                                        } else {
                                                            warning_col()
                                                        },
                                                    )
                                                }
                                                Err(err) => (err, danger_col()),
                                            };
                                            this.child(
                                                Label::new(summary)
                                                    .text_xs()
                                                    .text_color(col),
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
                                                    let run_addon_desc = addon.clone();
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
                                                    .when(!addon.is_builtin && has_command, |el| {
                                                        el.child(
                                                            Button::new(SharedString::from(
                                                                format!("addon-run-{id}"),
                                                            ))
                                                            .small()
                                                            .primary()
                                                            .label(if is_running {
                                                                "Running..."
                                                            } else {
                                                                "Run"
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.run_addon(
                                                                        run_addon_desc.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                        )
                                                    })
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
