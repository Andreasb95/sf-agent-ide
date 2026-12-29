pub mod devtools_panels;
pub mod theme;
pub mod workspace_panels;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme, IconName, Sizable, StyledExt, TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dock::{DockArea, DockLayout, DockPlacement, DockSkin, panel_handle},
    h_flex,
    label::Label,
    status_bar::StatusBar,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::agent::client::{AiProvider, LlmConfig};
use crate::harness_bridge::{
    BridgeEvent, IdePersistedState, load_ide_state, save_ide_state,
    spawn_pick_workspace_folder, spawn_sf_deploy, spawn_sf_org_list, spawn_sf_org_list_silent,
    spawn_sf_retrieve, validate_sf_file_target,
};
use crate::sf_devtools::{SfCliDeployOptions, SfOrgEntry, is_production_org};
use crate::workspace::{GitSummary, SfFileKind, WorkspaceFile, load_git_summary, scan_workspace_files};

use devtools_panels::{GitCockpitPanel, SfDevToolsPanel, SourceControlPanel};
use theme::{apply_billes_dark_theme, danger_col, success_col, warning_col};
use workspace_panels::{
    AgentChatPanel, EditorPanel, ExplorerPanel, ProblemsPanel, TerminalPanel, TestSuitePanel,
};

pub fn run(workspace_root: PathBuf) {
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        apply_billes_dark_theme(cx);
        cx.activate(true);

        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1520.0), px(940.0)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Bille's IDE".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(9.0), px(9.0))),
            }),
            ..Default::default()
        };

        gpui_kit::open_window(window_options, cx, move |window, cx| {
            cx.new(|cx| BilleWorkspace::new(workspace_root, window, cx))
        })
        .detach_and_log_err(cx);
    });
}

pub struct BilleWorkspace {
    workspace_root: PathBuf,
    persisted: IdePersistedState,
    orgs: Vec<SfOrgEntry>,
    selected_org: String,
    cli_options: SfCliDeployOptions,
    deploy_test_level: String,
    files: Vec<WorkspaceFile>,
    git: GitSummary,
    busy_task: Option<String>,
    status_note: String,
    tx: Sender<BridgeEvent>,
    dock_area: Entity<DockArea>,
    _skin: Rc<DockSkin>,
    explorer: Entity<ExplorerPanel>,
    source_control: Entity<SourceControlPanel>,
    #[allow(dead_code)]
    terminal: Entity<TerminalPanel>,
    problems: Entity<ProblemsPanel>,
    test_suite: Entity<TestSuitePanel>,
    agent_chat: Entity<AgentChatPanel>,
    sf_devtools: Entity<SfDevToolsPanel>,
    #[allow(dead_code)]
    git_cockpit: Entity<GitCockpitPanel>,
    open_editors: HashMap<PathBuf, Entity<EditorPanel>>,
    active_editor_path: Option<PathBuf>,
    logo: std::sync::Arc<gpui_kit::Image>,
    _bridge_pump: Task<()>,
}

