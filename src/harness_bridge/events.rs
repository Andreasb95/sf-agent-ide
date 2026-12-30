use crate::deploy_workflow::{DeploymentRecord, SfDebugLogEntry};
use crate::search::ProjectSearchMatch;
use crate::sf_devtools::SfOrgEntry;
use crate::test_suite::{CoverageEntry, TestCaseNode, TestFramework};
use billes_harness_adapter::{GateKind as AdapterGateKind, HarnessBridge};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct RoutingProfileSummary {
    pub global_default: String,
    #[serde(default)]
    pub role_defaults: HashMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingConfigSummary {
    pub default_profile: String,
    pub profiles: HashMap<String, RoutingProfileSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentStepTelemetry {
    pub role: String,
    pub status: String,
    pub model: String,
    pub rule: String,
    pub tokens: u64,
}

#[derive(Clone, Debug)]

pub struct SoqlResultData {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_size: usize,
}

#[derive(Clone, Debug)]
pub struct SObjectFieldInfo {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub custom: bool,
}

#[derive(Clone)]
pub struct HarnessGateRequestData {
    pub bridge: Arc<HarnessBridge>,
    pub gate_id: String,
    pub kind: AdapterGateKind,
    pub title: String,
    pub description: String,
    pub choices: Option<Vec<String>>,
    pub default_value: Option<String>,
    pub allow_custom: bool,
    pub is_deploy_gate: bool,
    pub is_org_selection_gate: bool,
    pub is_interactive_chat: bool,
    pub pr_url: Option<String>,
}

impl std::fmt::Debug for HarnessGateRequestData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarnessGateRequestData")
            .field("gate_id", &self.gate_id)
            .field("kind", &self.kind)
            .field("title", &self.title)
            .finish()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HarnessSpecSummary {
    pub id: String,
    pub title: String,
    pub flow_mode: String,
    pub status: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HarnessCheckpointSummary {
    pub spec_id: String,
    pub checkpoint_id: String,
    pub label: String,
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderPickPurpose {
    NewProjectParent,
    CloneTarget,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub enum BridgeEvent {
    LogLine(String),
    OrgsLoaded(Vec<SfOrgEntry>),
    WorkspacePicked(PathBuf),
    FolderPicked { purpose: FolderPickPurpose, path: PathBuf },
    ProjectCreated { project_dir: PathBuf, entry_file: Option<PathBuf>, note: String },
    ProjectCreateFailed(String),
    GitRefreshed,
    FilesChanged,
    DiffLoaded { path: String, diff: String },
    SearchResults(Vec<ProjectSearchMatch>),
    TestSuiteUpdated {
        framework: TestFramework,
        results: Vec<TestCaseNode>,
        coverage: Vec<CoverageEntry>,
    },
    TestRunProgress {
        phase: String,
        target: String,
        active: bool,
    },
    OrgTestSyncChecked(std::collections::HashMap<String, crate::test_suite::OrgSyncStatus>),
    DeployValidated(String),
    DeployWorkflowFinished(DeploymentRecord),
    DebugLogsLoaded(Vec<SfDebugLogEntry>),
    BlameLoaded { path: String, lines: Vec<(String, String, String)> },
    CloneFinished { target_dir: PathBuf, ok: bool, message: String },
    #[allow(dead_code)]
    LspStatusChanged { lang_id: String, running: bool, message: String },
    SoqlLoaded(SoqlResultData),
    SObjectDescribed { sobject: String, fields: Vec<SObjectFieldInfo> },
    ApexLineCoverageLoaded(std::collections::HashMap<String, crate::test_suite::ClassLineCoverage>),
    AsyncJobsLoaded(Vec<crate::sf_async_monitor::AsyncApexJobRow>),
    AsyncJobAborted { job_id: String, message: String },
    AnonApexOutput(String),
    AgentStep(AgentStepTelemetry),
    AgentStreamDelta { session_id: String, delta: String },
    #[allow(dead_code)]
    AgentTimelineUpdate { session_id: String, title: String, steps: Vec<(String, String)> },
    AgentToolCall {
        session_id: String,
        call_id: String,
        tool_name: String,
        args_summary: String,
        requires_approval: bool,
    },
    AgentToolResult {
        session_id: String,
        call_id: String,
        #[allow(dead_code)]
        tool_name: String,
        ok: bool,
        summary: String,
    },
    AgentProposedChanges {
        session_id: String,
        title: String,
        patches: Vec<crate::agent::session::FilePatchProposal>,
        verify_command: Option<String>,
    },
    AgentTurnFinished {
        session_id: String,
        ok: bool,
        reply: Option<String>,
        error: Option<String>,
        usage_tokens: u64,
    },
    HarnessGateRequest(HarnessGateRequestData),
    HarnessGateResolved { gate_id: String },
    HarnessStatusUpdate {
        session_id: String,
        stage_index: i32,
        message: String,
    },
    HarnessUsageUpdate {
        session_id: String,
        total_tokens: u64,
        cost_usd: f64,
    },
    HarnessContextUpdate {
        session_id: String,
        used_tokens: u64,
        max_tokens: u64,
        breakdown: Option<crate::agent::session::ContextWindowBreakdownSummary>,
    },
    HarnessModelUsed {
        session_id: String,
        role: String,
        tier: String,
        model: String,
        decision: Option<crate::agent::session::ModelRoutingDecisionSummary>,
    },
    HarnessTimelineEvent {
        session_id: String,
        entry: crate::agent::session::AgentTimelineEntry,
    },
    HarnessCycleUpdate {
        session_id: String,
        cycle: u32,
        max_cycles: u32,
    },
    HarnessPackageUpdate {
        session_id: String,
        package_id: String,
        kind: String,
        title: String,
        specialty: Option<String>,
        status: String,
        cycle: u32,
        error_summary: Option<String>,
    },
    HarnessSpecsLoaded(Vec<HarnessSpecSummary>),
    HarnessSpecUpserted(HarnessSpecSummary),
    HarnessCheckpointsLoaded(Vec<HarnessCheckpointSummary>),
    CodeIndexReady(crate::code_index::CodeIndex),
    InlineAiReady {
        target_file: String,
        anchor_line: usize,
        proposed_slice: String,
        proposed_full: String,
    },
    GhostSuggestionReady {
        target_file: String,
        char_idx: usize,
        text: String,
    },
    AiConnectionTestResult {
        ok: bool,
        message: String,
    },
    SfError {
        title: String,
        message: String,
    },
    DeployListScanned {
        items: Vec<crate::sf_deploy_list::DeployListItem>,
    },
    OrgMetadataListed {
        rows: Vec<crate::sf_deploy_list::OrgMetadataRow>,
    },
    OrgDiffLoaded {
        rel_path: String,
        local_content: String,
        org_content: String,
        org_modified_by: String,
        org_modified_date: String,
    },
    ConflictDetected(crate::sf_deploy_list::MergeConflictState),
    AnonApexParsed {
        raw_output: String,
        parsed: crate::sf_debug_center::ParsedApexExecutionLog,
    },
    TraceFlagsLoaded(Vec<crate::sf_debug_center::TraceFlagRecord>),
    OrgUsersLoaded(Vec<(String, String)>),
    ApexClassesLoaded(Vec<(String, String)>),
    RestExplorerResult {
        status_label: String,
        body: String,
    },
    PlatformEventPublished(String),
    SObjectNamesLoaded(Vec<String>),
    RestExplorerDiscovered {
        sobjects: Vec<crate::sf_explorers::SObjectSummary>,
        root_resources: Vec<(String, String)>,
        custom_endpoints: Vec<crate::sf_explorers::ApiEndpointItem>,
    },
    RestSampleBodyLoaded {
        sobject: String,
        body: String,
    },
    PlatformEventsDiscovered(Vec<crate::sf_explorers::PlatformEventInfo>),
    PlatformEventDescribed {
        event_name: String,
        fields: Vec<crate::sf_explorers::PlatformEventFieldInfo>,
        json_template: String,
        apex_template: String,
    },
    PrettierFormatted {
        rel_path: String,
        formatted: String,
    },
    PrettierOutput(String),
    OrgFieldsLoaded {
        sobject: String,
        fields: Vec<String>,
    },
    UpdateCheckFinished {
        silent_on_error: bool,
        result: Result<crate::updater::UpdateCheckOutcome, String>,
    },
    UpdateDownloadProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    UpdateDownloadFinished(Result<crate::updater::StagedUpdate, String>),
    ToolsChecked(Vec<crate::tool_installer::ToolStatus>),
    ToolInstallFinished {
        tool: crate::tool_installer::ToolKind,
        result: Result<String, String>,
        statuses: Vec<crate::tool_installer::ToolStatus>,
    },
    CommandFinished,
}

