pub mod devtools_panels;
pub mod sf_lsp_bridge;
pub mod theme;
pub mod workspace_panels;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use gpui_kit::component::{
    ActiveTheme, Disableable, IconName, Sizable, StyledExt, TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dock::{
        DockArea, DockAreaRenderer, DockContext, DockLayout, DockPlacement, DockSkin,
        DropIndicator, NodeId, PanelState, TabGroupContext, TabGroupRenderer, panel_handle,
    },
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
use theme::{LayoutTier, apply_billes_dark_theme, danger_col, success_col, warning_col};
use workspace_panels::{
    AgentChatPanel, EditorDeployOrg, EditorPanel, EditorRetrieveOrg, EditorRunTestClass,
    EditorRunTestDebug, EditorRunTestMethod, EditorToggleBreakpoint, EditorValidateOrg,
    ExplorerPanel, ProblemsPanel, TerminalPanel, TestSuitePanel,
};

struct BilleDockSkin {
    inner: Rc<DockSkin>,
}

impl DockAreaRenderer for BilleDockSkin {
    fn frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner.frame(window, cx)
    }

    fn split_frame(
        &self,
        node: NodeId,
        axis: Axis,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.inner.split_frame(node, axis, window, cx)
    }

    fn center_frame(&self, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner.center_frame(window, cx)
    }

    fn render_split_handle(
        &self,
        handle: &gpui_kit::base::ResizeHandleContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.inner.render_split_handle(handle, window, cx)
    }

    fn closed_dock_extent(&self, placement: DockPlacement) -> Pixels {
        self.inner.closed_dock_extent(placement)
    }

    fn render_dock(
        &self,
        dock: &DockContext,
        content: AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.inner.render_dock(dock, content, window, cx)
    }

    fn build_placeholder(
        &self,
        state: &PanelState,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<std::sync::Arc<dyn gpui_kit::component::dock::BasePanelView>> {
        self.inner.build_placeholder(state, window, cx)
    }

    fn tab_group_renderer(&self) -> Rc<dyn TabGroupRenderer> {
        Rc::new(BilleTabGroupSkin {
            inner: self.inner.tab_group_renderer(),
        })
    }
}

struct BilleTabGroupSkin {
    inner: Rc<dyn TabGroupRenderer>,
}

impl TabGroupRenderer for BilleTabGroupSkin {
    fn frame(&self, group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        self.inner.frame(group, window, cx)
    }

    fn content_frame(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        self.inner.content_frame(group, window, cx)
    }

    fn render_tab_bar(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // Hide the redundant tab bar in the left sidebar — navigation happens via the Activity Bar.
        let is_left_sidebar = !group.panels().is_empty()
            && group.panels().iter().all(|p| {
                matches!(
                    p.panel_name(cx),
                    "SwarmCommandPanel" | "ExplorerPanel" | "SourceControlPanel"
                )
            });
        if is_left_sidebar {
            return gpui::Empty.into_any_element();
        }
        self.inner.render_tab_bar(group, window, cx)
    }

    fn render_active_panel(
        &self,
        panel: AnyView,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        self.inner.render_active_panel(panel, group, window, cx)
    }

    fn render_drop_indicator(
        &self,
        indicator: DropIndicator,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.inner.render_drop_indicator(indicator, window, cx)
    }

    fn render_empty(
        &self,
        group: &TabGroupContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        self.inner.render_empty(group, window, cx)
    }
}

#[cfg(windows)]
fn set_windows_taskbar_icon() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    const IMAGE_ICON: u32 = 1;
    const LR_LOADFROMFILE: u32 = 0x0010;
    const WM_SETICON: u32 = 0x0080;
    const ICON_SMALL: usize = 0;
    const ICON_BIG: usize = 1;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn LoadImageW(
            hinst: isize,
            name: *const u16,
            ty: u32,
            cx: i32,
            cy: i32,
            fu_load: u32,
        ) -> isize;
        fn SendMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcessId() -> u32;
    }

    static ICO_BYTES: &[u8] = include_bytes!("../../assets/billes-ide.ico");
    let ico_path = std::env::temp_dir().join("billes-ide-taskbar.ico");
    if std::fs::write(&ico_path, ICO_BYTES).is_err() {
        return;
    }
    let wide: Vec<u16> = OsStr::new(&ico_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    struct Icons {
        pid: u32,
        big: isize,
        small: isize,
    }

    unsafe extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> i32 {
        let icons = unsafe { &*(lparam as *const Icons) };
        let mut win_pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut win_pid);
            if win_pid == icons.pid {
                if icons.big != 0 {
                    SendMessageW(hwnd, WM_SETICON, ICON_BIG, icons.big);
                }
                if icons.small != 0 {
                    SendMessageW(hwnd, WM_SETICON, ICON_SMALL, icons.small);
                }
            }
        }
        1
    }

    unsafe {
        let big = LoadImageW(0, wide.as_ptr(), IMAGE_ICON, 48, 48, LR_LOADFROMFILE);
        let small = LoadImageW(0, wide.as_ptr(), IMAGE_ICON, 16, 16, LR_LOADFROMFILE);
        if big != 0 || small != 0 {
            let icons = Icons {
                pid: GetCurrentProcessId(),
                big,
                small,
            };
            EnumWindows(enum_cb, (&icons as *const Icons) as isize);
        }
    }
}

