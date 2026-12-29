mod bridge_handlers;
mod chrome;
mod editor_pane;
mod git_cockpit_ui;
mod modals;
mod sf_panels;
mod state;
mod update;

use modals::*;
use state::*;
use crate::agent::client::{AiProvider, LlmConfig};
use crate::agent::context::{ContextAssemblyInput, ContextBudget, assemble_context_packet};
use crate::agent::runtime::{
    AgentTurnHandle, AgentTurnRequest, spawn_agent_turn, spawn_ghost_suggestion, spawn_inline_ai,
    spawn_test_connection,
};
use crate::agent::memory::{AgentMemoryStore, MemoryLayer, render_memory_inspector};
use crate::agent::session::{
    AgentChangeSet, AgentMode, AgentTimelineEntry, FilePatchProposal, HarnessPackageItem,
    PendingToolApproval, SessionStore, ToolActivityItem, WorkspaceCheckpoint,
};
use crate::agent::tools::DiagnosticSnapshot;
use crate::agent::ui::{AiPanelViewState, render_ai_panel};
use crate::agent::workspace_ui::{
    RightPanelTab, render_agent_timeline, render_agent_workspace, render_batch_diff_review_modal,
};
use crate::apex_syntax::{HighlightLang, HighlightOverlay, apply_layout_overlays, highlight_code_for_file};
use crate::code_index::{CodeIndex, IndexedReference};
use crate::deploy_workflow::{
    DeployStep, DeployWorkflowState, SfDebugLogEntry, classify_salesforce_metadata,
    compute_apex_references, detect_metadata_dependencies,
};
use crate::editor::{
    CodeSymbol, CompletionItem, GutterKind, LineEnding, RopeBuffer, active_symbol_at_line,
    apply_auto_pair_edit, apply_quick_fix_to_text, apply_smart_enter, char_idx_to_line_col,
    clear_wal, collect_completions, compute_continuous_indent_levels, delete_lines_range,
    duplicate_line_at, extract_symbols, find_all_match_offsets, find_in_text,
    find_matching_bracket, find_symbol_definition_line, find_word_occurrences_bytes,
    format_document, indent_lines_range, insert_line_above_at, insert_line_below_at,
    line_to_char_idx, load_wal, move_lines_range, replace_all_in_text, toggle_line_comment_range,
    word_at_char_idx, word_prefix_at, write_wal,
};
use crate::harness_bridge::{
    BridgeEvent, FolderPickPurpose, HarnessCheckpointSummary,
    HarnessSpecSummary, IdePersistedState, RoutingConfigSummary, SObjectFieldInfo, SoqlResultData,
    list_harness_checkpoints_local, load_ide_state, load_routing_config, save_ide_state,
    spawn_create_project, spawn_git_apply_patch, spawn_git_blame, spawn_git_clone,
    spawn_git_command, spawn_git_diff, spawn_git_init, spawn_git_set_identity,
    spawn_harness_list_specs, spawn_pick_folder_for, spawn_pick_workspace_folder,
    spawn_run_unit_tests, spawn_sf_anon_apex, spawn_sf_apex_tests, spawn_sf_debug_logs,
    spawn_sf_deploy, spawn_sf_deploy_workflow, spawn_sf_describe_sobject, spawn_sf_org_list,
    spawn_sf_org_list_silent, spawn_sf_quick_deploy, spawn_sf_retrieve, start_file_watcher,
    validate_sf_file_target,
};
use billes_harness_adapter::{GateKind as HarnessGateKind, GateResponse as HarnessGateResponse};
use crate::lsp_dap::{
    DapAdapterKind, DapConsoleEntry, DapEvent, DapState, DiagnosticItem, LspClient, LspEvent,
    path_to_file_uri, run_local_diagnostics,
};
use crate::platform::{ExtensionRegistry, LanguageRegistry, LanguageServerStatus};
use crate::project_templates::{
    GitignorePreset, NewProjectOptions, ProjectTemplateKind, RustTemplateVariant,
    SfdxTemplateVariant, validate_project_name,
};
use crate::search::{ProjectSearchMatch, replace_across_project, spawn_project_search};
use crate::sf_devtools::{
    SfCliDeployOptions, SfDeployVerbosity, SfOrgEntry, create_missing_companion_meta,
    is_production_org, run_local_metadata_preflight, scaffold_salesforce_component,
};
use crate::terminal::PtyTerminalSession;
use crate::test_suite::{
    CoverageEntry, TestFramework, TestStatus, TestSuiteGroup, discover_workspace_tests,
};
use crate::theme::{
    CobaltForgePalette, ForgeDesignTokens, IdeThemePreset, apply_theme_visuals_with_motion,
};
use crate::ui_widgets::{
    ActivityIcon, DiffAction, DiffViewMode, ToastKind, ToastManager, WelcomeAction,
    modal_window_frame, paint_brand_mark, paint_down_arrow, paint_file_type_badge,
    paint_folder_icon, paint_git_branch_icon, paint_search_icon, paint_tree_chevron,
    paint_workspace_split_icon, render_activity_button, render_diff_viewer, render_kbd_chip,
    render_minimap, render_underline_tab, render_welcome_dashboard,
};
use crate::workspace::{
    ExplorerNode, FlowNodeSummary, GitSummary, SfFileKind, WorkspaceFile, build_explorer_tree,
    default_expanded_dirs, is_sfdx_project, load_git_summary, parse_flow_nodes, read_text_file,
    scan_workspace_files, write_text_file,
};
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, text::CCursor, text::CCursorRange};
use notify::RecommendedWatcher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};


