use crate::editor::{
    CodeSymbol, RopeBuffer,
};
use crate::harness_bridge::HarnessGateRequestData;
use crate::lsp_dap::DiagnosticItem;
use crate::workspace::{
    FlowNodeSummary, WorkspaceFile,
};
use eframe::egui::{self};


pub(super) struct OpenBuffer {
    pub(super) file: WorkspaceFile,
    pub(super) buf: RopeBuffer,
    pub(super) dirty: bool,
    pub(super) pinned: bool,
    pub(super) is_scratchpad: bool,
    pub(super) cursor_line: usize,
    pub(super) cursor_col: usize,
    pub(super) cursor_char_idx: usize,
    pub(super) selection_start_char: usize,
    pub(super) selection_end_char: usize,
    pub(super) selection_chars: usize,
    pub(super) caret_screen_pos: Option<egui::Pos2>,
    pub(super) symbols: Vec<CodeSymbol>,
    pub(super) diagnostics: Vec<DiagnosticItem>,
    pub(super) flow_nodes: Vec<FlowNodeSummary>,
    pub(super) md_preview: bool,
    pub(super) disk_changed_prompt: bool,
    pub(super) multi_cursor_ranges: Vec<(usize, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BottomTab {
    Terminal,
    Problems,
    Tests,
    References,
    Debugger,
    ApexExecution,
    ApexSoql,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ApexExecutionTabKind {
    Apex,
    LogsList,
    #[allow(dead_code)]
    LogView,
}

#[derive(Clone, Debug)]
pub(super) struct ApexExecutionTab {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) kind: ApexExecutionTabKind,
    pub(super) source_rel_path: Option<String>,
    pub(super) target_org: String,
    pub(super) raw_output: String,
    pub(super) parsed: Option<crate::sf_debug_center::ParsedApexExecutionLog>,
    #[allow(dead_code)]
    pub(super) log_id: Option<String>,
    pub(super) pinned: bool,
}

#[derive(Clone, Debug)]
pub(super) struct SoqlResultTab {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) source_rel_path: Option<String>,
    pub(super) query: String,
    pub(super) result: Option<crate::harness_bridge::SoqlResultData>,
    pub(super) target_org: String,
    pub(super) is_tooling: bool,
    pub(super) pinned: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SfDevToolTab {
    Soql,
    Describe,
    AnonApex,
    DeployList,
    RetrieveMetadata,
    DebugCenter,
    RestExplorer,
    PlatformEvents,
    AsyncMonitor,
    OrgCompare,
    BulkStudio,
    PermBuilder,
    Generators,
    PrettierHub,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LeftTab {
    Explorer,
    Search,
    Git,
    Salesforce,
    SfDevTools,
    Outline,
}

#[derive(Clone, Debug)]
pub(super) struct GhostSuggestion {
    pub(super) target_file: String,
    pub(super) char_idx: usize,
    pub(super) text: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct InlineAiState {
    pub(super) open: bool,
    pub(super) prompt: String,
    pub(super) focus_requested: bool,
    pub(super) generating: bool,
    pub(super) target_file: String,
    pub(super) anchor_line: usize,
    pub(super) selection_range: (usize, usize),
    pub(super) original_slice: String,
    pub(super) proposed_slice: Option<String>,
    pub(super) proposed_full: Option<String>,
}

pub(super) struct HarnessGateModalState {
    pub(super) req: HarnessGateRequestData,
    pub(super) input_text: String,
    pub(super) feedback_text: String,
    pub(super) minimized: bool,
}

pub(super) enum SfFileAction {
    Validate(String),
    Deploy(String),
    Retrieve(String),
}

#[derive(Default)]
pub(super) struct BufferPaneActions {
    pub(super) should_save: bool,
    pub(super) changed: bool,
    pub(super) should_format: bool,
    pub(super) toggle_bookmark_line: Option<usize>,
    pub(super) goto_line: Option<usize>,
    pub(super) quick_fix_idx: Option<usize>,
    pub(super) font_delta: f32,
    pub(super) toggle_wrap: bool,
    pub(super) toggle_minimap: bool,
    pub(super) copy_path: bool,
    pub(super) run_apex_tests: bool,
    pub(super) refresh_apex_coverage: bool,
    pub(super) cover_uncovered_branches: bool,
    pub(super) escalate_inline_ai_prompt: Option<String>,
    pub(super) open_deploy_wizard: bool,
    pub(super) open_debug_logs: bool,
    pub(super) sf_validate_file: bool,
    pub(super) sf_deploy_file: bool,
    pub(super) sf_retrieve_file: bool,
    pub(super) sf_diff_org: bool,
    pub(super) sf_delete_org: bool,
    pub(super) sf_grant_access: bool,
    pub(super) undo_file: bool,
    pub(super) redo_file: bool,
    pub(super) cut_selection: bool,
    pub(super) copy_selection: bool,
    pub(super) paste_clipboard: bool,
    pub(super) select_all: bool,
    pub(super) ai_draft_suggestion: Option<String>,
    pub(super) dismiss_ai_suggestion: bool,
    pub(super) accept_ghost_word: bool,
    pub(super) go_to_definition: bool,
    pub(super) find_references: Option<String>,
    pub(super) toggle_comment: bool,
    pub(super) duplicate_line: bool,
    pub(super) delete_line: bool,
    pub(super) trigger_autocomplete: bool,
    pub(super) ask_ai_selection: Option<String>,
    pub(super) open_merge_resolver: bool,
    pub(super) sf_run_apex: Option<String>,
    pub(super) sf_debug_apex: Option<String>,
    pub(super) sf_run_soql: Option<(String, bool)>,
    pub(super) sf_set_apex_target_org: bool,
    pub(super) sf_set_soql_target_org: bool,
    pub(super) sf_toggle_soql_tooling: bool,
}

#[derive(Clone, Debug)]
pub(super) struct MergeConflictHunk {
    pub(super) start_line: usize,
    pub(super) end_line: usize,
    pub(super) ours_label: String,
    pub(super) theirs_label: String,
    pub(super) ours_lines: Vec<String>,
    pub(super) theirs_lines: Vec<String>,
    /// None = unresolved, Some(0) = Current, Some(1) = Incoming, Some(2) = Both
    pub(super) choice: Option<u8>,
}

#[derive(Clone, Debug)]
pub(super) struct MergeConflictWindowState {
    pub(super) rel_path: String,
    pub(super) original_text: String,
    pub(super) hunks: Vec<MergeConflictHunk>,
    pub(super) selected_hunk: usize,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(super) enum ProtectedOrgAction {
    DeployFile(String),
    DeployFileList(Vec<String>),
    DeleteFile(String),
    DeployPermSet(String),
}

#[derive(Clone, Debug)]
pub(super) struct ProtectedOrgConfirm {
    pub(super) org: String,
    pub(super) reason: String,
    pub(super) action: ProtectedOrgAction,
}

#[derive(Clone, Debug)]
pub(super) struct FolderDeployGuardModal {
    pub(super) org: String,
    pub(super) folder_rel_path: String,
    pub(super) component_count: usize,
    pub(super) sample_files: Vec<String>,
    pub(super) action_label: String,
    pub(super) action: ProtectedOrgAction,
}

#[derive(Clone, Debug)]
pub(super) struct OrgDiffModalState {
    pub(super) rel_path: String,
    pub(super) local_content: String,
    pub(super) org_content: String,
    pub(super) org_modified_by: String,
    pub(super) org_modified_date: String,
}

#[derive(Clone, Debug)]
pub(super) struct GrantAccessModalState {
    pub(super) component_rel_path: String,
    pub(super) available_perm_files: Vec<(String, bool)>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct IdeUpdateState {
    pub(super) modal_open: bool,
    pub(super) checking: bool,
    pub(super) downloading: bool,
    pub(super) download_progress: Option<(u64, Option<u64>)>,
    pub(super) status_message: Option<String>,
    pub(super) error_message: Option<String>,
    pub(super) available_release: Option<crate::updater::UpdateCheckOutcome>,
    pub(super) staged_update: Option<crate::updater::StagedUpdate>,
    pub(super) repo_slug: String,
    pub(super) auto_check: bool,
}

