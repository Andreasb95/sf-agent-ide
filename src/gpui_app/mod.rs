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
    input::{Input, InputState},
    label::Label,
    status_bar::StatusBar,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::command_center::{
    ConfigSandboxPanel, EvalsPanel, EventLevel, EventStreamPanel, FactoryPanel, HarnessCommand,
    HarnessEvent, HarnessStore, HumanGateStudioPanel, QuarantineInspectorPanel,
    SelfHealingQueuePanel, SidecarConfig, SidecarManager, StoreUiAction, SwarmCommandPanel,
    harness_updater::{
        HarnessInstallKind, HarnessUpdateStatus, apply_harness_update_blocking,
        check_for_updates_blocking, default_install_dir, detect_harness_installation,
        install_harness_blocking,
    },
    mock_harness_sequence, render_mission_control_hud,
};
use crate::agent::client::{AiProvider, LlmConfig};
use crate::harness_bridge::{
    BridgeEvent, IdePersistedState, load_ide_state, save_ide_state,
    spawn_pick_workspace_folder, spawn_sf_deploy, spawn_sf_org_list, spawn_sf_org_list_silent,
    spawn_sf_retrieve, validate_sf_file_target,
};
use crate::sf_devtools::{SfCliDeployOptions, SfOrgEntry, is_production_org};
use crate::workspace::{GitSummary, SfFileKind, WorkspaceFile, load_git_summary, scan_workspace_files};

use crate::addons::{
    ADDON_JIRA_CLI, AddonsPanel, JiraStoriesPanel, SETTING_FACTORY_BRIDGE,
};
use devtools_panels::{GitCockpitPanel, SfDevToolsPanel, SourceControlPanel};
use theme::{apply_billes_dark_theme, danger_col, success_col, warning_col};
use workspace_panels::{
    AgentChatPanel, EditorPanel, ExplorerPanel, ProblemsPanel, TerminalPanel, TestSuitePanel,
};

pub fn run(workspace_root: PathBuf) {
    run_with_startup_options(workspace_root, false, false, false);
}

pub fn run_with_options(workspace_root: PathBuf, demo_factory: bool) {
    run_with_startup_options(workspace_root, demo_factory, false, false);
}

pub fn run_with_startup_options(
    workspace_root: PathBuf,
    demo_factory: bool,
    open_addons: bool,
    open_jira: bool,
) {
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
            cx.new(|cx| BilleWorkspace::new(workspace_root, demo_factory, open_addons, open_jira, window, cx))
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
    harness_store: Entity<HarnessStore>,
    sidecar: Option<SidecarManager>,
    _sidecar_pump: Option<Task<()>>,
    swarm_command: Entity<SwarmCommandPanel>,
    human_gate: Entity<HumanGateStudioPanel>,
    quarantine_inspector: Entity<QuarantineInspectorPanel>,
    evals_panel: Entity<EvalsPanel>,
    factory_panel: Entity<FactoryPanel>,
    config_panel: Entity<ConfigSandboxPanel>,
    self_healing_queue: Entity<SelfHealingQueuePanel>,
    #[allow(dead_code)]
    event_stream: Entity<EventStreamPanel>,
    sf_devtools: Entity<SfDevToolsPanel>,
    #[allow(dead_code)]
    git_cockpit: Entity<GitCockpitPanel>,
    addons_panel: Entity<AddonsPanel>,
    jira_stories_panel: Entity<JiraStoriesPanel>,
    open_editors: HashMap<PathBuf, WeakEntity<EditorPanel>>,
    active_editor_path: Option<PathBuf>,
    logo: std::sync::Arc<gpui_kit::Image>,
    _bridge_pump: Task<()>,
}