type BlameLines = Vec<(String, String, String)>;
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
    explorer_show_filter: bool,
    explorer_show_internal: bool,
    explorer_create_kind: Option<&'static str>,

    open_buffers: Vec<OpenBuffer>,
    active_tab: usize,
    split_tab: Option<usize>,
    scratchpad_counter: usize,
    pending_goto_line: Option<usize>,
    jump_back_stack: Vec<(String, usize)>,
    jump_forward_stack: Vec<(String, usize)>,
    request_editor_focus: bool,

    // Appearance & layout
    theme_preset: IdeThemePreset,
    show_left_sidebar: bool,
    show_right_panel: bool,
    zen_mode: bool,
    show_minimap: bool,
    show_flow_panel: bool,
    word_wrap: bool,
    auto_save: bool,
    reduced_motion: bool,
    show_codelens: bool,
    show_ai_suggestions: bool,
    dismissed_ai_suggestion_file: Option<String>,
    editor_font_size: f32,
    diff_view_mode: DiffViewMode,
    settings_open: bool,
    settings_tab: usize,
    settings_search: String,
    welcome_clone_url: String,

    // New Project & Clone Repository modals
    new_project_open: bool,
    new_project_name: String,
    new_project_parent: String,
    new_project_kind: ProjectTemplateKind,
    new_project_sfdx_variant: SfdxTemplateVariant,
    new_project_sfdx_api: String,
    new_project_rust_variant: RustTemplateVariant,
    new_project_init_git: bool,
    new_project_gitignore: bool,
    new_project_initial_commit: bool,
    new_project_error: Option<String>,
    new_project_creating: bool,
    clone_modal_open: bool,
    clone_modal_url: String,
    clone_modal_parent: String,

    // Git setup state
    git_init_branch: String,
    git_init_gitignore: GitignorePreset,
    git_identity_name: String,
    git_identity_email: String,
    git_identity_global: bool,
    git_remote_name: String,
    git_remote_url: String,

    // Platform registries
    language_registry: LanguageRegistry,
    extension_registry: ExtensionRegistry,
    active_lsp_clients: HashMap<String, LspClient>,
    /// (request id, rel_path, identifier anchor char idx)
    lsp_pending_completion: Option<(i64, String, usize)>,
    /// (rel_path, identifier anchor char idx, items) from the last LSP completion response
    lsp_completion_cache: Option<(String, usize, Vec<CompletionItem>)>,
    /// Latest LSP-published diagnostics per rel_path
    lsp_diagnostics: HashMap<String, Vec<DiagnosticItem>>,
    /// Hash of the text last synced to the server per document URI
    lsp_synced_hash: HashMap<String, u64>,
    lsp_autostart_attempted: HashSet<String>,
    lsp_pending_hover: Option<(i64, String, usize)>,
    lsp_hover_popup: Option<(String, usize, String)>,
    lsp_pending_definition: Option<(i64, String)>,
    lsp_pending_references: Option<(i64, String)>,
    lsp_pending_signature: Option<(i64, String)>,
    lsp_signature_hint: Option<(String, String)>,

    // Find & Replace (Ctrl+F / Ctrl+H)
    find_open: bool,
    find_query: String,
    replace_query: String,
    find_regex: bool,
    find_case: bool,
    find_match_idx: usize,
    find_focus_requested: bool,
    replace_focus_requested: bool,
    pending_select_range: Option<(usize, usize)>,

    // Inline Autocomplete (Ctrl+Space)
    autocomplete_open: bool,
    autocomplete_items: Vec<CompletionItem>,
    autocomplete_idx: usize,
    autocomplete_prefix_start: usize,

    // Global Search & Replace (Ctrl+Shift+F)
    global_query: String,
    global_replace_query: String,
    global_regex: bool,
    global_case: bool,
    global_results: Vec<ProjectSearchMatch>,

    // Agent & Routing state
    routing_config: Option<RoutingConfigSummary>,
    selected_profile: String,
    selected_flow: String,
    agent_prompt: String,
    agent_live_cli: bool,
    agent_attach_active_file: bool,
    agent_attach_diagnostics: bool,
    agent_attach_git_diff: bool,
    agent_attach_org: bool,
    agent_pinned_sobjects: Vec<String>,
    schema_cache: crate::sf_schema_cache::OrgSchemaCache,
    agent_history: Vec<(String, String)>,
    agent_sessions: SessionStore,
    active_agent_handle: Option<AgentTurnHandle>,
    pending_queued_dispatch_session: Option<String>,
    active_harness_gate: Option<HarnessGateModalState>,
    harness_role: String,
    harness_resume_spec: String,
    harness_resume_from: String,
    harness_skip_tests: bool,
    harness_specs: Vec<HarnessSpecSummary>,
    harness_checkpoints: Vec<HarnessCheckpointSummary>,
    code_index: CodeIndex,
    references_results: Vec<IndexedReference>,
    references_query: String,
    right_panel_tab: RightPanelTab,
    timeline_filter: String,
    timeline_kind_filter: String,
    agent_memory: AgentMemoryStore,
    memory_draft_layer: MemoryLayer,
    memory_draft_title: String,
    memory_draft_content: String,
    memory_filter: String,
    agent_diff_review_open: bool,
    agent_diff_review_idx: usize,
    agent_diff_side_by_side: bool,
    merge_resolver: Option<MergeConflictWindowState>,
    agent_renaming_thread: bool,
    agent_rename_draft: String,
    agent_file_picker_open: bool,
    agent_file_picker_query: String,
    ai_config: LlmConfig,
    ai_require_approval: bool,
    ai_auto_verify: bool,
    inline_ai: InlineAiState,
    ghost_suggestion: Option<GhostSuggestion>,
    last_edit_time: f64,
    ghost_requested_for_edit: bool,
    ai_agent_paused: bool,
    orgs: Vec<SfOrgEntry>,
    selected_org: String,
    validated_job_id: Option<String>,
    deploy_test_level: String,
    sf_cli_options: SfCliDeployOptions,
    deploy_workflow: DeployWorkflowState,
    sf_debug_logs: Vec<SfDebugLogEntry>,

    // SF DevTools state
    sf_devtool_tab: SfDevToolTab,
    soql_query: String,
    soql_result: Option<SoqlResultData>,
    soql_use_tooling: bool,
    soql_library: Vec<crate::sf_explorers::SavedSoqlQuery>,
    soql_save_name: String,
    soql_nl_prompt: String,
    soql_result_filter: String,
    describe_sobject: String,
    described_sobject_name: String,
    describe_filter: String,
    describe_fields: Vec<SObjectFieldInfo>,
    anon_apex_code: String,
    anon_apex_output: String,
    anon_apex_parsed: Option<crate::sf_debug_center::ParsedApexExecutionLog>,
    anon_log_filter: String,
    anon_script_name: String,
    anon_saved_scripts: Vec<String>,
    anon_prod_unlocked: bool,
    // Bille's DevTools extended state
    protected_org_confirm: Option<ProtectedOrgConfirm>,
    show_org_manager: bool,
    org_login_alias: String,
    org_login_url: String,
    folder_deploy_guard: Option<FolderDeployGuardModal>,
    org_sidebar_search: String,
    org_browser_search: String,
    org_browser_filter: String,
    deploy_status_filter: String,
    deploy_search_filter: String,
    retrieve_status_filter: String,
    retrieve_search_filter: String,
    deploy_list_mode: crate::sf_deploy_list::DeployListMode,
    deploy_list_items: Vec<crate::sf_deploy_list::DeployListItem>,
    pre_select_untracked_deploy: bool,
    org_metadata_type: String,
    org_metadata_rows: Vec<crate::sf_deploy_list::OrgMetadataRow>,
    org_diff_modal: Option<OrgDiffModalState>,
    active_conflict: Option<crate::sf_deploy_list::MergeConflictState>,
    debug_preset: crate::sf_debug_center::DebugLevelPreset,
    debug_duration_mins: u64,
    trace_flags: Vec<crate::sf_debug_center::TraceFlagRecord>,
    org_users_search: String,
    org_users_results: Vec<(String, String)>,
    debug_tail_active: bool,

    lwc_companion_modal: Option<Vec<(String, String, bool)>>,
    nav_references_results: Vec<crate::sf_lwc_apex::NavTarget>,
    perm_files: Vec<String>,
    active_perm_doc: Option<crate::sf_perm_builder::PermissionDocument>,
    perm_category: crate::sf_perm_builder::PermCategory,

    new_perm_api_name: String,
    new_perm_label: String,
    perm_search_filter: String,
    perm_fetch_sobject: String,
    grant_access_modal: Option<GrantAccessModalState>,
    rest_method: String,
    rest_path: String,
    rest_body: String,
    rest_status: String,
    rest_response: String,
    rest_api_version: String,
    rest_sobject: String,
    rest_history: Vec<(String, String, String)>,
    #[allow(dead_code)]
    pe_replay_id: i64,
    pe_publish_history: Vec<String>,
    rest_top_tab: usize,
    rest_body_tab: usize,
    rest_resp_tab: usize,
    rest_search: String,
    rest_method_filter: String,
    rest_sobjects: Vec<crate::sf_explorers::SObjectSummary>,
    rest_root_resources: Vec<(String, String)>,
    rest_custom_endpoints: Vec<crate::sf_explorers::ApiEndpointItem>,
    rest_selected_title: String,
    rest_selected_desc: String,
    rest_query_params: String,
    rest_headers: String,
    rest_discovered_org: String,
    pe_top_tab: usize,
    pe_payload_tab: usize,
    pe_publish_via_apex: bool,
    pe_search: String,
    pe_type_filter: String,
    pe_events: Vec<crate::sf_explorers::PlatformEventInfo>,
    pe_fields: Vec<crate::sf_explorers::PlatformEventFieldInfo>,
    pe_field_values: std::collections::HashMap<String, String>,
    pe_apex_payload: String,
    pe_discovered_org: String,
    platform_event_name: String,
    platform_event_payload: String,
    platform_event_status: String,
    show_cli_launcher: bool,
    cli_launcher_filter: String,
    cached_sobject_names: Vec<String>,
    prettier_output: String,

    // Bottom PTY / Problems / Tests / Debugger
    logs: Vec<String>,
    pty_sessions: Vec<PtyTerminalSession>,
    active_pty: usize,
    pty_input: String,
    show_terminal: bool,
    bottom_tab: BottomTab,
    // Bottom Apex Execution & SOQL Panels (VSX parity)
    apex_exec_tabs: Vec<ApexExecutionTab>,
    active_apex_exec_tab: String,
    apex_exec_split: bool,
    apex_exec_reuse_tab: bool,
    apex_exec_show_only_user_debug: bool,
    apex_exec_target_org: Option<String>,
    apex_exec_logs_target_org: Option<String>,
    apex_exec_auto_refresh_logs: bool,
    apex_exec_last_refresh_time: f64,
    apex_exec_log_filter: String,
    soql_result_tabs: Vec<SoqlResultTab>,
    active_soql_tab: String,
    soql_split_view: bool,
    soql_target_org: Option<String>,
    soql_result_search: String,
    soql_sort_col: Option<usize>,
    soql_sort_asc: bool,
    soql_reuse_tab: bool,
    left_tab: LeftTab,
    commit_message: String,
    new_branch_name: String,
    active_diff: Option<(String, String)>,
    active_diff_staged: bool,
    active_blame: Option<(String, BlameLines)>,
    test_suites: Vec<TestSuiteGroup>,
    test_coverage: Vec<CoverageEntry>,
    apex_line_coverage: HashMap<String, crate::test_suite::ClassLineCoverage>,
    async_jobs: Vec<crate::sf_async_monitor::AsyncApexJobRow>,
    async_jobs_filter: String,
    async_jobs_prod_unlocked: bool,
    anon_replay_idx: usize,
    org_compare_target: String,
    org_compare_rows: Vec<crate::sf_org_compare::OrgSchemaDiffRow>,
    bulk_sobject: String,
    bulk_op: crate::sf_bulk_api::BulkOperation,
    bulk_csv_input: String,
    bulk_ext_id: String,
    bulk_prod_unlocked: bool,
    bulk_status_msg: String,
    gen_kind: crate::sf_generators::GeneratorKind,
    gen_name: String,
    gen_sobject: String,
    perm_matrix_sobject: String,
    doctor_results: Vec<crate::env_doctor::DoctorCheckItem>,
    show_git_cockpit: bool,
    git_cockpit_tab: usize,
    git_graph_nodes: Vec<crate::git_cockpit::CommitGraphNode>,
    git_selected_commit: Option<String>,
    git_worktrees: Vec<crate::git_cockpit::WorktreeEntry>,
    git_reflog: Vec<crate::git_cockpit::ReflogEntry>,
    git_delta_base: String,
    git_delta_target: String,
    git_delta_files: Vec<String>,
    git_file_history: Vec<crate::git_cockpit::FileHistoryEntry>,
    explorer_sf_mode: bool,
    test_filter_text: String,
    test_status_filter: Option<TestStatus>,
    selected_test_id: Option<String>,
    dap_state: DapState,
    busy_task: Option<String>,

    // Command Palette (Ctrl+Shift+P / Ctrl+P / : / @)
    cmd_palette_open: bool,
    cmd_query: String,
    cmd_selected_idx: usize,
    cmd_focus_pending: bool,
    prev_shift_down: bool,
    shift_tap_clean: bool,
    last_shift_tap_time: Option<f64>,
    applied_theme_state: Option<(IdeThemePreset, bool)>,
    last_update_ms: f32,
    last_frame_breakdown: String,
    cached_context_budget: Option<(u64, ContextBudget)>,

    // Toasts
    toasts: ToastManager,
    last_time: f64,

    // GitHub Release Auto-Updater
    update_state: IdeUpdateState,

    screenshot_out: Option<PathBuf>,
    screenshot_frames: u32,
    screenshot_requested: bool,

    tx: Sender<BridgeEvent>,
    rx: Receiver<BridgeEvent>,
}

