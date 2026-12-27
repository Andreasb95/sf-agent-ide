use crate::apex_syntax::highlight_code;
use crate::editor::{
    CodeSymbol, GutterKind, RopeBuffer, clear_wal, extract_symbols, find_in_text, load_wal,
    replace_all_in_text, write_wal,
};
use crate::harness_bridge::{
    AgentStepTelemetry, ApexTestResult, BridgeEvent, IdePersistedState, RoutingConfigSummary,
    SObjectFieldInfo, SoqlResultData, load_ide_state, load_routing_config, save_ide_state,
    spawn_git_command, spawn_git_diff, spawn_harness_run, spawn_pick_workspace_folder,
    spawn_run_unit_tests, spawn_sf_anon_apex, spawn_sf_apex_tests, spawn_sf_deploy,
    spawn_sf_describe_sobject, spawn_sf_org_list, spawn_sf_quick_deploy, spawn_sf_retrieve,
    spawn_sf_soql_query, start_file_watcher,
};
use crate::lsp_dap::{DapState, DiagnosticItem, run_local_diagnostics};
use crate::search::{ProjectSearchMatch, spawn_project_search};
use crate::sf_devtools::{
    SfOrgEntry, is_production_org, run_local_metadata_preflight, scaffold_salesforce_component,
};
use crate::terminal::PtyTerminalSession;
use crate::test_suite::{
    CoverageEntry, TestFramework, TestStatus, TestSuiteGroup, discover_workspace_tests,
};
use crate::theme::{CobaltForgePalette, apply_cobalt_forge_visuals};
use crate::workspace::{
    ExplorerNode, FlowNodeSummary, GitSummary, SfFileKind, WorkspaceFile, build_explorer_tree,
    default_expanded_dirs, is_sfdx_project, load_git_summary, parse_flow_nodes, read_text_file,
    scan_workspace_files, write_text_file,
};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke};
use notify::RecommendedWatcher;
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