impl BilleWorkspace {
    pub fn new(workspace_root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut persisted = load_ide_state();
        persisted.last_workspace = Some(workspace_root.to_string_lossy().to_string());
        save_ide_state(&persisted);

        let orgs = persisted.cached_orgs.clone();
        let selected_org = persisted
            .selected_org
            .clone()
            .filter(|s| !s.is_empty())
            .or_else(|| orgs.first().map(|o| o.display_name().to_string()))
            .unwrap_or_default();
        let cli_options = persisted.sf_cli_options.clone();
        let deploy_test_level = persisted
            .deploy_test_level
            .clone()
            .unwrap_or_else(|| "RunLocalTests".to_string());

        let mut llm_config = LlmConfig::default();
        if let Some(p) = persisted.ai_provider.as_deref() {
            llm_config.provider = AiProvider::from_str(p);
        }
        if let Some(m) = persisted.ai_model.clone() {
            llm_config.model = m;
        }
        if let Some(b) = persisted.ai_base_url.clone() {
            llm_config.base_url = b;
        }
        if let Some(k) = persisted.ai_api_key_env.clone() {
            llm_config.api_key_env = k;
        }

        let (tx, rx) = mpsc::channel::<BridgeEvent>();
        let files = scan_workspace_files(&workspace_root, 1200);

        let (dock_area, skin) = DockSkin::dock_area("billes-ide-dock", Some(1), window, cx);

        let weak_self = cx.weak_entity();
        let explorer = cx.new(|cx| {
            ExplorerPanel::new(
                workspace_root.clone(),
                files.clone(),
                move |wf, window, cx| {
                    let _ = weak_self.update(cx, |ws, cx| {
                        ws.open_file(wf, window, cx);
                    });
                },
                window,
                cx,
            )
        });

        let source_control = cx.new(|cx| {
            SourceControlPanel::new(workspace_root.clone(), tx.clone(), window, cx)
        });
        let terminal = cx.new(|cx| TerminalPanel::new(workspace_root.clone(), window, cx));
        let problems = cx.new(ProblemsPanel::new);
        let test_suite = cx.new(|cx| {
            TestSuitePanel::new(
                workspace_root.clone(),
                selected_org.clone(),
                tx.clone(),
                &files,
                cx,
            )
        });
        let agent_chat = cx.new(|cx| {
            AgentChatPanel::new(
                workspace_root.clone(),
                selected_org.clone(),
                llm_config,
                tx.clone(),
                window,
                cx,
            )
        });
        let sf_devtools = cx.new(|cx| {
            SfDevToolsPanel::new(
                workspace_root.clone(),
                selected_org.clone(),
                tx.clone(),
                window,
                cx,
            )
        });
        let git_cockpit = cx.new(|cx| GitCockpitPanel::new(workspace_root.clone(), tx.clone(), window, cx));

        let initial_file = files
            .iter()
            .find(|f| {
                matches!(
                    f.kind,
                    SfFileKind::ApexClass
                        | SfFileKind::ApexTrigger
                        | SfFileKind::RustSource
                        | SfFileKind::ConfigJson
                )
            })
            .cloned()
            .or_else(|| files.first().cloned());

        let mut open_editors = HashMap::new();
        let mut active_editor_path = None;
        let mut center_tabs = DockLayout::tabs();

        if let Some(wf) = initial_file {
            let ed = cx.new(|cx| EditorPanel::new(&workspace_root, wf.clone(), window, cx));
            let diags = ed.read(cx).diagnostics.clone();
            problems.update(cx, |p, cx| {
                p.items = diags;
                cx.notify();
            });
            active_editor_path = Some(wf.abs_path.clone());
            open_editors.insert(wf.abs_path.clone(), ed.clone());
            center_tabs = center_tabs.panel_view(panel_handle(ed), cx);
        }

        center_tabs = center_tabs
            .panel_view(panel_handle(sf_devtools.clone()), cx)
            .panel_view(panel_handle(git_cockpit.clone()), cx);

        dock_area.update(cx, |area, cx| {
            area.set_center(center_tabs, window, cx);
            area.set_dock(
                DockPlacement::Left,
                DockLayout::tabs()
                    .panel_view(panel_handle(explorer.clone()), cx)
                    .panel_view(panel_handle(source_control.clone()), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Left, px(270.0), window, cx);

            area.set_dock(
                DockPlacement::Bottom,
                DockLayout::tabs()
                    .panel_view(panel_handle(terminal.clone()), cx)
                    .panel_view(panel_handle(problems.clone()), cx)
                    .panel_view(panel_handle(test_suite.clone()), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Bottom, px(220.0), window, cx);

            area.set_dock(
                DockPlacement::Right,
                DockLayout::tabs().panel_view(panel_handle(agent_chat.clone()), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Right, px(360.0), window, cx);
        });

        spawn_sf_org_list_silent(tx.clone());
        let initial_git = load_git_summary(&workspace_root);
        source_control.update(cx, |sc, _| {
            sc.git = initial_git.clone();
        });

        let bridge_pump = Self::spawn_bridge_pump(rx, window, cx);

        Self {
            workspace_root,
            persisted,
            orgs,
            selected_org,
            cli_options: cli_options.unwrap_or_default(),
            deploy_test_level,
            files,
            git: initial_git,
            busy_task: None,
            status_note: "Ready".to_string(),
            tx,
            dock_area,
            _skin: skin,
            explorer,
            source_control,
            terminal,
            problems,
            test_suite,
            agent_chat,
            sf_devtools,
            git_cockpit,
            open_editors,
            active_editor_path,
            logo: std::sync::Arc::new(gpui_kit::Image::from_bytes(
                gpui_kit::ImageFormat::Png,
                include_bytes!("../../assets/billes-ide-256.png").to_vec(),
            )),
            _bridge_pump: bridge_pump,
        }
    }

    fn spawn_bridge_pump(
        rx: Receiver<BridgeEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |weak_this, window| {
            loop {
                window
                    .background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let mut events = Vec::new();
                while let Ok(ev) = rx.try_recv() {
                    events.push(ev);
                }
                if events.is_empty() {
                    continue;
                }
                let updated = weak_this.update_in(window, |this, window, cx| {
                    for ev in events {
                        this.handle_bridge_event(ev, window, cx);
                    }
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
            }
        })
    }

    fn handle_bridge_event(&mut self, ev: BridgeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            BridgeEvent::OrgsLoaded(orgs) => {
                self.busy_task = None;
                if !orgs.is_empty() {
                    self.orgs = orgs.clone();
                    self.persisted.cached_orgs = orgs;
                    if self.selected_org.is_empty()
                        || !self.orgs.iter().any(|o| o.display_name() == self.selected_org)
                    {
                        if let Some(def) = self
                            .orgs
                            .iter()
                            .find(|o| o.is_default_username)
                            .or_else(|| self.orgs.first())
                        {
                            self.set_selected_org(def.display_name().to_string(), cx);
                        }
                    } else {
                        save_ide_state(&self.persisted);
                    }
                    self.status_note = format!("Loaded {} org(s)", self.orgs.len());
                }
            }
            BridgeEvent::GitRefreshed => {
                let git = load_git_summary(&self.workspace_root);
                self.git = git.clone();
                self.source_control.update(cx, |sc, cx| {
                    sc.git = git;
                    cx.notify();
                });
            }
            BridgeEvent::SoqlLoaded(res) => {
                self.busy_task = None;
                let total = res.total_size;
                self.sf_devtools.update(cx, |sf, cx| {
                    sf.soql_result = Some(res);
                    sf.status_msg = format!("Loaded {total} row(s)");
                    cx.notify();
                });
            }
            BridgeEvent::SObjectDescribed { sobject, fields } => {
                self.busy_task = None;
                self.sf_devtools.update(cx, |sf, cx| {
                    sf.schema_cache.upsert_from_field_info(&sobject, &fields);
                    sf.status_msg = format!("Described {sobject}");
                    cx.notify();
                });
                let updated_cache = self.sf_devtools.read(cx).schema_cache.clone();
                let _ = updated_cache.save_default();
                for ed in self.open_editors.values() {
                    ed.update(cx, |panel, cx| {
                        panel.schema_cache = updated_cache.clone();
                        cx.notify();
                    });
                }
            }
            BridgeEvent::WorkspacePicked(path) => {
                self.busy_task = None;
                if path.exists() {
                    self.switch_workspace(path, window, cx);
                }
            }
            BridgeEvent::FilesChanged => {
                self.files = scan_workspace_files(&self.workspace_root, 1200);
                let files_clone = self.files.clone();
                self.explorer.update(cx, |exp, cx| {
                    exp.set_files(files_clone, cx);
                });
                let _ = self.tx.send(BridgeEvent::GitRefreshed);
            }
            BridgeEvent::AgentStreamDelta { delta, .. } => {
                self.agent_chat.update(cx, |chat, cx| {
                    let msgs = &mut chat.sessions.active_mut().messages;
                    if let Some((r, body)) = msgs.last_mut()
                        && r == "Agent"
                    {
                        body.push_str(&delta);
                    } else {
                        msgs.push(("Agent".to_string(), delta));
                    }
                    cx.notify();
                });
            }
            BridgeEvent::CommandFinished => {
                self.busy_task = None;
                self.agent_chat.update(cx, |chat, cx| {
                    chat.busy = false;
                    chat.sessions.save_for_workspace(&chat.workspace_root);
                    cx.notify();
                });
                self.status_note = "Ready".to_string();
                let git = load_git_summary(&self.workspace_root);
                self.git = git.clone();
                self.source_control.update(cx, |sc, cx| {
                    sc.git = git;
                    cx.notify();
                });
            }
            BridgeEvent::TestSuiteUpdated { framework, results, .. } => {
                self.busy_task = None;
                self.status_note = format!("Tests updated ({})", framework.label());
                self.test_suite.update(cx, |ts, cx| {
                    for suite in &mut ts.suites {
                        if suite.framework == framework {
                            for res in &results {
                                if let Some(t) = suite.tests.iter_mut().find(|t| t.name == res.name) {
                                    t.status = res.status;
                                }
                            }
                        }
                    }
                    cx.notify();
                });
            }
            _ => {}
        }
    }

    fn switch_workspace(&mut self, root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_root = root.clone();
        self.persisted.last_workspace = Some(root.to_string_lossy().to_string());
        save_ide_state(&self.persisted);
        self.files = scan_workspace_files(&root, 1200);
        let files_clone = self.files.clone();
        self.explorer.update(cx, |exp, cx| {
            exp.workspace_root = root.clone();
            exp.set_files(files_clone, cx);
        });
        let _ = self.tx.send(BridgeEvent::GitRefreshed);
    }

    fn set_selected_org(&mut self, org: String, cx: &mut Context<Self>) {
        self.selected_org = org.clone();
        self.persisted.selected_org = Some(org.clone());
        save_ide_state(&self.persisted);
        self.sf_devtools.update(cx, |sf, cx| sf.set_org(org.clone(), cx));
        self.test_suite.update(cx, |ts, cx| {
            ts.selected_org = org.clone();
            cx.notify();
        });
        self.agent_chat.update(cx, |chat, cx| {
            chat.selected_org = org;
            cx.notify();
        });
    }

    fn is_deploy_guarded(&self) -> bool {
        if !self.cli_options.deploy_guard_enabled {
            return false;
        }
        is_production_org(&self.selected_org, &self.orgs)
            || self
                .persisted
                .write_protected_orgs
                .iter()
                .any(|o| o.eq_ignore_ascii_case(&self.selected_org))
    }

    fn open_file(&mut self, wf: WorkspaceFile, window: &mut Window, cx: &mut Context<Self>) {
        self.active_editor_path = Some(wf.abs_path.clone());
        if let Some(existing) = self.open_editors.get(&wf.abs_path).cloned() {
            self.dock_area.update(cx, |area, cx| {
                area.add_panel_view(panel_handle(existing), DockPlacement::Center, None, window, cx);
            });
            return;
        }
        let cache = self.sf_devtools.read(cx).schema_cache.clone();
        let ed = cx.new(|cx| EditorPanel::new(&self.workspace_root, wf.clone(), window, cx));
        ed.update(cx, |panel, _| {
            panel.schema_cache = cache;
        });
        let diags = ed.read(cx).diagnostics.clone();
        self.problems.update(cx, |p, cx| {
            p.items = diags;
            cx.notify();
        });
        self.open_editors.insert(wf.abs_path, ed.clone());
        self.dock_area.update(cx, |area, cx| {
            area.add_panel_view(panel_handle(ed), DockPlacement::Center, None, window, cx);
        });
    }

    fn active_rel_path(&self) -> Option<String> {
        let abs = self.active_editor_path.as_ref()?;
        self.files.iter().find(|f| &f.abs_path == abs).map(|f| f.rel_path.clone())
    }

    fn trigger_sf_deploy(&mut self, validate_only: bool, cx: &mut Context<Self>) {
        if !validate_only && self.is_deploy_guarded() {
            self.status_note = "BLOCKED: Deploy Guard active on Production/protected org".to_string();
            cx.notify();
            return;
        }
        let Some(rel) = self.active_rel_path() else {
            self.status_note = "Open a file to deploy/validate".to_string();
            return;
        };
        if let Ok(valid) = validate_sf_file_target(&self.workspace_root, &rel) {
            self.busy_task = Some(if validate_only {
                format!("Validate {valid}")
            } else {
                format!("Deploy {valid}")
            });
            spawn_sf_deploy(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                valid,
                self.deploy_test_level.clone(),
                validate_only,
                self.cli_options.clone(),
            );
            cx.notify();
        }
    }

    fn trigger_sf_retrieve(&mut self, cx: &mut Context<Self>) {
        let Some(rel) = self.active_rel_path() else {
            self.status_note = "Open a file to retrieve".to_string();
            return;
        };
        if let Ok(valid) = validate_sf_file_target(&self.workspace_root, &rel) {
            self.busy_task = Some(format!("Retrieve {valid}"));
            spawn_sf_retrieve(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                valid,
                self.cli_options.clone(),
            );
            cx.notify();
        }
    }

    fn open_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let Some(ws) = weak.upgrade() else {
                return dialog;
            };
            let state = ws.read(cx);
            let orgs = state.orgs.clone();
            let sel_org = state.selected_org.clone();
            let guard = state.cli_options.deploy_guard_enabled;
            let conflicts = state.cli_options.check_conflicts;
            let ignore_warn = state.cli_options.ignore_warnings;
            let ignore_err = state.cli_options.ignore_errors;
            let async_mode = state.cli_options.async_mode;
            let ws_c1 = ws.clone();
            let ws_c2 = ws.clone();
            let ws_c3 = ws.clone();
            let ws_c4 = ws.clone();
            let ws_c5 = ws.clone();
            let ws_c6 = ws.clone();

            dialog
                .title("Bille's IDE Settings — Salesforce & CLI")
                .child(
                    v_flex()
                        .gap_3()
                        .py_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .justify_between()
                                .child(Label::new(format!("Active Target Org: {}", if sel_org.is_empty() { "None" } else { &sel_org })).font_semibold())
                                .child(
                                    Button::new("dlg-refresh-orgs")
                                        .small()
                                        .label("Refresh SF Orgs")
                                        .on_click(move |_, _, cx| {
                                            ws_c1.update(cx, |this, cx| {
                                                this.busy_task = Some("sf org list".to_string());
                                                spawn_sf_org_list(this.tx.clone());
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .flex_wrap()
                                .children(orgs.into_iter().map(move |org| {
                                    let name = org.display_name().to_string();
                                    let active = name == sel_org;
                                    let ws_pick = ws_c2.clone();
                                    Button::new(SharedString::from(format!("pick-org-{name}")))
                                        .xsmall()
                                        .when(active, |b| b.primary())
                                        .label(name.clone())
                                        .on_click(move |_, _, cx| {
                                            ws_pick.update(cx, |this, cx| {
                                                this.set_selected_org(name.clone(), cx);
                                                cx.notify();
                                            });
                                        })
                                })),
                        )
                        .child(
                            Checkbox::new("set-guard")
                                .label("Enable Deploy Guard (protect Production & locked orgs)")
                                .checked(guard)
                                .on_click(move |v: &bool, _, cx| {
                                    ws_c3.update(cx, |this, cx| {
                                        this.cli_options.deploy_guard_enabled = *v;
                                        this.persisted.sf_cli_options = Some(this.cli_options.clone());
                                        save_ide_state(&this.persisted);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Checkbox::new("set-conflicts")
                                .label("Check for Conflicts (uncheck for --ignore-conflicts)")
                                .checked(conflicts)
                                .on_click(move |v: &bool, _, cx| {
                                    ws_c4.update(cx, |this, cx| {
                                        this.cli_options.check_conflicts = *v;
                                        this.persisted.sf_cli_options = Some(this.cli_options.clone());
                                        save_ide_state(&this.persisted);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Checkbox::new("set-warn")
                                .label("Ignore Warnings (--ignore-warnings)")
                                .checked(ignore_warn)
                                .on_click(move |v: &bool, _, cx| {
                                    ws_c5.update(cx, |this, cx| {
                                        this.cli_options.ignore_warnings = *v;
                                        this.persisted.sf_cli_options = Some(this.cli_options.clone());
                                        save_ide_state(&this.persisted);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Checkbox::new("set-err")
                                .label("Ignore Errors (--ignore-errors)")
                                .checked(ignore_err)
                                .on_click(move |v: &bool, _, cx| {
                                    ws_c6.update(cx, |this, cx| {
                                        this.cli_options.ignore_errors = *v;
                                        this.persisted.sf_cli_options = Some(this.cli_options.clone());
                                        save_ide_state(&this.persisted);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(Label::new(format!("Async Deploy: {async_mode}")).text_xs().text_color(cx.theme().muted_foreground)),
                )
                .width(px(580.0))
                .close_button(true)
        });
    }
}

impl Render for BilleWorkspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let ws_name = self
            .workspace_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_string();
        let org_label = if self.selected_org.is_empty() {
            "Select Org".to_string()
        } else {
            self.selected_org.clone()
        };
        let guarded = self.is_deploy_guarded();
        let guard_txt = if !self.cli_options.deploy_guard_enabled {
            "Guard Off"
        } else if guarded {
            "Prod Locked"
        } else {
            "Guard Safe"
        };
        let guard_col = if !self.cli_options.deploy_guard_enabled {
            warning_col()
        } else if guarded {
            danger_col()
        } else {
            success_col()
        };
        let branch = if self.git.branch.is_empty() {
            "no-git".to_string()
        } else {
            self.git.branch.clone()
        };

        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let mods = ev.keystroke.modifiers;
                if mods.control && !mods.alt && !mods.shift {
                    match ev.keystroke.key.as_str() {
                        "s" => {
                            if let Some(path) = this.active_editor_path.clone() {
                                if let Some(ed) = this.open_editors.get(&path).cloned() {
                                    let res = ed.update(cx, |panel, cx| panel.save(cx));
                                    this.status_note = match res {
                                        Ok(()) => "Saved".to_string(),
                                        Err(err) => format!("Save failed: {err}"),
                                    };
                                    cx.notify();
                                }
                            }
                        }
                        "b" => {
                            this.dock_area.update(cx, |area, cx| {
                                area.toggle_dock(DockPlacement::Left, window, cx);
                            });
                        }
                        "j" => {
                            this.dock_area.update(cx, |area, cx| {
                                area.toggle_dock(DockPlacement::Bottom, window, cx);
                            });
                        }
                        _ => {}
                    }
                }
            }))
            .child(
                TitleBar::new().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(img(self.logo.clone()).size(px(22.0)).rounded_sm())
                                .child(
                                    Button::new("open-ws")
                                        .xsmall()
                                        .ghost()
                                        .label(ws_name)
                                        .on_click(cx.listener(|this, _, _, _| {
                                            spawn_pick_workspace_folder(this.tx.clone(), this.workspace_root.clone());
                                        })),
                                )
                                .child(
                                    Label::new(format!("⎇ {branch}"))
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Button::new("top-org-btn")
                                        .xsmall()
                                        .label(format!("{org_label} · {guard_txt}"))
                                        .text_color(guard_col)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_settings_dialog(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("top-validate")
                                        .xsmall()
                                        .label("Validate")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_sf_deploy(true, cx);
                                        })),
                                )
                                .child(
                                    Button::new("top-deploy")
                                        .xsmall()
                                        .primary()
                                        .label("Deploy")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_sf_deploy(false, cx);
                                        })),
                                )
                                .child(
                                    Button::new("top-retrieve")
                                        .xsmall()
                                        .label("Retrieve")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_sf_retrieve(cx);
                                        })),
                                )
                                .child(
                                    Button::new("top-settings")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Settings)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_settings_dialog(window, cx);
                                        })),
                                ),
                        ),
                ),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .w(px(44.0))
                            .h_full()
                            .flex_shrink_0()
                            .py_2()
                            .justify_between()
                            .items_center()
                            .bg(theme.title_bar)
                            .border_r_1()
                            .border_color(theme.border)
                            .child(
                                v_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Button::new("ab-explorer")
                                            .ghost()
                                            .icon(IconName::Folder)
                                            .tooltip("Explorer")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.explorer.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Left, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-git")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::GitBranch)
                                            .tooltip("Source Control")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.source_control.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Left, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-sf")
                                            .ghost()
                                            .icon(IconName::Globe)
                                            .tooltip("SF DevTools")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.sf_devtools.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-cockpit")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::GitCommitHorizontal)
                                            .tooltip("Git Cockpit")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.git_cockpit.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                });
                                            })),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Button::new("ab-term")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::SquareTerminal)
                                            .tooltip("PTY Terminal")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.terminal.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Bottom, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-problems")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::TriangleAlert)
                                            .tooltip("Problems")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.problems.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Bottom, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-tests")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::FlaskConical)
                                            .tooltip("Test Suite")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.test_suite.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Bottom, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-agent")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::Sparkles)
                                            .tooltip("Agent Chat")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.agent_chat.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Right, None, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-settings")
                                            .ghost()
                                            .icon(IconName::Settings)
                                            .tooltip("Settings")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.open_settings_dialog(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .child(div().flex_1().h_full().min_h_0().min_w_0().child(self.dock_area.clone())),
            )
            .child(
                StatusBar::new()
                    .left(
                        Button::new("toggle-left")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelLeft)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dock_area.update(cx, |area, cx| {
                                    area.toggle_dock(DockPlacement::Left, window, cx);
                                });
                            })),
                    )
                    .left(
                        Button::new("toggle-bottom")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelBottom)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dock_area.update(cx, |area, cx| {
                                    area.toggle_dock(DockPlacement::Bottom, window, cx);
                                });
                            })),
                    )
                    .left(Label::new(format!("SF: {org_label}  ·  {}", self.status_note)).text_xs())
                    .right(
                        Button::new("toggle-right")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelRight)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dock_area.update(cx, |area, cx| {
                                    area.toggle_dock(DockPlacement::Right, window, cx);
                                });
                            })),
                    ),
            )
    }
}