impl SfAgentIdeApp {
    pub fn new(workspace_root: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut persisted_state = load_ide_state();
        let theme_preset = persisted_state
            .theme_preset
            .as_deref()
            .map(IdeThemePreset::from_name)
            .unwrap_or_else(|| {
                if persisted_state.dark_mode == Some(false) {
                    IdeThemePreset::ForgeLight
                } else {
                    IdeThemePreset::ForgeDark
                }
            });
        let editor_font_size = persisted_state.editor_font_size.unwrap_or(13.0).clamp(10.0, 22.0);
        let show_minimap = persisted_state.show_minimap.unwrap_or(true);
        let word_wrap = persisted_state.word_wrap.unwrap_or(false);
        let auto_save = persisted_state.auto_save.unwrap_or(false);
        let reduced_motion = persisted_state.reduced_motion.unwrap_or(false);
        let show_codelens = persisted_state.show_codelens.unwrap_or(true);
        let show_ai_suggestions = persisted_state.show_ai_suggestions.unwrap_or(true);
        let ai_require_approval = persisted_state.ai_require_approval.unwrap_or(true);
        let ai_auto_verify = persisted_state.ai_auto_verify.unwrap_or(true);
        let ai_provider = persisted_state
            .ai_provider
            .as_deref()
            .map(AiProvider::from_str)
            .unwrap_or(AiProvider::OpenAi);
        let ai_config = LlmConfig {
            provider: ai_provider,
            model: persisted_state
                .ai_model
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| ai_provider.default_model().to_string()),
            base_url: persisted_state
                .ai_base_url
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| ai_provider.default_base_url().to_string()),
            api_key_env: persisted_state
                .ai_api_key_env
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| ai_provider.default_key_env().to_string()),
            session_api_key: String::new(),
        };
        let agent_sessions = SessionStore::load_for_workspace(&workspace_root);
        let saved_flow_panel = persisted_state.show_flow_panel;
        let deploy_test_level = persisted_state
            .deploy_test_level
            .clone()
            .filter(|s| {
                matches!(
                    s.as_str(),
                    "NoTestRun" | "RunLocalTests" | "RunAllTestsInOrg" | "RunSpecifiedTests" | "RunRelevantTests"
                )
            })
            .unwrap_or_else(|| "RunLocalTests".to_string());
        let cached_orgs = persisted_state.cached_orgs.clone();
        let initial_selected_org = persisted_state
            .selected_org
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                cached_orgs
                    .iter()
                    .find(|o| o.is_default_username)
                    .or_else(|| cached_orgs.first())
                    .map(|o| o.display_name().to_string())
            })
            .unwrap_or_default();
        let sf_cli_options = persisted_state.sf_cli_options.clone().unwrap_or_default();

        let ws_str = workspace_root.to_string_lossy().to_string();
        let trusted_workspace = persisted_state.trusted_workspaces.contains(&ws_str);
        persisted_state.last_workspace = Some(ws_str.clone());
        persisted_state.recent_workspaces.retain(|w| w != &ws_str);
        persisted_state.recent_workspaces.insert(0, ws_str);
        if persisted_state.recent_workspaces.len() > 12 {
            persisted_state.recent_workspaces.truncate(12);
        }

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
            "[ide] Bille's IDE Studio ({}) initialized in {}",
            theme_preset.label(),
            workspace_root.display()
        )];
        match PtyTerminalSession::spawn("pwsh-1", &workspace_root) {
            Ok(pty) => pty_sessions.push(pty),
            Err(err) => logs.push(format!("[pty] {err}")),
        }

        let pre_select_untracked_deploy = persisted_state.pre_select_untracked_deploy.unwrap_or(false);
        let harness_checkpoints = list_harness_checkpoints_local(&workspace_root);
        let agent_memory = AgentMemoryStore::load_for_workspace(&workspace_root);
        let code_index = CodeIndex::default();
        {
            let tx_idx = tx.clone();
            let root_idx = workspace_root.clone();
            let files_idx = files.clone();
            std::thread::spawn(move || {
                let idx = CodeIndex::build_for_workspace(&root_idx, &files_idx);
                let _ = tx_idx.send(BridgeEvent::CodeIndexReady(idx));
            });
        }
        let update_repo = persisted_state
            .update_github_repo
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| crate::updater::DEFAULT_GITHUB_REPO.to_string());
        let auto_check_updates = persisted_state.auto_check_updates.unwrap_or(true);
        let mut update_state = IdeUpdateState {
            repo_slug: update_repo.clone(),
            auto_check: auto_check_updates,
            ..Default::default()
        };
        if auto_check_updates && crate::updater::normalize_repo_slug(&update_repo).is_some() {
            update_state.checking = true;
            crate::updater::spawn_check_for_updates(tx.clone(), update_repo, true);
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
            explorer_show_filter: false,
            explorer_show_internal: false,
            explorer_create_kind: None,
            open_buffers: Vec::new(),
            active_tab: 0,
            split_tab: None,
            scratchpad_counter: 1,
            pending_goto_line: None,
            jump_back_stack: Vec::new(),
            jump_forward_stack: Vec::new(),
            request_editor_focus: false,
            theme_preset,
            show_left_sidebar: true,
            show_right_panel: true,
            zen_mode: false,
            show_minimap,
            show_flow_panel: saved_flow_panel.unwrap_or(is_sfdx),
            word_wrap,
            auto_save,
            reduced_motion,
            show_codelens,
            show_ai_suggestions,
            dismissed_ai_suggestion_file: None,
            editor_font_size,
            diff_view_mode: DiffViewMode::SideBySide,
            settings_open: false,
            settings_tab: 0,
            settings_search: String::new(),
            welcome_clone_url: String::new(),
            new_project_open: false,
            new_project_name: "my-project".to_string(),
            new_project_parent: workspace_root
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| workspace_root.to_string_lossy().to_string()),
            new_project_kind: ProjectTemplateKind::SalesforceDx,
            new_project_sfdx_variant: SfdxTemplateVariant::Standard,
            new_project_sfdx_api: "62.0".to_string(),
            new_project_rust_variant: RustTemplateVariant::Binary,
            new_project_init_git: true,
            new_project_gitignore: true,
            new_project_initial_commit: true,
            new_project_error: None,
            new_project_creating: false,
            clone_modal_open: false,
            clone_modal_url: String::new(),
            clone_modal_parent: workspace_root
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| workspace_root.to_string_lossy().to_string()),
            git_init_branch: "main".to_string(),
            git_init_gitignore: GitignorePreset::Auto,
            git_identity_name: String::new(),
            git_identity_email: String::new(),
            git_identity_global: false,
            git_remote_name: "origin".to_string(),
            git_remote_url: String::new(),
            language_registry: LanguageRegistry::default_wave_one(),
            extension_registry: ExtensionRegistry::default_installed(),
            active_lsp_clients: HashMap::new(),
            lsp_pending_completion: None,
            lsp_completion_cache: None,
            lsp_diagnostics: HashMap::new(),
            lsp_synced_hash: HashMap::new(),
            lsp_autostart_attempted: HashSet::new(),
            lsp_pending_hover: None,
            lsp_hover_popup: None,
            lsp_pending_definition: None,
            lsp_pending_references: None,
            lsp_pending_signature: None,
            lsp_signature_hint: None,
            find_open: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_regex: false,
            find_case: false,
            find_match_idx: 0,
            find_focus_requested: false,
            replace_focus_requested: false,
            pending_select_range: None,
            autocomplete_open: false,
            autocomplete_items: Vec::new(),
            autocomplete_idx: 0,
            autocomplete_prefix_start: 0,
            global_query: String::new(),
            global_replace_query: String::new(),
            global_regex: false,
            global_case: false,
            global_results: Vec::new(),
            routing_config,
            selected_profile,
            selected_flow: "SDD".to_string(),
            agent_prompt: "Add FLS check in LeadScoringService & sync Flow v3".to_string(),
            agent_live_cli: false,
            agent_attach_active_file: true,
            agent_attach_diagnostics: true,
            agent_attach_git_diff: false,
            agent_attach_org: is_sfdx,
            agent_pinned_sobjects: Vec::new(),
            schema_cache: crate::sf_schema_cache::OrgSchemaCache::load_for_org("No Org"),
            agent_history: Vec::new(),
            agent_sessions,
            active_agent_handle: None,
            pending_queued_dispatch_session: None,
            active_harness_gate: None,
            harness_role: "auto".to_string(),
            harness_resume_spec: String::new(),
            harness_resume_from: String::new(),
            harness_skip_tests: false,
            harness_specs: Vec::new(),
            harness_checkpoints,
            code_index,
            references_results: Vec::new(),
            references_query: String::new(),
            right_panel_tab: RightPanelTab::Chat,
            timeline_filter: String::new(),
            timeline_kind_filter: String::new(),
            agent_memory,
            memory_draft_layer: MemoryLayer::Project,
            memory_draft_title: String::new(),
            memory_draft_content: String::new(),
            memory_filter: String::new(),
            agent_diff_review_open: false,
            agent_diff_review_idx: 0,
            agent_diff_side_by_side: false,
            merge_resolver: None,
            agent_renaming_thread: false,
            agent_rename_draft: String::new(),
            agent_file_picker_open: false,
            agent_file_picker_query: String::new(),
            ai_config,
            ai_require_approval,
            ai_auto_verify,
            inline_ai: InlineAiState::default(),
            ghost_suggestion: None,
            last_edit_time: 0.0,
            ghost_requested_for_edit: false,
            ai_agent_paused: false,
            orgs: cached_orgs,
            selected_org: initial_selected_org,
            validated_job_id: None,
            deploy_test_level: deploy_test_level.clone(),
            sf_cli_options,
            deploy_workflow: DeployWorkflowState {
                test_level: deploy_test_level,
                ..Default::default()
            },
            sf_debug_logs: Vec::new(),
            sf_devtool_tab: SfDevToolTab::Soql,
            soql_query: "SELECT Id, Name, Industry FROM Account LIMIT 10".to_string(),
            soql_result: None,
            soql_use_tooling: false,
            soql_library: crate::sf_explorers::load_soql_library(&workspace_root),
            soql_save_name: String::new(),
            soql_nl_prompt: String::new(),
            soql_result_filter: String::new(),
            describe_sobject: "Account".to_string(),
            described_sobject_name: String::new(),
            describe_filter: String::new(),
            describe_fields: Vec::new(),
            anon_apex_code: "System.debug('Hello from Bille\\'s IDE');".to_string(),
            anon_apex_output: String::new(),
            anon_apex_parsed: None,
            anon_log_filter: "All".to_string(),
            anon_script_name: "scratch".to_string(),
            anon_saved_scripts: crate::sf_debug_center::list_anon_apex_scripts(&workspace_root),
            anon_prod_unlocked: false,
            protected_org_confirm: None,
            show_org_manager: false,
            org_login_alias: String::new(),
            org_login_url: "https://test.salesforce.com".to_string(),
            folder_deploy_guard: None,
            org_sidebar_search: String::new(),
            org_browser_search: String::new(),
            org_browser_filter: "All".to_string(),
            deploy_status_filter: "All".to_string(),
            deploy_search_filter: String::new(),
            retrieve_status_filter: "All".to_string(),
            retrieve_search_filter: String::new(),
            deploy_list_mode: crate::sf_deploy_list::DeployListMode::WorkingTree,
            deploy_list_items: Vec::new(),
            pre_select_untracked_deploy,
            org_metadata_type: "ApexClass".to_string(),
            org_metadata_rows: Vec::new(),
            org_diff_modal: None,
            active_conflict: None,
            debug_preset: crate::sf_debug_center::DebugLevelPreset::ReplayDebuggerFinest,
            debug_duration_mins: 15,
            trace_flags: Vec::new(),
            org_users_search: String::new(),
            org_users_results: Vec::new(),
            debug_tail_active: false,

            lwc_companion_modal: None,
            nav_references_results: Vec::new(),
            perm_files: crate::sf_perm_builder::list_permission_files(&workspace_root),
            active_perm_doc: None,
            perm_category: crate::sf_perm_builder::PermCategory::Overview,

            new_perm_api_name: String::new(),
            new_perm_label: String::new(),
            perm_search_filter: String::new(),
            perm_fetch_sobject: "Account".to_string(),
            grant_access_modal: None,
            rest_method: "GET".to_string(),
            rest_path: "/services/data/v62.0/limits".to_string(),
            rest_body: String::new(),
            rest_status: String::new(),
            rest_response: String::new(),
            rest_api_version: "v62.0".to_string(),
            rest_sobject: "Account".to_string(),
            rest_history: Vec::new(),
            pe_replay_id: -1,
            pe_publish_history: Vec::new(),
            rest_top_tab: 0,
            rest_body_tab: 0,
            rest_resp_tab: 0,
            rest_search: String::new(),
            rest_method_filter: "ALL".to_string(),
            rest_sobjects: Vec::new(),
            rest_root_resources: Vec::new(),
            rest_custom_endpoints: Vec::new(),
            rest_selected_title: "Describe Account".to_string(),
            rest_selected_desc: "Switch the Active SObject to instantly generate Describe, CRUD, Upsert, Replication, Layout, and UI-API endpoints.".to_string(),
            rest_query_params: String::new(),
            rest_headers: "Content-Type: application/json".to_string(),
            rest_discovered_org: String::new(),
            pe_top_tab: 0,
            pe_payload_tab: 0,
            pe_publish_via_apex: false,
            pe_search: String::new(),
            pe_type_filter: "ALL".to_string(),
            pe_events: Vec::new(),
            pe_fields: Vec::new(),
            pe_field_values: std::collections::HashMap::new(),
            pe_apex_payload: String::new(),
            pe_discovered_org: String::new(),
            platform_event_name: "Order_Event__e".to_string(),
            platform_event_payload: "{\n  \"Message__c\": \"Hello from Bille's IDE\"\n}".to_string(),
            platform_event_status: String::new(),
            show_cli_launcher: false,
            cli_launcher_filter: String::new(),
            cached_sobject_names: Vec::new(),
            prettier_output: String::new(),
            logs,
            pty_sessions,
            active_pty: 0,
            pty_input: String::new(),
            show_terminal: true,
            bottom_tab: BottomTab::Terminal,
            apex_exec_tabs: Vec::new(),
            active_apex_exec_tab: String::new(),
            apex_exec_split: false,
            apex_exec_reuse_tab: true,
            apex_exec_show_only_user_debug: true,
            apex_exec_target_org: None,
            apex_exec_logs_target_org: None,
            apex_exec_auto_refresh_logs: false,
            apex_exec_last_refresh_time: 0.0,
            apex_exec_log_filter: String::new(),
            soql_result_tabs: Vec::new(),
            active_soql_tab: String::new(),
            soql_split_view: false,
            soql_target_org: None,
            soql_result_search: String::new(),
            soql_sort_col: None,
            soql_sort_asc: true,
            soql_reuse_tab: true,
            left_tab: LeftTab::Explorer,
            commit_message: String::new(),
            new_branch_name: String::new(),
            active_diff: None,
            active_diff_staged: false,
            active_blame: None,
            test_suites,
            test_coverage: Vec::new(),
            apex_line_coverage: HashMap::new(),
            async_jobs: Vec::new(),
            async_jobs_filter: "All".to_string(),
            async_jobs_prod_unlocked: false,
            anon_replay_idx: 0,
            org_compare_target: String::new(),
            org_compare_rows: Vec::new(),
            bulk_sobject: "Account".to_string(),
            bulk_op: crate::sf_bulk_api::BulkOperation::Insert,
            bulk_csv_input: "Name,Industry\nAcme Corp,Technology\n".to_string(),
            bulk_ext_id: String::new(),
            bulk_prod_unlocked: false,
            bulk_status_msg: String::new(),
            gen_kind: crate::sf_generators::GeneratorKind::ApexService,
            gen_name: "AccountLookupService".to_string(),
            gen_sobject: "Account".to_string(),
            perm_matrix_sobject: "Account".to_string(),
            doctor_results: Vec::new(),
            show_git_cockpit: false,
            git_cockpit_tab: 0,
            git_graph_nodes: Vec::new(),
            git_selected_commit: None,
            git_worktrees: Vec::new(),
            git_reflog: Vec::new(),
            git_delta_base: String::new(),
            git_delta_target: String::new(),
            git_delta_files: Vec::new(),
            git_file_history: Vec::new(),
            explorer_sf_mode: false,
            test_filter_text: String::new(),
            test_status_filter: None,
            selected_test_id: None,
            dap_state: DapState::default(),
            busy_task: None,
            cmd_palette_open: false,
            cmd_query: String::new(),
            cmd_selected_idx: 0,
            cmd_focus_pending: false,
            prev_shift_down: false,
            shift_tap_clean: false,
            last_shift_tap_time: None,
            applied_theme_state: None,
            last_update_ms: 0.0,
            last_frame_breakdown: String::new(),
            cached_context_budget: None,
            toasts: ToastManager::default(),
            last_time: 0.0,
            update_state,
            screenshot_out: std::env::var_os("BILLES_IDE_SCREENSHOT_OUT").map(PathBuf::from),
            screenshot_frames: 0,
            screenshot_requested: false,
            tx,
            rx,
        };

        if let Ok(ws) = std::env::var("BILLES_IDE_SCREENSHOT_WORKSPACE") {
            let pb = PathBuf::from(ws.trim());
            if pb.exists() {
                app.switch_workspace(pb);
            }
        }
        if let Ok(view) = std::env::var("BILLES_IDE_SCREENSHOT_VIEW") {
            match view.trim().to_ascii_lowercase().as_str() {
                "devtools" => {
                    app.left_tab = LeftTab::SfDevTools;
                }
                "git" => {
                    app.left_tab = LeftTab::Git;
                    app.show_left_sidebar = true;
                }
                "git-cockpit" => {
                    app.left_tab = LeftTab::Git;
                    app.show_left_sidebar = true;
                    app.show_git_cockpit = true;
                    app.refresh_git_cockpit();
                }
                "settings" => {
                    app.settings_open = true;
                    app.settings_tab = 4;
                }
                "welcome" => {
                    app.open_buffers.clear();
                }
                _ => {}
            }
        }

        save_ide_state(&app.persisted_state);
        spawn_sf_org_list_silent(app.tx.clone());

        if let Some(first_interesting) = app
            .files
            .iter()
            .find(|f| matches!(f.kind, SfFileKind::ApexClass | SfFileKind::FlowMetadata | SfFileKind::RustSource | SfFileKind::ConfigJson))
            .cloned()
        {
            app.open_file(first_interesting);
        }

        app
    }

    fn toast(&mut self, kind: ToastKind, title: &str, message: impl Into<String>) {
        self.toasts.push(kind, title, message, self.last_time);
    }

    fn set_theme(&mut self, preset: IdeThemePreset) {
        self.theme_preset = preset;
        self.persisted_state.theme_preset = Some(preset.label().to_string());
        self.persisted_state.dark_mode = Some(preset.is_dark());
        save_ide_state(&self.persisted_state);
        self.toast(ToastKind::Info, "Theme", format!("Switched to {}", preset.label()));
    }

    pub(super) fn set_selected_org(&mut self, org: String) {
        if self.selected_org != org {
            self.selected_org = org;
            self.persisted_state.selected_org = if self.selected_org.trim().is_empty() {
                None
            } else {
                Some(self.selected_org.clone())
            };
            save_ide_state(&self.persisted_state);
            self.sync_schema_cache_for_selected_org();
        }
    }

    pub(super) fn persist_sf_cli_options(&mut self) {
        self.persisted_state.sf_cli_options = Some(self.sf_cli_options.clone());
        save_ide_state(&self.persisted_state);
    }

    pub(super) fn is_deploy_guarded(&self, org: &str) -> bool {
        self.sf_cli_options.deploy_guard_enabled && self.is_org_write_protected(org)
    }

    fn persist_editor_prefs(&mut self) {
        self.persisted_state.editor_font_size = Some(self.editor_font_size);
        self.persisted_state.show_minimap = Some(self.show_minimap);
        self.persisted_state.word_wrap = Some(self.word_wrap);
        self.persisted_state.auto_save = Some(self.auto_save);
        self.persisted_state.show_flow_panel = Some(self.show_flow_panel);
        self.persisted_state.deploy_test_level = Some(self.deploy_test_level.clone());
        self.persisted_state.sf_cli_options = Some(self.sf_cli_options.clone());
        self.persisted_state.reduced_motion = Some(self.reduced_motion);
        self.persisted_state.show_codelens = Some(self.show_codelens);
        self.persisted_state.show_ai_suggestions = Some(self.show_ai_suggestions);
        self.persisted_state.ai_require_approval = Some(self.ai_require_approval);
        self.persisted_state.ai_provider = Some(self.ai_config.provider.as_str().to_string());
        self.persisted_state.ai_model = Some(self.ai_config.model.clone());
        self.persisted_state.ai_base_url = Some(self.ai_config.base_url.clone());
        self.persisted_state.ai_api_key_env = Some(self.ai_config.api_key_env.clone());
        self.persisted_state.ai_auto_verify = Some(self.ai_auto_verify);
        save_ide_state(&self.persisted_state);
    }

    fn active_file_rel_path(&self) -> Option<String> {
        self.open_buffers
            .get(self.active_tab)
            .map(|b| b.file.rel_path.clone())
            .filter(|rel| validate_sf_file_target(&self.workspace_root, rel).is_ok())
    }

    fn trigger_sf_deploy_file(&mut self, rel_path: String, dry_run: bool) {
        if self.busy_task.is_some() {
            return;
        }
        if !dry_run && self.is_deploy_guarded(&self.selected_org) {
            self.protected_org_confirm = Some(ProtectedOrgConfirm {
                org: self.selected_org.clone(),
                reason: "Deploying to a Production or write-protected org requires explicit confirmation.".to_string(),
                action: ProtectedOrgAction::DeployFile(rel_path),
            });
            return;
        }
        match validate_sf_file_target(&self.workspace_root, &rel_path) {
            Ok(valid) => {
                self.busy_task = Some(if dry_run {
                    format!("sf deploy --dry-run {valid}")
                } else {
                    format!("sf deploy {valid}")
                });
                self.bottom_tab = BottomTab::Terminal;
                self.show_terminal = true;
                spawn_sf_deploy(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    valid,
                    self.deploy_test_level.clone(),
                    dry_run,
                    self.sf_cli_options.clone(),
                );
            }
            Err(err) => {
                self.toast(ToastKind::Warning, "Folder Deploy Blocked", err);
            }
        }
    }

    fn trigger_sf_retrieve_file(&mut self, rel_path: String) {
        if self.busy_task.is_some() {
            return;
        }
        match validate_sf_file_target(&self.workspace_root, &rel_path) {
            Ok(valid) => {
                self.busy_task = Some(format!("sf retrieve {valid}"));
                self.bottom_tab = BottomTab::Terminal;
                self.show_terminal = true;
                spawn_sf_retrieve(
                    self.tx.clone(),
                    self.workspace_root.clone(),
                    self.selected_org.clone(),
                    valid,
                    self.sf_cli_options.clone(),
                );
            }
            Err(err) => {
                self.toast(ToastKind::Warning, "Folder Retrieve Blocked", err);
            }
        }
    }

    fn save_all_buffers(&mut self) {
        let dirty_indices: Vec<usize> = self
            .open_buffers
            .iter()
            .enumerate()
            .filter(|(_, b)| b.dirty)
            .map(|(i, _)| i)
            .collect();
        let count = dirty_indices.len();
        for idx in dirty_indices {
            self.save_buffer_at(idx);
        }
        if count == 0 {
            self.toast(ToastKind::Info, "Save All", "No unsaved changes");
        }
    }

    fn reset_layout_defaults(&mut self) {
        self.show_left_sidebar = true;
        self.show_right_panel = true;
        self.show_terminal = true;
        self.zen_mode = false;
        self.show_minimap = true;
        self.show_flow_panel = self.is_sfdx;
        self.word_wrap = false;
        self.auto_save = false;
        self.reduced_motion = false;
        self.show_codelens = true;
        self.show_ai_suggestions = true;
        self.ai_require_approval = true;
        self.editor_font_size = 13.0;
        self.diff_view_mode = DiffViewMode::SideBySide;
        self.set_theme(IdeThemePreset::ForgeDark);
        self.persist_editor_prefs();
        self.toast(ToastKind::Success, "Reset", "Restored default layout & preferences");
    }

    fn record_recent_file(&mut self, rel_path: &str) {
        self.persisted_state.recent_files.retain(|r| r != rel_path);
        self.persisted_state.recent_files.insert(0, rel_path.to_string());
        if self.persisted_state.recent_files.len() > 12 {
            self.persisted_state.recent_files.truncate(12);
        }
        save_ide_state(&self.persisted_state);
    }

    fn open_palette_with(&mut self, prefix: &str) {
        self.cmd_palette_open = true;
        self.cmd_query = prefix.to_string();
        self.cmd_selected_idx = 0;
        self.cmd_focus_pending = true;
    }

    fn open_scratchpad(&mut self, title: &str, ext: &str, body: &str) {
        let name = format!("{title}-{}.{ext}", self.scratchpad_counter);
        self.scratchpad_counter += 1;
        let abs_path = self.workspace_root.join(".billes-ide").join("scratchpads").join(&name);
        let kind = SfFileKind::from_path(&abs_path);
        let buf = RopeBuffer::from_text(body);
        let symbols = extract_symbols(&buf.text_cache, &kind);
        let diagnostics = run_local_diagnostics(&name, &buf.text_cache);
        let flow_nodes = if kind == SfFileKind::FlowMetadata {
            parse_flow_nodes(&buf.text_cache)
        } else {
            Vec::new()
        };
        self.open_buffers.push(OpenBuffer {
            file: WorkspaceFile {
                name: name.clone(),
                rel_path: format!("scratch/{name}"),
                abs_path,
                kind,
            },
            buf,
            dirty: !body.is_empty(),
            pinned: false,
            is_scratchpad: true,
            cursor_line: 1,
            cursor_col: 1,
            cursor_char_idx: 0,
            selection_start_char: 0,
            selection_end_char: 0,
            selection_chars: 0,
            caret_screen_pos: None,
            symbols,
            diagnostics,
            flow_nodes,
            md_preview: false,
            disk_changed_prompt: false,
            multi_cursor_ranges: Vec::new(),
        });
        self.active_diff = None;
        self.active_tab = self.open_buffers.len() - 1;
        self.toast(ToastKind::Info, "Scratchpad", format!("Opened {name}"));
    }

    fn open_file(&mut self, file: WorkspaceFile) {
        self.active_diff = None;
        if let Some(idx) = self.open_buffers.iter().position(|b| b.file.abs_path == file.abs_path) {
            self.active_tab = idx;
            self.request_editor_focus = true;
            return;
        }
        match read_text_file(&file.abs_path) {
            Ok(disk_content) => {
                let (content, recovered) = if let Some(wal) = load_wal(&self.workspace_root, &file.rel_path) {
                    if wal != disk_content {
                        self.logs.push(format!("[wal] Recovered unsaved buffer for {}", file.rel_path));
                        self.toast(ToastKind::Warning, "WAL Recovery", format!("Restored unsaved edits for {}", file.name));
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
                let rel_copy = file.rel_path.clone();

                self.open_buffers.push(OpenBuffer {
                    file,
                    buf,
                    dirty: recovered,
                    pinned: false,
                    is_scratchpad: false,
                    cursor_line: 1,
                    cursor_col: 1,
                    cursor_char_idx: 0,
                    selection_start_char: 0,
                    selection_end_char: 0,
                    selection_chars: 0,
                    caret_screen_pos: None,
                    symbols,
                    diagnostics,
                    flow_nodes,
                    md_preview: false,
                    disk_changed_prompt: false,
                    multi_cursor_ranges: Vec::new(),
                });
                self.active_tab = self.open_buffers.len() - 1;
                self.request_editor_focus = true;
                self.record_recent_file(&rel_copy);
            }
            Err(err) => {
                self.logs.push(format!("[error] {err}"));
                self.toast(ToastKind::Error, "Open Failed", err);
            }
        }
    }

    fn open_file_at_line(&mut self, file: WorkspaceFile, line: usize) {
        self.open_file(file);
        self.pending_goto_line = Some(line.max(1));
    }

    fn open_in_split(&mut self, file: WorkspaceFile) {
        let prev_active = self.active_tab;
        self.open_file(file);
        if self.open_buffers.len() > 1 {
            let new_idx = self.active_tab;
            if prev_active < self.open_buffers.len() && prev_active != new_idx {
                self.active_tab = prev_active;
                self.split_tab = Some(new_idx);
            } else {
                self.split_tab = Some(if new_idx == 0 { 1 } else { 0 });
            }
        }
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.open_buffers.len() {
            return;
        }
        self.open_buffers.remove(idx);
        if self.open_buffers.is_empty() {
            self.active_tab = 0;
            self.split_tab = None;
            return;
        }
        if self.active_tab >= self.open_buffers.len() {
            self.active_tab = self.open_buffers.len() - 1;
        }
        if let Some(sp) = self.split_tab {
            if sp == idx || sp >= self.open_buffers.len() {
                self.split_tab = None;
            } else if sp > idx {
                self.split_tab = Some(sp - 1);
            }
        }
    }

    fn switch_workspace(&mut self, next_root: PathBuf) {
        self.workspace_root = next_root.clone();
        self.is_sfdx = is_sfdx_project(&next_root);
        let ws_str = next_root.to_string_lossy().to_string();
        self.trusted_workspace = self.persisted_state.trusted_workspaces.contains(&ws_str);
        self.persisted_state.last_workspace = Some(ws_str.clone());
        self.persisted_state.recent_workspaces.retain(|w| w != &ws_str);
        self.persisted_state.recent_workspaces.insert(0, ws_str);
        if self.persisted_state.recent_workspaces.len() > 12 {
            self.persisted_state.recent_workspaces.truncate(12);
        }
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
        self.test_suites = discover_workspace_tests(&next_root, &self.files);
        self.test_coverage.clear();
        self.selected_test_id = None;
        self.logs.push(format!("[ide] Switched workspace to {}", next_root.display()));
        self.toast(ToastKind::Success, "Workspace", format!("Opened {}", next_root.display()));

        if let Ok(pty) = PtyTerminalSession::spawn("pwsh-1", &next_root) {
            self.pty_sessions.clear();
            self.pty_sessions.push(pty);
            self.active_pty = 0;
        }

        if let Some(first) = self
            .files
            .iter()
            .find(|f| matches!(f.kind, SfFileKind::ApexClass | SfFileKind::FlowMetadata | SfFileKind::RustSource | SfFileKind::ConfigJson))
            .cloned()
        {
            self.open_file(first);
        }
    }

    fn save_buffer_at(&mut self, idx: usize) {
        let Some(buf) = self.open_buffers.get_mut(idx) else {
            return;
        };
        if buf.is_scratchpad
            && let Some(parent) = buf.file.abs_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
        let disk_str = buf.buf.to_disk_string();
        match write_text_file(&buf.file.abs_path, &disk_str) {
            Ok(()) => {
                buf.dirty = false;
                let rel = buf.file.rel_path.clone();
                let name = buf.file.name.clone();
                if !buf.is_scratchpad {
                    clear_wal(&self.workspace_root, &rel);
                    buf.buf.refresh_git_gutter(&self.workspace_root, &rel);
                }
                buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                buf.diagnostics = run_local_diagnostics(&rel, &buf.buf.text_cache);
                buf.diagnostics.extend(run_local_metadata_preflight(
                    &self.workspace_root,
                    &rel,
                    &buf.buf.text_cache,
                ));
                if buf.file.kind == SfFileKind::FlowMetadata {
                    buf.flow_nodes = parse_flow_nodes(&buf.buf.text_cache);
                }
                if let Some(lsp_diags) = self.lsp_diagnostics.get(&rel) {
                    buf.diagnostics.extend(lsp_diags.iter().cloned());
                }
                let save_uri = path_to_file_uri(&buf.file.abs_path);
                self.lsp_sync_buffer(idx);
                if let Some(lang_id) = self.lsp_ready_lang(&rel)
                    && let Some(client) = self.active_lsp_clients.get_mut(&lang_id) {
                        client.did_save(&save_uri);
                    }
                self.git_summary = load_git_summary(&self.workspace_root);
                self.logs.push(format!("[save] Saved {rel}"));
                self.toast(ToastKind::Success, "Saved", name);
            }
            Err(err) => {
                self.logs.push(format!("[error] {err}"));
                self.toast(ToastKind::Error, "Save Failed", err);
            }
        }
    }

    fn format_buffer_at(&mut self, idx: usize) {
        let Some(buf) = self.open_buffers.get_mut(idx) else {
            return;
        };
        match format_document(&buf.buf.text_cache, &buf.file.rel_path) {
            Ok(formatted) => {
                let name = buf.file.name.clone();
                if formatted != buf.buf.text_cache {
                    let prev = buf.buf.text_cache.clone();
                    buf.buf.text_cache = formatted;
                    buf.buf.apply_edit(prev);
                    buf.dirty = true;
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
                    self.toast(ToastKind::Success, "Formatted", name);
                } else {
                    self.toast(ToastKind::Info, "Format", format!("{name} is already formatted"));
                }
            }
            Err(err) => {
                self.toast(ToastKind::Error, "Format Error", err);
            }
        }
    }

    fn apply_quick_fix_at(&mut self, buf_idx: usize, diag_idx: usize) {
        let (rel, msg, text_snapshot) = {
            let Some(buf) = self.open_buffers.get(buf_idx) else { return };
            let Some(diag) = buf.diagnostics.get(diag_idx) else { return };
            (buf.file.rel_path.clone(), diag.message.clone(), buf.buf.text_cache.clone())
        };

        if msg.contains("Missing companion metadata file") {
            match create_missing_companion_meta(&self.workspace_root, &rel) {
                Ok(created) => {
                    if let Some(buf) = self.open_buffers.get_mut(buf_idx) {
                        buf.diagnostics = run_local_diagnostics(&rel, &buf.buf.text_cache);
                        buf.diagnostics.extend(run_local_metadata_preflight(
                            &self.workspace_root,
                            &rel,
                            &buf.buf.text_cache,
                        ));
                    }
                    self.files = scan_workspace_files(&self.workspace_root, 600);
                    self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
                    self.toast(ToastKind::Success, "Quick Fix", format!("Created {created}"));
                }
                Err(err) => self.toast(ToastKind::Error, "Quick Fix Failed", err),
            }
            return;
        }

        if let Some((next_text, label)) = apply_quick_fix_to_text(&rel, &text_snapshot, &msg) {
            if let Some(buf) = self.open_buffers.get_mut(buf_idx) {
                let prev = buf.buf.text_cache.clone();
                buf.buf.text_cache = next_text;
                buf.buf.apply_edit(prev);
                buf.dirty = true;
                write_wal(&self.workspace_root, &rel, &buf.buf.text_cache);
                buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                buf.diagnostics = run_local_diagnostics(&rel, &buf.buf.text_cache);
                buf.diagnostics.extend(run_local_metadata_preflight(
                    &self.workspace_root,
                    &rel,
                    &buf.buf.text_cache,
                ));
            }
            self.toast(ToastKind::Success, "Quick Fix", label);
        } else {
            self.toast(ToastKind::Info, "Quick Fix", "No automated fix available for this diagnostic");
        }
    }

    fn collect_diagnostic_snapshots(&self) -> Vec<DiagnosticSnapshot> {
        self.open_buffers
            .iter()
            .flat_map(|b| {
                b.diagnostics.iter().map(move |d| DiagnosticSnapshot {
                    rel_path: b.file.rel_path.clone(),
                    line: d.line,
                    severity: d.severity.to_string(),
                    message: d.message.clone(),
                })
            })
            .collect()
    }

    pub(super) fn push_jump_location(&mut self) {
        if let Some(buf) = self.open_buffers.get(self.active_tab) {
            let loc = (buf.file.rel_path.clone(), buf.cursor_line.max(1));
            if self.jump_back_stack.last() != Some(&loc) {
                self.jump_back_stack.push(loc);
                if self.jump_back_stack.len() > 64 {
                    self.jump_back_stack.remove(0);
                }
            }
            self.jump_forward_stack.clear();
        }
    }

    pub(super) fn jump_back(&mut self) {
        let Some((rel, ln)) = self.jump_back_stack.pop() else {
            return;
        };
        if let Some(buf) = self.open_buffers.get(self.active_tab) {
            self.jump_forward_stack
                .push((buf.file.rel_path.clone(), buf.cursor_line.max(1)));
        }
        if let Some(wf) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
            self.open_file_at_line(wf, ln);
        }
    }

    pub(super) fn jump_forward(&mut self) {
        let Some((rel, ln)) = self.jump_forward_stack.pop() else {
            return;
        };
        if let Some(buf) = self.open_buffers.get(self.active_tab) {
            self.jump_back_stack
                .push((buf.file.rel_path.clone(), buf.cursor_line.max(1)));
        }
        if let Some(wf) = self.files.iter().find(|f| f.rel_path == rel).cloned() {
            self.open_file_at_line(wf, ln);
        }
    }

    fn sync_schema_cache_for_selected_org(&mut self) {
        if self.schema_cache.org != self.selected_org {
            self.schema_cache = crate::sf_schema_cache::OrgSchemaCache::load_for_org(&self.selected_org);
            self.cached_context_budget = None;
        }
    }

    fn toggle_pinned_sobject(&mut self, sobject: &str) {
        let trimmed = sobject.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(pos) = self
            .agent_pinned_sobjects
            .iter()
            .position(|s| s.eq_ignore_ascii_case(trimmed))
        {
            self.agent_pinned_sobjects.remove(pos);
        } else {
            self.agent_pinned_sobjects.push(trimmed.to_string());
        }
        self.cached_context_budget = None;
    }

    fn cached_context_budget(&mut self) -> ContextBudget {
        self.sync_schema_cache_for_selected_org();
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.active_tab.hash(&mut hasher);
        if let Some(buf) = self.open_buffers.get(self.active_tab) {
            buf.file.rel_path.hash(&mut hasher);
            buf.buf.text_cache.len().hash(&mut hasher);
        }
        self.agent_prompt.hash(&mut hasher);
        self.agent_attach_active_file.hash(&mut hasher);
        self.agent_attach_diagnostics.hash(&mut hasher);
        self.agent_attach_git_diff.hash(&mut hasher);
        self.agent_attach_org.hash(&mut hasher);
        self.agent_pinned_sobjects.hash(&mut hasher);
        self.schema_cache.revision.hash(&mut hasher);
        self.git_summary.changes.len().hash(&mut hasher);
        self.agent_sessions.active().messages.len().hash(&mut hasher);
        self.selected_org.hash(&mut hasher);
        self.total_problem_count().hash(&mut hasher);
        let key = hasher.finish();

        if let Some((cached_key, cached_budget)) = &self.cached_context_budget
            && *cached_key == key
        {
            return cached_budget.clone();
        }

        let active_file = self
            .open_buffers
            .get(self.active_tab)
            .map(|b| (b.file.rel_path.as_str(), b.buf.text_cache.as_str()));
        let diagnostics = self.collect_diagnostic_snapshots();
        let git_changed: Vec<String> = self
            .git_summary
            .changes
            .iter()
            .map(|c| c.path.clone())
            .collect();
        let history_chars: usize = self
            .agent_sessions
            .active()
            .messages
            .iter()
            .map(|(_, m)| m.len())
            .sum();
        let active_spec = self
            .harness_specs
            .first()
            .map(|s| format!("{} ({})", s.title, s.id));
        let latest_log = (!self.anon_apex_output.trim().is_empty()).then_some(self.anon_apex_output.as_str());
        let (_packet, budget) = assemble_context_packet(ContextAssemblyInput {
            workspace_root: &self.workspace_root,
            prompt: &self.agent_prompt,
            active_file,
            attach_active_file: self.agent_attach_active_file,
            attach_diagnostics: self.agent_attach_diagnostics,
            attach_git_diff: self.agent_attach_git_diff,
            attach_org: self.agent_attach_org,
            diagnostics: &diagnostics,
            git_branch: &self.git_summary.branch,
            git_changed_paths: &git_changed,
            selected_org: &self.selected_org,
            terminal_tail: "",
            history_chars,
            pinned_sobjects: &self.agent_pinned_sobjects,
            schema_cache: Some(&self.schema_cache),
            active_spec_summary: active_spec.as_deref(),
            latest_log_summary: latest_log,
        });
        self.cached_context_budget = Some((key, budget.clone()));
        budget
    }

    fn assemble_current_context(&self) -> (String, ContextBudget) {
        let active_file = self
            .open_buffers
            .get(self.active_tab)
            .map(|b| (b.file.rel_path.as_str(), b.buf.text_cache.as_str()));
        let diagnostics = self.collect_diagnostic_snapshots();
        let git_changed: Vec<String> = self
            .git_summary
            .changes
            .iter()
            .map(|c| c.path.clone())
            .collect();
        let terminal_tail = self
            .pty_sessions
            .get(self.active_pty)
            .and_then(|s| s.output.lock().ok().map(|g| g.clone()))
            .unwrap_or_default();
        let history_chars: usize = self
            .agent_sessions
            .active()
            .messages
            .iter()
            .map(|(_, m)| m.len())
            .sum();

        let active_spec = self
            .harness_specs
            .first()
            .map(|s| format!("{} ({})", s.title, s.id));
        let latest_log = (!self.anon_apex_output.trim().is_empty()).then_some(self.anon_apex_output.as_str());
        let (mut packet, budget) = assemble_context_packet(ContextAssemblyInput {
            workspace_root: &self.workspace_root,
            prompt: &self.agent_prompt,
            active_file,
            attach_active_file: self.agent_attach_active_file,
            attach_diagnostics: self.agent_attach_diagnostics,
            attach_git_diff: self.agent_attach_git_diff,
            attach_org: self.agent_attach_org,
            diagnostics: &diagnostics,
            git_branch: &self.git_summary.branch,
            git_changed_paths: &git_changed,
            selected_org: &self.selected_org,
            terminal_tail: &terminal_tail,
            history_chars,
            pinned_sobjects: &self.agent_pinned_sobjects,
            schema_cache: Some(&self.schema_cache),
            active_spec_summary: active_spec.as_deref(),
            latest_log_summary: latest_log,
        });
        let scored = self.code_index.build_scored_context(
            &self.workspace_root,
            active_file.map(|(p, _)| p),
            &self.agent_prompt,
            6,
        );
        if !scored.is_empty() {
            packet.push_str("\n\n--- CODEBASE CONTEXT ENGINE ---\n");
            packet.push_str(&scored);
        }
        let mem_block = self.agent_memory.format_for_prompt(&self.agent_prompt, 5);
        if !mem_block.is_empty() {
            packet.push_str(&mem_block);
        }
        (packet, budget)
    }

    fn dispatch_agent(&mut self) {
        if self.busy_task.is_some() {
            return;
        }
        let prompt = self.agent_prompt.trim().to_string();
        let active_mode = self.agent_sessions.active().mode;
        if prompt.is_empty() && !(active_mode == AgentMode::Harness && !self.harness_resume_spec.trim().is_empty()) {
            return;
        }

        let (context_packet, _budget) = self.assemble_current_context();
        let diagnostics = self.collect_diagnostic_snapshots();
        let summary_label: String = if prompt.is_empty() {
            format!("Resume {}", self.harness_resume_spec)
        } else {
            prompt.chars().take(48).collect()
        };

        let mut attached_contents: Vec<(String, String)> = Vec::new();
        let (session_id, mode, attached_paths) = {
            let sess = self.agent_sessions.active_mut();
            if sess.title == "New Thread" {
                sess.title = summary_label.clone();
            }
            let user_msg = if prompt.is_empty() {
                format!("Resume spec `{}`", self.harness_resume_spec)
            } else {
                prompt.clone()
            };
            sess.messages.push(("User".to_string(), user_msg));
            sess.streaming_buffer.clear();
            sess.tool_activities.clear();
            sess.pending_tool_approval = None;
            sess.harness_cycle = None;
            sess.harness_packages.clear();
            sess.harness_stage = None;
            sess.harness_cost_usd = 0.0;
            sess.harness_context_used = 0;
            sess.harness_context_max = 0;
            sess.harness_models.clear();
            if sess.mode != AgentMode::Ask {
                sess.steps.clear();
                sess.timeline = vec![
                    ("Assembled context & rules".to_string(), "done".to_string()),
                    ("Executing agent turn".to_string(), "running".to_string()),
                    ("Awaiting diff approval".to_string(), "pending".to_string()),
                    ("Verification".to_string(), "pending".to_string()),
                ];
            } else {
                sess.timeline.clear();
            }
            (sess.id.clone(), sess.mode, sess.attached_files.clone())
        };
        for rel in attached_paths {
            let abs = self.workspace_root.join(&rel);
            if let Ok(content) = std::fs::read_to_string(&abs) {
                attached_contents.push((rel, content));
            }
        }
        self.agent_prompt.clear();
        self.agent_sessions.save_for_workspace(&self.workspace_root);

        self.ai_agent_paused = false;
        self.agent_history.insert(0, (self.selected_flow.clone(), summary_label));
        if self.agent_history.len() > 5 {
            self.agent_history.truncate(5);
        }

        let profile_obj = self
            .routing_config
            .as_ref()
            .and_then(|c| c.profiles.get(&self.selected_profile).cloned());

        self.busy_task = Some(match mode {
            AgentMode::Ask => "agent ask".to_string(),
            AgentMode::Agent => "agent chat".to_string(),
            AgentMode::Harness => "billes harness".to_string(),
        });

        let handle = spawn_agent_turn(
            self.tx.clone(),
            AgentTurnRequest {
                session_id,
                mode,
                prompt,
                context_packet,
                workspace_root: self.workspace_root.clone(),
                diagnostics,
                config: self.ai_config.clone(),
                require_approval: self.ai_require_approval,
                flow: self.selected_flow.clone(),
                profile_name: self.selected_profile.clone(),
                profile: profile_obj,
                live_cli: self.agent_live_cli,
                harness_role: (!self.harness_role.trim().is_empty()).then(|| self.harness_role.clone()),
                resume_spec_id: (!self.harness_resume_spec.trim().is_empty()).then(|| self.harness_resume_spec.clone()),
                resume_from: (!self.harness_resume_from.trim().is_empty()).then(|| self.harness_resume_from.clone()),
                dev_org: (!self.selected_org.trim().is_empty()).then(|| self.selected_org.clone()),
                base_branch: (!self.git_summary.branch.trim().is_empty()).then(|| self.git_summary.branch.clone()),
                skip_tests: self.harness_skip_tests,
                attached_files: attached_contents,
            },
        );
        self.harness_resume_from.clear();
        self.active_agent_handle = Some(handle);
    }

    fn apply_patch_to_workspace(&mut self, patch: &FilePatchProposal) {
        if let Some(buf) = self
            .open_buffers
            .iter_mut()
            .find(|b| b.file.rel_path == patch.file_path)
        {
            let prev = buf.buf.text_cache.clone();
            buf.buf.text_cache = patch.proposed_text.clone();
            buf.buf.apply_edit(prev);
            buf.dirty = true;
            buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
            buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
            buf.diagnostics.extend(run_local_metadata_preflight(
                &self.workspace_root,
                &buf.file.rel_path,
                &buf.buf.text_cache,
            ));
        } else {
            let abs = self.workspace_root.join(&patch.file_path);
            if let Some(parent) = abs.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = write_text_file(&abs, &patch.proposed_text);
        }
    }

    fn snapshot_files_for_checkpoint(&self, paths: &[String]) -> WorkspaceCheckpoint {
        let mut snapshots = HashMap::new();
        for rel in paths {
            let content = if let Some(buf) = self.open_buffers.iter().find(|b| &b.file.rel_path == rel) {
                Some(buf.buf.text_cache.clone())
            } else {
                fs::read_to_string(self.workspace_root.join(rel)).ok()
            };
            snapshots.insert(rel.clone(), content);
        }
        WorkspaceCheckpoint {
            id: format!("cp-{}", self.agent_sessions.active().checkpoints.len() + 1),
            label: self.agent_sessions.active().title.clone(),
            file_snapshots: snapshots,
        }
    }

    fn apply_changeset(&mut self, patch_idx: Option<usize>) {
        let patches_to_apply: Vec<(usize, FilePatchProposal)> = {
            let Some(cs) = &self.agent_sessions.active().pending_changeset else {
                return;
            };
            cs.patches
                .iter()
                .enumerate()
                .filter(|(i, p)| p.accepted.is_none() && patch_idx.is_none_or(|target| *i == target))
                .map(|(i, p)| (i, p.clone()))
                .collect()
        };
        if patches_to_apply.is_empty() {
            return;
        }
        let paths: Vec<String> = patches_to_apply.iter().map(|(_, p)| p.file_path.clone()).collect();
        let cp = self.snapshot_files_for_checkpoint(&paths);
        self.agent_sessions.active_mut().checkpoints.push(cp);

        for (_, p) in &patches_to_apply {
            self.apply_patch_to_workspace(p);
        }

        let all_resolved = {
            let sess = self.agent_sessions.active_mut();
            if let Some(cs) = &mut sess.pending_changeset {
                for (idx, _) in &patches_to_apply {
                    if let Some(p) = cs.patches.get_mut(*idx) {
                        p.accepted = Some(true);
                    }
                }
                cs.patches.iter().all(|p| p.accepted.is_some())
            } else {
                true
            }
        };

        if all_resolved {
            self.agent_sessions.active_mut().pending_changeset = None;
            for (i, (_, st)) in self.agent_sessions.active_mut().timeline.iter_mut().enumerate() {
                if i <= 2 {
                    *st = "done".to_string();
                } else if i == 3 {
                    *st = if self.ai_auto_verify { "running".to_string() } else { "done".to_string() };
                }
            }
            if self.ai_auto_verify {
                if let Some(suite) = self.test_suites.first().cloned() {
                    let target = suite.tests.first().map(|t| t.name.clone());
                    spawn_run_unit_tests(
                        self.tx.clone(),
                        self.workspace_root.clone(),
                        self.selected_org.clone(),
                        suite.framework,
                        target,
                    );
                }
                for (_, st) in &mut self.agent_sessions.active_mut().timeline {
                    *st = "done".to_string();
                }
            }
        }
        self.agent_sessions.save_for_workspace(&self.workspace_root);
        self.toast(
            ToastKind::Success,
            "Applied Agent Patch",
            format!("Updated {} file(s) (checkpoint saved)", patches_to_apply.len()),
        );
    }

    fn rollback_last_checkpoint(&mut self) {
        let Some(cp) = self.agent_sessions.active_mut().checkpoints.pop() else {
            self.toast(ToastKind::Info, "Rollback", "No checkpoint available to restore");
            return;
        };
        let count = cp.file_snapshots.len();
        for (rel, prev_opt) in cp.file_snapshots {
            match prev_opt {
                Some(prev_text) => {
                    if let Some(buf) = self.open_buffers.iter_mut().find(|b| b.file.rel_path == rel) {
                        let before = buf.buf.text_cache.clone();
                        buf.buf.text_cache = prev_text;
                        buf.buf.apply_edit(before);
                        buf.dirty = true;
                        buf.symbols = extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                        buf.diagnostics = run_local_diagnostics(&buf.file.rel_path, &buf.buf.text_cache);
                    } else {
                        let _ = write_text_file(&self.workspace_root.join(&rel), &prev_text);
                    }
                }
                None => {
                    let abs = self.workspace_root.join(&rel);
                    if abs.exists() {
                        let _ = fs::remove_file(abs);
                    }
                }
            }
        }
        self.agent_sessions.save_for_workspace(&self.workspace_root);
        self.toast(ToastKind::Info, "Checkpoint Restored", format!("Reverted {count} file(s)"));
    }

    fn total_problem_count(&self) -> usize {
        self.open_buffers.iter().map(|b| b.diagnostics.len()).sum()
    }

    fn total_bookmark_count(&self) -> usize {
        self.open_buffers.iter().map(|b| b.buf.bookmarks.len()).sum()
    }


}