struct OpenBuffer {
    file: WorkspaceFile,
    buf: RopeBuffer,
    dirty: bool,
    symbols: Vec<CodeSymbol>,
    diagnostics: Vec<DiagnosticItem>,
    flow_nodes: Vec<FlowNodeSummary>,
    show_flow_preview: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Terminal,
    Problems,
    Tests,
    SfDevTools,
    Debugger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SfDevToolTab {
    Soql,
    Describe,
    AnonApex,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftTab {
    Explorer,
    Search,
    Git,
    Outline,
}

pub struct SfAgentIdeApp {
    workspace_root: PathBuf,
    is_sfdx: bool,
    trusted_workspace: bool,
    persisted_state: IdePersistedState,
    _watcher: Option<RecommendedWatcher>,

    files: Vec<WorkspaceFile>,
    explorer_tree: Vec<ExplorerNode>,
    expanded_dirs: HashSet<String>,
    git_summary: GitSummary,
    file_filter: String,
    new_item_name: String,

    open_buffers: Vec<OpenBuffer>,
    active_tab: usize,
    split_tab: Option<usize>,
    dark_mode: bool,

    // Find & Replace (Ctrl+F / Ctrl+H)
    find_open: bool,
    find_query: String,
    replace_query: String,
    find_regex: bool,
    find_case: bool,

    // Global Search (Ctrl+Shift+F)
    global_query: String,
    global_regex: bool,
    global_case: bool,
    global_results: Vec<ProjectSearchMatch>,

    // Agent & Routing state
    routing_config: Option<RoutingConfigSummary>,
    selected_profile: String,
    selected_flow: String,
    agent_prompt: String,
    agent_live_cli: bool,
    agent_steps: Vec<AgentStepTelemetry>,
    orgs: Vec<SfOrgEntry>,
    selected_org: String,
    validated_job_id: Option<String>,
    deploy_test_level: String,

    // SF DevTools state
    sf_devtool_tab: SfDevToolTab,
    soql_query: String,
    soql_result: Option<SoqlResultData>,
    describe_sobject: String,
    describe_filter: String,
    describe_fields: Vec<SObjectFieldInfo>,
    anon_apex_code: String,
    anon_apex_output: String,

    // Bottom PTY / Problems / Tests / Debugger
    logs: Vec<String>,
    pty_sessions: Vec<PtyTerminalSession>,
    active_pty: usize,
    pty_input: String,
    show_terminal: bool,
    bottom_tab: BottomTab,
    left_tab: LeftTab,
    commit_message: String,
    new_branch_name: String,
    active_diff: Option<(String, String)>,
    apex_tests: Vec<ApexTestResult>,
    test_suites: Vec<TestSuiteGroup>,
    test_coverage: Vec<CoverageEntry>,
    test_filter_text: String,
    test_status_filter: Option<TestStatus>,
    selected_test_id: Option<String>,
    dap_state: DapState,
    busy_task: Option<String>,

    // Command Palette (Ctrl+Shift+P / Ctrl+P)
    cmd_palette_open: bool,
    cmd_query: String,
    cmd_selected_idx: usize,

    tx: Sender<BridgeEvent>,
    rx: Receiver<BridgeEvent>,
}

impl SfAgentIdeApp {
    pub fn new(workspace_root: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut persisted_state = load_ide_state();
        let dark_mode = persisted_state.dark_mode.unwrap_or(true);
        let ws_str = workspace_root.to_string_lossy().to_string();
        let trusted_workspace = persisted_state.trusted_workspaces.contains(&ws_str);
        persisted_state.last_workspace = Some(ws_str);

        let files = scan_workspace_files(&workspace_root, 600);
        let explorer_tree = build_explorer_tree(&files, "");
        let test_suites = discover_workspace_tests(&workspace_root, &files);
        let expanded_dirs = default_expanded_dirs(&explorer_tree);
        let git_summary = load_git_summary(&workspace_root);
        let is_sfdx = is_sfdx_project(&workspace_root);
        let routing_config = load_routing_config(&workspace_root);
        let selected_profile = persisted_state
            .selected_profile
            .clone()
            .filter(|p| routing_config.as_ref().is_some_and(|c| c.profiles.contains_key(p)))
            .or_else(|| routing_config.as_ref().map(|c| c.default_profile.clone()))
            .unwrap_or_else(|| "fusion-efficient".to_string());

        let watcher = start_file_watcher(workspace_root.clone(), tx.clone());
        let mut pty_sessions = Vec::new();
        let mut logs = vec![format!(
            "[ide] Bille's IDE (Cobalt Forge) initialized in {}",
            workspace_root.display()
        )];
        match PtyTerminalSession::spawn("pwsh-1", &workspace_root) {
            Ok(pty) => pty_sessions.push(pty),
            Err(err) => logs.push(format!("[pty] {err}")),
        }

        let mut app = Self {
            workspace_root: workspace_root.clone(),
            is_sfdx,
            trusted_workspace,
            persisted_state,
            _watcher: watcher,
            files,
            explorer_tree,
            expanded_dirs,
            git_summary,
            file_filter: String::new(),
            new_item_name: String::new(),
            open_buffers: Vec::new(),
            active_tab: 0,
            split_tab: None,
            dark_mode,
            find_open: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_regex: false,
            find_case: false,
            global_query: String::new(),
            global_regex: false,
            global_case: false,
            global_results: Vec::new(),
            routing_config,
            selected_profile,
            selected_flow: "SDD".to_string(),
            agent_prompt: "Add FLS check in LeadScoringService & sync Flow v3".to_string(),
            agent_live_cli: false,
            agent_steps: Vec::new(),
            orgs: Vec::new(),
            selected_org: String::new(),
            validated_job_id: None,
            deploy_test_level: "RunLocalTests".to_string(),
            sf_devtool_tab: SfDevToolTab::Soql,
            soql_query: "SELECT Id, Name, Industry FROM Account LIMIT 10".to_string(),
            soql_result: None,
            describe_sobject: "Account".to_string(),
            describe_filter: String::new(),
            describe_fields: Vec::new(),
            anon_apex_code: "System.debug('Hello from Bille\\'s IDE');".to_string(),
            anon_apex_output: String::new(),
            logs,
            pty_sessions,
            active_pty: 0,
            pty_input: String::new(),
            show_terminal: true,
            bottom_tab: BottomTab::Terminal,
            left_tab: LeftTab::Explorer,
            commit_message: String::new(),
            new_branch_name: String::new(),
            active_diff: None,
            apex_tests: Vec::new(),
            test_suites,
            test_coverage: Vec::new(),
            test_filter_text: String::new(),
            test_status_filter: None,
            selected_test_id: None,
            dap_state: DapState::default(),
            busy_task: None,
            cmd_palette_open: false,
            cmd_query: String::new(),
            cmd_selected_idx: 0,
            tx,
            rx,
        };

        save_ide_state(&app.persisted_state);

        if let Some(first_interesting) = app
            .files
            .iter()
            .find(|f| matches!(f.kind, SfFileKind::ApexClass | SfFileKind::FlowMetadata | SfFileKind::ConfigJson))
            .cloned()
        {
            app.open_file(first_interesting);
        }

        app
    }

    fn open_file(&mut self, file: WorkspaceFile) {
        if let Some(idx) = self.open_buffers.iter().position(|b| b.file.abs_path == file.abs_path) {
            self.active_tab = idx;
            return;
        }
        match read_text_file(&file.abs_path) {
            Ok(disk_content) => {
                let (content, recovered) = if let Some(wal) = load_wal(&self.workspace_root, &file.rel_path) {
                    if wal != disk_content {
                        self.logs.push(format!("[wal] Recovered unsaved buffer for {}", file.rel_path));
                        (wal, true)
                    } else {
                        (disk_content, false)
                    }
                } else {
                    (disk_content, false)
                };

                let mut buf = RopeBuffer::from_text(&content);
                buf.refresh_git_gutter(&self.workspace_root, &file.rel_path);
                let symbols = extract_symbols(&buf.text_cache, &file.kind);
                let mut diagnostics = run_local_diagnostics(&file.rel_path, &buf.text_cache);
                diagnostics.extend(run_local_metadata_preflight(&self.workspace_root, &file.rel_path, &buf.text_cache));
                let is_flow = file.kind == SfFileKind::FlowMetadata;
                let flow_nodes = if is_flow { parse_flow_nodes(&buf.text_cache) } else { Vec::new() };

                self.open_buffers.push(OpenBuffer {
                    file,
                    buf,
                    dirty: recovered,
                    symbols,
                    diagnostics,
                    flow_nodes,
                    show_flow_preview: is_flow,
                });
                self.active_tab = self.open_buffers.len() - 1;
            }
            Err(err) => self.logs.push(format!("[error] {err}")),
        }
    }

    fn switch_workspace(&mut self, next_root: PathBuf) {
        self.workspace_root = next_root.clone();
        self.is_sfdx = is_sfdx_project(&next_root);
        let ws_str = next_root.to_string_lossy().to_string();
        self.trusted_workspace = self.persisted_state.trusted_workspaces.contains(&ws_str);
        self.persisted_state.last_workspace = Some(ws_str);
        save_ide_state(&self.persisted_state);

        self._watcher = start_file_watcher(next_root.clone(), self.tx.clone());
        self.files = scan_workspace_files(&next_root, 600);
        self.file_filter.clear();
        self.explorer_tree = build_explorer_tree(&self.files, "");
        self.expanded_dirs = default_expanded_dirs(&self.explorer_tree);
        self.git_summary = load_git_summary(&next_root);
        self.routing_config = load_routing_config(&next_root);
        if let Some(cfg) = &self.routing_config {
            self.selected_profile = cfg.default_profile.clone();
        }
        self.open_buffers.clear();
        self.active_tab = 0;
        self.split_tab = None;
        self.active_diff = None;
        self.global_results.clear();
        self.apex_tests.clear();
        self.test_suites = discover_workspace_tests(&next_root, &self.files);
        self.test_coverage.clear();
        self.selected_test_id = None;
        self.logs.push(format!("[ide] Switched workspace to {}", next_root.display()));

        if let Ok(pty) = PtyTerminalSession::spawn("pwsh-1", &next_root) {
            self.pty_sessions.clear();
            self.pty_sessions.push(pty);
            self.active_pty = 0;
        }

        if let Some(first) = self
            .files
            .iter()
            .find(|f| matches!(f.kind, SfFileKind::ApexClass | SfFileKind::FlowMetadata | SfFileKind::ConfigJson))
            .cloned()
        {
            self.open_file(first);
        }
    }

    fn save_active_buffer(&mut self) {
        if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
            let disk_str = buf.buf.to_disk_string();
            match write_text_file(&buf.file.abs_path, &disk_str) {
                Ok(()) => {
                    buf.dirty = false;
                    clear_wal(&self.workspace_root, &buf.file.rel_path);
                    buf.buf.refresh_git_gutter(&self.workspace_root, &buf.file.rel_path);
                    buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                    buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                    buf.diagnostics.extend(run_local_metadata_preflight(
                        &self.workspace_root,
                        &buf.file.rel_path,
                        &buf.buf.text_cache,
                    ));
                    if buf.file.kind == SfFileKind::FlowMetadata {
                        buf.flow_nodes = parse_flow_nodes(&buf.buf.text_cache);
                    }
                    self.git_summary = load_git_summary(&self.workspace_root);
                    self.logs.push(format!("[save] Saved {}", buf.file.rel_path));
                }
                Err(err) => self.logs.push(format!("[error] {err}")),
            }
        }
    }

    fn dispatch_agent(&mut self) {
        if self.busy_task.is_some() {
            return;
        }
        self.agent_steps.clear();
        self.busy_task = Some("agent pipeline".to_string());
        let profile_obj = self
            .routing_config
            .as_ref()
            .and_then(|c| c.profiles.get(&self.selected_profile).cloned());
        spawn_harness_run(
            self.tx.clone(),
            self.workspace_root.clone(),
            self.agent_prompt.clone(),
            self.selected_flow.clone(),
            self.selected_profile.clone(),
            profile_obj,
            self.agent_live_cli,
        );
    }

    fn total_problem_count(&self) -> usize {
        self.open_buffers.iter().map(|b| b.diagnostics.len()).sum()
    }

    fn drain_bridge_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                BridgeEvent::LogLine(line) => self.logs.push(line),
                BridgeEvent::OrgsLoaded(orgs) => {
                    if self.selected_org.is_empty() {
                        if let Some(first) = orgs.first() {
                            self.selected_org = first.display_name().to_string();
                        }
                    }
                    self.orgs = orgs;
                }
                BridgeEvent::DeployValidated(job_id) => {
                    self.validated_job_id = Some(job_id);
                }
                BridgeEvent::SoqlLoaded(res) => {
                    self.soql_result = Some(res);
                    self.bottom_tab = BottomTab::SfDevTools;
                    self.show_terminal = true;
                }
                BridgeEvent::SObjectDescribed { sobject: _, fields } => {
                    self.describe_fields = fields;
                    self.bottom_tab = BottomTab::SfDevTools;
                    self.show_terminal = true;
                }
                BridgeEvent::AnonApexOutput(out) => {
                    self.anon_apex_output = out;
                    self.bottom_tab = BottomTab::SfDevTools;
                    self.show_terminal = true;
                }
                BridgeEvent::WorkspacePicked(path) => {
                    self.switch_workspace(path);
                }
                BridgeEvent::GitRefreshed | BridgeEvent::FilesChanged => {
                    self.git_summary = load_git_summary(&self.workspace_root);
                    self.files = scan_workspace_files(&self.workspace_root, 600);
                    self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                    let discovered = discover_workspace_tests(&self.workspace_root, &self.files);
                    // Preserve existing statuses on matching test IDs
                    let prev_status: std::collections::HashMap<String, (TestStatus, u64, String, String)> = self
                        .test_suites
                        .iter()
                        .flat_map(|s| s.tests.iter())
                        .map(|t| (t.id.clone(), (t.status, t.duration_ms, t.message.clone(), t.stack_trace.clone())))
                        .collect();
                    let mut next_suites = discovered;
                    for s in &mut next_suites {
                        for t in &mut s.tests {
                            if let Some((st, dur, msg, stack)) = prev_status.get(&t.id) {
                                t.status = *st;
                                t.duration_ms = *dur;
                                t.message = msg.clone();
                                t.stack_trace = stack.clone();
                            }
                        }
                    }
                    self.test_suites = next_suites;
                }
                BridgeEvent::DiffLoaded { path, diff } => {
                    self.active_diff = Some((path, diff));
                }
                BridgeEvent::SearchResults(results) => {
                    self.global_results = results;
                }
                BridgeEvent::ApexTestsLoaded(tests) => {
                    self.apex_tests = tests;
                    self.bottom_tab = BottomTab::Tests;
                    self.show_terminal = true;
                }
                BridgeEvent::TestSuiteUpdated { framework, results, coverage } => {
                    for res in results {
                        let mut matched = false;
                        for suite in &mut self.test_suites {
                            if suite.framework != framework {
                                continue;
                            }
                            if let Some(node) = suite.tests.iter_mut().find(|t| {
                                t.id.eq_ignore_ascii_case(&res.id)
                                    || (t.name.eq_ignore_ascii_case(&res.name)
                                        && (suite.name.eq_ignore_ascii_case(&res.suite_name) || res.rel_path.ends_with(&suite.rel_path)))
                            }) {
                                node.status = res.status;
                                node.duration_ms = res.duration_ms;
                                node.message = res.message.clone();
                                node.stack_trace = res.stack_trace.clone();
                                matched = true;
                                break;
                            }
                        }
                        if !matched {
                            if let Some(suite) = self.test_suites.iter_mut().find(|s| s.name == res.suite_name && s.framework == framework) {
                                suite.tests.push(res);
                            } else {
                                self.test_suites.push(TestSuiteGroup {
                                    name: res.suite_name.clone(),
                                    rel_path: res.rel_path.clone(),
                                    framework,
                                    tests: vec![res],
                                });
                            }
                        }
                    }
                    if !coverage.is_empty() {
                        self.test_coverage = coverage;
                    }
                    self.bottom_tab = BottomTab::Tests;
                    self.show_terminal = true;
                }
                BridgeEvent::AgentStep(step) => {
                    if let Some(existing) = self.agent_steps.iter_mut().find(|s| s.role == step.role) {
                        *existing = step;
                    } else {
                        self.agent_steps.push(step);
                    }
                }
                BridgeEvent::CommandFinished => {
                    self.busy_task = None;
                }
            }
            ctx.request_repaint();
        }
    }

    fn render_top_bar(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        egui::TopBottomPanel::top("top_bar")
            .exact_height(40.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_low)
                    .inner_margin(Margin::symmetric(12, 6))
                    .stroke(Stroke::new(1.0_f32, p.outline_variant)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Bille's IDE").color(p.primary).strong().size(15.0));
                    ui.label(RichText::new("/").color(p.outline_variant));

                    let ws_label = self
                        .workspace_root
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("workspace");
                    if ui
                        .add(
                            egui::Button::new(RichText::new(format!("{ws_label}  [Open...]")).color(p.on_surface).size(12.0))
                                .fill(p.surface_container)
                                .stroke(Stroke::new(1.0_f32, p.outline_variant)),
                        )
                        .on_hover_text("Click to select a different workspace folder")
                        .clicked()
                        && self.busy_task.is_none()
                    {
                        self.busy_task = Some("folder picker".to_string());
                        spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
                    }

                    // Workspace Trust badge
                    if !self.trusted_workspace {
                        if ui
                            .small_button(RichText::new("Trust Workspace").color(p.warning))
                            .on_hover_text("Click to trust this workspace for CLI & LSP execution")
                            .clicked()
                        {
                            self.trusted_workspace = true;
                            let ws_str = self.workspace_root.to_string_lossy().to_string();
                            if !self.persisted_state.trusted_workspaces.contains(&ws_str) {
                                self.persisted_state.trusted_workspaces.push(ws_str);
                                save_ide_state(&self.persisted_state);
                            }
                        }
                    } else {
                        ui.monospace(RichText::new("Trusted").color(p.success).size(11.0));
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let is_prod = is_production_org(&self.selected_org, &self.orgs);
                        let deploy_btn = egui::Button::new(
                            RichText::new("Deploy").color(p.on_primary).strong().size(12.0),
                        )
                        .fill(if is_prod { p.error } else { p.primary });
                        if ui.add_enabled(self.busy_task.is_none() && !is_prod, deploy_btn)
                            .on_hover_text(if is_prod {
                                "BLOKERET: Production/DevHub orgs kan ikke deployes direkte fra IDE"
                            } else {
                                "Deploy force-app til valgt org"
                            })
                            .clicked()
                        {
                            self.busy_task = Some("sf deploy".to_string());
                            self.bottom_tab = BottomTab::Terminal;
                            self.show_terminal = true;
                            spawn_sf_deploy(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.selected_org.clone(),
                                "force-app".to_string(),
                                self.deploy_test_level.clone(),
                                false,
                            );
                        }

                        if let Some(job_id) = self.validated_job_id.clone() {
                            let qd_btn = egui::Button::new(
                                RichText::new(format!("Quick Deploy ({})", &job_id[..job_id.len().min(10)]))
                                    .color(p.on_primary)
                                    .size(11.0),
                            )
                            .fill(p.success);
                            if ui.add_enabled(self.busy_task.is_none() && !is_prod, qd_btn).clicked() {
                                self.busy_task = Some(format!("sf quick-deploy {job_id}"));
                                self.bottom_tab = BottomTab::Terminal;
                                self.show_terminal = true;
                                spawn_sf_quick_deploy(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    self.selected_org.clone(),
                                    job_id,
                                );
                            }
                        }

                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Validate")).clicked() {
                            self.busy_task = Some("sf deploy --dry-run".to_string());
                            self.bottom_tab = BottomTab::Terminal;
                            self.show_terminal = true;
                            spawn_sf_deploy(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.selected_org.clone(),
                                "force-app".to_string(),
                                self.deploy_test_level.clone(),
                                true,
                            );
                        }

                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Retrieve")).clicked() {
                            self.busy_task = Some("sf retrieve".to_string());
                            self.bottom_tab = BottomTab::Terminal;
                            self.show_terminal = true;
                            spawn_sf_retrieve(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                self.selected_org.clone(),
                                "force-app".to_string(),
                            );
                        }

                        if ui.button(if self.dark_mode { "Light" } else { "Dark" }).clicked() {
                            self.dark_mode = !self.dark_mode;
                            self.persisted_state.dark_mode = Some(self.dark_mode);
                            save_ide_state(&self.persisted_state);
                        }

                        if ui.button("SF Orgs").clicked() && self.busy_task.is_none() {
                            self.busy_task = Some("sf org list".to_string());
                            spawn_sf_org_list(self.tx.clone());
                        }

                        // Routing profile chip
                        egui::Frame::new()
                            .fill(p.surface_high)
                            .stroke(Stroke::new(1.0_f32, p.outline_variant))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.monospace(RichText::new(&self.selected_profile).color(p.secondary).size(12.0));
                            });

                        // Interactive Org selector ComboBox
                        let org_label = if self.selected_org.is_empty() {
                            if self.is_sfdx { "DevSandbox".to_string() } else { "No Org".to_string() }
                        } else if is_prod {
                            format!("{} [PROD]", self.selected_org)
                        } else {
                            self.selected_org.clone()
                        };
                        egui::ComboBox::from_id_salt("top_org_selector")
                            .selected_text(RichText::new(&org_label).color(if is_prod { p.error } else { p.success }).size(12.0))
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                if self.orgs.is_empty() {
                                    ui.label("Ingen orgs hentet (klik SF Orgs)");
                                } else {
                                    for org in self.orgs.clone() {
                                        let name = org.display_name().to_string();
                                        let prod_mark = if is_production_org(&name, &self.orgs) { " [PROD]" } else { "" };
                                        let label = format!("{name}{prod_mark}");
                                        ui.selectable_value(&mut self.selected_org, name, label);
                                    }
                                }
                            });
                    });
                });
            });
    }

    fn render_status_bar(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(24.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_container)
                    .inner_margin(Margin::symmetric(12, 3))
                    .stroke(Stroke::new(1.0_f32, p.outline_variant)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.monospace(RichText::new("Rust GPU-UI · Rope").color(p.on_surface).size(11.5));
                    ui.separator();
                    let probs = self.total_problem_count();
                    let prob_col = if probs > 0 { p.warning } else { p.on_surface_variant };
                    if ui
                        .link(RichText::new(format!("Problems: {probs}")).color(prob_col).monospace().size(11.5))
                        .clicked()
                    {
                        self.bottom_tab = BottomTab::Problems;
                        self.show_terminal = true;
                    }
                    ui.separator();
                    if let Some(buf) = self.open_buffers.get(self.active_tab) {
                        ui.monospace(
                            RichText::new(format!("{} · {} lines", buf.buf.line_ending.label(), buf.buf.line_count()))
                                .color(p.on_surface_variant)
                                .size(11.5),
                        );
                        ui.separator();
                    }
                    let done_count = self.agent_steps.iter().filter(|s| s.status == "done").count();
                    ui.monospace(
                        RichText::new(format!("Swarm: {done_count}/5"))
                            .color(p.success)
                            .size(11.5),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .link(RichText::new("Ctrl+P / Ctrl+Shift+P").color(p.primary).monospace().size(11.5))
                            .clicked()
                        {
                            self.cmd_palette_open = !self.cmd_palette_open;
                            self.cmd_selected_idx = 0;
                        }
                        ui.separator();
                        if ui.small_button(if self.show_terminal { "Hide Panel" } else { "Show Panel" }).clicked() {
                            self.show_terminal = !self.show_terminal;
                        }
                    });
                });
            });
    }

    fn render_command_palette(&mut self, ctx: &egui::Context, p: CobaltForgePalette) {
        if !self.cmd_palette_open {
            return;
        }
        let mut open = self.cmd_palette_open;
        let mut close_after = false;
        let mut open_file_target: Option<WorkspaceFile> = None;
        let mut triggered_action: Option<&'static str> = None;

        let commands = [
            ("Workspace: Open Folder...", "open_folder"),
            ("Agent: Dispatch Swarm Pipeline", "dispatch"),
            ("Salesforce: Dry-Run Deploy Org", "deploy_dry"),
            ("Salesforce: Run Local Apex Tests", "apex_tests"),
            ("Salesforce: Refresh Org List", "orgs"),
            ("Search: Global Project Search (Ctrl+Shift+F)", "global_search"),
            ("Editor: Find / Replace in File (Ctrl+F)", "find_in_file"),
            ("Editor: Toggle Split Pane", "split"),
            ("Git: Refresh Status", "git_refresh"),
            ("Explorer: Refresh Workspace Files", "refresh"),
            ("View: Toggle Bottom Panel", "terminal"),
            ("Theme: Toggle Dark / Light", "theme"),
        ];

        let q = self.cmd_query.to_lowercase();
        let filtered_cmds: Vec<(&'static str, &'static str)> = commands
            .into_iter()
            .filter(|(label, _)| q.is_empty() || label.to_lowercase().contains(&q))
            .collect();
        let filtered_files: Vec<WorkspaceFile> = self
            .files
            .iter()
            .filter(|f| q.is_empty() || f.rel_path.to_lowercase().contains(&q))
            .take(40)
            .cloned()
            .collect();
        let total_items = filtered_cmds.len() + filtered_files.len();

        if total_items > 0 {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                self.cmd_selected_idx = (self.cmd_selected_idx + 1) % total_items;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                self.cmd_selected_idx = self.cmd_selected_idx.checked_sub(1).unwrap_or(total_items - 1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                if self.cmd_selected_idx < filtered_cmds.len() {
                    triggered_action = Some(filtered_cmds[self.cmd_selected_idx].1);
                    close_after = true;
                } else if let Some(f) = filtered_files.get(self.cmd_selected_idx - filtered_cmds.len()) {
                    open_file_target = Some(f.clone());
                    close_after = true;
                }
            }
        }

        egui::Window::new("Command Palette")
            .open(&mut open)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 56.0])
            .fixed_size([560.0, 340.0])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(p.surface_high)
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(RichText::new("Command Palette").color(p.primary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.weak("Up/Down/Enter · Esc to close");
                    });
                });
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.cmd_query)
                        .desired_width(f32::INFINITY)
                        .hint_text("Type a file name or command..."),
                );
                if resp.changed() {
                    self.cmd_selected_idx = 0;
                }
                resp.request_focus();
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, (label, action_id)) in filtered_cmds.iter().enumerate() {
                        let selected = idx == self.cmd_selected_idx;
                        if ui
                            .selectable_label(selected, RichText::new(*label).color(p.secondary))
                            .clicked()
                        {
                            triggered_action = Some(*action_id);
                            close_after = true;
                        }
                    }

                    for (f_idx, file) in filtered_files.iter().enumerate() {
                        let selected = filtered_cmds.len() + f_idx == self.cmd_selected_idx;
                        let row = format!("[{}] {}", file.kind.badge(), file.rel_path);
                        if ui.selectable_label(selected, row).clicked() {
                            open_file_target = Some(file.clone());
                            close_after = true;
                        }
                    }
                });
            });

        if let Some(act) = triggered_action {
            match act {
                "open_folder" => {
                    if self.busy_task.is_none() {
                        self.busy_task = Some("folder picker".to_string());
                        spawn_pick_workspace_folder(self.tx.clone(), self.workspace_root.clone());
                    }
                }
                "dispatch" => self.dispatch_agent(),
                "deploy_dry" => {
                    if self.busy_task.is_none() {
                        self.busy_task = Some("sf deploy --dry-run".to_string());
                        spawn_sf_deploy(
                            self.tx.clone(),
                            self.workspace_root.clone(),
                            self.selected_org.clone(),
                            "force-app".to_string(),
                            self.deploy_test_level.clone(),
                            true,
                        );
                    }
                }
                "apex_tests" => {
                    if self.busy_task.is_none() {
                        self.busy_task = Some("sf apex run test".to_string());
                        spawn_sf_apex_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone());
                    }
                }
                "global_search" => self.left_tab = LeftTab::Search,
                "find_in_file" => self.find_open = !self.find_open,
                "split" => {
                    if self.split_tab.is_some() {
                        self.split_tab = None;
                    } else if self.open_buffers.len() > 1 {
                        let other = if self.active_tab == 0 { 1 } else { 0 };
                        self.split_tab = Some(other);
                    } else {
                        self.split_tab = Some(self.active_tab);
                    }
                }
                "git_refresh" => self.git_summary = load_git_summary(&self.workspace_root),
                "orgs" => {
                    if self.busy_task.is_none() {
                        self.busy_task = Some("sf org list".to_string());
                        spawn_sf_org_list(self.tx.clone());
                    }
                }
                "refresh" => {
                    self.files = scan_workspace_files(&self.workspace_root, 600);
                    self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                    self.git_summary = load_git_summary(&self.workspace_root);
                }
                "terminal" => self.show_terminal = !self.show_terminal,
                "theme" => {
                    self.dark_mode = !self.dark_mode;
                    self.persisted_state.dark_mode = Some(self.dark_mode);
                    save_ide_state(&self.persisted_state);
                }
                _ => {}
            }
        }

        if let Some(f) = open_file_target {
            self.active_diff = None;
            self.open_file(f);
        }
        self.cmd_palette_open = open && !close_after;
    }

    fn render_explorer_nodes(
        ui: &mut egui::Ui,
        nodes: &[ExplorerNode],
        depth: usize,
        expanded_dirs: &mut HashSet<String>,
        active_path: Option<&std::path::Path>,
        git_statuses: &std::collections::HashMap<String, char>,
        p: CobaltForgePalette,
        force_expand: bool,
        clicked_file: &mut Option<WorkspaceFile>,
        delete_target: &mut Option<WorkspaceFile>,
    ) {
        let indent = (depth as f32) * 12.0;
        for node in nodes {
            match node {
                ExplorerNode::Dir {
                    name,
                    rel_path,
                    children,
                } => {
                    let is_open = force_expand || expanded_dirs.contains(rel_path);
                    let arrow = if is_open { "v" } else { ">" };
                    let mut toggle_dir = false;
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(arrow).monospace().color(p.on_surface_variant).size(11.0),
                                )
                                .frame(false),
                            )
                            .clicked()
                        {
                            toggle_dir = true;
                        }
                        let (rect, icon_resp) =
                            ui.allocate_exact_size(egui::vec2(13.0, 11.0), egui::Sense::click());
                        if icon_resp.clicked() {
                            toggle_dir = true;
                        }
                        let tab_rect = egui::Rect::from_min_size(rect.min, egui::vec2(5.5, 2.5));
                        let body_rect = egui::Rect::from_min_size(
                            rect.min + egui::vec2(0.0, 2.5),
                            egui::vec2(13.0, 8.5),
                        );
                        let folder_col = if is_open { p.primary } else { p.on_surface_variant };
                        ui.painter().rect_filled(tab_rect, 1.0, folder_col);
                        ui.painter().rect_filled(body_rect, 1.5, folder_col);

                        if ui
                            .selectable_label(false, RichText::new(name).color(p.on_surface).size(12.0))
                            .clicked()
                        {
                            toggle_dir = true;
                        }
                    });
                    if toggle_dir {
                        if expanded_dirs.contains(rel_path) {
                            expanded_dirs.remove(rel_path);
                        } else {
                            expanded_dirs.insert(rel_path.clone());
                        }
                    }
                    if is_open {
                        Self::render_explorer_nodes(
                            ui,
                            children,
                            depth + 1,
                            expanded_dirs,
                            active_path,
                            git_statuses,
                            p,
                            force_expand,
                            clicked_file,
                            delete_target,
                        );
                    }
                }
                ExplorerNode::File(file) => {
                    let is_active = active_path.is_some_and(|ap| ap == file.abs_path);
                    let icon_color = match file.kind {
                        SfFileKind::ApexClass => p.primary,
                        SfFileKind::ApexTrigger => p.secondary,
                        SfFileKind::FlowMetadata => Color32::from_rgb(0xD2, 0xA8, 0xFF),
                        SfFileKind::LwcComponent => p.warning,
                        SfFileKind::ConfigJson => p.success,
                        _ => p.on_surface_variant,
                    };
                    let git_ch = git_statuses.get(&file.rel_path).copied();
                    let row_bg = if is_active { p.surface_high } else { Color32::TRANSPARENT };

                    egui::Frame::new()
                        .fill(row_bg)
                        .corner_radius(CornerRadius::same(2))
                        .inner_margin(Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add_space(indent + 12.0);
                                ui.monospace(RichText::new(file.kind.icon()).color(icon_color).size(11.0));
                                let name_color = if is_active { p.on_surface } else { p.on_surface_variant };
                                let resp = ui.selectable_label(
                                    false,
                                    RichText::new(&file.name).monospace().color(name_color).size(12.0),
                                );
                                if resp.clicked() {
                                    *clicked_file = Some(file.clone());
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Delete File").clicked() {
                                        *delete_target = Some(file.clone());
                                        ui.close_menu();
                                    }
                                });
                                if let Some(ch) = git_ch {
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let ch_col = if ch == 'A' { p.success } else { p.warning };
                                        ui.monospace(RichText::new(ch.to_string()).color(ch_col).strong().size(11.0));
                                    });
                                }
                            });
                        });
                }
            }
        }
    }

    fn render_buffer_pane(
        ui: &mut egui::Ui,
        buf: &mut OpenBuffer,
        workspace_root: &PathBuf,
        dark_mode: bool,
        p: CobaltForgePalette,
        find_open: bool,
        find_query: &str,
        find_regex: bool,
        find_case: bool,
        dap_state: &mut DapState,
        logs: &mut Vec<String>,
        should_save: &mut bool,
    ) {
        egui::Frame::new()
            .fill(p.surface_lowest)
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.monospace(RichText::new(&buf.file.rel_path).color(p.on_surface_variant).size(11.5));
                    if buf.dirty && ui.button("Save (Ctrl+S)").clicked() {
                        *should_save = true;
                    }
                    if buf.file.kind == SfFileKind::FlowMetadata {
                        ui.checkbox(&mut buf.show_flow_preview, "Flow Graph");
                    }
                    if find_open && !find_query.is_empty() {
                        let hits = find_in_text(&buf.buf.text_cache, find_query, find_regex, find_case);
                        ui.monospace(RichText::new(format!("{} match(es)", hits.len())).color(p.secondary).size(11.0));
                    }
                });

                if buf.file.kind == SfFileKind::FlowMetadata && buf.show_flow_preview {
                    ui.add_space(4.0);
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (i, node) in buf.flow_nodes.iter().enumerate() {
                                egui::Frame::group(ui.style())
                                    .fill(p.surface_container)
                                    .stroke(Stroke::new(1.0_f32, p.primary))
                                    .show(ui, |ui| {
                                        ui.small(RichText::new(node.tag.to_uppercase()).color(p.secondary));
                                        ui.strong(&node.label);
                                        ui.weak(&node.name);
                                    });
                                if i + 1 < buf.flow_nodes.len() {
                                    ui.label(RichText::new("->").color(p.primary));
                                }
                            }
                        });
                    });
                    ui.separator();
                }

                // Inline Diagnostic Banner if file has warnings/errors
                if let Some(first_diag) = buf.diagnostics.first() {
                    let diag_col = if first_diag.severity == "error" { p.error } else { p.warning };
                    egui::Frame::new()
                        .fill(p.surface_container)
                        .stroke(Stroke::new(1.0_f32, diag_col))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.monospace(
                                RichText::new(format!("L{}: {}", first_diag.line, first_diag.message))
                                    .color(diag_col)
                                    .size(11.5),
                            );
                        });
                    ui.add_space(4.0);
                }

                egui::ScrollArea::both().show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        // Left Gutter: Breakpoints + Line Numbers + Git Diff Marker
                        let line_total = buf.buf.line_count();
                        ui.vertical(|ui| {
                            ui.set_min_width(48.0);
                            for line_no in 1..=line_total {
                                let has_bp = buf.buf.breakpoints.contains(&line_no);
                                let gutter_mark = buf.buf.git_gutter.get(&line_no).copied();
                                ui.horizontal(|ui| {
                                    let bp_label = if has_bp { "●" } else { " " };
                                    let bp_col = if has_bp { p.error } else { p.on_surface_variant };
                                    if ui
                                        .add(
                                            egui::Button::new(RichText::new(bp_label).color(bp_col).monospace().size(11.0))
                                                .frame(false),
                                        )
                                        .on_hover_text("Toggle DAP Breakpoint")
                                        .clicked()
                                    {
                                        buf.buf.toggle_breakpoint(line_no);
                                        dap_state.status = format!(
                                            "Breakpoints: {} active",
                                            buf.buf.breakpoints.len()
                                        );
                                    }
                                    ui.monospace(
                                        RichText::new(format!("{line_no:>3}"))
                                            .color(p.on_surface_variant)
                                            .size(11.5),
                                    );
                                    let bar = match gutter_mark {
                                        Some(GutterKind::Added) => ("|", p.success),
                                        Some(GutterKind::Modified) => ("|", p.warning),
                                        None => (" ", Color32::TRANSPARENT),
                                    };
                                    ui.monospace(RichText::new(bar.0).color(bar.1).strong().size(11.5));
                                });
                            }
                        });

                        // Rope-backed Syntax-Highlighted Code Editor
                        let prev = buf.buf.text_cache.clone();
                        let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                            let mut job = highlight_code(text, dark_mode, 13.0);
                            job.wrap.max_width = wrap_width;
                            ui.fonts(|f| f.layout_job(job))
                        };
                        let resp = ui.add(
                            egui::TextEdit::multiline(&mut buf.buf.text_cache)
                                .font(egui::TextStyle::Monospace)
                                .code_editor()
                                .desired_width(f32::INFINITY)
                                .layouter(&mut layouter),
                        );
                        if resp.changed() {
                            buf.buf.apply_edit(prev);
                            buf.dirty = true;
                            write_wal(workspace_root, &buf.file.rel_path, &buf.buf.text_cache);
                            buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                            buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                            buf.diagnostics.extend(run_local_metadata_preflight(
                                workspace_root,
                                &buf.file.rel_path,
                                &buf.buf.text_cache,
                            ));
                            logs.truncate(500);
                        }
                    });
                });
            });
    }
}