fn focus_or_open_panel(
    area: &mut DockArea,
    panel: std::sync::Arc<dyn gpui_kit::component::dock::BasePanelView>,
    default_placement: DockPlacement,
    window: &mut Window,
    cx: &mut Context<DockArea>,
) {
    let id = panel.panel_id(cx);
    let current_placement = [
        DockPlacement::Left,
        DockPlacement::Bottom,
        DockPlacement::Right,
        DockPlacement::Center,
    ]
    .into_iter()
    .find(|&p| area.layout(p).is_some_and(|tree| tree.find_panel_node(id).is_some()));

    if let Some(current) = current_placement {
        if current != DockPlacement::Center && !area.is_dock_open(current) {
            area.toggle_dock(current, window, cx);
        }
        area.select_panel(id, window, cx);
    } else {
        if default_placement != DockPlacement::Center && !area.is_dock_open(default_placement) {
            area.toggle_dock(default_placement, window, cx);
        }
        area.add_panel_view(panel, default_placement, None, window, cx);
    }
}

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
                ..TitleBar::title_bar_options()
            }),
            ..TitleBar::window_options()
        };

        gpui_kit::open_window(window_options, cx, move |window, cx| {
            let view = cx.new(|cx| {
                BilleWorkspace::new(workspace_root, demo_factory, open_addons, open_jira, window, cx)
            });
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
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
    code_index: std::sync::Arc<crate::code_index::CodeIndex>,
    busy_task: Option<String>,
    status_note: String,
    sf_op_visible: bool,
    sf_op_running: bool,
    sf_op_progress_tick: usize,
    sf_op_title: String,
    sf_op_logs: Vec<String>,
    sf_op_error: Option<String>,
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
    tool_statuses: Vec<crate::tool_installer::ToolStatus>,
    tool_installing: Option<crate::tool_installer::ToolKind>,
    setup_status_message: Option<String>,
    setup_error_message: Option<String>,
    last_layout_tier: Option<LayoutTier>,
    sf_lsp: std::sync::Arc<sf_lsp_bridge::SfLspBridge>,
    _lsp_pump: Task<()>,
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
        let ws_str = workspace_root.to_string_lossy().to_string();
        persisted.last_workspace = Some(ws_str.clone());
        persisted.recent_workspaces.retain(|w| w != &ws_str);
        persisted.recent_workspaces.insert(0, ws_str);
        if persisted.recent_workspaces.len() > 12 {
            persisted.recent_workspaces.truncate(12);
        }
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

        let mut skin_holder: Option<Rc<DockSkin>> = None;
        let dock_area = cx.new(|cx| {
            let skin = DockSkin::new(cx);
            skin_holder = Some(skin.clone());
            DockArea::new("billes-ide-dock", Some(1), window, cx)
                .with_renderer(Rc::new(BilleDockSkin { inner: skin }))
        });
        let skin = skin_holder.expect("DockSkin initialized");
        skin.set_close_button_visible(true, cx);

        let weak_self = cx.weak_entity();
        let weak_proj = cx.weak_entity();
        let explorer = cx.new(|cx| {
            let mut panel = ExplorerPanel::new(
                workspace_root.clone(),
                files.clone(),
                move |wf, window, cx| {
                    let _ = weak_self.update(cx, |ws, cx| {
                        ws.open_file(wf, window, cx);
                    });
                },
                window,
                cx,
            );
            panel.on_open_project = Some(Rc::new(move |window, cx| {
                let _ = weak_proj.update(cx, |ws, cx| {
                    ws.open_project_switcher_dialog(window, cx);
                });
            }));
            panel
        });

        let source_control = cx.new(|cx| {
            SourceControlPanel::new(workspace_root.clone(), tx.clone(), window, cx)
        });
        let terminal = cx.new(|cx| TerminalPanel::new(workspace_root.clone(), window, cx));
        let problems = cx.new(ProblemsPanel::new);
        let weak_ts_run = cx.weak_entity();
        let weak_ts_log = cx.weak_entity();
        let weak_ts_jump = cx.weak_entity();
        let test_suite = cx.new(|cx| {
            let mut ts = TestSuitePanel::new(
                workspace_root.clone(),
                selected_org.clone(),
                tx.clone(),
                &files,
                window,
                cx,
            );
            ts.on_run_target = Some(Rc::new(move |target, with_debug, window, cx| {
                let _ = weak_ts_run.update(cx, |ws, cx| {
                    ws.trigger_run_apex_test_target(target, with_debug, window, cx);
                });
            }));
            ts.on_open_debug_log = Some(Rc::new(move |wf, window, cx| {
                let _ = weak_ts_log.update(cx, |ws, cx| {
                    ws.open_file(wf, window, cx);
                });
            }));
            ts.on_jump_to_location = Some(Rc::new(move |target, line, window, cx| {
                let _ = weak_ts_jump.update(cx, |ws, cx| {
                    ws.open_file_and_jump(target, line, window, cx);
                });
            }));
            ts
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

        let sf_lsp = std::sync::Arc::new(sf_lsp_bridge::SfLspBridge::new(workspace_root.clone()));

        if let Some(wf) = initial_file {
            let ed = cx.new(|cx| {
                EditorPanel::new(
                    &workspace_root,
                    wf.clone(),
                    Some(std::sync::Arc::clone(&sf_lsp)),
                    window,
                    cx,
                )
            });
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
                    .panel_view(panel_handle(source_control.clone()), cx)
                    .panel_view(panel_handle(explorer.clone()), cx),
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
        let lsp_pump = {
            let lsp_ref = std::sync::Arc::clone(&sf_lsp);
            cx.spawn(async move |weak, cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let updates = lsp_ref.poll_diagnostics();
                if updates.is_empty() {
                    continue;
                }
                let ok = weak.update(cx, |ws, cx| {
                    for (norm_uri, diags) in updates {
                        for (path, weak_ed) in &ws.open_editors {
                            let ed_uri = sf_lsp_bridge::SfLspBridge::normalize_uri(
                                &crate::lsp_dap::path_to_file_uri(path),
                            );
                            if ed_uri == norm_uri
                                && let Some(ed) = weak_ed.upgrade()
                            {
                                ed.update(cx, |panel, cx| {
                                    panel.lsp_diagnostics = diags.clone();
                                    panel.refresh_editor_diagnostics(cx);
                                });
                            }
                        }
                    }
                    ws.problems.update(cx, |p, cx| {
                        let mut merged = Vec::new();
                        for weak_ed in ws.open_editors.values() {
                            if let Some(ed) = weak_ed.upgrade() {
                                let rd = ed.read(cx);
                                merged.extend(rd.diagnostics.clone());
                                merged.extend(rd.lsp_diagnostics.clone());
                            }
                        }
                        p.items = merged;
                        cx.notify();
                    });
                });
                if ok.is_err() {
                    break;
                }
            })
        };

        {
            let tx_tools = tx.clone();
            let ws_tools = workspace_root.clone();
            std::thread::spawn(move || {
                let statuses = crate::tool_installer::check_essential_tools(&ws_tools);
                let _ = tx_tools.send(BridgeEvent::ToolsChecked(statuses));
            });
        }

        {
            let tx_idx = tx.clone();
            let ws_idx = workspace_root.clone();
            let files_idx = files.clone();
            std::thread::spawn(move || {
                let idx = crate::code_index::CodeIndex::build_for_workspace(&ws_idx, &files_idx);
                let _ = tx_idx.send(BridgeEvent::CodeIndexReady(idx));
            });
        }

        #[cfg(windows)]
        cx.defer_in(window, |_, _, _| {
            set_windows_taskbar_icon();
        });

        Self {
            workspace_root,
            persisted,
            orgs,
            selected_org,
            cli_options: cli_options.unwrap_or_default(),
            deploy_test_level,
            files,
            git: initial_git,
            code_index: std::sync::Arc::new(crate::code_index::CodeIndex::default()),
            busy_task: None,
            status_note: "Ready".to_string(),
            sf_op_visible: false,
            sf_op_running: false,
            sf_op_progress_tick: 0,
            sf_op_title: String::new(),
            sf_op_logs: Vec::new(),
            sf_op_error: None,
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
            tool_statuses: Vec::new(),
            tool_installing: None,
            setup_status_message: None,
            setup_error_message: None,
            last_layout_tier: None,
            sf_lsp,
            _lsp_pump: lsp_pump,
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
                let updated = weak_this.update_in(window, |this, window, cx| {
                    let has_events = !events.is_empty();
                    for ev in events {
                        this.handle_bridge_event(ev, window, cx);
                    }
                    if this.sf_op_running {
                        this.sf_op_progress_tick = this.sf_op_progress_tick.wrapping_add(1);
                    }
                    if has_events || this.sf_op_running {
                        cx.notify();
                    }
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
                            panel.set_schema_cache(std::sync::Arc::clone(&updated_cache));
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
            BridgeEvent::LogLine(line) => {
                if self.sf_op_running || line.starts_with("[sf]") {
                    self.sf_op_logs.push(line.clone());
                    if self.sf_op_logs.len() > 200 {
                        let excess = self.sf_op_logs.len() - 200;
                        self.sf_op_logs.drain(0..excess);
                    }
                    self.status_note = line;
                }
            }
            BridgeEvent::DeployValidated(msg) => {
                self.sf_op_logs.push(msg.clone());
                self.status_note = msg;
            }
            BridgeEvent::SfError { title, message } => {
                self.sf_op_running = false;
                self.sf_op_error = Some(format!("{title}: {message}"));
                self.sf_op_logs.push(format!("[error] {title}: {message}"));
                self.status_note = format!("{title}: {message}");
            }
            BridgeEvent::CommandFinished => {
                self.busy_task = None;
                if self.sf_op_running {
                    self.sf_op_running = false;
                    if self.sf_op_error.is_none() {
                        self.sf_op_logs.push("Operation finished.".to_string());
                        // Auto-hide a few seconds after clean completion unless user closes earlier.
                        cx.spawn_in(window, async move |weak_this, window| {
                            window
                                .background_executor()
                                .timer(Duration::from_secs(4))
                                .await;
                            let _ = weak_this.update(window, |this, cx| {
                                if !this.sf_op_running && this.sf_op_error.is_none() {
                                    this.sf_op_visible = false;
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                }
                self.agent_chat.update(cx, |chat, cx| {
                    chat.busy = false;
                    chat.run_started = None;
                    chat.sessions.save_for_workspace(&chat.workspace_root);
                    cx.notify();
                });
                self.status_note = "Ready".to_string();
                self.refresh_git_async(window, cx);
            }
            BridgeEvent::TestSuiteUpdated { results, coverage, .. } => {
                self.busy_task = None;
                self.sf_op_running = false;
                let failed_cnt = results
                    .iter()
                    .filter(|t| t.status == crate::test_suite::TestStatus::Failed)
                    .count();
                let passed_cnt = results
                    .iter()
                    .filter(|t| t.status == crate::test_suite::TestStatus::Passed)
                    .count();
                if failed_cnt > 0 {
                    let msg = format!("{failed_cnt} test(s) failed ({passed_cnt} passed)");
                    self.sf_op_error = Some(msg.clone());
                    self.sf_op_logs.push(format!("[failed] {msg}"));
                    for t in results.iter().filter(|t| t.status == crate::test_suite::TestStatus::Failed).take(5) {
                        self.sf_op_logs.push(format!("  ✕ {}.{}: {}", t.suite_name, t.name, t.message));
                    }
                    self.status_note = msg;
                } else {
                    self.sf_op_error = None;
                    let msg = format!("{passed_cnt} test(s) passed");
                    self.sf_op_logs.push(format!("[ok] {msg}"));
                    self.status_note = msg;
                }
                self.test_suite.update(cx, |ts, cx| {
                    ts.apply_test_results(&results, &coverage, cx);
                });
            }
            BridgeEvent::TestRunProgress { phase, target, active } => {
                self.sf_op_running = active;
                if !active {
                    self.busy_task = None;
                }
                self.test_suite.update(cx, |ts, cx| {
                    ts.run_phase = phase;
                    if !active {
                        ts.running_target = None;
                    } else if ts.running_target.is_none() {
                        ts.running_target = Some(target);
                    }
                    cx.notify();
                });
            }
            BridgeEvent::ApexLineCoverageLoaded(map) => {
                self.test_suite.update(cx, |ts, cx| {
                    ts.line_coverage = map.clone();
                    cx.notify();
                });
                for weak_ed in self.open_editors.values() {
                    if let Some(ed) = weak_ed.upgrade() {
                        let stem = ed
                            .read(cx)
                            .file
                            .abs_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_string();
                        if let Some(cov) = map.get(&stem).cloned() {
                            ed.update(cx, |panel, cx| {
                                panel.apply_line_coverage(Some(cov), cx);
                            });
                        }
                    }
                }
            }
            BridgeEvent::OrgTestSyncChecked(map) => {
                self.test_suite.update(cx, |ts, cx| {
                    ts.org_sync = map;
                    ts.status_note = "Org test sync updated".to_string();
                    cx.notify();
                });
            }
            BridgeEvent::CodeIndexReady(idx) => {
                let arc_idx = std::sync::Arc::new(idx);
                self.code_index = std::sync::Arc::clone(&arc_idx);
                for weak_ed in self.open_editors.values() {
                    if let Some(ed) = weak_ed.upgrade() {
                        ed.update(cx, |panel, _| {
                            panel.set_code_index(std::sync::Arc::clone(&arc_idx));
                        });
                    }
                }
            }
            BridgeEvent::ToolsChecked(statuses) => {
                let missing_required =
                    crate::tool_installer::has_missing_required_tools(&statuses);
                self.tool_statuses = statuses;
                if !self.persisted.setup_wizard_completed && missing_required {
                    self.persisted.setup_wizard_completed = true;
                    save_ide_state(&self.persisted);
                    self.open_setup_wizard_dialog(window, cx);
                }
            }
            BridgeEvent::ToolInstallFinished {
                tool,
                result,
                statuses,
            } => {
                self.tool_installing = None;
                self.tool_statuses = statuses;
                match result {
                    Ok(msg) => {
                        self.setup_error_message = None;
                        self.setup_status_message = Some(msg.clone());
                        self.status_note = msg;
                        if tool == crate::tool_installer::ToolKind::SalesforceCli {
                            spawn_sf_org_list_silent(self.tx.clone());
                        }
                    }
                    Err(err) => {
                        self.setup_status_message = None;
                        self.setup_error_message = Some(err.clone());
                        self.status_note = err;
                    }
                }
            }
            _ => {}
        }
    }

    fn switch_workspace(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_root = root.clone();
        let ws_str = root.to_string_lossy().to_string();
        self.persisted.last_workspace = Some(ws_str.clone());
        self.persisted.recent_workspaces.retain(|w| w != &ws_str);
        self.persisted.recent_workspaces.insert(0, ws_str);
        if self.persisted.recent_workspaces.len() > 12 {
            self.persisted.recent_workspaces.truncate(12);
        }
        save_ide_state(&self.persisted);
        self.files = scan_workspace_files(&root, 1200);
        let files_clone = self.files.clone();
        self.explorer.update(cx, |exp, cx| {
            exp.workspace_root = root.clone();
            exp.set_files(files_clone, cx);
        });
        self.source_control.update(cx, |sc, cx| {
            sc.workspace_root = root.clone();
            cx.notify();
        });
        self.sf_devtools.update(cx, |sf, cx| {
            sf.workspace_root = root.clone();
            cx.notify();
        });
        self.git_cockpit.update(cx, |gc, cx| {
            gc.workspace_root = root.clone();
            cx.notify();
        });
        self.agent_chat.update(cx, |chat, cx| {
            chat.workspace_root = root.clone();
            cx.notify();
        });
        self.test_suite.update(cx, |ts, cx| {
            ts.workspace_root = root.clone();
            cx.notify();
        });
        let name = root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace");
        self.status_note = format!("Project: {name}");
        self.refresh_git_async(window, cx);
        cx.notify();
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

    fn open_file_and_jump(
        &mut self,
        target: String,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lower_t = target.to_ascii_lowercase();
        let found = self
            .files
            .iter()
            .find(|f| {
                f.rel_path.to_ascii_lowercase() == lower_t
                    || f.abs_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.eq_ignore_ascii_case(&target))
            })
            .cloned();
        if let Some(wf) = found {
            let abs = wf.abs_path.clone();
            self.open_file(wf, window, cx);
            if let Some(ed) = self.open_editors.get(&abs).and_then(|w| w.upgrade()) {
                ed.update(cx, |panel, cx| {
                    panel.jump_to_line(line, window, cx);
                });
            }
        }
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
        let code_idx = std::sync::Arc::clone(&self.code_index);
        let stem = wf
            .abs_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let cached_cov = self.test_suite.read(cx).line_coverage.get(&stem).cloned();
        let weak_ed_run = cx.weak_entity();
        let weak_ed_cov = cx.weak_entity();
        let weak_ed_watch = cx.weak_entity();
        let weak_ed_goto = cx.weak_entity();
        let sf_lsp_opt = Some(std::sync::Arc::clone(&self.sf_lsp));
        let ed = cx.new(|cx| EditorPanel::new(&self.workspace_root, wf.clone(), sf_lsp_opt, window, cx));
        ed.update(cx, |panel, cx| {
            panel.set_schema_cache(cache);
            panel.set_code_index(code_idx);
            if let Some(cov) = cached_cov {
                panel.apply_line_coverage(Some(cov), cx);
            }
            panel.editor.update(cx, |ed_state, _| {
                ed_state.lsp_mut().show_document = Some(Rc::new(move |params, window, cx| {
                    if params.external.unwrap_or(false) {
                        return false;
                    }
                    let raw_uri = params.uri.as_str();
                    if let Some(stripped) = raw_uri.strip_prefix("file:///").or_else(|| raw_uri.strip_prefix("file://")) {
                        let path = std::path::PathBuf::from(stripped);
                        let line = params
                            .selection
                            .as_ref()
                            .map(|r| r.start.line as usize + 1)
                            .unwrap_or(1);
                        let target = path.to_string_lossy().to_string();
                        let _ = weak_ed_goto.update(cx, |ws, cx| {
                            if let Some(found) = ws
                                .files
                                .iter()
                                .find(|f| f.abs_path == path)
                                .cloned()
                            {
                                let abs = found.abs_path.clone();
                                ws.open_file(found, window, cx);
                                if let Some(ed) = ws.open_editors.get(&abs).and_then(|w| w.upgrade()) {
                                    ed.update(cx, |p, cx| p.jump_to_line(line, window, cx));
                                }
                            } else {
                                ws.open_file_and_jump(target, line, window, cx);
                            }
                        });
                        return true;
                    }
                    false
                }));
            });
            panel.on_run_test = Some(Rc::new(move |target, with_debug, window, cx| {
                let _ = weak_ed_run.update(cx, |ws, cx| {
                    ws.trigger_run_apex_test_target(target, with_debug, window, cx);
                });
            }));
            panel.on_run_test_coverage = Some(Rc::new(move |target, window, cx| {
                let _ = weak_ed_cov.update(cx, |ws, cx| {
                    ws.test_suite.update(cx, |ts, _| {
                        ts.code_coverage_enabled = true;
                    });
                    ws.trigger_run_apex_test_target(target, false, window, cx);
                });
            }));
            panel.on_save_watch = Some(Rc::new(move |rel_path, window, cx| {
                let _ = weak_ed_watch.update(cx, |ws, cx| {
                    if ws.test_suite.read(cx).watch_mode && rel_path.to_ascii_lowercase().ends_with(".cls") {
                        let cls = std::path::Path::new(&rel_path)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_string();
                        if !cls.is_empty() {
                            let target = if cls.to_ascii_lowercase().ends_with("test") {
                                cls
                            } else {
                                format!("{cls}Test")
                            };
                            ws.trigger_run_apex_test_target(target, false, window, cx);
                        }
                    }
                });
            }));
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

    fn active_editor_entity(&self, window: &Window, cx: &App) -> Option<Entity<EditorPanel>> {
        for weak_ed in self.open_editors.values() {
            if let Some(ed) = weak_ed.upgrade()
                && ed.read(cx).editor.read(cx).focus_handle(cx).is_focused(window)
            {
                return Some(ed);
            }
        }
        for weak_ed in self.open_editors.values() {
            if let Some(ed) = weak_ed.upgrade()
                && ed.read(cx).is_active_tab
            {
                return Some(ed);
            }
        }
        let abs = self.active_editor_path.as_ref()?;
        self.open_editors
            .get(abs)
            .and_then(|w| w.upgrade())
    }

    fn active_rel_path(&self, window: &Window, cx: &App) -> Option<String> {
        if let Some(ed) = self.active_editor_entity(window, cx) {
            return Some(ed.read(cx).file.rel_path.clone());
        }
        let abs = self.active_editor_path.as_ref()?;
        self.files.iter().find(|f| &f.abs_path == abs).map(|f| f.rel_path.clone())
    }

    fn trigger_run_apex_test(
        &mut self,
        single_method: bool,
        with_debug: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ed) = self.active_editor_entity(window, cx) else {
            self.sf_op_visible = true;
            self.sf_op_running = false;
            self.sf_op_title = "Run Apex Test — No Editor".to_string();
            self.sf_op_logs = vec!["Open an Apex test class (.cls) first.".to_string()];
            self.sf_op_error = Some("No active Apex editor found.".to_string());
            cx.notify();
            return;
        };
        let Some((class_name, method_opt)) = ed.read(cx).apex_test_context(cx) else {
            self.sf_op_visible = true;
            self.sf_op_running = false;
            self.sf_op_title = "Not an Apex Test Class".to_string();
            self.sf_op_logs = vec![format!("File {} has no @IsTest / testMethod.", ed.read(cx).file.name)];
            self.sf_op_error = Some("Current file is not an Apex test class.".to_string());
            cx.notify();
            return;
        };
        let target = if single_method {
            if let Some(m) = method_opt {
                format!("{class_name}.{m}")
            } else {
                class_name
            }
        } else {
            class_name
        };
        self.trigger_run_apex_test_target(target, with_debug, window, cx);
    }

    fn trigger_run_apex_test_target(
        &mut self,
        target: String,
        with_debug: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_org.trim().is_empty() || self.selected_org == "No Org" {
            self.sf_op_visible = true;
            self.sf_op_running = false;
            self.sf_op_title = "Run Apex Test — No Org".to_string();
            self.sf_op_logs = vec!["Select a target org in Settings first.".to_string()];
            self.sf_op_error = Some("No target org selected.".to_string());
            cx.notify();
            return;
        }

        // Open Test Suite so user sees running tests immediately
        let ts_panel = self.test_suite.clone();
        self.dock_area.update(cx, |area, cx| {
            focus_or_open_panel(area, panel_handle(ts_panel), DockPlacement::Bottom, window, cx);
        });
        self.test_suite.update(cx, |ts, cx| {
            ts.mark_running(&target, cx);
        });

        let mode_label = if with_debug { "Debug Test" } else { "Run Test" };
        self.busy_task = Some(format!("{mode_label} {target}"));
        self.sf_op_visible = true;
        self.sf_op_running = true;
        self.sf_op_title = format!("{mode_label} — {target}");
        self.sf_op_error = None;
        self.sf_op_logs = vec![
            format!("Target org: {}", self.selected_org),
            format!("Running {target}..."),
        ];
        self.status_note = format!("{mode_label} {target}...");

        if !with_debug {
            let opts = self.test_suite.read(cx).current_run_options();
            crate::harness_bridge::spawn_run_unit_tests_with_options(
                self.tx.clone(),
                self.workspace_root.clone(),
                self.selected_org.clone(),
                crate::test_suite::TestFramework::Apex,
                Some(target),
                opts,
            );
            cx.notify();
            return;
        }

        // Run test + parse results + fetch latest Apex Debug Log and open it
        let root = self.workspace_root.clone();
        let org = self.selected_org.clone();
        let tx = self.tx.clone();
        let target_for_log = target.clone();
        cx.spawn_in(window, async move |weak_this, window| {
            let outcome = window
                .background_executor()
                .spawn(async move {
                    let _ = tx.send(BridgeEvent::LogLine(format!(
                        "[sf] sf apex run test --tests {target_for_log} --code-coverage --result-format json --target-org {org}"
                    )));
                    let out = crate::harness_bridge::sf_command()
                        .args([
                            "apex",
                            "run",
                            "test",
                            "--tests",
                            &target_for_log,
                            "--code-coverage",
                            "--result-format",
                            "json",
                            "--target-org",
                            &org,
                        ])
                        .current_dir(&root)
                        .output();

                    let mut parsed_results = Vec::new();
                    if let Ok(res) = out {
                        let stdout = String::from_utf8_lossy(&res.stdout);
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout)
                            && let Some(tests) = json.pointer("/result/tests").and_then(|v| v.as_array())
                        {
                            for t in tests {
                                let full_name = t
                                    .get("FullName")
                                    .or_else(|| t.get("fullName"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(&target_for_log);
                                let (suite_name, method_name) = full_name
                                    .rsplit_once('.')
                                    .map(|(c, m)| (c.rsplit('.').next().unwrap_or(c).to_string(), m.to_string()))
                                    .unwrap_or_else(|| (target_for_log.clone(), full_name.to_string()));
                                let outcome = t
                                    .get("Outcome")
                                    .or_else(|| t.get("outcome"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("Fail");
                                let msg = t
                                    .get("Message")
                                    .or_else(|| t.get("message"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let stack_trace = t
                                    .get("StackTrace")
                                    .or_else(|| t.get("stackTrace"))
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let duration_ms = t
                                    .get("RunTime")
                                    .or_else(|| t.get("runTime"))
                                    .and_then(|v| v.as_u64())
                                    .unwrap_or(0);
                                let _ = tx.send(BridgeEvent::LogLine(format!("[test] {full_name}: {outcome}")));
                                parsed_results.push(crate::test_suite::TestCaseNode {
                                    id: full_name.to_string(),
                                    name: method_name,
                                    suite_name,
                                    rel_path: String::new(),
                                    line: 1,
                                    framework: crate::test_suite::TestFramework::Apex,
                                    status: if outcome.eq_ignore_ascii_case("Pass")
                                        || outcome.eq_ignore_ascii_case("Passed")
                                    {
                                        crate::test_suite::TestStatus::Passed
                                    } else if outcome.eq_ignore_ascii_case("Skip")
                                        || outcome.eq_ignore_ascii_case("Skipped")
                                    {
                                        crate::test_suite::TestStatus::Skipped
                                    } else {
                                        crate::test_suite::TestStatus::Failed
                                    },
                                    duration_ms,
                                    message: msg,
                                    stack_trace,
                                });
                            }
                        }
                    }

                    let _ = tx.send(BridgeEvent::LogLine("[sf] Fetching latest Apex Debug Log...".to_string()));
                    let api = crate::sf_api::sf_api();
                    let logs_json = api.rest_json(
                        &org,
                        "GET",
                        "tooling/query/?q=SELECT+Id,Operation,Status,LogLength+FROM+ApexLog+ORDER+BY+StartTime+DESC+LIMIT+1",
                        None,
                    )?;
                    let log_id = logs_json
                        .pointer("/records/0/Id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| "No ApexLog found on org after test run.".to_string())?;
                    let body = api.rest_text(&org, &format!("tooling/sobjects/ApexLog/{log_id}/Body"))?;
                    let log_dir = root.join(".billes-ide").join("logs");
                    let _ = std::fs::create_dir_all(&log_dir);
                    let safe_name = target_for_log.replace('.', "_");
                    let abs_path = log_dir.join(format!("{safe_name}.apex.log"));
                    std::fs::write(&abs_path, &body).map_err(|e| e.to_string())?;
                    let rel_path = format!(".billes-ide/logs/{safe_name}.apex.log");
                    let wf = WorkspaceFile {
                        name: format!("{safe_name}.apex.log"),
                        rel_path,
                        abs_path,
                        kind: SfFileKind::Other,
                    };
                    Ok::<(Vec<crate::test_suite::TestCaseNode>, WorkspaceFile), String>((parsed_results, wf))
                })
                .await;

            let _ = weak_this.update_in(window, |this, window, cx| {
                this.busy_task = None;
                this.sf_op_running = false;
                match outcome {
                    Ok((results, wf)) => {
                        let failed_cnt = results
                            .iter()
                            .filter(|t| t.status == crate::test_suite::TestStatus::Failed)
                            .count();
                        let passed_cnt = results
                            .iter()
                            .filter(|t| t.status == crate::test_suite::TestStatus::Passed)
                            .count();
                        this.test_suite.update(cx, |ts, cx| {
                            ts.apply_test_results(&results, &[], cx);
                            ts.last_debug_log = Some(wf.clone());
                            cx.notify();
                        });
                        this.sf_op_logs.push(format!("Opened debug log: {}", wf.rel_path));
                        if failed_cnt > 0 {
                            let msg = format!("{failed_cnt} test(s) failed ({passed_cnt} passed)");
                            this.sf_op_error = Some(msg.clone());
                            this.status_note = msg;
                        } else {
                            this.sf_op_error = None;
                            this.status_note = format!("Opened {}", wf.name);
                        }
                        this.open_file(wf, window, cx);
                    }
                    Err(err) => {
                        this.test_suite.update(cx, |ts, cx| {
                            ts.running_target = None;
                            cx.notify();
                        });
                        this.sf_op_error = Some(err.clone());
                        this.sf_op_logs.push(format!("[error] {err}"));
                        this.status_note = format!("Debug log error: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn trigger_sf_deploy(&mut self, validate_only: bool, window: &mut Window, cx: &mut Context<Self>) {
        let action_label = if validate_only { "Validate" } else { "Deploy" };
        if !validate_only && self.is_deploy_guarded() {
            let msg = "BLOCKED: Deploy Guard active on Production/protected org".to_string();
            self.status_note = msg.clone();
            self.sf_op_running = false;
            self.sf_op_title = format!("{action_label} Blocked");
            self.sf_op_logs = vec![msg.clone()];
            self.sf_op_error = Some(msg);
            self.open_sf_progress_dialog(window, cx);
            cx.notify();
            return;
        }
        if self.selected_org.trim().is_empty() || self.selected_org == "No Org" {
            let msg = "No target org selected. Select an org in Settings first.".to_string();
            self.status_note = msg.clone();
            self.sf_op_running = false;
            self.sf_op_title = format!("{action_label} — No Org");
            self.sf_op_logs = vec![msg.clone()];
            self.sf_op_error = Some(msg);
            self.open_sf_progress_dialog(window, cx);
            cx.notify();
            return;
        }
        let Some(rel) = self.active_rel_path(window, cx) else {
            let msg = format!("Open a Salesforce file in the editor to {action_label}.");
            self.status_note = msg.clone();
            self.sf_op_running = false;
            self.sf_op_title = format!("{action_label} — No File");
            self.sf_op_logs = vec![msg.clone()];
            self.sf_op_error = Some(msg);
            self.open_sf_progress_dialog(window, cx);
            cx.notify();
            return;
        };
        match validate_sf_file_target(&self.workspace_root, &rel) {
            Ok(valid) => {
                self.busy_task = Some(format!("{action_label} {valid}"));
                self.sf_op_running = true;
                self.sf_op_title = format!("{action_label} — {valid}");
                self.sf_op_error = None;
                self.sf_op_logs = vec![
                    format!("Target org: {}", self.selected_org),
                    format!("Target file: {valid}"),
                    format!("Starting {action_label}..."),
                ];
                self.status_note = format!("{action_label} {valid}...");
                spawn_sf_deploy(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    valid,
                    self.deploy_test_level.clone(),
                    validate_only,
                    self.cli_options.clone(),
                );
                self.open_sf_progress_dialog(window, cx);
                cx.notify();
            }
            Err(err) => {
                self.status_note = err.clone();
                self.sf_op_running = false;
                self.sf_op_title = format!("{action_label} Blocked");
                self.sf_op_logs = vec![err.clone()];
                self.sf_op_error = Some(err);
                self.open_sf_progress_dialog(window, cx);
                cx.notify();
            }
        }
    }

    fn trigger_sf_retrieve(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_org.trim().is_empty() || self.selected_org == "No Org" {
            let msg = "No target org selected. Select an org in Settings first.".to_string();
            self.status_note = msg.clone();
            self.sf_op_running = false;
            self.sf_op_title = "Retrieve — No Org".to_string();
            self.sf_op_logs = vec![msg.clone()];
            self.sf_op_error = Some(msg);
            self.open_sf_progress_dialog(window, cx);
            cx.notify();
            return;
        }
        let Some(rel) = self.active_rel_path(window, cx) else {
            let msg = "Open a Salesforce file in the editor to Retrieve.".to_string();
            self.status_note = msg.clone();
            self.sf_op_running = false;
            self.sf_op_title = "Retrieve — No File".to_string();
            self.sf_op_logs = vec![msg.clone()];
            self.sf_op_error = Some(msg);
            self.open_sf_progress_dialog(window, cx);
            cx.notify();
            return;
        };
        match validate_sf_file_target(&self.workspace_root, &rel) {
            Ok(valid) => {
                self.busy_task = Some(format!("Retrieve {valid}"));
                self.sf_op_running = true;
                self.sf_op_title = format!("Retrieve — {valid}");
                self.sf_op_error = None;
                self.sf_op_logs = vec![
                    format!("Target org: {}", self.selected_org),
                    format!("Target file: {valid}"),
                    "Starting Retrieve...".to_string(),
                ];
                self.status_note = format!("Retrieve {valid}...");
                spawn_sf_retrieve(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    valid,
                    self.cli_options.clone(),
                );
                self.open_sf_progress_dialog(window, cx);
                cx.notify();
            }
            Err(err) => {
                self.status_note = err.clone();
                self.sf_op_running = false;
                self.sf_op_title = "Retrieve Blocked".to_string();
                self.sf_op_logs = vec![err.clone()];
                self.sf_op_error = Some(err);
                self.open_sf_progress_dialog(window, cx);
                cx.notify();
            }
        }
    }

    fn open_sf_progress_dialog(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.sf_op_visible = true;
        cx.notify();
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

    fn open_project_switcher_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let Some(ws) = weak.upgrade() else {
                return dialog;
            };
            let state = ws.read(cx);
            let current_root = state.workspace_root.clone();
            let current_str = current_root.to_string_lossy().to_string();
            let recent = state.persisted.recent_workspaces.clone();
            let tx = state.tx.clone();
            let theme = cx.theme().clone();

            dialog
                .title("Switch Project / Open Workspace Folder")
                .child(
                    v_flex()
                        .gap_3()
                        .py_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .justify_between()
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .child(Label::new("Current Project").text_xs().text_color(theme.muted_foreground))
                                        .child(Label::new(current_str.clone()).text_xs().font_semibold()),
                                )
                                .child(
                                    Button::new("proj-browse-btn")
                                        .small()
                                        .primary()
                                        .icon(IconName::FolderOpen)
                                        .label("Open Folder...")
                                        .on_click(move |_, window, cx| {
                                            spawn_pick_workspace_folder(tx.clone(), current_root.clone());
                                            window.close_dialog(cx);
                                        }),
                                ),
                        )
                        .child(
                            Label::new("Recent Projects")
                                .text_xs()
                                .font_semibold()
                                .text_color(theme.muted_foreground),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .when(recent.is_empty(), |col| {
                                    col.child(
                                        Label::new("No recent projects yet.")
                                            .text_xs()
                                            .text_color(theme.muted_foreground),
                                    )
                                })
                                .children(recent.into_iter().enumerate().map(|(ix, path_str)| {
                                    let is_current = path_str == current_str;
                                    let path = PathBuf::from(&path_str);
                                    let folder_name = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or(&path_str)
                                        .to_string();
                                    let ws_pick = ws.clone();
                                    let path_for_click = path.clone();
                                    Button::new(("recent-proj", ix))
                                        .small()
                                        .when(is_current, |b| b.primary())
                                        .when(!is_current, |b| b.ghost())
                                        .icon(IconName::Folder)
                                        .label(if is_current {
                                            format!("{folder_name} (active) — {path_str}")
                                        } else {
                                            format!("{folder_name} — {path_str}")
                                        })
                                        .on_click(move |_, window, cx| {
                                            if path_for_click.exists() {
                                                ws_pick.update(cx, |this, cx| {
                                                    this.switch_workspace(path_for_click.clone(), window, cx);
                                                });
                                            }
                                            window.close_dialog(cx);
                                        })
                                })),
                        ),
                )
        });
    }

    fn spawn_refresh_tools(&mut self, cx: &mut Context<Self>) {
        let tx = self.tx.clone();
        let ws = self.workspace_root.clone();
        self.setup_status_message = Some("Checking installed tools...".to_string());
        self.setup_error_message = None;
        cx.notify();
        std::thread::spawn(move || {
            crate::tool_installer::refresh_process_path_from_system();
            let statuses = crate::tool_installer::check_essential_tools(&ws);
            let _ = tx.send(BridgeEvent::ToolsChecked(statuses));
        });
    }

    fn spawn_install_tool(&mut self, kind: crate::tool_installer::ToolKind, cx: &mut Context<Self>) {
        if self.tool_installing.is_some() {
            return;
        }
        self.tool_installing = Some(kind);
        self.setup_error_message = None;
        self.setup_status_message = Some(format!("Installing {} in background...", kind.label()));
        cx.notify();
        let tx = self.tx.clone();
        let ws = self.workspace_root.clone();
        std::thread::spawn(move || {
            let result = crate::tool_installer::install_tool_non_interactive(kind);
            let statuses = crate::tool_installer::check_essential_tools(&ws);
            let _ = tx.send(BridgeEvent::ToolInstallFinished {
                tool: kind,
                result,
                statuses,
            });
        });
    }

    fn open_setup_wizard_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool_statuses.is_empty() {
            self.spawn_refresh_tools(cx);
        }
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, _, cx| {
            let Some(ws) = weak.upgrade() else {
                return dialog;
            };
            let state = ws.read(cx);
            let statuses = state.tool_statuses.clone();
            let installing = state.tool_installing;
            let status_msg = state.setup_status_message.clone();
            let err_msg = state.setup_error_message.clone();
            let missing_req = crate::tool_installer::has_missing_required_tools(&statuses);
            let ws_recheck = ws.clone();
            let ws_login = ws.clone();
            let theme_green = cx.theme().green;
            let theme_yellow = cx.theme().yellow;
            let theme_red = cx.theme().red;
            let theme_muted = cx.theme().muted_foreground;
            let theme_border = cx.theme().border;

            dialog
                .title("Bille's IDE — Setup & Tools (No Terminal Needed)")
                .child(
                    v_flex()
                        .gap_3()
                        .py_2()
                        .child(
                            Label::new(if missing_req {
                                "Install missing tools with 1 click. Everything runs silently in the background."
                            } else {
                                "All required tools are installed and ready."
                            })
                            .text_sm()
                            .text_color(theme_muted),
                        )
                        .child(
                            v_flex()
                                .gap_2()
                                .children(statuses.into_iter().map(move |item| {
                                    let kind = item.kind;
                                    let is_installing_this = installing == Some(kind);
                                    let any_installing = installing.is_some();
                                    let ws_inst = ws.clone();
                                    let badge_color = if item.installed {
                                        theme_green
                                    } else if kind.required() {
                                        theme_yellow
                                    } else {
                                        theme_muted
                                    };
                                    let badge_text = if item.installed {
                                        "READY"
                                    } else if kind.required() {
                                        "MISSING"
                                    } else {
                                        "OPTIONAL"
                                    };

                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .justify_between()
                                        .p_2()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(theme_border)
                                        .child(
                                            v_flex()
                                                .gap_0p5()
                                                .child(
                                                    h_flex()
                                                        .gap_2()
                                                        .items_center()
                                                        .child(Label::new(badge_text).text_xs().font_semibold().text_color(badge_color))
                                                        .child(Label::new(kind.label()).font_semibold()),
                                                )
                                                .child(Label::new(kind.description()).text_xs().text_color(theme_muted))
                                                .child(Label::new(item.detail).text_xs().text_color(theme_muted)),
                                        )
                                        .when(!item.installed, |row| {
                                            row.child(
                                                Button::new(SharedString::from(format!("install-tool-{}", kind.id())))
                                                    .small()
                                                    .primary()
                                                    .disabled(any_installing)
                                                    .label(if is_installing_this { "Installing..." } else { "Install" })
                                                    .on_click(move |_, _, cx| {
                                                        ws_inst.update(cx, |this, cx| {
                                                            this.spawn_install_tool(kind, cx);
                                                        });
                                                    }),
                                            )
                                        })
                                })),
                        )
                        .when_some(status_msg, |col, msg| {
                            col.child(Label::new(msg).text_xs().text_color(theme_green))
                        })
                        .when_some(err_msg, |col, err| {
                            col.child(Label::new(err).text_xs().text_color(theme_red))
                        })
                        .child(
                            h_flex()
                                .gap_2()
                                .pt_1()
                                .justify_between()
                                .child(
                                    Button::new("setup-recheck-tools")
                                        .small()
                                        .disabled(installing.is_some())
                                        .label("Re-check Tools")
                                        .on_click(move |_, _, cx| {
                                            ws_recheck.update(cx, |this, cx| {
                                                this.spawn_refresh_tools(cx);
                                            });
                                        }),
                                )
                                .child(
                                    Button::new("setup-connect-sf-org")
                                        .small()
                                        .primary()
                                        .label("Connect Salesforce Org (Browser)")
                                        .on_click(move |_, _, cx| {
                                            ws_login.update(cx, |this, cx| {
                                                this.busy_task = Some("sf org login web".to_string());
                                                this.status_note = "Opening browser for Salesforce login...".to_string();
                                                crate::harness_bridge::spawn_sf_org_login(
                                                    this.tx.clone(),
                                                    this.workspace_root.clone(),
                                                    String::new(),
                                                    String::new(),
                                                );
                                                cx.notify();
                                            });
                                        }),
                                ),
                        ),
                )
                .width(px(620.0))
                .close_button(true)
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
            let ws_c7 = ws.clone();
            let ws_c8 = ws.clone();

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
                                    h_flex()
                                        .gap_1()
                                        .child(
                                            Button::new("dlg-connect-org")
                                                .small()
                                                .primary()
                                                .label("Connect Org (Browser)")
                                                .on_click(move |_, _, cx| {
                                                    ws_c7.update(cx, |this, cx| {
                                                        this.busy_task = Some("sf org login web".to_string());
                                                        this.status_note = "Opening browser for Salesforce login...".to_string();
                                                        crate::harness_bridge::spawn_sf_org_login(
                                                            this.tx.clone(),
                                                            this.workspace_root.clone(),
                                                            String::new(),
                                                            String::new(),
                                                        );
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new("dlg-setup-tools")
                                                .small()
                                                .label("Setup & Tools")
                                                .on_click(move |_, window, cx| {
                                                    ws_c8.update(cx, |this, cx| {
                                                        this.open_setup_wizard_dialog(window, cx);
                                                    });
                                                }),
                                        )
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let tier = LayoutTier::from_width(window.viewport_size().width);
        if self.last_layout_tier != Some(tier) {
            self.last_layout_tier = Some(tier);
            let dock_area = self.dock_area.clone();
            window.defer(cx, move |window, cx| {
                dock_area.update(cx, |area, cx| match tier {
                    LayoutTier::Narrow => {
                        if area.is_dock_open(DockPlacement::Right) {
                            area.toggle_dock(DockPlacement::Right, window, cx);
                        }
                        if area.is_dock_open(DockPlacement::Bottom) {
                            area.toggle_dock(DockPlacement::Bottom, window, cx);
                        }
                        area.set_dock_size(DockPlacement::Left, px(220.0), window, cx);
                    }
                    LayoutTier::Medium => {
                        if !area.is_dock_open(DockPlacement::Left) {
                            area.toggle_dock(DockPlacement::Left, window, cx);
                        }
                        area.set_dock_size(DockPlacement::Left, px(260.0), window, cx);
                        area.set_dock_size(DockPlacement::Right, px(340.0), window, cx);
                    }
                    LayoutTier::Wide => {
                        if !area.is_dock_open(DockPlacement::Left) {
                            area.toggle_dock(DockPlacement::Left, window, cx);
                        }
                        area.set_dock_size(DockPlacement::Left, px(280.0), window, cx);
                        area.set_dock_size(DockPlacement::Right, px(400.0), window, cx);
                    }
                });
            });
        }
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
            .on_action(cx.listener(|this, _: &EditorRetrieveOrg, window, cx| {
                this.trigger_sf_retrieve(window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditorValidateOrg, window, cx| {
                this.trigger_sf_deploy(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditorDeployOrg, window, cx| {
                this.trigger_sf_deploy(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditorRunTestClass, window, cx| {
                this.trigger_run_apex_test(false, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditorRunTestMethod, window, cx| {
                this.trigger_run_apex_test(true, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditorRunTestDebug, window, cx| {
                this.trigger_run_apex_test(true, true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EditorToggleBreakpoint, window, cx| {
                if let Some(ed) = this.active_editor_entity(window, cx) {
                    ed.update(cx, |panel, cx| {
                        panel.toggle_breakpoint_at_cursor(cx);
                    });
                }
            }))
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
                        .min_w_0()
                        .flex_wrap()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .px_3()
                        .child(
                            h_flex()
                                .min_w_0()
                                .flex_wrap()
                                .gap_2()
                                .items_center()
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .child(img(self.logo.clone()).size(px(22.0)).rounded_sm())
                                .child(
                                    Button::new("open-ws")
                                        .xsmall()
                                        .outline()
                                        .icon(IconName::FolderOpen)
                                        .label(format!("{ws_name} ▾"))
                                        .tooltip("Switch Project / Open Folder")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_project_switcher_dialog(window, cx);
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
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.trigger_sf_deploy(true, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("top-deploy")
                                        .xsmall()
                                        .primary()
                                        .label("Deploy")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.trigger_sf_deploy(false, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("top-retrieve")
                                        .xsmall()
                                        .label("Retrieve")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.trigger_sf_retrieve(window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Left, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Left, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-swarm")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::Bot)
                                            .tooltip("Swarm & Harness")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.swarm_command.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Left, window, cx);
                                                });
                                            })),
                                    )
                                    .child(
                                        Button::new("ab-factory")
                                            .ghost()
                                            .icon(gpui_kit::assets::IconName::Cpu)
                                            .tooltip("Software Factory / Harness")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let p = this.factory_panel.clone();
                                                this.dock_area.update(cx, |area, cx| {
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Center, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Center, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Center, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Center, window, cx);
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
                                                            focus_or_open_panel(
                                                                area,
                                                                panel_handle(p),
                                                                DockPlacement::Center,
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Bottom, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Bottom, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Bottom, window, cx);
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
                                                    focus_or_open_panel(area, panel_handle(p), DockPlacement::Right, window, cx);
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
            .when(self.sf_op_visible, |root| {
                let (badge_txt, badge_col) = if self.sf_op_running {
                    ("Running...", theme.accent)
                } else if self.sf_op_error.is_some() {
                    ("Failed / Blocked", danger_col())
                } else {
                    ("Completed", success_col())
                };
                let recent_logs: Vec<String> = self
                    .sf_op_logs
                    .iter()
                    .rev()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let title = if self.sf_op_title.is_empty() {
                    "Salesforce Operation".to_string()
                } else {
                    self.sf_op_title.clone()
                };

                root.child(
                    v_flex()
                        .id("sf-op-toast")
                        .absolute()
                        .bottom(px(36.0))
                        .right(px(16.0))
                        .w_full()
                        .max_w(px(400.0))
                        .min_w(px(220.0))
                        .gap_2()
                        .p_3()
                        .rounded_md()
                        .bg(theme.popover)
                        .border_1()
                        .border_color(if self.sf_op_error.is_some() {
                            danger_col()
                        } else {
                            theme.border
                        })
                        .shadow_lg()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(
                                            Label::new(badge_txt)
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(badge_col),
                                        )
                                        .child(Label::new(title).text_xs().font_semibold()),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .items_center()
                                        .when(self.sf_op_running, |row| {
                                            row.child(
                                                Button::new("sf-toast-cancel")
                                                    .xsmall()
                                                    .danger()
                                                    .label("Cancel")
                                                    .on_click(|_, _, _| {
                                                        crate::sf_api::global_sf_cancel().cancel_active();
                                                    }),
                                            )
                                        })
                                        .child(
                                            Button::new("sf-toast-close")
                                                .xsmall()
                                                .ghost()
                                                .icon(IconName::Close)
                                                .tooltip("Close")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.sf_op_visible = false;
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        .child({
                            let track_w: f32 = 374.0;
                            let bar_col = if self.sf_op_running {
                                theme.accent
                            } else if self.sf_op_error.is_some() {
                                danger_col()
                            } else {
                                success_col()
                            };
                            let (bar_left, bar_w) = if self.sf_op_running {
                                let phase = (self.sf_op_progress_tick * 12) % ((track_w as usize) + 110);
                                let raw_left = phase as f32 - 110.0;
                                let clamped_left = raw_left.max(0.0);
                                let right = (raw_left + 110.0).min(track_w);
                                (clamped_left, (right - clamped_left).max(0.0))
                            } else {
                                (0.0, track_w)
                            };
                            div()
                                .w_full()
                                .h(px(4.0))
                                .rounded_full()
                                .bg(theme.border)
                                .overflow_hidden()
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(px(bar_left))
                                        .w(px(bar_w))
                                        .rounded_full()
                                        .bg(bar_col),
                                )
                        })
                        .when_some(self.sf_op_error.clone(), |col, err| {
                            col.child(
                                div()
                                    .p_2()
                                    .rounded_sm()
                                    .bg(hsla(0.0, 0.5, 0.2, 0.28))
                                    .border_1()
                                    .border_color(danger_col())
                                    .child(Label::new(err).text_xs().text_color(danger_col())),
                            )
                        })
                        .when(!recent_logs.is_empty(), |col| {
                            col.child(
                                v_flex()
                                    .gap_0p5()
                                    .p_2()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .children(recent_logs.into_iter().map(|line| {
                                        Label::new(line)
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                    })),
                            )
                        }),
                )
            })
    }
}