impl BilleWorkspace {
    pub fn new(
        workspace_root: PathBuf,
        demo_factory: bool,
        open_addons: bool,
        open_jira: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
                llm_config.clone(),
                tx.clone(),
                window,
                cx,
            )
        });
        let harness_store = cx.new(|_| HarnessStore::new(None));
        cx.observe(&harness_store, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&harness_store, window, |this, _, ev: &HarnessEvent, window, cx| {
            if matches!(ev, HarnessEvent::HumanGateRequired { .. }) {
                let p = this.human_gate.clone();
                this.dock_area.update(cx, |area, cx| {
                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                });
            }
        })
        .detach();
        cx.subscribe_in(&harness_store, window, |this, _, ev: &StoreUiAction, window, cx| {
            match ev {
                StoreUiAction::CheckHarnessUpdates => this.check_harness_updates(cx),
                StoreUiAction::ApplyHarnessUpdate => this.apply_harness_update(cx),
                StoreUiAction::RestartSidecar => this.restart_sidecar(cx),
                StoreUiAction::OpenConfigPanel => {
                    let p = this.config_panel.clone();
                    this.dock_area.update(cx, |area, cx| {
                        area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                    });
                }
            }
        })
        .detach();
        harness_store.update(cx, |s, cx| {
            s.init_updater(&workspace_root, cx);
        });
        let swarm_command = cx.new(|cx| SwarmCommandPanel::new(harness_store.clone(), cx));
        let human_gate = cx.new(|cx| HumanGateStudioPanel::new(harness_store.clone(), window, cx));
        let quarantine_inspector =
            cx.new(|cx| QuarantineInspectorPanel::new(harness_store.clone(), window, cx));
        let initial_git = load_git_summary(&workspace_root);
        let routing_summary = crate::harness_bridge::load_routing_config(&workspace_root);
        harness_store.update(cx, |s, _| {
            s.state.routing_summary = routing_summary;
            if !selected_org.is_empty() {
                s.state.config.dev_org = Some(selected_org.clone());
            }
            if !initial_git.branch.is_empty() {
                s.state.config.base_branch = Some(initial_git.branch.clone());
            }
        });
        let evals_panel = cx.new(|cx| EvalsPanel::new(harness_store.clone(), cx));
        let factory_panel = cx.new(|cx| {
            FactoryPanel::new(
                harness_store.clone(),
                selected_org.clone(),
                initial_git.branch.clone(),
                window,
                cx,
            )
        });
        let config_panel = cx.new(|cx| ConfigSandboxPanel::new(harness_store.clone(), window, cx));
        let self_healing_queue =
            cx.new(|cx| SelfHealingQueuePanel::new(harness_store.clone(), cx));
        let event_stream = cx.new(|cx| EventStreamPanel::new(harness_store.clone(), window, cx));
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

        let weak_addons_toggle = cx.weak_entity();
        let weak_addons_open_jira = cx.weak_entity();
        let weak_addons_open_secrets = cx.weak_entity();
        let weak_addons_open_policy = cx.weak_entity();
        let weak_addons_trust = cx.weak_entity();
        let addons_panel = cx.new(|cx| {
            AddonsPanel::new(
                workspace_root.clone(),
                persisted.enabled_addons.clone(),
                move |id, enabled, _window, cx| {
                    let id = id.to_string();
                    let _ = weak_addons_toggle.update(cx, |ws, cx| {
                        ws.persisted.enabled_addons.insert(id.clone(), enabled);
                        if id == SETTING_FACTORY_BRIDGE {
                            ws.jira_stories_panel.update(cx, |jp, cx| {
                                jp.factory_bridge_enabled = enabled;
                                cx.notify();
                            });
                        }
                        save_ide_state(&ws.persisted);
                        ws.status_note = format!(
                            "Add-on '{}' {}",
                            id,
                            if enabled { "enabled" } else { "disabled" }
                        );
                        cx.notify();
                    });
                },
                move |id, window, cx| {
                    if id == ADDON_JIRA_CLI {
                        let _ = weak_addons_open_jira.update(cx, |ws, cx| {
                            let p = ws.jira_stories_panel.clone();
                            ws.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(
                                    panel_handle(p),
                                    DockPlacement::Center,
                                    None,
                                    window,
                                    cx,
                                );
                            });
                        });
                    }
                },
                move |window, cx| {
                    let _ = weak_addons_open_secrets.update(cx, |ws, cx| {
                        match crate::secrets::ensure_workspace_secrets_config(&ws.workspace_root) {
                            Ok(abs_path) => {
                                let wf = WorkspaceFile {
                                    name: "secrets.json".to_string(),
                                    rel_path: ".billes-ide/secrets.json".to_string(),
                                    abs_path,
                                    kind: SfFileKind::ConfigJson,
                                };
                                ws.open_file(wf, window, cx);
                                ws.status_note =
                                    "Opened .billes-ide/secrets.json for 1Password secret configuration"
                                        .to_string();
                                cx.notify();
                            }
                            Err(err) => {
                                ws.status_note = format!("Failed to open secrets.json: {err}");
                                cx.notify();
                            }
                        }
                    });
                },
                move |window, cx| {
                    let _ = weak_addons_open_policy.update(cx, |ws, cx| {
                        match crate::security::ensure_user_policy_file() {
                            Ok(abs_path) => {
                                let wf = WorkspaceFile {
                                    name: "policy.json".to_string(),
                                    rel_path: "~/.billes-ide/policy.json".to_string(),
                                    abs_path,
                                    kind: SfFileKind::ConfigJson,
                                };
                                ws.open_file(wf, window, cx);
                                ws.status_note =
                                    "Opened ~/.billes-ide/policy.json for Enterprise Security Policy"
                                        .to_string();
                                cx.notify();
                            }
                            Err(err) => {
                                ws.status_note = format!("Failed to open policy.json: {err}");
                                cx.notify();
                            }
                        }
                    });
                },
                move |trusted, _window, cx| {
                    let _ = weak_addons_trust.update(cx, |ws, cx| {
                        let ws_str = ws.workspace_root.to_string_lossy().to_string();
                        if trusted {
                            if !crate::security::is_workspace_trusted_in_list(
                                &ws.workspace_root,
                                &ws.persisted.trusted_workspaces,
                            ) {
                                ws.persisted.trusted_workspaces.push(ws_str.clone());
                            }
                        } else {
                            let target = ws.workspace_root.clone();
                            ws.persisted.trusted_workspaces.retain(|entry| {
                                !crate::security::is_workspace_trusted_in_list(
                                    &target,
                                    std::slice::from_ref(entry),
                                )
                            });
                        }
                        save_ide_state(&ws.persisted);
                        let policy = crate::security::load_enterprise_policy();
                        crate::security::record_audit_event_if_enabled(
                            policy.audit_logging,
                            "workspace_trust",
                            &ws_str,
                            if trusted { "trusted" } else { "revoked" },
                            "updated via AddonsPanel",
                        );
                        ws.status_note = if trusted {
                            "Workspace marked as trusted for secrets & add-ons".to_string()
                        } else {
                            "Workspace trust revoked — workspace secrets & add-ons blocked"
                                .to_string()
                        };
                        cx.notify();
                    });
                },
                window,
                cx,
            )
        });

        let weak_jira_open_spec = cx.weak_entity();
        let weak_jira_spec_run = cx.weak_entity();
        let weak_jira_prefs = cx.weak_entity();
        let factory_bridge_enabled = persisted
            .enabled_addons
            .get(SETTING_FACTORY_BRIDGE)
            .copied()
            .unwrap_or(false);
        let jira_stories_panel = cx.new(|cx| {
            JiraStoriesPanel::new(
                workspace_root.clone(),
                llm_config.clone(),
                factory_bridge_enabled,
                persisted.jira_project_key.clone(),
                persisted.jira_jql_filter.clone(),
                move |wf, window, cx| {
                    let _ = weak_jira_open_spec.update(cx, |ws, cx| {
                        ws.open_file(wf, window, cx);
                    });
                },
                move |req, cx| {
                    let _ = weak_jira_spec_run.update(cx, |ws, cx| {
                        ws.start_spec_run(req, cx);
                    });
                },
                move |proj, jql, cx| {
                    let _ = weak_jira_prefs.update(cx, |ws, _| {
                        ws.persisted.jira_project_key = proj;
                        ws.persisted.jira_jql_filter = jql;
                        save_ide_state(&ws.persisted);
                    });
                },
                window,
                cx,
            )
        });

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
            open_editors.insert(wf.abs_path.clone(), ed.downgrade());
            center_tabs = center_tabs.panel_view(panel_handle(ed), cx);
        }

        center_tabs = center_tabs
            .panel_view(panel_handle(human_gate.clone()), cx)
            .panel_view(panel_handle(quarantine_inspector.clone()), cx)
            .panel_view(panel_handle(evals_panel.clone()), cx)
            .panel_view(panel_handle(factory_panel.clone()), cx)
            .panel_view(panel_handle(config_panel.clone()), cx)
            .panel_view(panel_handle(sf_devtools.clone()), cx)
            .panel_view(panel_handle(git_cockpit.clone()), cx)
            .panel_view(panel_handle(addons_panel.clone()), cx);
        if persisted.enabled_addons.get(ADDON_JIRA_CLI).copied().unwrap_or(false) {
            center_tabs = center_tabs.panel_view(panel_handle(jira_stories_panel.clone()), cx);
        }

        dock_area.update(cx, |area, cx| {
            area.set_center(center_tabs, window, cx);
            area.set_dock(
                DockPlacement::Left,
                DockLayout::tabs()
                    .panel_view(panel_handle(swarm_command.clone()), cx)
                    .panel_view(panel_handle(explorer.clone()), cx)
                    .panel_view(panel_handle(source_control.clone()), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Left, px(270.0), window, cx);

            area.set_dock(
                DockPlacement::Bottom,
                DockLayout::tabs()
                    .panel_view(panel_handle(event_stream.clone()), cx)
                    .panel_view(panel_handle(terminal.clone()), cx)
                    .panel_view(panel_handle(problems.clone()), cx)
                    .panel_view(panel_handle(test_suite.clone()), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Bottom, px(220.0), window, cx);

            area.set_dock(
                DockPlacement::Right,
                DockLayout::tabs()
                    .panel_view(panel_handle(agent_chat.clone()), cx)
                    .panel_view(panel_handle(self_healing_queue.clone()), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Right, px(360.0), window, cx);
        });

        spawn_sf_org_list_silent(tx.clone());
        source_control.update(cx, |sc, _| {
            sc.git = initial_git.clone();
        });

        if open_addons {
            let p = addons_panel.clone();
            let da = dock_area.clone();
            cx.defer_in(window, move |_, window, cx| {
                da.update(cx, |area, cx| {
                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                });
            });
        } else if open_jira {
            jira_stories_panel.update(cx, |jp, cx| {
                jp.load_demo_stories(window, cx);
            });
            let p = jira_stories_panel.clone();
            let da = dock_area.clone();
            cx.defer_in(window, move |_, window, cx| {
                da.update(cx, |area, cx| {
                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                });
            });
        }

        if demo_factory {
            harness_store.update(cx, |s, cx| {
                for ev in mock_harness_sequence() {
                    s.apply_event(ev, cx);
                }
            });
            let p = factory_panel.clone();
            let da = dock_area.clone();
            cx.defer_in(window, move |_, window, cx| {
                da.update(cx, |area, cx| {
                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                });
            });
        } else if harness_store.read(cx).state.updater.settings.auto_check_on_startup {
            cx.defer_in(window, move |this, _, cx| {
                this.check_harness_updates(cx);
            });
        }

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
            harness_store,
            sidecar: None,
            _sidecar_pump: None,
            swarm_command,
            human_gate,
            quarantine_inspector,
            evals_panel,
            factory_panel,
            config_panel,
            self_healing_queue,
            event_stream,
            sf_devtools,
            git_cockpit,
            addons_panel,
            jira_stories_panel,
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
                self.refresh_git_async(window, cx);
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
                let updated_cache = std::sync::Arc::new(self.sf_devtools.read(cx).schema_cache.clone());
                let _ = updated_cache.save_default();
                self.open_editors.retain(|_, w| w.upgrade().is_some());
                for weak_ed in self.open_editors.values() {
                    if let Some(ed) = weak_ed.upgrade() {
                        ed.update(cx, |panel, cx| {
                            panel.schema_cache = std::sync::Arc::clone(&updated_cache);
                            cx.notify();
                        });
                    }
                }
            }
            BridgeEvent::WorkspacePicked(path) => {
                self.busy_task = None;
                if path.exists() {
                    self.switch_workspace(path, window, cx);
                }
            }
            BridgeEvent::FilesChanged => {
                self.refresh_files_and_git_async(window, cx);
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
                self.refresh_git_async(window, cx);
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

    fn refresh_git_async(&self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.workspace_root.clone();
        cx.spawn_in(window, async move |weak_this, window| {
            let git = window
                .background_executor()
                .spawn(async move { load_git_summary(&root) })
                .await;
            let _ = weak_this.update(window, |this, cx| {
                this.git = git.clone();
                this.source_control.update(cx, |sc, cx| {
                    sc.git = git;
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_files_and_git_async(&self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.workspace_root.clone();
        cx.spawn_in(window, async move |weak_this, window| {
            let (files, git) = window
                .background_executor()
                .spawn(async move {
                    let files = scan_workspace_files(&root, 1200);
                    let git = load_git_summary(&root);
                    (files, git)
                })
                .await;
            let _ = weak_this.update(window, |this, cx| {
                this.files = files.clone();
                this.explorer.update(cx, |exp, cx| {
                    exp.set_files(files, cx);
                });
                this.git = git.clone();
                this.source_control.update(cx, |sc, cx| {
                    sc.git = git;
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn open_file(&mut self, wf: WorkspaceFile, window: &mut Window, cx: &mut Context<Self>) {
        self.active_editor_path = Some(wf.abs_path.clone());
        self.open_editors.retain(|_, w| w.upgrade().is_some());
        if let Some(existing) = self.open_editors.get(&wf.abs_path).and_then(|w| w.upgrade()) {
            self.dock_area.update(cx, |area, cx| {
                area.add_panel_view(panel_handle(existing), DockPlacement::Center, None, window, cx);
            });
            return;
        }
        let cache = std::sync::Arc::new(self.sf_devtools.read(cx).schema_cache.clone());
        let ed = cx.new(|cx| EditorPanel::new(&self.workspace_root, wf.clone(), window, cx));
        ed.update(cx, |panel, _| {
            panel.schema_cache = cache;
        });
        let diags = ed.read(cx).diagnostics.clone();
        self.problems.update(cx, |p, cx| {
            p.items = diags;
            cx.notify();
        });
        self.open_editors.insert(wf.abs_path, ed.downgrade());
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

    fn restart_sidecar(&mut self, cx: &mut Context<Self>) {
        self._sidecar_pump = None;
        self.sidecar = None;

        let config = SidecarConfig::discover(self.workspace_root.clone());
        let mut async_cx = cx.to_async();
        match SidecarManager::spawn(config, &mut async_cx) {
            Ok(mgr) => {
                let cmd_tx = mgr.command_sender();
                self.harness_store.update(cx, |s, _| {
                    s.set_command_sender(cmd_tx);
                });
                let pump = mgr.start_store_pump(self.harness_store.clone(), &mut async_cx);
                self._sidecar_pump = Some(pump);
                self.sidecar = Some(mgr);
                self.status_note = "Sidecar RPC connected".to_string();
            }
            Err(err) => {
                self.harness_store.update(cx, |s, cx| {
                    s.apply_event(
                        HarnessEvent::SidecarStatus {
                            connected: false,
                            message: err.clone(),
                        },
                        cx,
                    );
                });
                self.status_note = format!("Sidecar error: {err}");
            }
        }
        cx.notify();
    }

    fn check_harness_updates(&mut self, cx: &mut Context<Self>) {
        let (workspace_root, custom_path, channel) = {
            let u = &self.harness_store.read(cx).state.updater;
            if matches!(
                u.status,
                HarnessUpdateStatus::Checking | HarnessUpdateStatus::Updating { .. }
            ) {
                return;
            }
            (
                self.workspace_root.clone(),
                u.settings.custom_harness_path.clone(),
                u.settings.channel,
            )
        };

        self.harness_store.update(cx, |s, cx| {
            s.update_updater(
                |u| {
                    u.status = HarnessUpdateStatus::Checking;
                    u.push_log("Søger efter nye Bille Agent Harness releases...");
                },
                cx,
            );
        });

        let store = self.harness_store.clone();
        cx.spawn(async move |_, cx| {
            let result = cx
                .background_spawn(async move {
                    let detected =
                        detect_harness_installation(&workspace_root, custom_path.as_deref());
                    let check = check_for_updates_blocking(&detected, channel);
                    (detected, check)
                })
                .await;

            store.update(cx, |s, cx| {
                let (detected, check) = result;
                s.update_updater(
                    |u| {
                        u.install_kind = detected.install_kind;
                        u.install_path_display = detected.install_path_display;
                        u.current_version = detected.current_version.clone();
                        u.git_branch = detected.git_branch;
                        u.git_dirty = detected.git_dirty;

                        match check {
                            Ok((release_opt, has_update)) => {
                                u.latest_release = release_opt.clone();
                                let cur = detected
                                    .current_version
                                    .unwrap_or_else(|| "0.0.0".to_string());
                                if let Some(rel) = release_opt {
                                    if has_update {
                                        u.push_log(format!(
                                            "Ny release fundet: v{} (nuværende: v{cur})",
                                            rel.version
                                        ));
                                        u.status = HarnessUpdateStatus::UpdateAvailable {
                                            current: cur,
                                            latest: rel.version,
                                            notes: rel.body,
                                            url: rel.html_url,
                                        };
                                    } else {
                                        u.push_log(format!("Up to date (v{cur})"));
                                        u.status = HarnessUpdateStatus::UpToDate {
                                            current: cur,
                                            latest: rel.version,
                                        };
                                    }
                                } else {
                                    u.status = HarnessUpdateStatus::UpToDate {
                                        current: cur.clone(),
                                        latest: cur,
                                    };
                                }
                            }
                            Err(err) => {
                                u.push_log(format!("Fejl ved update-check: {err}"));
                                u.status = HarnessUpdateStatus::Error(err);
                            }
                        }
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    fn apply_harness_update(&mut self, cx: &mut Context<Self>) {
        let (workspace_root, custom_path, channel, target_tag) = {
            let u = &self.harness_store.read(cx).state.updater;
            if matches!(
                u.status,
                HarnessUpdateStatus::Checking | HarnessUpdateStatus::Updating { .. }
            ) {
                return;
            }
            (
                self.workspace_root.clone(),
                u.settings.custom_harness_path.clone(),
                u.settings.channel,
                u.latest_release.as_ref().map(|r| r.tag.clone()),
            )
        };

        // Stop active sidecar cleanly before checkout/build so dist/cli.js is not file-locked.
        self._sidecar_pump = None;
        self.sidecar = None;

        self.harness_store.update(cx, |s, cx| {
            s.update_updater(
                |u| {
                    u.status = HarnessUpdateStatus::Updating {
                        step: "Henter og bygger release...".to_string(),
                    };
                    u.push_log("Stopper sidecar og starter harness-opdatering...");
                },
                cx,
            );
            s.apply_event(
                HarnessEvent::SidecarStatus {
                    connected: false,
                    message: "Sidecar paused during harness update".to_string(),
                },
                cx,
            );
        });

        let store = self.harness_store.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let detected =
                        detect_harness_installation(&workspace_root, custom_path.as_deref());
                    let res = if detected.install_kind == HarnessInstallKind::NotFound {
                        let target_dir =
                            default_install_dir(&workspace_root, custom_path.as_deref());
                        install_harness_blocking(&target_dir, channel, target_tag.as_deref())
                    } else {
                        apply_harness_update_blocking(
                            &detected.install_kind,
                            channel,
                            target_tag.as_deref(),
                        )
                    };
                    let after =
                        detect_harness_installation(&workspace_root, custom_path.as_deref());
                    (after, res)
                })
                .await;

            store.update(cx, |s, cx| {
                let (after, res) = result;
                s.update_updater(
                    |u| {
                        u.install_kind = after.install_kind;
                        u.install_path_display = after.install_path_display;
                        u.current_version = after.current_version;
                        u.git_branch = after.git_branch;
                        u.git_dirty = after.git_dirty;
                        match &res {
                            Ok((new_ver, logs)) => {
                                for l in logs {
                                    u.push_log(l.clone());
                                }
                                u.status = HarnessUpdateStatus::Updated {
                                    version: new_ver.clone(),
                                };
                            }
                            Err(err) => {
                                u.push_log(format!("Opdatering fejlede: {err}"));
                                u.status = HarnessUpdateStatus::Error(err.clone());
                            }
                        }
                    },
                    cx,
                );
                if let Ok((new_ver, _)) = &res {
                    s.apply_event(
                        HarnessEvent::LogEvent {
                            level: EventLevel::Info,
                            source: "harness-updater".to_string(),
                            message: format!("Bille Agent Harness opdateret til v{new_ver}"),
                            timestamp: String::new(),
                        },
                        cx,
                    );
                }
            });

            let _ = this.update(cx, |ws, cx| {
                ws.restart_sidecar(cx);
            });
        })
        .detach();
    }

    fn start_spec_run(&mut self, feature_request: String, cx: &mut Context<Self>) {
        let trimmed = feature_request.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        if self.sidecar.is_none() {
            self.restart_sidecar(cx);
        }
        let cfg = self.harness_store.read(cx).state.config.clone();
        let cmd = HarnessCommand::StartSpecRun {
            feature_request: trimmed.clone(),
            flow_mode: Some("SDD".to_string()),
            workspace_root: Some(self.workspace_root.to_string_lossy().to_string()),
            config: cfg,
        };
        match self.harness_store.read(cx).send_command(cmd) {
            Ok(()) => {
                self.status_note = format!("Started Spec Run: {trimmed}");
            }
            Err(err) => {
                self.harness_store.update(cx, |s, cx| {
                    s.apply_event(
                        HarnessEvent::LogEvent {
                            level: EventLevel::Error,
                            source: "command-center".to_string(),
                            message: err.clone(),
                            timestamp: String::new(),
                        },
                        cx,
                    );
                });
                self.status_note = err;
            }
        }
        cx.notify();
    }

    fn export_event_log(&mut self, cx: &mut Context<Self>) {
        let dir = self.workspace_root.join(".harness");
        let _ = std::fs::create_dir_all(&dir);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let path = dir.join(format!("event-log-{ts}.ndjson"));
        let lines: Vec<String> = self
            .harness_store
            .read(cx)
            .state
            .event_log
            .iter()
            .filter_map(|rec| serde_json::to_string(&rec.event).ok())
            .collect();
        match std::fs::write(&path, lines.join("\n")) {
            Ok(()) => {
                self.status_note = format!("Exported event log to {}", path.display());
            }
            Err(err) => {
                self.status_note = format!("Export failed: {err}");
            }
        }
        cx.notify();
    }

    fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let spec_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Feature request for StartSpecRun (e.g. Add AccountService)...")
        });
        window.open_dialog(cx, move |dialog, window, cx| {
            let Some(ws) = weak.upgrade() else {
                return dialog;
            };
            let ws_start = ws.clone();
            let ws_restart = ws.clone();
            let ws_check_upd = ws.clone();
            let ws_apply_upd = ws.clone();
            let ws_export = ws.clone();
            let ws_abort = ws.clone();
            let ws_p1 = ws.clone();
            let ws_p2 = ws.clone();
            let ws_p3 = ws.clone();
            let ws_p4 = ws.clone();
            let ws_p5 = ws.clone();
            let ws_p6 = ws.clone();
            let ws_p7 = ws.clone();
            let spec_in = spec_input.clone();

            let _ = window;
            let state = &ws.read(cx).harness_store.read(cx).state;
            let gate_badge = if state.active_gate.is_some() {
                "Human Gate Studio (ACTIVE)"
            } else {
                "Human Gate Studio"
            };
            let q_count = state.unresolved_quarantine_count();
            let q_badge = if q_count > 0 {
                format!("Quarantine Inspector ({q_count} blocked)")
            } else {
                "Quarantine Inspector".to_string()
            };

            dialog
                .title("Command Palette (Ctrl+K)")
                .child(
                    v_flex()
                        .gap_3()
                        .py_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().flex_1().child(Input::new(&spec_input)))
                                .child(
                                    Button::new("cp-start-spec-run")
                                        .small()
                                        .primary()
                                        .label("Start Spec Run")
                                        .on_click(move |_, window, cx| {
                                            let req = spec_in.read(cx).value().to_string();
                                            ws_start.update(cx, |this, cx| {
                                                this.start_spec_run(req, cx);
                                            });
                                            window.close_dialog(cx);
                                        }),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_1p5()
                                .child(
                                    Label::new("Navigation & Operations")
                                        .text_xs()
                                        .font_semibold(),
                                )
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            Button::new("cp-jump-swarm")
                                                .small()
                                                .ghost()
                                                .label("Swarm (Alt+1)")
                                                .on_click(move |_, window, cx| {
                                                    ws_p1.update(cx, |this, cx| {
                                                        let p = this.swarm_command.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Left, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-jump-gate")
                                                .small()
                                                .ghost()
                                                .label(format!("{gate_badge} (Alt+2)"))
                                                .on_click(move |_, window, cx| {
                                                    ws_p2.update(cx, |this, cx| {
                                                        let p = this.human_gate.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-jump-quarantine")
                                                .small()
                                                .ghost()
                                                .label(format!("{q_badge} (Alt+3)"))
                                                .on_click(move |_, window, cx| {
                                                    ws_p3.update(cx, |this, cx| {
                                                        let p = this.quarantine_inspector.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-jump-healing")
                                                .small()
                                                .ghost()
                                                .label("Self-Healing (Alt+4)")
                                                .on_click(move |_, window, cx| {
                                                    ws_p4.update(cx, |this, cx| {
                                                        let p = this.self_healing_queue.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Right, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-jump-evals")
                                                .small()
                                                .ghost()
                                                .label("Evals (Alt+5)")
                                                .on_click(move |_, window, cx| {
                                                    ws_p5.update(cx, |this, cx| {
                                                        let p = this.evals_panel.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-jump-factory")
                                                .small()
                                                .ghost()
                                                .label("Software Factory (Alt+6)")
                                                .on_click(move |_, window, cx| {
                                                    ws_p6.update(cx, |this, cx| {
                                                        let p = this.factory_panel.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-jump-config")
                                                .small()
                                                .ghost()
                                                .label("Config & Sandbox (Alt+7)")
                                                .on_click(move |_, window, cx| {
                                                    ws_p7.update(cx, |this, cx| {
                                                        let p = this.config_panel.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                        });
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            Button::new("cp-restart-sidecar")
                                                .small()
                                                .label("Restart Sidecar (--mode=rpc)")
                                                .on_click(move |_, window, cx| {
                                                    ws_restart.update(cx, |this, cx| {
                                                        this.restart_sidecar(cx);
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-check-harness-upd")
                                                .small()
                                                .label("Check for Harness Updates")
                                                .on_click(move |_, window, cx| {
                                                    ws_check_upd.update(cx, |this, cx| {
                                                        this.check_harness_updates(cx);
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-apply-harness-upd")
                                                .small()
                                                .label(
                                                    if state.updater.install_kind == HarnessInstallKind::NotFound {
                                                        "Install Bille Agent Harness"
                                                    } else {
                                                        "Update Bille Agent Harness"
                                                    },
                                                )
                                                .on_click(move |_, window, cx| {
                                                    ws_apply_upd.update(cx, |this, cx| {
                                                        this.apply_harness_update(cx);
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-export-log")
                                                .small()
                                                .label("Export Event Log (NDJSON)")
                                                .on_click(move |_, window, cx| {
                                                    ws_export.update(cx, |this, cx| {
                                                        this.export_event_log(cx);
                                                    });
                                                    window.close_dialog(cx);
                                                }),
                                        )
                                        .child(
                                            Button::new("cp-abort-all")
                                                .small()
                                                .danger()
                                                .label("Abort All")
                                                .on_click(move |_, window, cx| {
                                                    let _ = ws_abort
                                                        .read(cx)
                                                        .harness_store
                                                        .read(cx)
                                                        .send_command(HarnessCommand::AbortAll);
                                                    window.close_dialog(cx);
                                                }),
                                        ),
                                ),
                        ),
                )
        });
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
                if mods.control && mods.shift && !mods.alt {
                    match ev.keystroke.key.as_str() {
                        "enter" => {
                            let _ = this.human_gate.read(cx).approve_current_gate(cx);
                            return;
                        }
                        "backspace" => {
                            let _ = this
                                .harness_store
                                .read(cx)
                                .send_command(HarnessCommand::AbortAll);
                            return;
                        }
                        _ => {}
                    }
                } else if mods.alt && !mods.control && !mods.shift {
                    match ev.keystroke.key.as_str() {
                        "1" => {
                            let p = this.swarm_command.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Left, None, window, cx);
                            });
                            return;
                        }
                        "2" => {
                            let p = this.human_gate.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                            });
                            return;
                        }
                        "3" => {
                            let p = this.quarantine_inspector.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                            });
                            return;
                        }
                        "4" => {
                            let p = this.self_healing_queue.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Right, None, window, cx);
                            });
                            return;
                        }
                        "5" => {
                            let p = this.evals_panel.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                            });
                            return;
                        }
                        "6" => {
                            let p = this.factory_panel.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                            });
                            return;
                        }
                        "7" => {
                            let p = this.config_panel.clone();
                            this.dock_area.update(cx, |area, cx| {
                                area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                            });
                            return;
                        }
                        _ => {}
                    }
                }
                if mods.control && !mods.alt && !mods.shift {
                    match ev.keystroke.key.as_str() {
                        "k" => {
                            this.open_command_palette(window, cx);
                        }
                        "m" => {
                            this.harness_store.update(cx, |s, cx| {
                                for ev in mock_harness_sequence() {
                                    s.apply_event(ev, cx);
                                }
                            });
                        }
                        "s" => {
                            if let Some(path) = this.active_editor_path.clone() {
                                if let Some(ed) = this.open_editors.get(&path).and_then(|w| w.upgrade()) {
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
            .child(render_mission_control_hud(&self.harness_store, cx))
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
                                    )
                                    .child(
                                        Button::new("ab-addons")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::Blocks)
                                            .tooltip("Add-ons & Capabilities")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.addons_panel.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    area.add_panel_view(panel_handle(p), DockPlacement::Center, None, window, cx);
                                                });
                                            })),
                                    )
                                    .when(
                                        self.persisted
                                            .enabled_addons
                                            .get(ADDON_JIRA_CLI)
                                            .copied()
                                            .unwrap_or(false),
                                        |el| {
                                            el.child(
                                                Button::new("ab-jira")
                                                    .ghost()
                                                    .icon(gpui_kit::assets::IconName::Ticket)
                                                    .tooltip("Jira User Stories")
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        let p = this.jira_stories_panel.clone();
                                                        this.dock_area.update(cx, |area, cx| {
                                                            area.add_panel_view(
                                                                panel_handle(p),
                                                                DockPlacement::Center,
                                                                None,
                                                                window,
                                                                cx,
                                                            );
                                                        });
                                                    })),
                                            )
                                        },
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