impl eframe::App for SfAgentIdeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_bridge_events(ctx);
        let p = apply_cobalt_forge_visuals(ctx, self.dark_mode);

        // Keyboard shortcuts
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::S)) {
            self.save_active_buffer();
        }
        if ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::P))
            || ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::P))
        {
            self.cmd_palette_open = !self.cmd_palette_open;
            self.cmd_query.clear();
            self.cmd_selected_idx = 0;
        }
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::F)) {
            self.left_tab = LeftTab::Search;
        } else if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F)) {
            self.find_open = !self.find_open;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
            if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                if buf.buf.undo() {
                    buf.dirty = true;
                }
            }
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Y)) {
            if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                if buf.buf.redo() {
                    buf.dirty = true;
                }
            }
        }
        if self.cmd_palette_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.cmd_palette_open = false;
        }

        self.render_top_bar(ctx, p);
        self.render_status_bar(ctx, p);

        // Left Pane: Explorer | Search | Git | Outline
        egui::SidePanel::left("explorer_panel")
            .resizable(true)
            .default_width(255.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_low)
                    .inner_margin(Margin::same(8))
                    .stroke(Stroke::new(1.0_f32, p.outline_variant)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (tab, label) in [
                        (LeftTab::Explorer, "EXPLORER"),
                        (LeftTab::Search, "SEARCH"),
                        (LeftTab::Git, "GIT"),
                        (LeftTab::Outline, "OUTLINE"),
                    ] {
                        let active = self.left_tab == tab;
                        let title = if tab == LeftTab::Git && !self.git_summary.changes.is_empty() {
                            format!("GIT({})", self.git_summary.changes.len())
                        } else {
                            label.to_string()
                        };
                        if ui
                            .selectable_label(
                                active,
                                RichText::new(title)
                                    .color(if active { p.primary } else { p.on_surface_variant })
                                    .strong()
                                    .size(11.0),
                            )
                            .clicked()
                        {
                            self.left_tab = tab;
                        }
                    }
                });
                ui.add_space(4.0);

                // Git Branch Summary Footer
                egui::TopBottomPanel::bottom("explorer_git_footer")
                    .exact_height(26.0)
                    .frame(
                        egui::Frame::new()
                            .fill(p.surface_low)
                            .inner_margin(Margin::symmetric(4, 4))
                            .stroke(Stroke::new(1.0_f32, p.outline_variant)),
                    )
                    .show_inside(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.monospace(
                                RichText::new(format!("git: {}", self.git_summary.branch))
                                    .color(p.on_surface_variant)
                                    .size(11.5),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.monospace(
                                    RichText::new(format!(
                                        "{}M {}A",
                                        self.git_summary.modified_count, self.git_summary.added_count
                                    ))
                                    .color(p.warning)
                                    .size(11.0),
                                );
                            });
                        });
                    });

                match self.left_tab {
                    LeftTab::Explorer => {
                        ui.horizontal(|ui| {
                            if ui.small_button("+ File").clicked() && !self.new_item_name.trim().is_empty() {
                                let rel = self.new_item_name.trim().to_string();
                                let target = self.workspace_root.join(&rel);
                                if let Some(parent) = target.parent() {
                                    let _ = fs::create_dir_all(parent);
                                }
                                if fs::write(&target, "").is_ok() {
                                    self.new_item_name.clear();
                                    self.files = scan_workspace_files(&self.workspace_root, 600);
                                    self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                                }
                            }
                            if ui.small_button("+ Dir").clicked() && !self.new_item_name.trim().is_empty() {
                                let target = self.workspace_root.join(self.new_item_name.trim());
                                if fs::create_dir_all(target).is_ok() {
                                    self.new_item_name.clear();
                                }
                            }
                            if ui.small_button("Collapse").clicked() {
                                self.expanded_dirs.clear();
                            }
                        });
                        if self.is_sfdx {
                            ui.horizontal(|ui| {
                                for (btn, kind) in [
                                    ("+ Class", "apex-class"),
                                    ("+ Trigger", "apex-trigger"),
                                    ("+ LWC", "lwc"),
                                ] {
                                    if ui.small_button(btn).clicked() && !self.new_item_name.trim().is_empty() {
                                        let name = self.new_item_name.trim().to_string();
                                        match scaffold_salesforce_component(
                                            &self.workspace_root,
                                            kind,
                                            &name,
                                            Some("Account"),
                                        ) {
                                            Ok(rel_created) => {
                                                self.logs.push(format!("[sf-scaffold] Oprettet {rel_created}"));
                                                self.new_item_name.clear();
                                                self.files = scan_workspace_files(&self.workspace_root, 600);
                                                self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                                                if let Some(entry) = self.files.iter().find(|f| f.rel_path == rel_created).cloned() {
                                                    self.open_file(entry);
                                                }
                                            }
                                            Err(e) => self.logs.push(format!("[sf-scaffold] Fejl: {e}")),
                                        }
                                    }
                                }
                            });
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_item_name)
                                .desired_width(f32::INFINITY)
                                .hint_text("New file/folder path..."),
                        );
                        let filter_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.file_filter)
                                .desired_width(f32::INFINITY)
                                .hint_text("Filter (.cls, .flow, .json)..."),
                        );
                        if filter_resp.changed() {
                            self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                        }
                        ui.separator();

                        let mut clicked_file: Option<WorkspaceFile> = None;
                        let mut delete_target: Option<WorkspaceFile> = None;
                        let active_path = self.open_buffers.get(self.active_tab).map(|b| b.file.abs_path.clone());
                        let force_expand = !self.file_filter.trim().is_empty();

                        egui::ScrollArea::vertical().show(ui, |ui| {
                            Self::render_explorer_nodes(
                                ui,
                                &self.explorer_tree,
                                0,
                                &mut self.expanded_dirs,
                                active_path.as_deref(),
                                &self.git_summary.statuses,
                                p,
                                force_expand,
                                &mut clicked_file,
                                &mut delete_target,
                            );
                        });

                        if let Some(del) = delete_target {
                            if fs::remove_file(&del.abs_path).is_ok() {
                                self.logs.push(format!("[explorer] Deleted {}", del.rel_path));
                                self.files = scan_workspace_files(&self.workspace_root, 600);
                                self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                            }
                        }
                        if let Some(f) = clicked_file {
                            self.active_diff = None;
                            self.open_file(f);
                        }
                    }
                    LeftTab::Search => {
                        ui.label(RichText::new("GLOBAL SEARCH (.gitignore aware)").color(p.on_surface_variant).size(11.0));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.global_query)
                                .desired_width(f32::INFINITY)
                                .hint_text("Search across workspace..."),
                        );
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.global_regex, "Regex");
                            ui.checkbox(&mut self.global_case, "Case");
                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Search")).clicked() {
                                self.busy_task = Some("global search".to_string());
                                spawn_project_search(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    self.global_query.clone(),
                                    self.global_regex,
                                    self.global_case,
                                );
                            }
                        });
                        ui.separator();
                        let results = self.global_results.clone();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            for m in results {
                                let label = format!("{}:{}  {}", m.rel_path, m.line, m.preview);
                                if ui.selectable_label(false, RichText::new(label).monospace().size(11.0)).clicked() {
                                    self.open_file(WorkspaceFile {
                                        name: m.rel_path.rsplit('/').next().unwrap_or(&m.rel_path).to_string(),
                                        rel_path: m.rel_path,
                                        abs_path: m.abs_path,
                                        kind: SfFileKind::Other,
                                    });
                                }
                            }
                        });
                    }
                    LeftTab::Git => {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Branch:").color(p.on_surface_variant).size(11.5));
                            let mut target_branch = self.git_summary.branch.clone();
                            egui::ComboBox::from_id_salt("git_branch_select")
                                .selected_text(&self.git_summary.branch)
                                .show_ui(ui, |ui| {
                                    for br in &self.git_summary.branches {
                                        ui.selectable_value(&mut target_branch, br.clone(), br);
                                    }
                                });
                            if target_branch != self.git_summary.branch && self.busy_task.is_none() {
                                self.busy_task = Some(format!("git checkout {target_branch}"));
                                spawn_git_command(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    vec!["checkout".into(), target_branch],
                                );
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_branch_name)
                                    .desired_width(130.0)
                                    .hint_text("New branch..."),
                            );
                            if ui
                                .add_enabled(
                                    self.busy_task.is_none() && !self.new_branch_name.trim().is_empty(),
                                    egui::Button::new("Create"),
                                )
                                .clicked()
                            {
                                let br = self.new_branch_name.trim().to_string();
                                self.new_branch_name.clear();
                                self.busy_task = Some(format!("git checkout -b {br}"));
                                spawn_git_command(
                                    self.tx.clone(),
                                    self.workspace_root.clone(),
                                    vec!["checkout".into(), "-b".into(), br],
                                );
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Pull")).clicked() {
                                self.busy_task = Some("git pull".to_string());
                                spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["pull".into()]);
                            }
                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Push")).clicked() {
                                self.busy_task = Some("git push".to_string());
                                spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["push".into()]);
                            }
                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Stage All")).clicked() {
                                self.busy_task = Some("git add -A".to_string());
                                spawn_git_command(self.tx.clone(), self.workspace_root.clone(), vec!["add".into(), "-A".into()]);
                            }
                        });
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.commit_message)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text("Commit message..."),
                        );
                        ui.add_space(4.0);
                        let can_commit = self.busy_task.is_none() && !self.commit_message.trim().is_empty();
                        if ui
                            .add_enabled(
                                can_commit,
                                egui::Button::new(RichText::new("Commit Staged").color(p.on_primary).strong())
                                    .fill(p.primary_container),
                            )
                            .clicked()
                        {
                            let msg = self.commit_message.trim().to_string();
                            self.commit_message.clear();
                            self.busy_task = Some("git commit".to_string());
                            spawn_git_command(
                                self.tx.clone(),
                                self.workspace_root.clone(),
                                vec!["commit".into(), "-m".into(), msg],
                            );
                        }
                        ui.separator();

                        let changes = self.git_summary.changes.clone();
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            if changes.is_empty() {
                                ui.weak("Working tree clean.");
                            }
                            for ch in changes {
                                ui.horizontal(|ui| {
                                    let badge_col = if ch.status == 'A' {
                                        p.success
                                    } else if ch.status == 'D' {
                                        p.error
                                    } else {
                                        p.warning
                                    };
                                    ui.monospace(RichText::new(ch.status.to_string()).color(badge_col).strong().size(11.0));
                                    let short = ch.path.rsplit('/').next().unwrap_or(&ch.path);
                                    if ui
                                        .selectable_label(false, RichText::new(short).monospace().size(11.5))
                                        .on_hover_text(&ch.path)
                                        .clicked()
                                        && self.busy_task.is_none()
                                    {
                                        self.busy_task = Some("git diff".to_string());
                                        spawn_git_diff(self.tx.clone(), self.workspace_root.clone(), ch.path.clone(), ch.staged);
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button("x").on_hover_text("Discard changes").clicked()
                                            && self.busy_task.is_none()
                                        {
                                            self.busy_task = Some("git discard".to_string());
                                            spawn_git_command(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                vec!["checkout".into(), "--".into(), ch.path.clone()],
                                            );
                                        }
                                        let btn_lbl = if ch.staged { "-" } else { "+" };
                                        if ui
                                            .small_button(btn_lbl)
                                            .on_hover_text(if ch.staged { "Unstage" } else { "Stage" })
                                            .clicked()
                                            && self.busy_task.is_none()
                                        {
                                            self.busy_task = Some("git stage".to_string());
                                            let args = if ch.staged {
                                                vec!["reset".into(), "HEAD".into(), "--".into(), ch.path.clone()]
                                            } else {
                                                vec!["add".into(), "--".into(), ch.path.clone()]
                                            };
                                            spawn_git_command(self.tx.clone(), self.workspace_root.clone(), args);
                                        }
                                    });
                                });
                            }
                        });
                    }
                    LeftTab::Outline => {
                        ui.label(RichText::new("FILE SYMBOLS").color(p.on_surface_variant).strong().size(11.0));
                        ui.separator();
                        if let Some(buf) = self.open_buffers.get(self.active_tab) {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                if buf.symbols.is_empty() {
                                    ui.weak("No Apex/JS symbols in active file.");
                                }
                                for sym in &buf.symbols {
                                    ui.horizontal(|ui| {
                                        ui.monospace(RichText::new(sym.kind).color(p.secondary).size(10.5));
                                        ui.monospace(RichText::new(format!("L{} {}", sym.line, sym.label)).size(11.5));
                                    });
                                }
                            });
                        } else {
                            ui.weak("Open a file to inspect symbols.");
                        }
                    }
                }
            });

        // Right Drawer: Agent-First Control & Routing Panel
        egui::SidePanel::right("agent_panel")
            .resizable(true)
            .default_width(360.0)
            .frame(
                egui::Frame::new()
                    .fill(p.surface_low)
                    .inner_margin(Margin::same(12))
                    .stroke(Stroke::new(1.0_f32, p.outline_variant)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Agent Control & Routing").color(p.on_surface).strong().size(14.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let total_tok: u64 = self.agent_steps.iter().map(|s| s.tokens).sum();
                        let tok_label = format!("{:.1}k tok", total_tok as f64 / 1000.0);
                        ui.monospace(RichText::new(tok_label).color(p.secondary).size(11.5));
                    });
                });
                ui.add_space(6.0);

                egui::Frame::new()
                    .fill(p.surface_lowest)
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(4))
                    .show(ui, |ui| {
                        ui.columns(3, |cols| {
                            for (idx, flow) in ["SDD", "System Design", "Build on the Go"].iter().enumerate() {
                                let selected = self.selected_flow == *flow;
                                let text = RichText::new(*flow)
                                    .size(11.5)
                                    .color(if selected { p.primary } else { p.on_surface_variant });
                                if cols[idx].selectable_label(selected, text).clicked() {
                                    self.selected_flow = (*flow).to_string();
                                }
                            }
                        });
                    });

                ui.add_space(6.0);
                if let Some(cfg) = &self.routing_config {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Profile:").color(p.on_surface_variant).size(12.0));
                        let mut names: Vec<String> = cfg.profiles.keys().cloned().collect();
                        names.sort();
                        let prev_prof = self.selected_profile.clone();
                        egui::ComboBox::from_id_salt("profile_select")
                            .selected_text(&self.selected_profile)
                            .show_ui(ui, |ui| {
                                for name in names {
                                    ui.selectable_value(&mut self.selected_profile, name.clone(), name);
                                }
                            });
                        if self.selected_profile != prev_prof {
                            self.persisted_state.selected_profile = Some(self.selected_profile.clone());
                            save_ide_state(&self.persisted_state);
                        }
                        ui.checkbox(&mut self.agent_live_cli, "Live CLI");
                    });
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("LIVE AGENT SWARM").color(p.on_surface_variant).strong().size(11.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let active = self.agent_steps.len();
                        ui.monospace(RichText::new(format!("{active}/5 active")).color(p.success).size(11.0));
                    });
                });
                ui.add_space(4.0);

                egui::ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                    let roles = ["planner", "architect", "developer", "tester", "reviewer"];
                    for role in roles {
                        let step = self.agent_steps.iter().find(|s| s.role == role);
                        let is_running = step.is_some_and(|s| s.status == "running");
                        let border_color = if is_running { p.primary } else { p.outline_variant };
                        let bg_color = if is_running { p.surface_high } else { p.surface_container };

                        egui::Frame::new()
                            .fill(bg_color)
                            .stroke(Stroke::new(1.0_f32, border_color))
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::same(8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let title = format!("{}{}", &role[..1].to_uppercase(), &role[1..]);
                                    ui.label(RichText::new(title).color(p.on_surface).strong().size(13.0));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let (status_txt, status_col) = match step.map(|s| s.status.as_str()) {
                                            Some("done") => ("Done", p.success),
                                            Some("running") => ("Streaming", p.secondary),
                                            _ => ("Ready", p.on_surface_variant),
                                        };
                                        ui.monospace(RichText::new(status_txt).color(status_col).size(11.5));
                                    });
                                });
                                let default_model = self
                                    .routing_config
                                    .as_ref()
                                    .and_then(|c| c.profiles.get(&self.selected_profile))
                                    .and_then(|prof| prof.role_defaults.get(role).or(Some(&prof.global_default)))
                                    .map(String::as_str)
                                    .unwrap_or("fusion");
                                let rule_line = if let Some(s) = step {
                                    format!("rule: {} -> {}", s.rule, s.model)
                                } else {
                                    format!("rule: role_default:{role} -> {default_model}")
                                };
                                ui.monospace(RichText::new(rule_line).color(p.on_surface_variant).size(11.0));
                            });
                        ui.add_space(4.0);
                    }
                });

                ui.separator();
                ui.label(RichText::new("Swarm Prompt").color(p.on_surface_variant).size(12.0));
                ui.add(
                    egui::TextEdit::multiline(&mut self.agent_prompt)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.monospace(
                        RichText::new(format!("Profile: {}", self.selected_profile))
                            .color(p.on_surface_variant)
                            .size(11.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = egui::Button::new(
                            RichText::new("Dispatch Swarm").color(p.on_primary).strong().size(12.0),
                        )
                        .fill(p.primary_container);
                        if ui.add_enabled(self.busy_task.is_none(), btn).clicked() {
                            self.dispatch_agent();
                        }
                    });
                });
            });

        // Center Pane: Tabbed Editor + Split View + Find/Replace + Interactive PTY Terminal
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.surface_lowest).inner_margin(Margin::same(0)))
            .show(ctx, |ui| {
                // Bottom PTY / Problems / Tests / Debugger inside Center Pane
                if self.show_terminal {
                    egui::TopBottomPanel::bottom("center_pty_panel")
                        .resizable(true)
                        .default_height(185.0)
                        .frame(
                            egui::Frame::new()
                                .fill(p.surface_low)
                                .inner_margin(Margin::same(8))
                                .stroke(Stroke::new(1.0_f32, p.outline_variant)),
                        )
                        .show_inside(ui, |ui| {
                            ui.horizontal(|ui| {
                                let probs = self.total_problem_count();
                                    let total_discovered: usize = self.test_suites.iter().map(|s| s.tests.len()).sum();
                                    let failed_discovered: usize = self
                                        .test_suites
                                        .iter()
                                        .flat_map(|s| s.tests.iter())
                                        .filter(|t| t.status == TestStatus::Failed)
                                        .count();
                                    let test_tab_label = if failed_discovered > 0 {
                                        format!("Test Suite ({total_discovered}, {failed_discovered} fail)")
                                    } else {
                                        format!("Test Suite ({total_discovered})")
                                    };
                                    for (tab, label) in [
                                    (BottomTab::Terminal, "PTY Terminal".to_string()),
                                    (BottomTab::Problems, format!("Problems ({probs})")),
                                    (BottomTab::Tests, test_tab_label),
                                    (BottomTab::Debugger, "Debugger (DAP)".to_string()),
                                    (BottomTab::SfDevTools, "SF DevTools".to_string()),
                                ] {
                                    let active = self.bottom_tab == tab;
                                    if ui
                                        .selectable_label(
                                            active,
                                            RichText::new(label)
                                                .color(if active { p.primary } else { p.on_surface_variant })
                                                .strong()
                                                .size(11.5),
                                        )
                                        .clicked()
                                    {
                                        self.bottom_tab = tab;
                                    }
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if let Some(task) = &self.busy_task {
                                        ui.spinner();
                                        ui.monospace(RichText::new(task).color(p.secondary).size(11.0));
                                    } else if self.bottom_tab == BottomTab::Tests {
                                        if ui.small_button("Run Local Tests").clicked() && self.busy_task.is_none() {
                                            self.busy_task = Some("sf apex run test".to_string());
                                            spawn_sf_apex_tests(
                                                self.tx.clone(),
                                                self.workspace_root.clone(),
                                                self.selected_org.clone(),
                                            );
                                        }
                                    } else if self.bottom_tab == BottomTab::Terminal {
                                        if ui.small_button("+ Shell").clicked() {
                                            let idx = self.pty_sessions.len() + 1;
                                            if let Ok(pty) = PtyTerminalSession::spawn(format!("pwsh-{idx}"), &self.workspace_root) {
                                                self.pty_sessions.push(pty);
                                                self.active_pty = self.pty_sessions.len() - 1;
                                            }
                                        }
                                    }
                                });
                            });
                            ui.separator();

                            match self.bottom_tab {
                                BottomTab::Terminal => {
                                    if !self.pty_sessions.is_empty() {
                                        ui.horizontal(|ui| {
                                            for (idx, sess) in self.pty_sessions.iter().enumerate() {
                                                if ui.selectable_label(idx == self.active_pty, &sess.title).clicked() {
                                                    self.active_pty = idx;
                                                }
                                            }
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.small_button("Ctrl+C").clicked() {
                                                    if let Some(s) = self.pty_sessions.get(self.active_pty) {
                                                        s.send_ctrl_c();
                                                    }
                                                }
                                            });
                                        });
                                        if let Some(sess) = self.pty_sessions.get(self.active_pty) {
                                            let text = sess.output.lock().map(|g| g.clone()).unwrap_or_default();
                                            egui::ScrollArea::vertical().max_height(95.0).stick_to_bottom(true).show(ui, |ui| {
                                                ui.monospace(RichText::new(text).color(p.on_surface).size(11.5));
                                            });
                                            ui.horizontal(|ui| {
                                                let resp = ui.add(
                                                    egui::TextEdit::singleline(&mut self.pty_input)
                                                        .desired_width(ui.available_width() - 60.0)
                                                        .hint_text("Type shell command and press Enter..."),
                                                );
                                                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                                if enter || ui.button("Run").clicked() {
                                                    let cmd = self.pty_input.trim().to_string();
                                                    if !cmd.is_empty() {
                                                        sess.send_line(&cmd);
                                                        self.pty_input.clear();
                                                    }
                                                    resp.request_focus();
                                                }
                                            });
                                        }
                                    } else {
                                        egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                                            for line in &self.logs {
                                                ui.monospace(RichText::new(line).color(p.on_surface).size(12.0));
                                            }
                                        });
                                    }
                                }
                                BottomTab::Problems => {
                                    egui::ScrollArea::vertical().show(ui, |ui| {
                                        let mut any = false;
                                        for buf in &self.open_buffers {
                                            for d in &buf.diagnostics {
                                                any = true;
                                                let col = if d.severity == "error" { p.error } else { p.warning };
                                                ui.monospace(
                                                    RichText::new(format!("[{}] {}:{} — {}", d.severity, d.file, d.line, d.message))
                                                        .color(col)
                                                        .size(11.5),
                                                );
                                            }
                                        }
                                        if !any {
                                            ui.monospace(RichText::new("No problems detected in open buffers.").color(p.success).size(12.0));
                                        }
                                    });
                                }
                                BottomTab::Tests => {
                                    let all_tests: Vec<_> = self.test_suites.iter().flat_map(|s| s.tests.iter()).collect();
                                    let passed_n = all_tests.iter().filter(|t| t.status == TestStatus::Passed).count();
                                    let failed_n = all_tests.iter().filter(|t| t.status == TestStatus::Failed).count();
                                    let pending_n = all_tests.iter().filter(|t| t.status == TestStatus::Pending).count();

                                    ui.horizontal(|ui| {
                                        if ui.small_button("Discover").clicked() {
                                            self.test_suites = discover_workspace_tests(&self.workspace_root, &self.files);
                                        }
                                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("▶ Run All").small()).clicked() {
                                            let fw = self
                                                .test_suites
                                                .first()
                                                .map(|s| s.framework)
                                                .unwrap_or(if self.is_sfdx { TestFramework::Apex } else { TestFramework::VitestJest });
                                            for s in &mut self.test_suites {
                                                if s.framework == fw {
                                                    for t in &mut s.tests {
                                                        t.status = TestStatus::Running;
                                                    }
                                                }
                                            }
                                            self.busy_task = Some(format!("Run {} tests", fw.label()));
                                            spawn_run_unit_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone(), fw, None);
                                        }
                                        if ui.add_enabled(self.busy_task.is_none() && failed_n > 0, egui::Button::new("↻ Run Failed").small()).clicked() {
                                            if let Some(failed_suite) = self.test_suites.iter().find(|s| s.tests.iter().any(|t| t.status == TestStatus::Failed)) {
                                                let fw = failed_suite.framework;
                                                let filter = if fw == TestFramework::Apex {
                                                    Some(failed_suite.name.clone())
                                                } else {
                                                    Some(failed_suite.rel_path.clone())
                                                };
                                                self.busy_task = Some(format!("Re-run {}", failed_suite.name));
                                                spawn_run_unit_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone(), fw, filter);
                                            }
                                        }
                                        ui.separator();
                                        ui.label(RichText::new(format!("✓ {passed_n}")).color(p.success).size(11.5));
                                        ui.label(RichText::new(format!("✕ {failed_n}")).color(if failed_n > 0 { p.error } else { p.on_surface_variant }).size(11.5));
                                        ui.label(RichText::new(format!("○ {pending_n}")).color(p.on_surface_variant).size(11.5));
                                        ui.separator();
                                        ui.selectable_value(&mut self.test_status_filter, None, "All");
                                        ui.selectable_value(&mut self.test_status_filter, Some(TestStatus::Failed), "Failed");
                                        ui.selectable_value(&mut self.test_status_filter, Some(TestStatus::Passed), "Passed");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.test_filter_text)
                                                .hint_text("Filter tests...")
                                                .desired_width(140.0),
                                        );
                                    });
                                    ui.separator();

                                    let mut jump_to: Option<(String, usize)> = None;
                                    let mut run_target: Option<(TestFramework, String, String)> = None;
                                    let filter_q = self.test_filter_text.to_lowercase();

                                    ui.columns(2, |cols| {
                                        cols[0].vertical(|ui| {
                                            egui::ScrollArea::vertical().id_salt("test_tree_scroll").max_height(150.0).show(ui, |ui| {
                                                if self.test_suites.is_empty() {
                                                    ui.monospace(RichText::new("Ingen unit tests fundet i workspace (@isTest, *.test.ts/js, #[test]).").color(p.on_surface_variant).size(11.5));
                                                }
                                                for suite in &self.test_suites {
                                                    let (sp, sf, st) = suite.counts();
                                                    let header = format!("[{}] {} ({}/{})", suite.framework.label(), suite.name, sp, st);
                                                    let suite_col = if sf > 0 { p.error } else if sp == st && st > 0 { p.success } else { p.on_surface };
                                                    ui.horizontal(|ui| {
                                                        if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("▶").small()).clicked() {
                                                            let target = if suite.framework == TestFramework::Apex {
                                                                suite.name.clone()
                                                            } else if suite.framework == TestFramework::Cargo {
                                                                suite.name.clone()
                                                            } else {
                                                                suite.rel_path.clone()
                                                            };
                                                            run_target = Some((suite.framework, target, suite.name.clone()));
                                                        }
                                                        egui::CollapsingHeader::new(RichText::new(header).color(suite_col).strong().size(11.5))
                                                            .id_salt(format!("suite_{}", suite.rel_path))
                                                            .default_open(sf > 0 || self.test_suites.len() <= 8)
                                                            .show(ui, |ui| {
                                                                for t in &suite.tests {
                                                                    if let Some(st_filter) = self.test_status_filter {
                                                                        if t.status != st_filter {
                                                                            continue;
                                                                        }
                                                                    }
                                                                    if !filter_q.is_empty() && !t.name.to_lowercase().contains(&filter_q) {
                                                                        continue;
                                                                    }
                                                                    let t_col = match t.status {
                                                                        TestStatus::Passed => p.success,
                                                                        TestStatus::Failed => p.error,
                                                                        TestStatus::Running => p.secondary,
                                                                        TestStatus::Skipped | TestStatus::Pending => p.on_surface_variant,
                                                                    };
                                                                    ui.horizontal(|ui| {
                                                                        if t.framework == TestFramework::Apex {
                                                                            if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("▶").small()).clicked() {
                                                                                run_target = Some((t.framework, format!("{}.{}", suite.name, t.name), t.id.clone()));
                                                                            }
                                                                        }
                                                                        let selected = self.selected_test_id.as_deref() == Some(t.id.as_str());
                                                                        let dur = if t.duration_ms > 0 { format!(" ({} ms)", t.duration_ms) } else { String::new() };
                                                                        let lbl = format!("{} {}{}", t.status.icon(), t.name, dur);
                                                                        if ui.selectable_label(selected, RichText::new(lbl).color(t_col).size(11.5)).clicked() {
                                                                            self.selected_test_id = Some(t.id.clone());
                                                                            if !t.rel_path.is_empty() {
                                                                                jump_to = Some((t.rel_path.clone(), t.line));
                                                                            }
                                                                        }
                                                                    });
                                                                }
                                                            });
                                                    });
                                                }
                                            });
                                        });

                                        cols[1].vertical(|ui| {
                                            egui::ScrollArea::vertical().id_salt("test_detail_scroll").max_height(150.0).show(ui, |ui| {
                                                if let Some(sel_id) = &self.selected_test_id {
                                                    if let Some(node) = self.test_suites.iter().flat_map(|s| s.tests.iter()).find(|t| &t.id == sel_id) {
                                                        ui.strong(format!("{} :: {}", node.suite_name, node.name));
                                                        ui.monospace(RichText::new(format!("Status: {:?}  |  Line: {}:{}", node.status, node.rel_path, node.line)).size(11.0));
                                                        if !node.message.is_empty() {
                                                            ui.monospace(RichText::new(&node.message).color(p.error).size(11.0));
                                                        }
                                                        if !node.stack_trace.is_empty() {
                                                            ui.monospace(RichText::new(&node.stack_trace).color(p.on_surface_variant).size(10.5));
                                                        }
                                                    }
                                                } else {
                                                    ui.label(RichText::new("Vælg en test for at se detaljer/stacktrace eller hoppe til koden.").color(p.on_surface_variant).size(11.5));
                                                }
                                                if !self.test_coverage.is_empty() {
                                                    ui.separator();
                                                    ui.strong("Apex Code Coverage");
                                                    for cov in &self.test_coverage {
                                                        let col = if cov.percent >= 75.0 { p.success } else { p.error };
                                                        ui.monospace(RichText::new(format!("{:<28} {:>5.1}% ({}/{})", cov.name, cov.percent, cov.covered_lines, cov.covered_lines + cov.uncovered_lines)).color(col).size(11.0));
                                                    }
                                                }
                                            });
                                        });
                                    });

                                    if let Some((fw, target, label)) = run_target {
                                        self.busy_task = Some(format!("Test {label}"));
                                        spawn_run_unit_tests(self.tx.clone(), self.workspace_root.clone(), self.selected_org.clone(), fw, Some(target));
                                    }
                                    if let Some((rel, line)) = jump_to {
                                        if let Some(entry) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
                                            self.open_file(entry);
                                            self.logs.push(format!("[test-suite] Åbnede {rel}:{line}"));
                                        }
                                    }
                                }
                                BottomTab::Debugger => {
                                    ui.monospace(RichText::new(&self.dap_state.status).color(p.primary).size(12.0));
                                    for buf in &self.open_buffers {
                                        if !buf.buf.breakpoints.is_empty() {
                                            let mut bps: Vec<usize> = buf.buf.breakpoints.iter().copied().collect();
                                            bps.sort();
                                            ui.monospace(format!("{}: lines {:?}", buf.file.rel_path, bps));
                                        }
                                    }
                                }
                                BottomTab::SfDevTools => {
                                    ui.horizontal(|ui| {
                                        ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::Soql, "SOQL Runner");
                                        ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::Describe, "SObject Describe");
                                        ui.selectable_value(&mut self.sf_devtool_tab, SfDevToolTab::AnonApex, "Anonymous Apex");
                                        ui.separator();
                                        ui.label("TestLevel:");
                                        egui::ComboBox::from_id_salt("deploy_test_level")
                                            .selected_text(&self.deploy_test_level)
                                            .width(140.0)
                                            .show_ui(ui, |ui| {
                                                for lvl in ["NoTestRun", "RunLocalTests", "RunAllTestsInOrg"] {
                                                    ui.selectable_value(&mut self.deploy_test_level, lvl.to_string(), lvl);
                                                }
                                            });
                                    });
                                    ui.separator();
                                    match self.sf_devtool_tab {
                                        SfDevToolTab::Soql => {
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::TextEdit::singleline(&mut self.soql_query)
                                                        .desired_width(520.0)
                                                        .font(egui::TextStyle::Monospace),
                                                );
                                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Run SOQL")).clicked() {
                                                    self.busy_task = Some("sf data query".to_string());
                                                    spawn_sf_soql_query(
                                                        self.tx.clone(),
                                                        self.workspace_root.clone(),
                                                        self.selected_org.clone(),
                                                        self.soql_query.clone(),
                                                    );
                                                }
                                            });
                                            if let Some(res) = &self.soql_result {
                                                ui.label(RichText::new(format!("Total records: {}", res.total_size)).color(p.secondary).size(11.0));
                                                egui::ScrollArea::both().max_height(130.0).show(ui, |ui| {
                                                    egui::Grid::new("soql_result_grid").striped(true).show(ui, |ui| {
                                                        for col in &res.columns {
                                                            ui.strong(col);
                                                        }
                                                        ui.end_row();
                                                        for row in &res.rows {
                                                            for cell in row {
                                                                ui.monospace(cell);
                                                            }
                                                            ui.end_row();
                                                        }
                                                    });
                                                });
                                            }
                                        }
                                        SfDevToolTab::Describe => {
                                            ui.horizontal(|ui| {
                                                ui.label("SObject:");
                                                ui.add(egui::TextEdit::singleline(&mut self.describe_sobject).desired_width(140.0));
                                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Describe")).clicked() {
                                                    self.busy_task = Some(format!("describe {}", self.describe_sobject));
                                                    spawn_sf_describe_sobject(
                                                        self.tx.clone(),
                                                        self.workspace_root.clone(),
                                                        self.selected_org.clone(),
                                                        self.describe_sobject.clone(),
                                                    );
                                                }
                                                ui.label("Filter:");
                                                ui.add(egui::TextEdit::singleline(&mut self.describe_filter).desired_width(160.0));
                                            });
                                            let filter_lower = self.describe_filter.to_lowercase();
                                            egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                                                for f in &self.describe_fields {
                                                    if !filter_lower.is_empty()
                                                        && !f.name.to_lowercase().contains(&filter_lower)
                                                        && !f.label.to_lowercase().contains(&filter_lower)
                                                    {
                                                        continue;
                                                    }
                                                    ui.monospace(format!("{} ({}) : {} [{}]", f.name, f.label, f.field_type, if f.custom { "custom" } else { "std" }));
                                                }
                                            });
                                        }
                                        SfDevToolTab::AnonApex => {
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    egui::TextEdit::multiline(&mut self.anon_apex_code)
                                                        .desired_rows(4)
                                                        .desired_width(480.0)
                                                        .font(egui::TextStyle::Monospace),
                                                );
                                                if ui.add_enabled(self.busy_task.is_none(), egui::Button::new("Execute Apex")).clicked() {
                                                    self.busy_task = Some("sf apex run".to_string());
                                                    spawn_sf_anon_apex(
                                                        self.tx.clone(),
                                                        self.workspace_root.clone(),
                                                        self.selected_org.clone(),
                                                        self.anon_apex_code.clone(),
                                                    );
                                                }
                                            });
                                            if !self.anon_apex_output.is_empty() {
                                                egui::ScrollArea::vertical().max_height(80.0).show(ui, |ui| {
                                                    ui.monospace(&self.anon_apex_output);
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        });
                }

                // Find & Replace Bar (Ctrl+F / Ctrl+H)
                if self.find_open {
                    egui::Frame::new()
                        .fill(p.surface_container)
                        .inner_margin(Margin::symmetric(10, 6))
                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.find_query)
                                        .desired_width(170.0)
                                        .hint_text("Find..."),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.replace_query)
                                        .desired_width(170.0)
                                        .hint_text("Replace..."),
                                );
                                ui.checkbox(&mut self.find_regex, "Regex");
                                ui.checkbox(&mut self.find_case, "Case");
                                if ui.button("Replace All").clicked() {
                                    if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                                        if let Ok((next, count)) = replace_all_in_text(
                                            &buf.buf.text_cache,
                                            &self.find_query,
                                            &self.replace_query,
                                            self.find_regex,
                                            self.find_case,
                                        ) {
                                            if count > 0 {
                                                let prev = buf.buf.text_cache.clone();
                                                buf.buf.text_cache = next;
                                                buf.buf.apply_edit(prev);
                                                buf.dirty = true;
                                            }
                                            self.logs.push(format!("[find] Replaced {count} occurrence(s)."));
                                        }
                                    }
                                }
                                if ui.small_button("Close").clicked() {
                                    self.find_open = false;
                                }
                            });
                        });
                }

                if let Some((diff_path, diff_text)) = self.active_diff.clone() {
                    let mut close_diff = false;
                    egui::Frame::new()
                        .fill(p.surface_low)
                        .inner_margin(Margin::symmetric(12, 6))
                        .stroke(Stroke::new(1.0_f32, p.outline_variant))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.monospace(RichText::new(format!("Git Diff: {diff_path}")).color(p.primary).strong().size(12.0));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Close Diff").clicked() {
                                        close_diff = true;
                                    }
                                });
                            });
                        });
                    if close_diff {
                        self.active_diff = None;
                    } else {
                        egui::ScrollArea::both().show(ui, |ui| {
                            for line in diff_text.lines() {
                                let col = if line.starts_with('+') && !line.starts_with("+++") {
                                    p.success
                                } else if line.starts_with('-') && !line.starts_with("---") {
                                    p.error
                                } else if line.starts_with("@@") {
                                    p.primary
                                } else {
                                    p.on_surface_variant
                                };
                                ui.monospace(RichText::new(line).color(col).size(12.0));
                            }
                        });
                        return;
                    }
                }

                if self.open_buffers.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("Select a file in the Explorer or press Ctrl+P").color(p.on_surface_variant));
                    });
                    return;
                }

                // Horizontal Editor Tabs + Split Toggle
                let mut close_idx: Option<usize> = None;
                egui::Frame::new()
                    .fill(p.surface_low)
                    .inner_margin(Margin::symmetric(8, 4))
                    .stroke(Stroke::new(1.0_f32, p.outline_variant))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for (idx, buf) in self.open_buffers.iter().enumerate() {
                                let title = if buf.dirty {
                                    format!("{} *", buf.file.name)
                                } else {
                                    buf.file.name.clone()
                                };
                                let active = idx == self.active_tab;
                                let text = RichText::new(title)
                                    .monospace()
                                    .size(12.0)
                                    .color(if active { p.primary } else { p.on_surface_variant });
                                if ui.selectable_label(active, text).on_hover_text(&buf.file.rel_path).clicked() {
                                    self.active_tab = idx;
                                }
                                if ui.small_button("×").clicked() {
                                    close_idx = Some(idx);
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let split_lbl = if self.split_tab.is_some() { "Close Split" } else { "Split" };
                                if ui.small_button(split_lbl).clicked() {
                                    if self.split_tab.is_some() {
                                        self.split_tab = None;
                                    } else if self.open_buffers.len() > 1 {
                                        self.split_tab = Some(if self.active_tab == 0 { 1 } else { 0 });
                                    } else {
                                        self.split_tab = Some(self.active_tab);
                                    }
                                }
                            });
                        });
                    });

                if let Some(idx) = close_idx {
                    self.open_buffers.remove(idx);
                    if self.active_tab >= self.open_buffers.len() && !self.open_buffers.is_empty() {
                        self.active_tab = self.open_buffers.len() - 1;
                    }
                    self.split_tab = None;
                    return;
                }

                let mut should_save = false;
                let dark_mode = self.dark_mode;
                let ws_root = self.workspace_root.clone();

                if let Some(split_idx) = self.split_tab.filter(|&i| i < self.open_buffers.len() && i != self.active_tab) {
                    let active_idx = self.active_tab;
                    ui.columns(2, |cols| {
                        Self::render_buffer_pane(
                            &mut cols[0],
                            &mut self.open_buffers[active_idx],
                            &ws_root,
                            dark_mode,
                            p,
                            self.find_open,
                            &self.find_query,
                            self.find_regex,
                            self.find_case,
                            &mut self.dap_state,
                            &mut self.logs,
                            &mut should_save,
                        );
                        Self::render_buffer_pane(
                            &mut cols[1],
                            &mut self.open_buffers[split_idx],
                            &ws_root,
                            dark_mode,
                            p,
                            self.find_open,
                            &self.find_query,
                            self.find_regex,
                            self.find_case,
                            &mut self.dap_state,
                            &mut self.logs,
                            &mut should_save,
                        );
                    });
                } else if let Some(buf) = self.open_buffers.get_mut(self.active_tab) {
                    Self::render_buffer_pane(
                        ui,
                        buf,
                        &ws_root,
                        dark_mode,
                        p,
                        self.find_open,
                        &self.find_query,
                        self.find_regex,
                        self.find_case,
                        &mut self.dap_state,
                        &mut self.logs,
                        &mut should_save,
                    );
                }

                if should_save {
                    self.save_active_buffer();
                }
            });

        self.render_command_palette(ctx, p);
    }
}
