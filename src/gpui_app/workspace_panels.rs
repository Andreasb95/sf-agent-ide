use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use gpui_kit::base::input::{Diagnostic, DiagnosticSeverity};
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{
        CompletionProvider, DefinitionProvider, DocumentRangeSemanticTokensProvider, Editor,
        EditorState, HoverProvider, Input, InputEvent, InputState, Position, Rope, RopeExt as _,
        TabSize, default_context_menu,
    },
    label::Label,
    menu::{DropdownMenu as _, PopupMenuItem},
    scroll::ScrollableElement,
    tree::{TreeItem, TreeState, tree},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::agent::client::{AiProvider, ChatMessage, LlmClient, LlmConfig};
use crate::agent::session::{AgentMode, SessionStore};
use crate::code_index::CodeIndex;
use crate::harness_bridge::BridgeEvent;
use crate::lsp_dap::{DiagnosticItem, run_local_diagnostics};
use crate::sf_devtools::run_local_metadata_preflight;
use crate::sf_schema_cache::{OrgSchemaCache, SoqlSuggestionResult, apply_soql_suggestion, suggest_soql_at_end};
use crate::terminal::PtyTerminalSession;
use crate::test_suite::{TestFramework, TestStatus, TestSuiteGroup, discover_workspace_tests};
use crate::workspace::{
    ExplorerNode, SfFileKind, WorkspaceFile, build_explorer_tree_with_options,
};

use super::theme::{UiTheme, cobalt, danger_col, success_col, teal, ui_theme, warning_col};

actions!(
    billes_editor,
    [
        EditorRetrieveOrg,
        EditorValidateOrg,
        EditorDeployOrg,
        EditorRunTestClass,
        EditorRunTestMethod,
        EditorRunTestDebug,
        EditorToggleBreakpoint,
    ]
);

pub struct ExplorerPanel {
    pub workspace_root: PathBuf,
    pub files: Vec<WorkspaceFile>,
    file_index: Rc<HashMap<String, WorkspaceFile>>,
    pub filter_input: Entity<InputState>,
    pub show_internal: bool,
    pub sf_mode: bool,
    pub tree_state: Entity<TreeState>,
    pub on_open_file: std::rc::Rc<dyn Fn(WorkspaceFile, &mut Window, &mut App) + 'static>,
    pub on_open_project: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App) + 'static>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ExplorerPanel {
    pub fn new(
        workspace_root: PathBuf,
        files: Vec<WorkspaceFile>,
        on_open_file: impl Fn(WorkspaceFile, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter files..."));
        let nodes = build_explorer_tree_with_options(&files, "", &Default::default(), false, true);
        let items = to_tree_items(&nodes, false, false);
        let tree_state = cx.new(|cx| TreeState::new(cx).items(items));

        let sub = cx.subscribe_in(&filter_input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.rebuild_tree(cx);
            }
        });

        let file_index = Rc::new(
            files
                .iter()
                .map(|f| (f.rel_path.clone(), f.clone()))
                .collect::<HashMap<_, _>>(),
        );

        Self {
            workspace_root,
            files,
            file_index,
            filter_input,
            show_internal: false,
            sf_mode: false,
            tree_state,
            on_open_file: std::rc::Rc::new(on_open_file),
            on_open_project: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        }
    }

    pub fn set_files(&mut self, files: Vec<WorkspaceFile>, cx: &mut Context<Self>) {
        self.file_index = Rc::new(
            files
                .iter()
                .map(|f| (f.rel_path.clone(), f.clone()))
                .collect::<HashMap<_, _>>(),
        );
        self.files = files;
        self.rebuild_tree(cx);
    }

    pub fn rebuild_tree(&mut self, cx: &mut Context<Self>) {
        let filter = self.filter_input.read(cx).value().to_string();
        let force_expand = !filter.trim().is_empty();
        let nodes = build_explorer_tree_with_options(
            &self.files,
            &filter,
            &Default::default(),
            self.sf_mode,
            !self.sf_mode,
        );
        let items = to_tree_items(&nodes, self.show_internal, force_expand);
        self.tree_state.update(cx, |ts, cx| {
            ts.set_items(items, cx);
        });
        cx.notify();
    }
}

fn to_tree_items(nodes: &[ExplorerNode], show_internal: bool, force_expand: bool) -> Vec<TreeItem> {
    nodes
        .iter()
        .filter_map(|node| match node {
            ExplorerNode::Dir { name, rel_path, children } => {
                if !show_internal && !force_expand && name.starts_with('.') {
                    return None;
                }
                Some(
                    TreeItem::new(rel_path.clone(), name.clone())
                        .expanded(force_expand)
                        .children(to_tree_items(children, show_internal, force_expand)),
                )
            }
            ExplorerNode::File(f) => {
                if !show_internal && !force_expand && f.name.starts_with('.') {
                    return None;
                }
                Some(TreeItem::new(f.rel_path.clone(), f.name.clone()))
            }
        })
        .collect()
}

impl EventEmitter<PanelEvent> for ExplorerPanel {}
impl Focusable for ExplorerPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for ExplorerPanel {
    fn panel_name(&self) -> &'static str {
        "ExplorerPanel"
    }
}
impl Panel for ExplorerPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Explorer"
    }
}

impl Render for ExplorerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = ui_theme();
        let file_index = Rc::clone(&self.file_index);
        let on_open_file = std::rc::Rc::clone(&self.on_open_file);

        v_flex()
            .size_full()
            .bg(t.bg_panel)
            .child(
                h_flex()
                    .px(t.pad_x)
                    .py(t.pad_y)
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .child(
                        div()
                            .text_size(t.header_size)
                            .font_weight(t.header_weight)
                            .line_height(t.header_line_height)
                            .text_color(t.text_primary)
                            .child("Explorer"),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .when_some(self.on_open_project.clone(), |row, on_open_proj| {
                                row.child(
                                    Button::new("exp-open-proj")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::FolderOpen)
                                        .tooltip("Switch Project / Open Folder")
                                        .on_click(move |_, window, cx| {
                                            (on_open_proj)(window, cx);
                                        }),
                                )
                            })
                            .child(
                                Button::new("exp-sf")
                                    .xsmall()
                                    .when(self.sf_mode, |b| b.primary())
                                    .when(!self.sf_mode, |b| b.ghost())
                                    .label(if self.sf_mode { "SF" } else { "Files" })
                                    .tooltip("Toggle Files / SF Metadata tree")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sf_mode = !this.sf_mode;
                                        this.rebuild_tree(cx);
                                    })),
                            )
                            .child(
                                Button::new("exp-hidden")
                                    .xsmall()
                                    .when(self.show_internal, |b| b.primary())
                                    .when(!self.show_internal, |b| b.ghost())
                                    .label(".*")
                                    .tooltip("Toggle hidden dotfiles (.*)")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_internal = !this.show_internal;
                                        this.rebuild_tree(cx);
                                    })),
                            ),
                    ),
            )
            .child(div().px_2().py_1().child(Input::new(&self.filter_input)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px_1()
                    .child(tree(&self.tree_state, move |ix, entry, selected, _, _| {
                        let item = entry.item();
                        let rel = item.id.to_string();
                        let is_folder = entry.is_folder();
                        let icon = if is_folder {
                            if entry.is_expanded() {
                                IconName::FolderOpen
                            } else {
                                IconName::Folder
                            }
                        } else {
                            IconName::File
                        };
                        let found_file = file_index.get(&rel).cloned();
                        let on_open = std::rc::Rc::clone(&on_open_file);
                        let (badge_txt, badge_col) = file_icon_badge(found_file.as_ref(), &rel, is_folder);

                        gpui_kit::component::list::ListItem::new(ix)
                            .selected(selected)
                            .on_click(move |_, window, cx| {
                                if let Some(wf) = found_file.clone() {
                                    (on_open)(wf, window, cx);
                                }
                            })
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Icon::new(icon)
                                            .small()
                                            .when_some(badge_col, |i, c| i.text_color(c)),
                                    )
                                    .when_some(badge_txt, |row, tag| {
                                        row.child(
                                            Label::new(tag)
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(badge_col.unwrap_or(theme.muted_foreground)),
                                        )
                                    })
                                    .child(Label::new(item.label.clone()).text_xs()),
                            )
                    })),
            )
    }
}

fn file_icon_badge(
    file: Option<&WorkspaceFile>,
    rel: &str,
    is_folder: bool,
) -> (Option<&'static str>, Option<Hsla>) {
    if is_folder {
        return (None, Some(cobalt()));
    }
    let lower = rel.to_ascii_lowercase();
    if let Some(wf) = file {
        match wf.kind {
            SfFileKind::ApexClass => return (Some("CLS"), Some(cobalt())),
            SfFileKind::ApexTrigger => return (Some("TRG"), Some(warning_col())),
            SfFileKind::FlowMetadata => return (Some("FLOW"), Some(teal())),
            SfFileKind::XmlMetadata => return (Some("XML"), Some(teal())),
            SfFileKind::LwcComponent => {
                if lower.ends_with(".html") {
                    return (Some("HTML"), Some(danger_col()));
                } else if lower.ends_with(".css") {
                    return (Some("CSS"), Some(teal()));
                }
                return (Some("JS"), Some(warning_col()));
            }
            SfFileKind::RustSource => return (Some("RS"), Some(warning_col())),
            SfFileKind::ConfigJson => return (Some("JSON"), Some(success_col())),
            SfFileKind::Markdown => return (Some("MD"), Some(teal())),
            SfFileKind::Other => {}
        }
    }
    if lower.ends_with(".rs") {
        (Some("RS"), Some(warning_col()))
    } else if lower.ends_with(".toml") {
        (Some("TOML"), Some(cobalt()))
    } else if lower.ends_with(".json") {
        (Some("JSON"), Some(success_col()))
    } else if lower.ends_with(".md") {
        (Some("MD"), Some(teal()))
    } else if lower.ends_with(".xml") {
        (Some("XML"), Some(teal()))
    } else if lower.ends_with(".js") {
        (Some("JS"), Some(warning_col()))
    } else if lower.ends_with(".html") {
        (Some("HTML"), Some(danger_col()))
    } else if lower.ends_with(".css") {
        (Some("CSS"), Some(teal()))
    } else {
        (None, None)
    }
}

pub struct EditorPanel {
    pub file: WorkspaceFile,
    pub editor: Entity<EditorState>,
    pub dirty: bool,
    pub is_active_tab: bool,
    pub diagnostics: Vec<DiagnosticItem>,
    pub lsp_diagnostics: Vec<DiagnosticItem>,
    pub schema_cache: Arc<OrgSchemaCache>,
    shared_schema_cache: Arc<std::sync::RwLock<Arc<OrgSchemaCache>>>,
    shared_code_index: Arc<std::sync::RwLock<Arc<CodeIndex>>>,
    sf_lsp: Option<Arc<super::sf_lsp_bridge::SfLspBridge>>,
    soql_suggestions: Option<SoqlSuggestionResult>,
    pub breakpoints: std::collections::BTreeSet<usize>,
    pub line_coverage: Option<crate::test_suite::ClassLineCoverage>,
    pub active_replay_line: Option<usize>,
    pub on_run_test: Option<Rc<dyn Fn(String, bool, &mut Window, &mut App) + 'static>>,
    pub on_run_test_coverage: Option<Rc<dyn Fn(String, &mut Window, &mut App) + 'static>>,
    pub on_save_watch: Option<Rc<dyn Fn(String, &mut Window, &mut App) + 'static>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

fn is_soql_capable_path(rel_path: &str) -> bool {
    let lower_path = rel_path.to_ascii_lowercase();
    lower_path.ends_with(".cls")
        || lower_path.ends_with(".trigger")
        || lower_path.ends_with(".apex")
        || lower_path.ends_with(".soql")
        || lower_path.ends_with(".sql")
}

fn extract_method_name_from_line(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let void_pos = lower.find("void ")?;
    let after_void = line[void_pos + 5..].trim_start();
    let end = after_void.find('(')?;
    let name = after_void[..end].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

impl EditorPanel {
    pub fn new(
        workspace_root: &PathBuf,
        file: WorkspaceFile,
        sf_lsp: Option<Arc<super::sf_lsp_bridge::SfLspBridge>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let content = std::fs::read_to_string(&file.abs_path).unwrap_or_default();
        if let Some(ref bridge) = sf_lsp {
            bridge.notify_open_or_change(&file.abs_path, &file.rel_path, &content);
        }
        let lsp_diagnostics = sf_lsp
            .as_ref()
            .map(|b| b.diagnostics_for_path(&file.abs_path))
            .unwrap_or_default();
        let lang = language_for_file(&file);
        let mut diagnostics = run_local_diagnostics(&file.rel_path, &content);
        diagnostics.extend(run_local_metadata_preflight(workspace_root, &file.rel_path, &content));
        let schema_cache = Arc::new(OrgSchemaCache::default());
        let shared_schema_cache = Arc::new(std::sync::RwLock::new(Arc::clone(&schema_cache)));
        let shared_code_index = Arc::new(std::sync::RwLock::new(Arc::new(CodeIndex::default())));
        let soql_suggestions = if is_soql_capable_path(&file.rel_path) {
            Some(suggest_soql_at_end(&content, &schema_cache))
        } else {
            None
        };

        let rel_for_comp = file.rel_path.clone();
        let ws_for_comp = workspace_root.clone();
        let cache_for_comp = Arc::clone(&shared_schema_cache);
        let idx_for_comp = Arc::clone(&shared_code_index);
        let editor = cx.new(|cx| {
            let mut ed = EditorState::new(window, cx)
                .language(lang)
                .searchable(true)
                .line_number(true)
                .indent_guides(true)
                .tab_size(TabSize { tab_size: 4, hard_tabs: false })
                .default_value(content);
            ed.lsp_mut().completion_provider = Some(Rc::new(BilleCompletionProvider {
                rel_path: rel_for_comp.clone(),
                workspace_root: ws_for_comp.clone(),
                schema_cache: Arc::clone(&cache_for_comp),
                code_index: Arc::clone(&idx_for_comp),
            }));
            ed.lsp_mut().hover_provider = Some(Rc::new(BilleHoverProvider {
                rel_path: rel_for_comp.clone(),
                workspace_root: ws_for_comp.clone(),
                schema_cache: cache_for_comp,
                code_index: Arc::clone(&idx_for_comp),
            }));
            ed.lsp_mut().definition_provider = Some(Rc::new(BilleDefinitionProvider {
                rel_path: rel_for_comp,
                workspace_root: ws_for_comp,
                code_index: idx_for_comp,
            }));
            ed.lsp_mut().semantic_tokens_provider = Some(Rc::new(RainbowBracketsProvider));
            ed
        });

        let ws_root = workspace_root.clone();
        let rel_path = file.rel_path.clone();
        let abs_path = file.abs_path.clone();
        let sub = cx.subscribe_in(&editor, window, move |this, ed, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.dirty = true;
                let text = ed.read(cx).value().to_string();
                if let Some(ref bridge) = this.sf_lsp {
                    bridge.notify_open_or_change(&abs_path, &rel_path, &text);
                }
                let mut diags = run_local_diagnostics(&rel_path, &text);
                diags.extend(run_local_metadata_preflight(&ws_root, &rel_path, &text));
                this.diagnostics = diags;
                this.soql_suggestions = if is_soql_capable_path(&rel_path) {
                    Some(suggest_soql_at_end(&text, &this.schema_cache))
                } else {
                    None
                };
                this.refresh_editor_diagnostics(cx);
                cx.notify();
            }
        });

        let panel = Self {
            file,
            editor,
            dirty: false,
            is_active_tab: true,
            diagnostics,
            lsp_diagnostics,
            schema_cache,
            shared_schema_cache,
            shared_code_index,
            sf_lsp,
            soql_suggestions,
            breakpoints: std::collections::BTreeSet::new(),
            line_coverage: None,
            active_replay_line: None,
            on_run_test: None,
            on_run_test_coverage: None,
            on_save_watch: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        };
        panel.refresh_editor_diagnostics(cx);
        panel
    }

    pub fn set_schema_cache(&mut self, cache: Arc<OrgSchemaCache>) {
        self.schema_cache = Arc::clone(&cache);
        if let Ok(mut guard) = self.shared_schema_cache.write() {
            *guard = cache;
        }
    }

    pub fn set_code_index(&mut self, index: Arc<CodeIndex>) {
        if let Ok(mut guard) = self.shared_code_index.write() {
            *guard = index;
        }
    }

    pub fn jump_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let zero_line = line.saturating_sub(1) as u32;
        self.editor.update(cx, |ed, cx| {
            ed.set_cursor_position(Position::new(zero_line, 0), window, cx);
        });
        cx.notify();
    }

    pub fn toggle_breakpoint_at_cursor(&mut self, cx: &mut Context<Self>) {
        let line = self.editor.read(cx).cursor_position().line as usize + 1;
        if !self.breakpoints.remove(&line) {
            self.breakpoints.insert(line);
        }
        self.refresh_editor_diagnostics(cx);
        cx.notify();
    }

    pub fn apply_line_coverage(
        &mut self,
        cov: Option<crate::test_suite::ClassLineCoverage>,
        cx: &mut Context<Self>,
    ) {
        self.line_coverage = cov;
        self.refresh_editor_diagnostics(cx);
        cx.notify();
    }

    pub fn set_replay_line(&mut self, line: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.active_replay_line = line;
        if let Some(ln) = line {
            self.jump_to_line(ln, window, cx);
        }
        self.refresh_editor_diagnostics(cx);
        cx.notify();
    }

    pub fn refresh_editor_diagnostics(&self, cx: &mut Context<Self>) {
        let local_diags = self.diagnostics.clone();
        let lsp_diags = self.lsp_diagnostics.clone();
        let cov = self.line_coverage.clone();
        let bps = self.breakpoints.clone();
        let replay = self.active_replay_line;
        self.editor.update(cx, |ed, cx| {
            if let Some(diags) = ed.diagnostics_mut() {
                diags.clear();
                for d in &local_diags {
                    let z = d.line.saturating_sub(1) as u32;
                    let sev = if d.severity.eq_ignore_ascii_case("error") {
                        DiagnosticSeverity::Error
                    } else {
                        DiagnosticSeverity::Warning
                    };
                    diags.push(
                        Diagnostic::new(Position::new(z, 0)..Position::new(z, 120), d.message.clone())
                            .with_severity(sev)
                            .with_source("apex-local"),
                    );
                }
                for d in &lsp_diags {
                    let z = d.line.saturating_sub(1) as u32;
                    let sev = if d.severity.eq_ignore_ascii_case("error") {
                        DiagnosticSeverity::Error
                    } else {
                        DiagnosticSeverity::Warning
                    };
                    diags.push(
                        Diagnostic::new(Position::new(z, 0)..Position::new(z, 120), d.message.clone())
                            .with_severity(sev)
                            .with_source("sf-lsp"),
                    );
                }
                if let Some(ref c) = cov {
                    for &ln in &c.uncovered {
                        let z = ln.saturating_sub(1) as u32;
                        diags.push(
                            Diagnostic::new(Position::new(z, 0)..Position::new(z, 120), "Uncovered by Apex tests")
                                .with_severity(DiagnosticSeverity::Warning)
                                .with_source("coverage"),
                        );
                    }
                }
                for &bp in &bps {
                    let z = bp.saturating_sub(1) as u32;
                    diags.push(
                        Diagnostic::new(Position::new(z, 0)..Position::new(z, 2), format!("Breakpoint (Line {bp})"))
                            .with_severity(DiagnosticSeverity::Hint)
                            .with_source("breakpoint"),
                    );
                }
                if let Some(rl) = replay {
                    let z = rl.saturating_sub(1) as u32;
                    diags.push(
                        Diagnostic::new(Position::new(z, 0)..Position::new(z, 120), format!("Replay Debugger ▶ Line {rl}"))
                            .with_severity(DiagnosticSeverity::Info)
                            .with_source("replay"),
                    );
                }
            }
            cx.notify();
        });
    }

    pub fn detected_inline_test_lenses(&self, cx: &App) -> Vec<(bool, String, usize)> {
        if !self.file.rel_path.to_ascii_lowercase().ends_with(".cls") {
            return Vec::new();
        }
        let content = self.editor.read(cx).value().to_string();
        if !content.to_ascii_lowercase().contains("@istest") {
            return Vec::new();
        }
        let class_name = self
            .file
            .abs_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("ApexTest")
            .to_string();

        let mut lenses = Vec::new();
        let mut lines_with_offsets: Vec<(usize, &str)> = Vec::new();
        let mut offset = 0usize;
        for line in content.split_inclusive('\n') {
            let trimmed_nl = line.trim_end_matches(['\r', '\n']);
            lines_with_offsets.push((offset, trimmed_nl));
            offset += line.len();
        }
        if lines_with_offsets.is_empty() && !content.is_empty() {
            lines_with_offsets.push((0, content.as_str()));
        }

        for (idx, (line_start, raw)) in lines_with_offsets.iter().enumerate() {
            let lower = raw.to_ascii_lowercase();
            let Some(at_pos) = lower.find("@istest") else {
                continue;
            };
            let byte_end = line_start + at_pos + "@istest".len();
            // Check inline or lookahead lines to determine class vs method
            let mut is_class = false;
            let mut method_name: Option<String> = None;

            if lower.contains(" class ") {
                is_class = true;
            } else if lower.contains("void ") {
                method_name = extract_method_name_from_line(raw);
            } else {
                for (_, next_raw) in lines_with_offsets.iter().skip(idx + 1).take(5) {
                    let nl = next_raw.trim().to_ascii_lowercase();
                    if nl.is_empty() || nl.starts_with("//") || nl.starts_with('@') {
                        continue;
                    }
                    if nl.contains(" class ") || nl.starts_with("class ") {
                        is_class = true;
                    } else if nl.contains("void ") {
                        method_name = extract_method_name_from_line(next_raw);
                    }
                    break;
                }
            }

            if is_class {
                lenses.push((true, class_name.clone(), byte_end));
            } else if let Some(m) = method_name {
                lenses.push((false, format!("{class_name}.{m}"), byte_end));
            }
        }
        lenses
    }

    pub fn save_with_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        self.save(cx)?;
        if let Some(cb) = self.on_save_watch.clone() {
            (cb)(self.file.rel_path.clone(), window, cx);
        }
        Ok(())
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let text = self.editor.read(cx).value().to_string();
        std::fs::write(&self.file.abs_path, text).map_err(|e| e.to_string())?;
        self.dirty = false;
        cx.notify();
        Ok(())
    }

    /// Returns `(ClassName, Option<MethodAtCursor>)` if this file is an Apex test class.
    pub fn apex_test_context(&self, cx: &App) -> Option<(String, Option<String>)> {
        if !self.file.rel_path.to_ascii_lowercase().ends_with(".cls") {
            return None;
        }
        let ed = self.editor.read(cx);
        let text = ed.value().to_string();
        let lower = text.to_ascii_lowercase();
        if !lower.contains("@istest") && !lower.contains("testmethod") {
            return None;
        }
        let class_name = self
            .file
            .name
            .strip_suffix(".cls")
            .unwrap_or(&self.file.name)
            .to_string();
        let cursor = ed.cursor();
        let method = find_apex_test_method_at_offset(&text, cursor);
        Some((class_name, method))
    }
}

fn find_apex_test_method_at_offset(text: &str, cursor_offset: usize) -> Option<String> {
    let mut byte_pos = 0usize;
    let mut saw_test_attr = false;
    let mut best_method: Option<String> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("@istest") {
            saw_test_attr = true;
        }
        let is_test_method = lower.contains("testmethod")
            || (saw_test_attr
                && trimmed.contains('(')
                && !lower.starts_with('@')
                && !lower.contains(" class ")
                && !trimmed.starts_with("//"));

        if is_test_method
            && let Some(paren_ix) = trimmed.find('(')
            && let Some(name) = trimmed[..paren_ix].split_whitespace().last()
            && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        {
            if byte_pos <= cursor_offset {
                best_method = Some(name.to_string());
            } else if best_method.is_none() {
                best_method = Some(name.to_string());
            }
            saw_test_attr = false;
        } else if !lower.starts_with('@') && !trimmed.is_empty() && !trimmed.starts_with("//") {
            saw_test_attr = false;
        }
        byte_pos += line.len() + 1;
    }

    best_method
}

fn language_for_file(file: &WorkspaceFile) -> &'static str {
    let lower = file.rel_path.to_ascii_lowercase();
    if lower.ends_with(".rs") {
        "rust"
    } else if lower.ends_with(".json") {
        "json"
    } else if lower.ends_with(".js") || lower.ends_with(".cjs") || lower.ends_with(".mjs") {
        "javascript"
    } else if lower.ends_with(".ts") {
        "typescript"
    } else if lower.ends_with(".html") {
        "html"
    } else if lower.ends_with(".css") {
        "css"
    } else if lower.ends_with(".xml") {
        "xml"
    } else if lower.ends_with(".md") {
        "markdown"
    } else if lower.ends_with(".toml") {
        "toml"
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        "yaml"
    } else if lower.ends_with(".sh") {
        "bash"
    } else if lower.ends_with(".ps1") {
        "powershell"
    } else if lower.ends_with(".soql") || lower.ends_with(".sql") {
        "sql"
    } else {
        match file.kind {
            SfFileKind::ApexClass | SfFileKind::ApexTrigger => "java",
            _ => "plaintext",
        }
    }
}

struct RainbowBracketsProvider;

impl DocumentRangeSemanticTokensProvider for RainbowBracketsProvider {
    fn legend(&self) -> lsp_types::SemanticTokensLegend {
        lsp_types::SemanticTokensLegend {
            token_types: vec![
                lsp_types::SemanticTokenType::new("keyword"),
                lsp_types::SemanticTokenType::new("string"),
                lsp_types::SemanticTokenType::new("number"),
                lsp_types::SemanticTokenType::new("function"),
                lsp_types::SemanticTokenType::new("type"),
                lsp_types::SemanticTokenType::new("variable.special"),
            ],
            token_modifiers: vec![],
        }
    }

    fn semantic_tokens(
        &self,
        text: &Rope,
        _range: std::ops::Range<usize>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<lsp_types::SemanticTokens>> {
        let full = text.to_string();
        let mut data = Vec::new();
        let mut depth: usize = 0;
        let mut prev_line: u32 = 0;
        let mut prev_col: u32 = 0;
        let mut in_block_comment = false;
        let mut in_single_quote = false;
        let mut in_double_quote = false;

        for (line_idx, line) in full.lines().enumerate() {
            let bytes = line.as_bytes();
            let mut i = 0;
            let line_u32 = line_idx as u32;
            while i < bytes.len() {
                let b = bytes[i];
                let next = bytes.get(i + 1).copied();
                if in_block_comment {
                    if b == b'*' && next == Some(b'/') {
                        in_block_comment = false;
                        i += 2;
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if in_single_quote {
                    if b == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b == b'\'' {
                        in_single_quote = false;
                    }
                    i += 1;
                    continue;
                }
                if in_double_quote {
                    if b == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b == b'"' {
                        in_double_quote = false;
                    }
                    i += 1;
                    continue;
                }
                if b == b'/' && next == Some(b'/') {
                    break;
                }
                if b == b'/' && next == Some(b'*') {
                    in_block_comment = true;
                    i += 2;
                    continue;
                }
                if b == b'\'' {
                    in_single_quote = true;
                    i += 1;
                    continue;
                }
                if b == b'"' {
                    in_double_quote = true;
                    i += 1;
                    continue;
                }

                let token_type = match b {
                    b'(' | b'{' | b'[' => {
                        let t = (depth % 6) as u32;
                        depth += 1;
                        Some(t)
                    }
                    b')' | b'}' | b']' => {
                        depth = depth.saturating_sub(1);
                        Some((depth % 6) as u32)
                    }
                    _ => None,
                };

                if let Some(tt) = token_type {
                    let col = i as u32;
                    let delta_line = line_u32 - prev_line;
                    let delta_start = if delta_line == 0 {
                        col - prev_col
                    } else {
                        col
                    };
                    data.push(lsp_types::SemanticToken {
                        delta_line,
                        delta_start,
                        length: 1,
                        token_type: tt,
                        token_modifiers_bitset: 0,
                    });
                    prev_line = line_u32;
                    prev_col = col;
                }
                i += 1;
            }
        }

        Task::ready(Ok(lsp_types::SemanticTokens {
            result_id: None,
            data,
        }))
    }
}

struct BilleCompletionProvider {
    rel_path: String,
    workspace_root: PathBuf,
    schema_cache: Arc<std::sync::RwLock<Arc<OrgSchemaCache>>>,
    code_index: Arc<std::sync::RwLock<Arc<CodeIndex>>>,
}

impl CompletionProvider for BilleCompletionProvider {
    fn is_completion_trigger(&self, _offset: usize, new_text: &str, _cx: &mut App) -> bool {
        new_text
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '@' | '<' | ':'))
    }

    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _trigger: lsp_types::CompletionContext,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<lsp_types::CompletionResponse>> {
        let len = text.len();
        let clamped = offset.min(len);
        let start = clamped.saturating_sub(160);
        let before = text.slice(start..clamped).to_string();
        let full_text = text.to_string();

        let token_start = before
            .rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '@')
            .map(|i| i + 1)
            .unwrap_or(0);
        let replace_byte_start = start + token_start;
        let replace_range = lsp_types::Range {
            start: text.offset_to_position(replace_byte_start),
            end: text.offset_to_position(clamped),
        };

        let cache = self
            .schema_cache
            .read()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_default();
        let code_idx = self
            .code_index
            .read()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_default();
        let items = build_code_completions(
            &self.rel_path,
            &self.workspace_root,
            &before,
            &full_text,
            &cache,
            &code_idx,
            replace_range,
        );
        Task::ready(Ok(lsp_types::CompletionResponse::Array(items)))
    }
}

fn mk_completion(
    label: &str,
    kind: lsp_types::CompletionItemKind,
    detail: &str,
    insert_text: Option<&str>,
    replace_range: lsp_types::Range,
) -> lsp_types::CompletionItem {
    let new_text = insert_text.unwrap_or(label).to_string();
    let is_snippet = new_text.contains("$0");
    lsp_types::CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail: if detail.is_empty() {
            None
        } else {
            Some(detail.to_string())
        },
        insert_text_format: is_snippet.then_some(lsp_types::InsertTextFormat::SNIPPET),
        text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
            range: replace_range,
            new_text,
        })),
        ..Default::default()
    }
}

fn infer_receiver_type(full_text: &str, receiver: &str) -> Option<String> {
    if receiver == "this" {
        return Some("this".to_string());
    }
    // Look for declarations like `Type receiver`, `List<Type> receiver`, `for (Type receiver : ...)`
    for line in full_text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
            continue;
        }
        // Match `<Type> <receiver>` followed by `=`, `;`, `)`, `:`, `,`
        if let Some(pos) = trimmed.find(receiver) {
            let after_ok = trimmed[pos + receiver.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            let before = trimmed[..pos].trim_end();
            let before_ok = trimmed[..pos]
                .chars()
                .last()
                .is_some_and(|c| c.is_whitespace());
            if after_ok && before_ok && !before.is_empty() {
                // Extract the type token right before `receiver` (handling `List<Account>` or `Account`)
                let mut depth = 0i32;
                let mut type_start = 0usize;
                for (idx, ch) in before.char_indices().rev() {
                    match ch {
                        '>' => depth += 1,
                        '<' => depth -= 1,
                        c if depth == 0 && !c.is_alphanumeric() && c != '_' && c != '.' => {
                            type_start = idx + ch.len_utf8();
                            break;
                        }
                        _ => {}
                    }
                }
                let raw_type = before[type_start..].trim();
                let base_type = raw_type.split('<').next().unwrap_or(raw_type).trim();
                if !base_type.is_empty()
                    && !matches!(
                        base_type,
                        "return" | "new" | "if" | "else" | "for" | "while" | "public" | "private" | "global" | "static"
                    )
                {
                    return Some(base_type.to_string());
                }
            }
        }
    }
    None
}

fn extract_file_methods_and_props(full_text: &str) -> Vec<(String, String, String)> {
    let mut results = Vec::new();
    for line in full_text.lines() {
        let t = line.trim();
        if t.starts_with("//")
            || t.starts_with("/*")
            || t.starts_with('*')
            || t.starts_with('@')
            || t.contains("new ")
            || t.contains('=')
            || t.starts_with("return ")
            || t.starts_with("insert ")
            || t.starts_with("update ")
            || t.starts_with("upsert ")
            || t.starts_with("delete ")
        {
            continue;
        }
        if !(t.ends_with('{') || t.ends_with(';')) {
            continue;
        }
        // Only treat lines starting with a modifier or return type as method declarations
        if let Some(paren_ix) = t.find('(') {
            let head = t[..paren_ix].trim();
            if let Some(name) = head.split_whitespace().last() {
                let valid = name
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '_')
                    && !matches!(
                        name,
                        "if" | "for" | "while" | "switch" | "catch" | "return" | "new" | "System"
                    );
                if valid && head.contains(' ') {
                    let tail = t[paren_ix..].split('{').next().unwrap_or("()").trim();
                    let sig = format!("{name}{tail}");
                    let ins = if tail.starts_with("()") {
                        format!("{name}()")
                    } else {
                        format!("{name}($0)")
                    };
                    results.push((name.to_string(), sig, ins));
                }
            }
        }
    }
    results
}

fn discover_local_sobject_fields(workspace_root: &std::path::Path, sobject: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let target_seg = format!("objects{}{}", std::path::MAIN_SEPARATOR, sobject.to_ascii_lowercase());
    let target_seg_slash = format!("objects/{}", sobject.to_ascii_lowercase());
    for entry in walkdir::WalkDir::new(workspace_root)
        .max_depth(8)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path_str = entry.path().to_string_lossy();
        let lower_path = path_str.to_ascii_lowercase();
        if (lower_path.contains(&target_seg) || lower_path.contains(&target_seg_slash))
            && lower_path.ends_with(".field-meta.xml")
            && let Some(fname) = entry.path().file_name().and_then(|n| n.to_str())
        {
            let api_name = fname.trim_end_matches(".field-meta.xml");
            if !api_name.is_empty() {
                fields.push(api_name.to_string());
            }
        }
    }
    fields.sort();
    fields.dedup();
    fields
}

fn apex_members_for_type(type_name: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    match type_name {
        "Assert" => &[
            ("areEqual", "void Assert.areEqual(Object expected, Object actual, [String msg])", "areEqual($0)"),
            ("areNotEqual", "void Assert.areNotEqual(Object notExpected, Object actual, [String msg])", "areNotEqual($0)"),
            ("isTrue", "void Assert.isTrue(Boolean condition, [String msg])", "isTrue($0)"),
            ("isFalse", "void Assert.isFalse(Boolean condition, [String msg])", "isFalse($0)"),
            ("isNull", "void Assert.isNull(Object value, [String msg])", "isNull($0)"),
            ("isNotNull", "void Assert.isNotNull(Object value, [String msg])", "isNotNull($0)"),
            ("isInstanceOfType", "void Assert.isInstanceOfType(Object instance, Type expectedType, [String msg])", "isInstanceOfType($0)"),
            ("isNotInstanceOfType", "void Assert.isNotInstanceOfType(Object instance, Type notExpectedType, [String msg])", "isNotInstanceOfType($0)"),
            ("fail", "void Assert.fail([String msg])", "fail($0)"),
        ],
        "System" => &[
            ("debug", "void System.debug([LoggingLevel logLevel], Object msg)", "debug($0)"),
            ("assert", "void System.assert(Boolean condition, [Object msg])", "assert($0)"),
            ("assertEquals", "void System.assertEquals(Object expected, Object actual, [Object msg])", "assertEquals($0)"),
            ("assertNotEquals", "void System.assertNotEquals(Object unexpected, Object actual, [Object msg])", "assertNotEquals($0)"),
            ("today", "Date System.today()", "today()"),
            ("now", "Datetime System.now()", "now()"),
            ("isBatch", "Boolean System.isBatch()", "isBatch()"),
            ("isFuture", "Boolean System.isFuture()", "isFuture()"),
            ("isQueueable", "Boolean System.isQueueable()", "isQueueable()"),
            ("isScheduled", "Boolean System.isScheduled()", "isScheduled()"),
            ("enqueueJob", "Id System.enqueueJob(Object queueable)", "enqueueJob($0)"),
            ("schedule", "String System.schedule(String jobName, String cronExp, Schedulable schedulable)", "schedule($0)"),
        ],
        "Database" => &[
            ("query", "List<SObject> Database.query(String query)", "query($0)"),
            ("insert", "Database.SaveResult[] Database.insert(SObject[] records, [Boolean allOrNone])", "insert($0)"),
            ("update", "Database.SaveResult[] Database.update(SObject[] records, [Boolean allOrNone])", "update($0)"),
            ("upsert", "Database.UpsertResult[] Database.upsert(SObject[] records, [Boolean allOrNone])", "upsert($0)"),
            ("delete", "Database.DeleteResult[] Database.delete(SObject[] records, [Boolean allOrNone])", "delete($0)"),
            ("undelete", "Database.UndeleteResult[] Database.undelete(SObject[] records, [Boolean allOrNone])", "undelete($0)"),
            ("executeBatch", "Id Database.executeBatch(Database.Batchable batchable, [Integer scopeSize])", "executeBatch($0)"),
            ("getQueryLocator", "Database.QueryLocator Database.getQueryLocator(String query)", "getQueryLocator($0)"),
            ("setSavepoint", "Savepoint Database.setSavepoint()", "setSavepoint()"),
            ("rollback", "void Database.rollback(Savepoint sp)", "rollback($0)"),
        ],
        "Schema" => &[
            ("getGlobalDescribe", "Map<String, Schema.SObjectType> Schema.getGlobalDescribe()", "getGlobalDescribe()"),
            ("SObjectType", "Schema.SObjectType", "SObjectType"),
            ("DescribeSObjectResult", "Schema.DescribeSObjectResult", "DescribeSObjectResult"),
            ("DescribeFieldResult", "Schema.DescribeFieldResult", "DescribeFieldResult"),
            ("SObjectField", "Schema.SObjectField", "SObjectField"),
        ],
        "Trigger" => &[
            ("new", "List<SObject> Trigger.new", "new"),
            ("old", "List<SObject> Trigger.old", "old"),
            ("newMap", "Map<Id, SObject> Trigger.newMap", "newMap"),
            ("oldMap", "Map<Id, SObject> Trigger.oldMap", "oldMap"),
            ("isInsert", "Boolean Trigger.isInsert", "isInsert"),
            ("isUpdate", "Boolean Trigger.isUpdate", "isUpdate"),
            ("isDelete", "Boolean Trigger.isDelete", "isDelete"),
            ("isUndelete", "Boolean Trigger.isUndelete", "isUndelete"),
            ("isBefore", "Boolean Trigger.isBefore", "isBefore"),
            ("isAfter", "Boolean Trigger.isAfter", "isAfter"),
            ("isExecuting", "Boolean Trigger.isExecuting", "isExecuting"),
            ("size", "Integer Trigger.size", "size"),
        ],
        "UserInfo" => &[
            ("getUserId", "String UserInfo.getUserId()", "getUserId()"),
            ("getUserName", "String UserInfo.getUserName()", "getUserName()"),
            ("getUserEmail", "String UserInfo.getUserEmail()", "getUserEmail()"),
            ("getName", "String UserInfo.getName()", "getName()"),
            ("getProfileId", "String UserInfo.getProfileId()", "getProfileId()"),
            ("getOrganizationId", "String UserInfo.getOrganizationId()", "getOrganizationId()"),
            ("getTimeZone", "TimeZone UserInfo.getTimeZone()", "getTimeZone()"),
        ],
        "Test" => &[
            ("startTest", "void Test.startTest()", "startTest()"),
            ("stopTest", "void Test.stopTest()", "stopTest()"),
            ("isRunningTest", "Boolean Test.isRunningTest()", "isRunningTest()"),
            ("setMock", "void Test.setMock(Type interfaceType, Object instance)", "setMock($0)"),
            ("loadData", "List<SObject> Test.loadData(Schema.SObjectType sobjectType, String resourceName)", "loadData($0)"),
            ("getStandardPricebookId", "Id Test.getStandardPricebookId()", "getStandardPricebookId()"),
        ],
        "JSON" => &[
            ("serialize", "String JSON.serialize(Object obj, [Boolean suppressApexObjectNulls])", "serialize($0)"),
            ("serializePretty", "String JSON.serializePretty(Object obj, [Boolean suppressApexObjectNulls])", "serializePretty($0)"),
            ("deserialize", "Object JSON.deserialize(String jsonString, Type apexType)", "deserialize($0)"),
            ("deserializeUntyped", "Object JSON.deserializeUntyped(String jsonString)", "deserializeUntyped($0)"),
        ],
        "String" => &[
            ("isBlank", "Boolean String.isBlank(String inputString)", "isBlank($0)"),
            ("isNotBlank", "Boolean String.isNotBlank(String inputString)", "isNotBlank($0)"),
            ("isEmpty", "Boolean String.isEmpty(String inputString)", "isEmpty($0)"),
            ("valueOf", "String String.valueOf(Object obj)", "valueOf($0)"),
            ("join", "String String.join(Iterable<Object> iterableObj, String separator)", "join($0)"),
            ("format", "String String.format(String stringToFormat, List<Object> formattingArguments)", "format($0)"),
            ("escapeSingleQuotes", "String String.escapeSingleQuotes(String stringToEscape)", "escapeSingleQuotes($0)"),
            ("trim", "String trim()", "trim()"),
            ("length", "Integer length()", "length()"),
            ("contains", "Boolean contains(String substring)", "contains($0)"),
            ("containsIgnoreCase", "Boolean containsIgnoreCase(String substring)", "containsIgnoreCase($0)"),
            ("startsWith", "Boolean startsWith(String prefix)", "startsWith($0)"),
            ("endsWith", "Boolean endsWith(String suffix)", "endsWith($0)"),
            ("equals", "Boolean equals(Object other)", "equals($0)"),
            ("equalsIgnoreCase", "Boolean equalsIgnoreCase(String secondString)", "equalsIgnoreCase($0)"),
            ("toLowerCase", "String toLowerCase()", "toLowerCase()"),
            ("toUpperCase", "String toUpperCase()", "toUpperCase()"),
            ("split", "List<String> split(String regExp, [Integer limit])", "split($0)"),
            ("substring", "String substring(Integer startIndex, [Integer endIndex])", "substring($0)"),
            ("replace", "String replace(String target, String replacement)", "replace($0)"),
            ("replaceAll", "String replaceAll(String regExp, String replacement)", "replaceAll($0)"),
        ],
        "Date" => &[
            ("today", "Date Date.today()", "today()"),
            ("newInstance", "Date Date.newInstance(Integer year, Integer month, Integer day)", "newInstance($0)"),
            ("addDays", "Date addDays(Integer additionalDays)", "addDays($0)"),
            ("addMonths", "Date addMonths(Integer additionalMonths)", "addMonths($0)"),
            ("addYears", "Date addYears(Integer additionalYears)", "addYears($0)"),
            ("year", "Integer year()", "year()"),
            ("month", "Integer month()", "month()"),
            ("day", "Integer day()", "day()"),
            ("format", "String format()", "format()"),
        ],
        "Datetime" => &[
            ("now", "Datetime Datetime.now()", "now()"),
            ("addDays", "Datetime addDays(Integer additionalDays)", "addDays($0)"),
            ("addHours", "Datetime addHours(Integer additionalHours)", "addHours($0)"),
            ("addMinutes", "Datetime addMinutes(Integer additionalMinutes)", "addMinutes($0)"),
            ("date", "Date date()", "date()"),
            ("time", "Time time()", "time()"),
            ("format", "String format([String dateFormatString, String timezone])", "format($0)"),
            ("getTime", "Long getTime()", "getTime()"),
        ],
        "Limits" => &[
            ("getQueries", "Integer Limits.getQueries()", "getQueries()"),
            ("getLimitQueries", "Integer Limits.getLimitQueries()", "getLimitQueries()"),
            ("getDmlStatements", "Integer Limits.getDmlStatements()", "getDmlStatements()"),
            ("getLimitDmlStatements", "Integer Limits.getLimitDmlStatements()", "getLimitDmlStatements()"),
            ("getHeapSize", "Integer Limits.getHeapSize()", "getHeapSize()"),
            ("getCpuTime", "Integer Limits.getCpuTime()", "getCpuTime()"),
        ],
        "List" => &[
            ("add", "void add(Object element)", "add($0)"),
            ("addAll", "void addAll(List<Object> fromList)", "addAll($0)"),
            ("get", "Object get(Integer index)", "get($0)"),
            ("set", "void set(Integer index, Object element)", "set($0)"),
            ("remove", "Object remove(Integer index)", "remove($0)"),
            ("size", "Integer size()", "size()"),
            ("isEmpty", "Boolean isEmpty()", "isEmpty()"),
            ("clear", "void clear()", "clear()"),
            ("contains", "Boolean contains(Object element)", "contains($0)"),
            ("sort", "void sort()", "sort()"),
            ("clone", "List<T> clone()", "clone()"),
        ],
        "Set" => &[
            ("add", "Boolean add(Object element)", "add($0)"),
            ("addAll", "Boolean addAll(Set<Object> fromSet)", "addAll($0)"),
            ("remove", "Boolean remove(Object element)", "remove($0)"),
            ("contains", "Boolean contains(Object element)", "contains($0)"),
            ("containsAll", "Boolean containsAll(Set<Object> setToCompare)", "containsAll($0)"),
            ("size", "Integer size()", "size()"),
            ("isEmpty", "Boolean isEmpty()", "isEmpty()"),
            ("clear", "void clear()", "clear()"),
            ("clone", "Set<T> clone()", "clone()"),
        ],
        "Map" => &[
            ("put", "Object put(Object key, Object value)", "put($0)"),
            ("putAll", "void putAll(Map<Object, Object> fromMap)", "putAll($0)"),
            ("get", "Object get(Object key)", "get($0)"),
            ("containsKey", "Boolean containsKey(Object key)", "containsKey($0)"),
            ("keySet", "Set<K> keySet()", "keySet()"),
            ("values", "List<V> values()", "values()"),
            ("remove", "Object remove(Object key)", "remove($0)"),
            ("size", "Integer size()", "size()"),
            ("isEmpty", "Boolean isEmpty()", "isEmpty()"),
            ("clear", "void clear()", "clear()"),
            ("clone", "Map<K, V> clone()", "clone()"),
        ],
        _ => &[],
    }
}

fn lookup_local_field_reference_to(
    workspace_root: &std::path::Path,
    sobject: &str,
    rel_or_field_name: &str,
) -> Option<String> {
    let candidate_field = if let Some(stem) = rel_or_field_name.strip_suffix("__r") {
        format!("{stem}__c")
    } else {
        rel_or_field_name.to_string()
    };
    let target_seg = format!("objects{}{}", std::path::MAIN_SEPARATOR, sobject.to_ascii_lowercase());
    let target_seg_slash = format!("objects/{}", sobject.to_ascii_lowercase());
    let expected_file = format!("{}.field-meta.xml", candidate_field.to_ascii_lowercase());

    for entry in walkdir::WalkDir::new(workspace_root)
        .max_depth(8)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path_str = entry.path().to_string_lossy();
        let lower_path = path_str.to_ascii_lowercase();
        if (lower_path.contains(&target_seg) || lower_path.contains(&target_seg_slash))
            && entry
                .path()
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&expected_file))
            && let Ok(xml) = std::fs::read_to_string(entry.path())
            && let Some(start) = xml.find("<referenceTo>")
            && let Some(end) = xml[start + 13..].find("</referenceTo>")
        {
            let target = xml[start + 13..start + 13 + end].trim();
            if !target.is_empty() {
                return Some(target.to_string());
            }
        }
    }
    None
}

fn resolve_field_apex_type(
    workspace_root: &std::path::Path,
    sobject_type: &str,
    field_name: &str,
    schema_cache: &OrgSchemaCache,
) -> Option<String> {
    // 1. Check OrgSchemaCache (exact field name OR lookup relationship name)
    if let Some((_, schema)) = schema_cache
        .sobjects
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(sobject_type))
    {
        // Relationship name lookup (e.g. `Account` -> `AccountId`, `My_Lookup__r` -> `My_Lookup__c`)
        if let Some(f) = schema.fields.iter().find(|f| {
            let rel_match = if let Some(stem) = f.name.strip_suffix("__c") {
                format!("{stem}__r").eq_ignore_ascii_case(field_name)
            } else if let Some(stem) = f.name.strip_suffix("Id") {
                !stem.is_empty() && stem.eq_ignore_ascii_case(field_name)
            } else {
                false
            };
            rel_match && !f.reference_to.is_empty()
        }) {
            return Some(f.reference_to[0].clone());
        }

        if let Some(f) = schema
            .fields
            .iter()
            .find(|f| f.name.eq_ignore_ascii_case(field_name))
        {
            return match f.field_type.to_ascii_lowercase().as_str() {
                "string" | "textarea" | "email" | "phone" | "url" | "picklist"
                | "multipicklist" | "id" | "reference" | "combobox" | "encryptedstring" => {
                    Some("String".to_string())
                }
                "date" => Some("Date".to_string()),
                "datetime" => Some("Datetime".to_string()),
                _ => None,
            };
        }
    }

    // 2. Check standard Salesforce lookup relationships (works even without OrgSchemaCache)
    let lower = field_name.to_ascii_lowercase();
    match lower.as_str() {
        "account" | "parent" => return Some("Account".to_string()),
        "contact" | "reportsto" => return Some("Contact".to_string()),
        "opportunity" => return Some("Opportunity".to_string()),
        "case" => return Some("Case".to_string()),
        "lead" => return Some("Lead".to_string()),
        "owner" | "createdby" | "lastmodifiedby" => return Some("User".to_string()),
        "recordtype" => return Some("RecordType".to_string()),
        "what" | "who" => return Some("SObject".to_string()),
        _ => {}
    }

    // 3. Check custom lookup relationship (`My_Lookup__r`) via workspace `.field-meta.xml`
    if lower.ends_with("__r") {
        if let Some(target) = lookup_local_field_reference_to(workspace_root, sobject_type, field_name) {
            return Some(target);
        }
        if let Some(stem) = field_name.strip_suffix("__r") {
            return Some(format!("{stem}__c"));
        }
    }

    // 4. Standard scalar field types
    if matches!(
        lower.as_str(),
        "id" | "name"
            | "industry"
            | "type"
            | "phone"
            | "website"
            | "billingcity"
            | "billingstreet"
            | "billingcountry"
            | "shippingcity"
            | "description"
            | "email"
            | "firstname"
            | "lastname"
            | "title"
            | "subject"
            | "status"
            | "priority"
            | "stagename"
            | "accountnumber"
    ) || lower.ends_with("id")
        || lower.ends_with("name__c")
        || lower.ends_with("code__c")
        || lower.ends_with("text__c")
        || lower.ends_with("email__c")
    {
        return Some("String".to_string());
    }
    if lower == "closedate" || lower == "activitydate" || lower.ends_with("date__c") {
        return Some("Date".to_string());
    }
    if lower == "createddate" || lower == "lastmodifieddate" || lower.ends_with("datetime__c") {
        return Some("Datetime".to_string());
    }
    if lower.ends_with("__c") {
        return Some("String".to_string());
    }
    None
}

fn resolve_receiver_chain_type(
    workspace_root: &std::path::Path,
    full_text: &str,
    chain: &str,
    schema_cache: &OrgSchemaCache,
    code_index: &CodeIndex,
) -> String {
    let parts: Vec<&str> = chain.split('.').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return String::new();
    }
    let base_raw = parts[0].split('(').next().unwrap_or(parts[0]);
    let mut current_type = infer_receiver_type(full_text, base_raw).unwrap_or_else(|| base_raw.to_string());
    for seg in &parts[1..] {
        let clean = seg.split('(').next().unwrap_or(seg);
        if seg.contains('(')
            && let Some(ret) = code_index.resolve_apex_method_return_type(&current_type, clean)
        {
            current_type = ret;
            continue;
        }
        if let Some(ft) = resolve_field_apex_type(workspace_root, &current_type, clean, schema_cache) {
            current_type = ft;
        } else if let Some(cls) = code_index.find_apex_class(&current_type)
            && let Some(f) = cls.fields.iter().find(|f| f.name.eq_ignore_ascii_case(clean))
        {
            current_type = f.field_type.clone();
        } else {
            return clean.to_string();
        }
    }
    current_type
}

struct BilleHoverProvider {
    rel_path: String,
    workspace_root: PathBuf,
    schema_cache: Arc<std::sync::RwLock<Arc<OrgSchemaCache>>>,
    code_index: Arc<std::sync::RwLock<Arc<CodeIndex>>>,
}

impl HoverProvider for BilleHoverProvider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<Option<lsp_types::Hover>>> {
        let len = text.len();
        let clamped = offset.min(len);
        let full = text.to_string();

        // Find the identifier / dotted expression under `clamped`
        let bytes = full.as_bytes();
        let mut word_start = clamped;
        while word_start > 0
            && (bytes[word_start - 1].is_ascii_alphanumeric() || bytes[word_start - 1] == b'_')
        {
            word_start -= 1;
        }
        let mut word_end = clamped;
        while word_end < bytes.len()
            && (bytes[word_end].is_ascii_alphanumeric() || bytes[word_end] == b'_')
        {
            word_end += 1;
        }
        if word_start >= word_end {
            return Task::ready(Ok(None));
        }
        let word = &full[word_start..word_end];

        let cache = self
            .schema_cache
            .read()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_default();
        let code_idx = self
            .code_index
            .read()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_default();

        let mut markdown: Option<String> = None;

        // 1. Check if `word` is preceded by `Receiver.`
        if word_start > 0 && bytes[word_start - 1] == b'.' {
            let chain_end = word_start - 1;
            let mut chain_start = chain_end;
            while chain_start > 0
                && (bytes[chain_start - 1].is_ascii_alphanumeric()
                    || bytes[chain_start - 1] == b'_'
                    || bytes[chain_start - 1] == b'.'
                    || bytes[chain_start - 1] == b'('
                    || bytes[chain_start - 1] == b')')
            {
                chain_start -= 1;
            }
            let chain = &full[chain_start..chain_end];
            let recv_type = resolve_receiver_chain_type(&self.workspace_root, &full, chain, &cache, &code_idx);

            if let Some((_, sig, _)) = apex_members_for_type(&recv_type)
                .iter()
                .find(|(m, _, _)| *m == word)
            {
                markdown = Some(format!("```apex\n{sig}\n```\nMember of `{recv_type}`"));
            } else if let Some(cls) = code_idx.find_apex_class(&recv_type) {
                if let Some(m) = cls.methods.iter().find(|m| m.name.eq_ignore_ascii_case(word)) {
                    markdown = Some(format!(
                        "```apex\n{} {}({})\n```\nDefined in `{}:{}`",
                        m.return_type, m.name, m.params_raw, cls.rel_path, m.line
                    ));
                } else if let Some(f) = cls.fields.iter().find(|f| f.name.eq_ignore_ascii_case(word)) {
                    markdown = Some(format!(
                        "```apex\n{} {}\n```\nField in `{}:{}`",
                        f.field_type, f.name, cls.rel_path, f.line
                    ));
                }
            } else if let Some((_, schema)) = cache
                .sobjects
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&recv_type))
                && let Some(f) = schema.fields.iter().find(|f| f.name.eq_ignore_ascii_case(word))
            {
                markdown = Some(format!(
                    "**{}.{}** (`{}`)\n\nLabel: {}",
                    recv_type, f.name, f.field_type, f.label
                ));
            } else if discover_local_sobject_fields(&self.workspace_root, &recv_type)
                .iter()
                .any(|f| f.eq_ignore_ascii_case(word))
            {
                markdown = Some(format!("**{recv_type}.{word}**\n\nCustom SObject field (workspace metadata)"));
            }
        }

        // 2. Check Apex built-in class / namespace
        if markdown.is_none() && !apex_members_for_type(word).is_empty() {
            let sample: Vec<&str> = apex_members_for_type(word)
                .iter()
                .take(5)
                .map(|(_, sig, _)| *sig)
                .collect();
            markdown = Some(format!(
                "**{word}** (Apex Type)\n```apex\n{}\n```",
                sample.join("\n")
            ));
        }

        // 3. Check methods in current file
        if markdown.is_none()
            && let Some((_, sig, _)) = extract_file_methods_and_props(&full)
                .into_iter()
                .find(|(n, _, _)| n == word)
        {
            markdown = Some(format!("```apex\n{sig}\n```\nDefined in `{}`", self.rel_path));
        }

        // 4. Check project Apex class in CodeIndex, SObject in OrgSchemaCache, or local variable type
        if markdown.is_none() {
            if let Some(cls) = code_idx.find_apex_class(word) {
                markdown = Some(format!(
                    "**{}** (Apex Class — {} methods, {} fields)\n\n`{}:{}`",
                    cls.name,
                    cls.methods.len(),
                    cls.fields.len(),
                    cls.rel_path,
                    cls.line
                ));
            } else if let Some(inferred) = infer_receiver_type(&full, word) {
                markdown = Some(format!("`{inferred} {word}` (local variable)"));
            } else if let Some((name, schema)) = cache
                .sobjects
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(word))
            {
                markdown = Some(format!(
                    "**{name}** (Salesforce SObject — {} fields cached)",
                    schema.fields.len()
                ));
            }
        }

        let hover = markdown.map(|value| lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value,
            }),
            range: Some(lsp_types::Range {
                start: text.offset_to_position(word_start),
                end: text.offset_to_position(word_end),
            }),
        });
        Task::ready(Ok(hover))
    }
}

struct BilleDefinitionProvider {
    rel_path: String,
    workspace_root: PathBuf,
    code_index: Arc<std::sync::RwLock<Arc<CodeIndex>>>,
}

impl DefinitionProvider for BilleDefinitionProvider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Task<Result<Vec<lsp_types::LocationLink>>> {
        let len = text.len();
        let clamped = offset.min(len);
        let full = text.to_string();
        let bytes = full.as_bytes();
        let mut word_start = clamped;
        while word_start > 0
            && (bytes[word_start - 1].is_ascii_alphanumeric() || bytes[word_start - 1] == b'_')
        {
            word_start -= 1;
        }
        let mut word_end = clamped;
        while word_end < bytes.len()
            && (bytes[word_end].is_ascii_alphanumeric() || bytes[word_end] == b'_')
        {
            word_end += 1;
        }
        if word_start >= word_end {
            return Task::ready(Ok(Vec::new()));
        }
        let word = &full[word_start..word_end];
        let origin_range = Some(lsp_types::Range {
            start: text.offset_to_position(word_start),
            end: text.offset_to_position(word_end),
        });

        let code_idx = self
            .code_index
            .read()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_default();

        let mut target: Option<(String, usize)> = None;

        // 1. Check `Receiver.member`
        if word_start > 0 && bytes[word_start - 1] == b'.' {
            let chain_end = word_start - 1;
            let mut chain_start = chain_end;
            while chain_start > 0
                && (bytes[chain_start - 1].is_ascii_alphanumeric()
                    || bytes[chain_start - 1] == b'_'
                    || bytes[chain_start - 1] == b'.')
            {
                chain_start -= 1;
            }
            let base = full[chain_start..chain_end]
                .split('.')
                .next()
                .unwrap_or("");
            let recv_type = infer_receiver_type(&full, base).unwrap_or_else(|| base.to_string());
            if let Some(cls) = code_idx.find_apex_class(&recv_type) {
                if let Some(m) = cls.methods.iter().find(|m| m.name.eq_ignore_ascii_case(word)) {
                    target = Some((cls.rel_path.clone(), m.line));
                } else if let Some(f) = cls.fields.iter().find(|f| f.name.eq_ignore_ascii_case(word)) {
                    target = Some((cls.rel_path.clone(), f.line));
                }
            }
        }

        // 2. Check Apex class or indexed symbol across workspace
        if target.is_none() {
            if let Some(cls) = code_idx.find_apex_class(word) {
                target = Some((cls.rel_path.clone(), cls.line));
            } else if let Some(sym) = code_idx.find_definitions(word).into_iter().next() {
                target = Some((sym.rel_path.clone(), sym.line));
            }
        }

        // 3. Fallback: method/declaration inside current file
        if target.is_none() {
            for (idx, line) in full.lines().enumerate() {
                let t = line.trim();
                if (t.contains(&format!(" {word}(")) || t.contains(&format!(" {word} ")) || t.contains(&format!(" {word};")))
                    && !t.starts_with("//")
                {
                    target = Some((self.rel_path.clone(), idx + 1));
                    break;
                }
            }
        }

        let Some((rel, line_no)) = target else {
            return Task::ready(Ok(Vec::new()));
        };
        let abs = self.workspace_root.join(&rel);
        let uri_str = format!("file:///{}", abs.to_string_lossy().replace('\\', "/"));
        let Ok(uri) = uri_str.parse::<lsp_types::Uri>() else {
            return Task::ready(Ok(Vec::new()));
        };
        let pos = lsp_types::Position::new(line_no.saturating_sub(1) as u32, 0);
        let range = lsp_types::Range::new(pos, pos);
        Task::ready(Ok(vec![lsp_types::LocationLink {
            origin_selection_range: origin_range,
            target_uri: uri,
            target_range: range,
            target_selection_range: range,
        }]))
    }
}

fn build_code_completions(
    rel_path: &str,
    workspace_root: &std::path::Path,
    before_cursor: &str,
    full_text: &str,
    schema_cache: &OrgSchemaCache,
    code_index: &CodeIndex,
    replace_range: lsp_types::Range,
) -> Vec<lsp_types::CompletionItem> {
    use lsp_types::CompletionItemKind as Kind;

    let lower_path = rel_path.to_ascii_lowercase();
    let is_apex = lower_path.ends_with(".cls")
        || lower_path.ends_with(".trigger")
        || lower_path.ends_with(".apex");
    let is_js = lower_path.ends_with(".js") || lower_path.ends_with(".ts");
    let is_rust = lower_path.ends_with(".rs");

    // Extract current token & optional dot receiver (e.g. `System.deb` -> receiver="System", prefix="deb")
    let token_start = before_cursor
        .rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '@')
        .map(|i| i + 1)
        .unwrap_or(0);
    let current_word = &before_cursor[token_start..];
    let before_word = &before_cursor[..token_start];

    let mut out: Vec<lsp_types::CompletionItem> = Vec::new();
    let mut seen = std::collections::HashSet::<String>::new();
    let mut push_item = |item: lsp_types::CompletionItem| {
        if seen.insert(item.label.clone()) {
            out.push(item);
        }
    };

    // 1. Dot completions (`Receiver.prefix` or `var.Field.prefix`)
    if let Some(without_dot) = before_word.strip_suffix('.') {
        let recv_start = without_dot
            .rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
            .map(|i| i + 1)
            .unwrap_or(0);
        let chain = &without_dot[recv_start..];
        let effective_type = resolve_receiver_chain_type(workspace_root, full_text, chain, schema_cache, code_index);
        let q = current_word.to_ascii_lowercase();

        for (name, detail, ins) in apex_members_for_type(effective_type.as_str()) {
            if q.is_empty() || name.to_ascii_lowercase().contains(&q) {
                push_item(mk_completion(name, Kind::METHOD, detail, Some(ins), replace_range));
            }
        }

        // Include cross-file Apex class methods & fields from CodeIndex (walking super_class)
        let mut cur_cls_name = Some(effective_type.clone());
        for _ in 0..4 {
            let Some(cn) = cur_cls_name else { break };
            let Some(cls_info) = code_index.find_apex_class(&cn) else { break };
            for m in &cls_info.methods {
                if q.is_empty() || m.name.to_ascii_lowercase().contains(&q) {
                    let sig = format!("{} {}({})", m.return_type, m.name, m.params_raw);
                    let ins = if m.params_raw.is_empty() {
                        format!("{}()", m.name)
                    } else {
                        format!("{}($0)", m.name)
                    };
                    push_item(mk_completion(&m.name, Kind::METHOD, &sig, Some(&ins), replace_range));
                }
            }
            for f in &cls_info.fields {
                if q.is_empty() || f.name.to_ascii_lowercase().contains(&q) {
                    push_item(mk_completion(&f.name, Kind::FIELD, &f.field_type, Some(&f.name), replace_range));
                }
            }
            cur_cls_name = cls_info.super_class.clone();
        }

        // Also include local custom fields from force-app/**/objects/<SObject>/fields/*.field-meta.xml
        for local_field in discover_local_sobject_fields(workspace_root, &effective_type) {
            if q.is_empty() || local_field.to_ascii_lowercase().contains(&q) {
                push_item(mk_completion(
                    &local_field,
                    Kind::FIELD,
                    "Custom Field (Workspace)",
                    Some(&local_field),
                    replace_range,
                ));
            }
            if let Some(stem) = local_field.strip_suffix("__c")
                && let Some(target) = lookup_local_field_reference_to(workspace_root, &effective_type, &local_field)
            {
                let rel_name = format!("{stem}__r");
                if q.is_empty() || rel_name.to_ascii_lowercase().contains(&q) {
                    push_item(mk_completion(
                        &rel_name,
                        Kind::REFERENCE,
                        &format!("Lookup -> {target}"),
                        Some(&rel_name),
                        replace_range,
                    ));
                }
            }
        }

        // Check SObject fields from OrgSchemaCache (case-insensitive)
        let cached_sobj = schema_cache
            .sobjects
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&effective_type))
            .map(|(_, v)| v);
        if let Some(schema) = cached_sobj {
            for f in &schema.fields {
                if q.is_empty() || f.name.to_ascii_lowercase().contains(&q) {
                    push_item(mk_completion(
                        &f.name,
                        Kind::FIELD,
                        &format!("{} · {}", f.field_type, f.label),
                        Some(&f.name),
                        replace_range,
                    ));
                }
                if !f.reference_to.is_empty() {
                    let rel_name = if let Some(stem) = f.name.strip_suffix("__c") {
                        Some(format!("{stem}__r"))
                    } else if let Some(stem) = f.name.strip_suffix("Id") {
                        (!stem.is_empty()).then(|| stem.to_string())
                    } else {
                        None
                    };
                    if let Some(rel) = rel_name
                        && (q.is_empty() || rel.to_ascii_lowercase().contains(&q))
                    {
                        push_item(mk_completion(
                            &rel,
                            Kind::REFERENCE,
                            &format!("Lookup -> {}", f.reference_to.join(", ")),
                            Some(&rel),
                            replace_range,
                        ));
                    }
                }
            }
        } else if matches!(
            effective_type.as_str(),
            "Account" | "Contact" | "Opportunity" | "Case" | "Lead" | "Task" | "Event" | "User" | "SObject"
        ) || effective_type.ends_with("__c")
            || effective_type.ends_with("__e")
        {
            for (field, ftype) in [
                ("Id", "id (Primary Key)"),
                ("Name", "string"),
                ("CreatedDate", "datetime"),
                ("CreatedById", "reference(User)"),
                ("CreatedBy", "Lookup -> User"),
                ("LastModifiedDate", "datetime"),
                ("LastModifiedBy", "Lookup -> User"),
                ("OwnerId", "reference(User)"),
                ("Owner", "Lookup -> User"),
                ("Account", "Lookup -> Account"),
                ("Parent", "Lookup -> Account"),
                ("Contact", "Lookup -> Contact"),
            ] {
                if q.is_empty() || field.to_ascii_lowercase().contains(&q) {
                    push_item(mk_completion(field, Kind::FIELD, ftype, Some(field), replace_range));
                }
            }
            for (m, detail, ins) in [
                ("get", "Object get(String fieldName)", "get($0)"),
                ("put", "Object put(String fieldName, Object value)", "put($0)"),
                ("getSObjectType", "Schema.SObjectType getSObjectType()", "getSObjectType()"),
                ("clone", "SObject clone([Boolean preserveId, Boolean isDeepClone])", "clone($0)"),
            ] {
                if q.is_empty() || m.to_ascii_lowercase().contains(&q) {
                    push_item(mk_completion(m, Kind::METHOD, detail, Some(ins), replace_range));
                }
            }
        }

        // Methods defined in the current file (for `this.` or same-file classes)
        drop(push_item);
        if effective_type == "this" || out.is_empty() {
            for (m_name, sig, ins) in extract_file_methods_and_props(full_text) {
                if (q.is_empty() || m_name.to_ascii_lowercase().contains(&q))
                    && seen.insert(m_name.clone())
                {
                    out.push(mk_completion(&m_name, Kind::METHOD, &sig, Some(&ins), replace_range));
                }
            }
        }

        out.truncate(35);
        return out;
    }

    // 2. Annotation completions (`@...`)
    if current_word.starts_with('@') {
        let q = current_word.to_ascii_lowercase();
        let annotations: &[(&str, &str)] = if is_apex {
            &[
                ("@AuraEnabled", "Expose Apex method/property to LWC & Aura"),
                ("@AuraEnabled(cacheable=true)", "Cacheable wire-ready Apex method"),
                ("@InvocableMethod", "Expose method to Salesforce Flow"),
                ("@InvocableVariable", "Expose variable to Salesforce Flow"),
                ("@IsTest", "Mark Apex test class or test method"),
                ("@TestSetup", "Setup shared test data once per test class"),
                ("@TestVisible", "Allow tests to access private/protected members"),
                ("@Future", "Run method asynchronously"),
                ("@RestResource(urlMapping='/*')", "Expose Apex class as REST endpoint"),
                ("@HttpGet", "Handle HTTP GET in @RestResource"),
                ("@HttpPost", "Handle HTTP POST in @RestResource"),
                ("@HttpPatch", "Handle HTTP PATCH in @RestResource"),
                ("@HttpDelete", "Handle HTTP DELETE in @RestResource"),
                ("@Deprecated", "Mark Apex symbol as deprecated"),
            ]
        } else if is_js {
            &[
                ("@api", "LWC public reactive property or method"),
                ("@track", "LWC deep reactive tracking"),
                ("@wire", "LWC wire adapter decorator"),
            ]
        } else {
            &[]
        };

        for (ann, detail) in annotations {
            if ann.to_ascii_lowercase().starts_with(&q) {
                push_item(mk_completion(ann, Kind::KEYWORD, detail, Some(ann), replace_range));
            }
        }
        return out;
    }

    if current_word.is_empty() {
        return out;
    }

    let q = current_word.to_ascii_lowercase();

    // 2b. Cross-file Apex classes from CodeIndex
    if is_apex {
        for cls in code_index.apex_classes.values() {
            if cls.name.to_ascii_lowercase().contains(&q) {
                push_item(mk_completion(
                    &cls.name,
                    Kind::CLASS,
                    &format!("Apex Class ({})", cls.rel_path),
                    Some(&cls.name),
                    replace_range,
                ));
            }
        }
    }

    // 3. Language keywords & standard types
    let keywords: &[(&str, Kind, &str)] = if is_apex {
        &[
            ("public", Kind::KEYWORD, "Apex access modifier"),
            ("private", Kind::KEYWORD, "Apex access modifier"),
            ("protected", Kind::KEYWORD, "Apex access modifier"),
            ("global", Kind::KEYWORD, "Apex global access modifier"),
            ("with sharing", Kind::KEYWORD, "Enforce sharing rules"),
            ("without sharing", Kind::KEYWORD, "Bypass sharing rules"),
            ("inherited sharing", Kind::KEYWORD, "Inherit caller sharing rules"),
            ("class", Kind::KEYWORD, "Apex class declaration"),
            ("interface", Kind::KEYWORD, "Apex interface declaration"),
            ("trigger", Kind::KEYWORD, "Apex trigger declaration"),
            ("static", Kind::KEYWORD, "Static member"),
            ("final", Kind::KEYWORD, "Immutable variable/class"),
            ("void", Kind::KEYWORD, "No return value"),
            ("return", Kind::KEYWORD, "Return from method"),
            ("System", Kind::CLASS, "Apex System namespace"),
            ("Assert", Kind::CLASS, "Apex Assert test assertions"),
            ("Database", Kind::CLASS, "Apex Database DML & query"),
            ("Schema", Kind::CLASS, "Apex Schema metadata"),
            ("Trigger", Kind::CLASS, "Apex Trigger context"),
            ("UserInfo", Kind::CLASS, "Current user context"),
            ("Test", Kind::CLASS, "Apex test utilities"),
            ("JSON", Kind::CLASS, "JSON serialize/deserialize"),
            ("Limits", Kind::CLASS, "Governor limits inspection"),
            ("String", Kind::CLASS, "Apex String"),
            ("Integer", Kind::CLASS, "Apex 32-bit integer"),
            ("Long", Kind::CLASS, "Apex 64-bit integer"),
            ("Decimal", Kind::CLASS, "Apex Decimal"),
            ("Double", Kind::CLASS, "Apex Double"),
            ("Boolean", Kind::CLASS, "Apex Boolean"),
            ("Date", Kind::CLASS, "Apex Date"),
            ("Datetime", Kind::CLASS, "Apex Datetime"),
            ("Id", Kind::CLASS, "Salesforce 18-char Id"),
            ("SObject", Kind::CLASS, "Generic Salesforce SObject"),
            ("List", Kind::CLASS, "Ordered collection List<T>"),
            ("Set", Kind::CLASS, "Unique collection Set<T>"),
            ("Map", Kind::CLASS, "Key-value collection Map<K, V>"),
            ("Exception", Kind::CLASS, "Base exception class"),
            ("AuraHandledException", Kind::CLASS, "LWC-safe exception"),
            ("SELECT", Kind::KEYWORD, "SOQL SELECT clause"),
            ("FROM", Kind::KEYWORD, "SOQL FROM clause"),
            ("WHERE", Kind::KEYWORD, "SOQL WHERE clause"),
            ("ORDER BY", Kind::KEYWORD, "SOQL ORDER BY"),
            ("LIMIT", Kind::KEYWORD, "SOQL LIMIT"),
        ]
    } else if is_js {
        &[
            ("LightningElement", Kind::CLASS, "LWC base component class"),
            ("import", Kind::KEYWORD, "ES module import"),
            ("export", Kind::KEYWORD, "ES module export"),
            ("const", Kind::KEYWORD, "Block-scoped constant"),
            ("let", Kind::KEYWORD, "Block-scoped variable"),
            ("async", Kind::KEYWORD, "Async function"),
            ("await", Kind::KEYWORD, "Await Promise"),
            ("function", Kind::KEYWORD, "Function declaration"),
            ("return", Kind::KEYWORD, "Return statement"),
            ("ShowToastEvent", Kind::CLASS, "lightning/platformShowToastEvent"),
            ("NavigationMixin", Kind::CLASS, "lightning/navigation"),
            ("console", Kind::VARIABLE, "Browser console"),
        ]
    } else if is_rust {
        &[
            ("fn", Kind::KEYWORD, "Function"),
            ("pub", Kind::KEYWORD, "Public visibility"),
            ("struct", Kind::KEYWORD, "Struct definition"),
            ("enum", Kind::KEYWORD, "Enum definition"),
            ("impl", Kind::KEYWORD, "Implementation block"),
            ("trait", Kind::KEYWORD, "Trait definition"),
            ("let", Kind::KEYWORD, "Variable binding"),
            ("mut", Kind::KEYWORD, "Mutable binding"),
            ("match", Kind::KEYWORD, "Pattern matching"),
            ("Result", Kind::ENUM, "std::result::Result"),
            ("Option", Kind::ENUM, "std::option::Option"),
            ("String", Kind::STRUCT, "Owned UTF-8 string"),
            ("Vec", Kind::STRUCT, "Growable vector"),
        ]
    } else {
        &[]
    };

    for (kw, kind, detail) in keywords {
        if kw.to_ascii_lowercase().starts_with(&q) {
            push_item(mk_completion(kw, *kind, detail, Some(kw), replace_range));
        }
    }

    // 4. SOQL / SObject suggestions from schema cache + common SObjects (before file methods)
    if is_soql_capable_path(rel_path) {
        for sobj in schema_cache.sobjects.keys() {
            if sobj.to_ascii_lowercase().starts_with(&q) {
                push_item(mk_completion(sobj, Kind::CLASS, "Org SObject", Some(sobj), replace_range));
            }
        }
        for common in ["Account", "Contact", "Opportunity", "Case", "Lead", "Task", "Event", "User"] {
            if common.to_ascii_lowercase().starts_with(&q) {
                push_item(mk_completion(common, Kind::CLASS, "Standard SObject", Some(common), replace_range));
            }
        }
    }

    // 5. Methods defined in the current file
    for (m_name, sig, ins) in extract_file_methods_and_props(full_text) {
        if m_name.to_ascii_lowercase().starts_with(&q) {
            push_item(mk_completion(&m_name, Kind::METHOD, &sig, Some(&ins), replace_range));
        }
    }

    // 6. Identifiers from the current file
    for word in full_text.split(|c: char| !c.is_alphanumeric() && c != '_') {
        if word.len() >= 3
            && word != current_word
            && word.to_ascii_lowercase().starts_with(&q)
            && !word.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            push_item(mk_completion(word, Kind::TEXT, "In file", Some(word), replace_range));
        }
    }

    drop(push_item);
    out.truncate(30);
    out
}

impl EventEmitter<PanelEvent> for EditorPanel {}
impl Focusable for EditorPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for EditorPanel {
    fn panel_name(&self) -> &'static str {
        "EditorPanel"
    }

    fn set_active(&mut self, active: bool, _window: &mut Window, _cx: &mut Context<Self>) {
        self.is_active_tab = active;
    }
}
impl Panel for EditorPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.dirty {
            SharedString::from(format!("{} •", self.file.name))
        } else {
            SharedString::from(self.file.name.clone())
        }
    }
}

impl Render for EditorPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let suggest = self.soql_suggestions.clone();
        let inline_lenses = self.detected_inline_test_lenses(cx);
        let line_cov = self.line_coverage.clone();
        let bps: Vec<usize> = self.breakpoints.iter().copied().collect();
        let on_run_test = self.on_run_test.clone();
        let on_run_cov = self.on_run_test_coverage.clone();

        let (input_bounds, lens_overlays) = {
            let ed = self.editor.read(cx);
            let ib = ed.input_bounds();
            let mut overlays = Vec::new();
            for (ix, (is_class, target, byte_end)) in inline_lenses.into_iter().enumerate() {
                if let Some(b) = ed.range_to_bounds(&(byte_end..byte_end)) {
                    let rel_x = b.origin.x - ib.origin.x + px(10.0);
                    let rel_y = b.origin.y - ib.origin.y;
                    if rel_y >= px(0.0) && rel_y + px(16.0) <= ib.size.height && rel_x >= px(0.0) {
                        overlays.push((ix, is_class, target, rel_x, rel_y));
                    }
                }
            }
            (ib, overlays)
        };
        let _ = input_bounds;

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .bg(theme.background)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Label::new(self.file.rel_path.clone()).text_xs().text_color(theme.muted_foreground))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .when_some(line_cov, |el, cov| {
                                let pct = cov.percent();
                                let col = if pct >= 75.0 { success_col() } else { danger_col() };
                                el.child(Label::new(format!("Cov: {pct:.1}%")).text_xs().font_semibold().text_color(col))
                            })
                            .when(!bps.is_empty(), |el| {
                                el.child(Label::new(format!("● {} BP", bps.len())).text_xs().text_color(teal()))
                            })
                            .when(!self.diagnostics.is_empty(), |el| {
                                el.child(
                                    Label::new(format!("{} issue(s)", self.diagnostics.len()))
                                        .text_xs()
                                        .text_color(warning_col()),
                                )
                            })
                            .when(self.dirty, |el| {
                                el.child(
                                    Button::new("save-file")
                                        .xsmall()
                                        .primary()
                                        .label("Save")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let _ = this.save_with_window(window, cx);
                                        })),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child({
                        let ed_for_menu = self.editor.clone();
                        let test_ctx = self.apex_test_context(cx);
                        Editor::new(&self.editor)
                            .size_full()
                            .context_menu(move |menu, _, cx| {
                                let caps = ed_for_menu.read(cx).context_menu_capabilities();
                                let mut menu = default_context_menu(menu, caps)
                                    .separator()
                                    .menu("Toggle Breakpoint (Cursor Line)", Box::new(EditorToggleBreakpoint))
                                    .separator()
                                    .menu("Retrieve from Org", Box::new(EditorRetrieveOrg))
                                    .menu("Validate in Org", Box::new(EditorValidateOrg))
                                    .menu("Deploy to Org", Box::new(EditorDeployOrg));
                                if let Some((ref cls, ref m_opt)) = test_ctx {
                                    menu = menu
                                        .separator()
                                        .menu(format!("Run Test Class ({cls})"), Box::new(EditorRunTestClass));
                                    if let Some(m) = m_opt {
                                        menu = menu.menu(
                                            format!("Run Test Method ({m})"),
                                            Box::new(EditorRunTestMethod),
                                        );
                                    }
                                    menu = menu.menu(
                                        "Run Test with Debug Log",
                                        Box::new(EditorRunTestDebug),
                                    );
                                }
                                menu
                            })
                    })
                    .children(lens_overlays.into_iter().map(|(ix, is_class, target, rel_x, rel_y)| {
                        let t_run = target.clone();
                        let t_dbg = target.clone();
                        let t_cov = target.clone();
                        let cb_run = on_run_test.clone();
                        let cb_dbg = on_run_test.clone();
                        let cb_cov = on_run_cov.clone();
                        h_flex()
                            .absolute()
                            .left(rel_x)
                            .top(rel_y)
                            .gap_0p5()
                            .items_center()
                            .when_some(cb_run, |row, cb| {
                                row.child(
                                    Button::new(("inline-istest-run", ix))
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::Play)
                                        .tooltip(format!("Run {target}"))
                                        .on_click(move |_, window, cx| {
                                            (cb)(t_run.clone(), false, window, cx);
                                        }),
                                )
                            })
                            .when_some(cb_dbg, |row, cb| {
                                row.child(
                                    Button::new(("inline-istest-bug", ix))
                                        .xsmall()
                                        .ghost()
                                        .label("🐛")
                                        .tooltip(format!("Debug {target}"))
                                        .on_click(move |_, window, cx| {
                                            (cb)(t_dbg.clone(), true, window, cx);
                                        }),
                                )
                            })
                            .when(is_class, |row| {
                                row.when_some(cb_cov, |r, cb| {
                                    r.child(
                                        Button::new(("inline-istest-cov", ix))
                                            .xsmall()
                                            .ghost()
                                            .label("📊")
                                            .tooltip(format!("Run {target} with Code Coverage"))
                                            .on_click(move |_, window, cx| {
                                                (cb)(t_cov.clone(), window, cx);
                                            }),
                                    )
                                })
                            })
                    })),
            )
            .when_some(
                suggest.filter(|s| !s.items.is_empty()),
                |box_, s| {
                    let obj = s.target_sobject.unwrap_or_default();
                    box_.child(
                        h_flex()
                            .w_full()
                            .px_3()
                            .py_1()
                            .gap_1p5()
                            .flex_wrap()
                            .items_center()
                            .bg(theme.title_bar)
                            .border_t_1()
                            .border_color(theme.border)
                            .child(
                                Label::new(if obj.is_empty() {
                                    "SOQL:".to_string()
                                } else {
                                    format!("SOQL ({obj}):")
                                })
                                .text_xs()
                                .font_semibold()
                                .text_color(teal()),
                            )
                            .children(s.items.into_iter().enumerate().map(|(ix, item)| {
                                let ins = item.insert_text.clone();
                                Button::new(SharedString::from(format!("ed-soql-sug-{ix}")))
                                    .xsmall()
                                    .ghost()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        let cur = this.editor.read(cx).value().to_string();
                                        let next = apply_soql_suggestion(&cur, &ins);
                                        this.editor.update(cx, |ed, cx| {
                                            ed.set_value(next, window, cx);
                                        });
                                        cx.notify();
                                    }))
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(Label::new(item.insert_text).text_xs().font_semibold())
                                            .child(Label::new(item.detail).text_xs().text_color(theme.muted_foreground)),
                                    )
                            })),
                    )
                },
            )
    }
}

pub struct TerminalPanel {
    pub workspace_root: PathBuf,
    pub sessions: Vec<PtyTerminalSession>,
    pub active_idx: usize,
    pub cmd_input: Entity<InputState>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TerminalPanel {
    pub fn new(workspace_root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut sessions = Vec::new();
        if let Ok(s) = PtyTerminalSession::spawn("pwsh-1", &workspace_root) {
            sessions.push(s);
        }
        let cmd_input = cx.new(|cx| InputState::new(window, cx).placeholder("Run shell command and press Enter..."));
        let sub = cx.subscribe_in(&cmd_input, window, |this, input, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let cmd = input.read(cx).value().trim().to_string();
                if !cmd.is_empty()
                    && let Some(sess) = this.sessions.get(this.active_idx)
                {
                    sess.send_line(&cmd);
                    input.update(cx, |st, cx| st.set_value("", window, cx));
                    cx.notify();
                }
            }
        });
        Self {
            workspace_root,
            sessions,
            active_idx: 0,
            cmd_input,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        }
    }
}

impl EventEmitter<PanelEvent> for TerminalPanel {}
impl Focusable for TerminalPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for TerminalPanel {
    fn panel_name(&self) -> &'static str {
        "TerminalPanel"
    }
}
impl Panel for TerminalPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "PTY Terminal"
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let output = self
            .sessions
            .get(self.active_idx)
            .and_then(|s| s.output.lock().ok().map(|g| g.clone()))
            .unwrap_or_default();

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_1()
                            .children(self.sessions.iter().enumerate().map(|(i, s)| {
                                Button::new(SharedString::from(format!("pty-tab-{i}")))
                                    .xsmall()
                                    .when(i == self.active_idx, |b| b.primary())
                                    .when(i != self.active_idx, |b| b.ghost())
                                    .label(s.title.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.active_idx = i;
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("pty-add")
                                    .xsmall()
                                    .ghost()
                                    .label("+ Shell")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let idx = this.sessions.len() + 1;
                                        if let Ok(s) = PtyTerminalSession::spawn(format!("pwsh-{idx}"), &this.workspace_root) {
                                            this.sessions.push(s);
                                            this.active_idx = this.sessions.len() - 1;
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("pty-ctrlc")
                                    .xsmall()
                                    .ghost()
                                    .label("Ctrl+C")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        if let Some(s) = this.sessions.get(this.active_idx) {
                                            s.send_ctrl_c();
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .overflow_y_scrollbar()
                    .child(
                        Label::new(if output.trim().is_empty() {
                            "PS > Shell ready — type a command below and press Enter".to_string()
                        } else {
                            output
                        })
                        .text_xs()
                        .text_color(theme.foreground),
                    ),
            )
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(Label::new(">").text_color(teal()).font_semibold())
                    .child(div().flex_1().child(Input::new(&self.cmd_input))),
            )
    }
}

pub struct ProblemsPanel {
    pub items: Vec<DiagnosticItem>,
    focus_handle: FocusHandle,
}

impl ProblemsPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            items: Vec::new(),
            focus_handle: cx.focus_handle(),
        }
    }
}
impl EventEmitter<PanelEvent> for ProblemsPanel {}
impl Focusable for ProblemsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for ProblemsPanel {
    fn panel_name(&self) -> &'static str {
        "ProblemsPanel"
    }
}
impl Panel for ProblemsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        SharedString::from(format!("Problems ({})", self.items.len()))
    }
}
impl Render for ProblemsPanel {
    fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = ui_theme();
        v_flex()
            .size_full()
            .bg(t.bg_panel)
            .px(t.pad_x)
            .py(t.pad_y)
            .gap(px(8.0))
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .max_w(t.max_prose_width)
                    .gap(px(8.0))
                    .when(self.items.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(t.secondary_size)
                                .line_height(t.secondary_line_height)
                                .text_color(t.success)
                                .child("No problems detected in open buffers."),
                        )
                    })
                    .children(self.items.iter().map(|d| {
                        let col = if d.severity == "error" { t.danger } else { t.warning };
                        div()
                            .text_size(t.secondary_size)
                            .line_height(t.secondary_line_height)
                            .text_color(col)
                            .child(format!("[{}] {}:{} — {}", d.severity, d.file, d.line, d.message))
                    })),
            )
    }
}

pub struct TestSuitePanel {
    pub workspace_root: PathBuf,
    pub selected_org: String,
    pub tx: Sender<BridgeEvent>,
    pub suites: Vec<TestSuiteGroup>,
    pub coverage: Vec<crate::test_suite::CoverageEntry>,
    pub line_coverage: HashMap<String, crate::test_suite::ClassLineCoverage>,
    pub org_sync: HashMap<String, crate::test_suite::OrgSyncStatus>,
    pub logical_suites: Vec<crate::test_suite::LogicalTestSuite>,
    pub active_logical_suite: Option<String>,
    pub history: Vec<crate::test_suite::TestRunSnapshot>,
    pub regressions: std::collections::HashSet<String>,
    pub running_target: Option<String>,
    pub run_phase: String,
    pub cancel_flag: Arc<std::sync::atomic::AtomicBool>,
    pub test_level: crate::test_suite::ApexTestLevel,
    pub code_coverage_enabled: bool,
    pub sync_mode: bool,
    pub watch_mode: bool,
    pub filter_input: Entity<InputState>,
    pub filter_text: String,
    pub filter_framework: Option<TestFramework>,
    pub filter_status: Option<TestStatus>,
    pub sort_by_duration: bool,
    pub last_debug_log: Option<WorkspaceFile>,
    pub replay_steps: Vec<(String, usize, String)>,
    pub replay_idx: usize,
    pub status_note: String,
    pub on_run_target: Option<Rc<dyn Fn(String, bool, &mut Window, &mut App) + 'static>>,
    pub on_open_debug_log: Option<Rc<dyn Fn(WorkspaceFile, &mut Window, &mut App) + 'static>>,
    pub on_jump_to_location: Option<Rc<dyn Fn(String, usize, &mut Window, &mut App) + 'static>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TestSuitePanel {
    pub fn new(
        workspace_root: PathBuf,
        selected_org: String,
        tx: Sender<BridgeEvent>,
        files: &[WorkspaceFile],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let suites = discover_workspace_tests(&workspace_root, files);
        let logical_suites = crate::test_suite::load_logical_suites(&workspace_root);
        let history = crate::test_suite::load_test_history(&workspace_root);
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter tests or path..."));
        let sub = cx.subscribe_in(&filter_input, window, |this, state, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.filter_text = state.read(cx).value().to_string();
                cx.notify();
            }
        });
        Self {
            workspace_root,
            selected_org,
            tx,
            suites,
            coverage: Vec::new(),
            line_coverage: HashMap::new(),
            org_sync: HashMap::new(),
            logical_suites,
            active_logical_suite: None,
            history,
            regressions: std::collections::HashSet::new(),
            running_target: None,
            run_phase: "Idle".to_string(),
            cancel_flag: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            test_level: crate::test_suite::ApexTestLevel::RunLocalTests,
            code_coverage_enabled: true,
            sync_mode: false,
            watch_mode: false,
            filter_input,
            filter_text: String::new(),
            filter_framework: None,
            filter_status: None,
            sort_by_duration: false,
            last_debug_log: None,
            replay_steps: Vec::new(),
            replay_idx: 0,
            status_note: String::new(),
            on_run_target: None,
            on_open_debug_log: None,
            on_jump_to_location: None,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        }
    }

    pub fn current_run_options(&self) -> crate::harness_bridge::TestRunOptions {
        self.cancel_flag.store(false, std::sync::atomic::Ordering::Relaxed);
        crate::harness_bridge::TestRunOptions {
            test_level: self.test_level,
            code_coverage: self.code_coverage_enabled,
            synchronous: self.sync_mode,
            cancel_flag: Arc::clone(&self.cancel_flag),
        }
    }

    pub fn mark_running(&mut self, target: &str, cx: &mut Context<Self>) {
        self.running_target = Some(target.to_string());
        self.run_phase = "Running".to_string();
        let targets: Vec<&str> = target.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        for suite in &mut self.suites {
            for single in &targets {
                let (target_cls, target_method) = single
                    .split_once('.')
                    .map(|(c, m)| (c, Some(m)))
                    .unwrap_or((*single, None));
                if suite.name.eq_ignore_ascii_case(target_cls) {
                    for t in &mut suite.tests {
                        if target_method.is_none_or(|m| t.name.eq_ignore_ascii_case(m)) {
                            t.status = TestStatus::Running;
                            t.message.clear();
                            t.stack_trace.clear();
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    pub fn apply_test_results(
        &mut self,
        results: &[crate::test_suite::TestCaseNode],
        coverage: &[crate::test_suite::CoverageEntry],
        cx: &mut Context<Self>,
    ) {
        self.running_target = None;
        self.run_phase = "Done".to_string();
        if !coverage.is_empty() {
            self.coverage = coverage.to_vec();
        }
        let prev_snap = self.history.last().cloned();
        for suite in &mut self.suites {
            for res in results {
                if res.suite_name.eq_ignore_ascii_case(&suite.name)
                    && let Some(t) = suite.tests.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&res.name))
                {
                    t.status = res.status;
                    t.duration_ms = res.duration_ms;
                    t.message = res.message.clone();
                    t.stack_trace = res.stack_trace.clone();
                }
            }
        }
        self.regressions = crate::test_suite::compute_regressions(prev_snap.as_ref(), &self.suites);

        let mut statuses = HashMap::new();
        let mut passed = 0usize;
        let mut failed = 0usize;
        let mut duration_ms = 0u64;
        for s in &self.suites {
            for t in &s.tests {
                if t.status == TestStatus::Passed {
                    passed += 1;
                } else if t.status == TestStatus::Failed {
                    failed += 1;
                }
                duration_ms += t.duration_ms;
                if matches!(t.status, TestStatus::Passed | TestStatus::Failed) {
                    statuses.insert(t.id.clone(), t.status);
                }
            }
        }
        let cov_pct = self.overall_coverage_percent();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        self.history.push(crate::test_suite::TestRunSnapshot {
            timestamp_unix: ts,
            suite_name: self
                .active_logical_suite
                .clone()
                .unwrap_or_else(|| "Workspace".to_string()),
            passed,
            failed,
            duration_ms,
            coverage_percent: cov_pct,
            statuses,
        });
        let _ = crate::test_suite::save_test_history(&self.workspace_root, &self.history);
        cx.notify();
    }

    pub fn overall_coverage_percent(&self) -> Option<f32> {
        if self.coverage.is_empty() {
            return None;
        }
        let cov: usize = self.coverage.iter().map(|c| c.covered_lines).sum();
        let uncov: usize = self.coverage.iter().map(|c| c.uncovered_lines).sum();
        let total = cov + uncov;
        if total == 0 {
            None
        } else {
            Some((cov as f32 / total as f32) * 100.0)
        }
    }

    pub fn load_replay_from_log(&mut self, wf: &WorkspaceFile, cx: &mut Context<Self>) {
        let Ok(raw) = std::fs::read_to_string(&wf.abs_path) else {
            return;
        };
        let mut steps = Vec::new();
        for line in raw.lines() {
            if line.contains("|STATEMENT_EXECUTE|") || line.contains("|USER_DEBUG|") || line.contains("|METHOD_ENTRY|") {
                let line_no = line
                    .rsplit_once('[')
                    .and_then(|(_, r)| r.split(']').next())
                    .and_then(|d| d.parse::<usize>().ok())
                    .unwrap_or(1);
                let cls = line
                    .split('|')
                    .last()
                    .and_then(|s| s.split('.').next())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                steps.push((cls, line_no, line.to_string()));
            }
        }
        self.replay_steps = steps;
        self.replay_idx = 0;
        self.status_note = format!("Replay ready: {} trace step(s)", self.replay_steps.len());
        cx.notify();
    }

    fn filtered_suites(&self) -> Vec<TestSuiteGroup> {
        let needle = self.filter_text.trim().to_ascii_lowercase();
        let active_targets = self
            .active_logical_suite
            .as_ref()
            .and_then(|id| self.logical_suites.iter().find(|ls| &ls.id == id))
            .map(|ls| ls.targets.clone());

        let mut out: Vec<TestSuiteGroup> = self
            .suites
            .iter()
            .filter_map(|s| {
                if let Some(fw) = self.filter_framework
                    && s.framework != fw
                {
                    return None;
                }
                if let Some(ref targets) = active_targets
                    && !targets.iter().any(|t| {
                        s.name.eq_ignore_ascii_case(t)
                            || s.rel_path.to_ascii_lowercase().contains(&t.to_ascii_lowercase())
                    })
                {
                    return None;
                }
                let mut tests: Vec<crate::test_suite::TestCaseNode> = s
                    .tests
                    .iter()
                    .filter(|t| {
                        if let Some(st) = self.filter_status
                            && t.status != st
                        {
                            return false;
                        }
                        if !needle.is_empty() {
                            return s.name.to_ascii_lowercase().contains(&needle)
                                || t.name.to_ascii_lowercase().contains(&needle)
                                || s.rel_path.to_ascii_lowercase().contains(&needle);
                        }
                        true
                    })
                    .cloned()
                    .collect();
                if tests.is_empty() {
                    return None;
                }
                if self.sort_by_duration {
                    tests.sort_by(|a, b| b.duration_ms.cmp(&a.duration_ms));
                }
                Some(TestSuiteGroup {
                    name: s.name.clone(),
                    rel_path: s.rel_path.clone(),
                    framework: s.framework,
                    tests,
                })
            })
            .collect();

        if self.sort_by_duration {
            out.sort_by(|a, b| {
                let da: u64 = a.tests.iter().map(|t| t.duration_ms).sum();
                let db: u64 = b.tests.iter().map(|t| t.duration_ms).sum();
                db.cmp(&da)
            });
        }
        out
    }
}
impl EventEmitter<PanelEvent> for TestSuitePanel {}
impl Focusable for TestSuitePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for TestSuitePanel {
    fn panel_name(&self) -> &'static str {
        "TestSuitePanel"
    }
}
impl Panel for TestSuitePanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let total: usize = self.suites.iter().map(|s| s.tests.len()).sum();
        SharedString::from(format!("Test Suite ({total})"))
    }
}
impl Render for TestSuitePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let on_run = self.on_run_target.clone();
        let on_open_log = self.on_open_debug_log.clone();
        let on_jump = self.on_jump_to_location.clone();
        let running = self.running_target.clone();
        let debug_log = self.last_debug_log.clone();
        let visible_suites = self.filtered_suites();
        let overall_cov = self.overall_coverage_percent();
        let failed_targets: Vec<String> = self
            .suites
            .iter()
            .flat_map(|s| s.tests.iter().filter(|t| t.status == TestStatus::Failed).map(|t| t.id.clone()))
            .collect();

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .justify_between()
                    .items_center()
                    .gap_1p5()
                    .flex_wrap()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                Button::new("tests-run-all")
                                    .xsmall()
                                    .primary()
                                    .icon(IconName::Play)
                                    .label(if self.active_logical_suite.is_some() { "Run Suite" } else { "Run All" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let opts = this.current_run_options();
                                        let target = this.active_logical_suite.as_ref().and_then(|id| {
                                            this.logical_suites
                                                .iter()
                                                .find(|ls| &ls.id == id)
                                                .map(|ls| ls.targets.join(","))
                                        });
                                        let fw = this.filter_framework.unwrap_or_else(|| {
                                            this.suites.first().map(|s| s.framework).unwrap_or(TestFramework::Apex)
                                        });
                                        this.running_target = Some(target.clone().unwrap_or_else(|| "All".to_string()));
                                        this.run_phase = "Queued".to_string();
                                        cx.notify();
                                        crate::harness_bridge::spawn_run_unit_tests_with_options(
                                            this.tx.clone(),
                                            this.workspace_root.clone(),
                                            this.selected_org.clone(),
                                            fw,
                                            target,
                                            opts,
                                        );
                                    })),
                            )
                            .when(!failed_targets.is_empty(), |row| {
                                let targets_csv = failed_targets.join(",");
                                row.child(
                                    Button::new("tests-run-failed")
                                        .xsmall()
                                        .outline()
                                        .label(format!("Run Failed ({})", failed_targets.len()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let opts = this.current_run_options();
                                            this.running_target = Some("Failed Tests".to_string());
                                            this.run_phase = "Queued".to_string();
                                            cx.notify();
                                            crate::harness_bridge::spawn_run_unit_tests_with_options(
                                                this.tx.clone(),
                                                this.workspace_root.clone(),
                                                this.selected_org.clone(),
                                                TestFramework::Apex,
                                                Some(targets_csv.clone()),
                                                opts,
                                            );
                                        })),
                                )
                            })
                            .when(running.is_some(), |row| {
                                row.child(
                                    Button::new("tests-cancel")
                                        .xsmall()
                                        .danger()
                                        .label("Cancel")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
                                            this.run_phase = "Cancelling...".to_string();
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                Button::new("tests-level")
                                    .xsmall()
                                    .ghost()
                                    .label(format!("Level: {}", self.test_level.label()))
                                    .tooltip("Cycle Apex test level")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.test_level = this.test_level.next();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("tests-cov-toggle")
                                    .xsmall()
                                    .ghost()
                                    .label(if self.code_coverage_enabled { "Cov: ON" } else { "Cov: OFF" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.code_coverage_enabled = !this.code_coverage_enabled;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("tests-sync-toggle")
                                    .xsmall()
                                    .ghost()
                                    .label(if self.sync_mode { "Sync" } else { "Async" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sync_mode = !this.sync_mode;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("tests-watch-toggle")
                                    .xsmall()
                                    .ghost()
                                    .label(if self.watch_mode { "Watch: ON" } else { "Watch: OFF" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.watch_mode = !this.watch_mode;
                                        cx.notify();
                                    })),
                            )
                            .when_some(running, |row, target| {
                                row.child(
                                    Label::new(format!("[{}] {target}", self.run_phase))
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(teal()),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                Button::new("tests-sync-org")
                                    .xsmall()
                                    .outline()
                                    .label("Sync Org")
                                    .tooltip("Compare local Apex test classes with active org")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let classes: Vec<String> = this
                                            .suites
                                            .iter()
                                            .filter(|s| s.framework == TestFramework::Apex)
                                            .map(|s| s.name.clone())
                                            .collect();
                                        crate::harness_bridge::spawn_check_org_test_sync(
                                            this.tx.clone(),
                                            this.workspace_root.clone(),
                                            this.selected_org.clone(),
                                            classes,
                                        );
                                    })),
                            )
                            .child(
                                Button::new("tests-export-junit")
                                    .xsmall()
                                    .ghost()
                                    .label("JUnit XML")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let xml = crate::test_suite::export_junit_xml(&this.suites);
                                        let dir = this.workspace_root.join(".bille").join("reports");
                                        let _ = std::fs::create_dir_all(&dir);
                                        let path = dir.join("junit.xml");
                                        let _ = std::fs::write(&path, xml);
                                        this.status_note = format!("Exported {}", path.display());
                                        let _ = this.tx.send(BridgeEvent::LogLine(format!("[test-suite] {}", this.status_note)));
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("tests-export-json")
                                    .xsmall()
                                    .ghost()
                                    .label("JSON")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let json = crate::test_suite::export_results_json(&this.suites, &this.coverage);
                                        let dir = this.workspace_root.join(".bille").join("reports");
                                        let _ = std::fs::create_dir_all(&dir);
                                        let path = dir.join("test-results.json");
                                        let _ = std::fs::write(&path, json);
                                        this.status_note = format!("Exported {}", path.display());
                                        let _ = this.tx.send(BridgeEvent::LogLine(format!("[test-suite] {}", this.status_note)));
                                        cx.notify();
                                    })),
                            )
                            .when_some(debug_log.clone().zip(on_open_log.clone()), |row, (wf, open_cb)| {
                                let wf_replay = wf.clone();
                                row.child(
                                    Button::new("tests-open-log")
                                        .xsmall()
                                        .outline()
                                        .label("Log")
                                        .on_click(move |_, window, cx| {
                                            (open_cb)(wf.clone(), window, cx);
                                        }),
                                )
                                .child(
                                    Button::new("tests-load-replay")
                                        .xsmall()
                                        .outline()
                                        .label("Replay")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.load_replay_from_log(&wf_replay, cx);
                                        })),
                                )
                            }),
                    ),
            )
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .gap_1p5()
                    .flex_wrap()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(div().flex_1().min_w(px(120.0)).max_w(px(240.0)).child(Input::new(&self.filter_input).xsmall()))
                    .child(
                        Button::new("flt-fw-all")
                            .xsmall()
                            .ghost()
                            .label(match self.filter_framework {
                                None => "Type: All",
                                Some(TestFramework::Apex) => "Type: Apex",
                                Some(TestFramework::LwcJest) => "Type: LWC",
                                _ => "Type: Other",
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter_framework = match this.filter_framework {
                                    None => Some(TestFramework::Apex),
                                    Some(TestFramework::Apex) => Some(TestFramework::LwcJest),
                                    _ => None,
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("flt-st-all")
                            .xsmall()
                            .ghost()
                            .label(match self.filter_status {
                                None => "Status: All",
                                Some(TestStatus::Failed) => "Status: Failed",
                                Some(TestStatus::Passed) => "Status: Passed",
                                Some(TestStatus::Pending) => "Status: Not Run",
                                _ => "Status: Other",
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter_status = match this.filter_status {
                                    None => Some(TestStatus::Failed),
                                    Some(TestStatus::Failed) => Some(TestStatus::Passed),
                                    Some(TestStatus::Passed) => Some(TestStatus::Pending),
                                    _ => None,
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("flt-sort-dur")
                            .xsmall()
                            .ghost()
                            .label(if self.sort_by_duration { "Sort: Duration" } else { "Sort: Name" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sort_by_duration = !this.sort_by_duration;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("suite-save-new")
                            .xsmall()
                            .outline()
                            .label("+ Save Suite")
                            .tooltip("Save currently filtered classes as a logical suite")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let targets: Vec<String> = this.filtered_suites().into_iter().map(|s| s.name).collect();
                                if targets.is_empty() {
                                    return;
                                }
                                let idx = this.logical_suites.len() + 1;
                                let id = format!("suite-{idx}");
                                let name = format!("Suite {idx} ({})", targets.len());
                                this.logical_suites.push(crate::test_suite::LogicalTestSuite {
                                    id: id.clone(),
                                    name,
                                    targets,
                                });
                                this.active_logical_suite = Some(id);
                                let _ = crate::test_suite::save_logical_suites(&this.workspace_root, &this.logical_suites);
                                cx.notify();
                            })),
                    )
                    .when(self.active_logical_suite.is_some(), |row| {
                        row.child(
                            Button::new("suite-clear")
                                .xsmall()
                                .ghost()
                                .label("All Suites")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.active_logical_suite = None;
                                    cx.notify();
                                })),
                        )
                    })
                    .children(self.logical_suites.iter().enumerate().map(|(ix, ls)| {
                        let id = ls.id.clone();
                        let active = self.active_logical_suite.as_ref() == Some(&id);
                        Button::new(("ls-chip", ix))
                            .xsmall()
                            .ghost()
                            .label(if active { format!("[{}]", ls.name) } else { ls.name.clone() })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.active_logical_suite = Some(id.clone());
                                cx.notify();
                            }))
                    })),
            )
            .when(!self.replay_steps.is_empty(), |box_| {
                let total_steps = self.replay_steps.len();
                let cur_step = self.replay_idx + 1;
                let preview = self
                    .replay_steps
                    .get(self.replay_idx)
                    .map(|(cls, ln, raw)| format!("{cls}:{ln} — {}", raw.chars().take(80).collect::<String>()))
                    .unwrap_or_default();
                let on_jump_step = on_jump.clone();
                box_.child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .gap_2()
                        .items_center()
                        .bg(theme.title_bar)
                        .border_b_1()
                        .border_color(theme.border)
                        .child(Label::new(format!("Replay {cur_step}/{total_steps}: {preview}")).text_xs().text_color(teal()))
                        .child(
                            Button::new("replay-next")
                                .xsmall()
                                .primary()
                                .label("Step Over")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if this.replay_idx + 1 < this.replay_steps.len() {
                                        this.replay_idx += 1;
                                    }
                                    if let Some((cls, ln, _)) = this.replay_steps.get(this.replay_idx).cloned()
                                        && let Some(ref cb) = on_jump_step
                                        && !cls.is_empty()
                                    {
                                        (cb)(cls, ln, window, cx);
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when_some(overall_cov, |box_, pct| {
                let col = if pct >= 75.0 { success_col() } else { danger_col() };
                box_.child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .gap_3()
                        .items_center()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            Label::new(format!(
                                "Code Coverage: {pct:.1}% (SF min 75%: {})",
                                if pct >= 75.0 { "PASS ✓" } else { "BELOW 75% ✕" }
                            ))
                            .text_xs()
                            .font_semibold()
                            .text_color(col),
                        )
                        .when(!self.status_note.is_empty(), |r| {
                            r.child(Label::new(self.status_note.clone()).text_xs().text_color(theme.muted_foreground))
                        }),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_2()
                    .overflow_y_scrollbar()
                    .children(visible_suites.iter().take(60).enumerate().map(|(s_ix, s)| {
                        let (p_cnt, f_cnt, total) = s.counts();
                        let col = if f_cnt > 0 {
                            danger_col()
                        } else if p_cnt == total && total > 0 {
                            success_col()
                        } else {
                            theme.foreground
                        };
                        let cls_name = s.name.clone();
                        let on_run_cls = on_run.clone();
                        let on_dbg_cls = on_run.clone();
                        let is_apex_suite = s.framework == TestFramework::Apex;
                        let sync_badge = match self.org_sync.get(&s.name).copied() {
                            Some(crate::test_suite::OrgSyncStatus::LocalOnly) => Some(("LocalOnly", warning_col())),
                            Some(crate::test_suite::OrgSyncStatus::Synced) => Some(("Synced", success_col())),
                            _ => None,
                        };
                        let cls_cov = self.coverage.iter().find(|c| c.name.eq_ignore_ascii_case(&s.name));

                        v_flex()
                            .gap_1()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .child(
                                                Label::new(format!(
                                                    "[{}] {} ({}/{})",
                                                    s.framework.label(),
                                                    s.name,
                                                    p_cnt,
                                                    total
                                                ))
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(col),
                                            )
                                            .when_some(sync_badge, |r, (lbl, b_col)| {
                                                r.child(Label::new(format!("[{lbl}]")).text_xs().text_color(b_col))
                                            })
                                            .when_some(cls_cov, |r, c| {
                                                let c_col = if c.percent >= 75.0 { success_col() } else { danger_col() };
                                                r.child(Label::new(format!("{:.0}%", c.percent)).text_xs().text_color(c_col))
                                            }),
                                    )
                                    .when(is_apex_suite, |row| {
                                        let cls_for_run = cls_name.clone();
                                        let cls_for_dbg = cls_name.clone();
                                        row.child(
                                            h_flex()
                                                .gap_1()
                                                .when_some(on_run_cls, |r, cb| {
                                                    r.child(
                                                        Button::new(("ts-run-cls", s_ix))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::Play)
                                                            .label("Run")
                                                            .tooltip("Run entire test class")
                                                            .on_click(move |_, window, cx| {
                                                                (cb)(cls_for_run.clone(), false, window, cx);
                                                            }),
                                                    )
                                                })
                                                .when_some(on_dbg_cls, |r, cb| {
                                                    r.child(
                                                        Button::new(("ts-dbg-cls", s_ix))
                                                            .xsmall()
                                                            .ghost()
                                                            .label("Debug")
                                                            .tooltip("Run test class with Debug Log")
                                                            .on_click(move |_, window, cx| {
                                                                (cb)(cls_for_dbg.clone(), true, window, cx);
                                                            }),
                                                    )
                                                }),
                                        )
                                    }),
                            )
                            .children(s.tests.iter().enumerate().map(|(m_ix, t)| {
                                let (mark, m_col) = match t.status {
                                    TestStatus::Passed => ("✓", success_col()),
                                    TestStatus::Failed => ("✕", danger_col()),
                                    TestStatus::Running => ("◐", teal()),
                                    _ => ("○", theme.muted_foreground),
                                };
                                let method_target = format!("{}.{}", s.name, t.name);
                                let on_run_m = on_run.clone();
                                let on_dbg_m = on_run.clone();
                                let on_jump_m = on_jump.clone();
                                let is_reg = self.regressions.contains(&t.id);
                                let dur_lbl = if t.duration_ms > 0 {
                                    Some(format!("{}ms", t.duration_ms))
                                } else {
                                    None
                                };
                                let err_info = if t.status == TestStatus::Failed && !t.message.is_empty() {
                                    let kind = crate::test_suite::classify_test_failure(&t.message, &t.stack_trace);
                                    let loc = crate::test_suite::parse_stack_trace_location(&t.stack_trace, &t.message)
                                        .unwrap_or_else(|| (s.rel_path.clone(), t.line));
                                    Some((kind.label(), t.message.clone(), loc))
                                } else {
                                    None
                                };

                                h_flex()
                                    .pl_3()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Label::new(mark).text_xs().font_semibold().text_color(m_col))
                                            .child(Label::new(t.name.clone()).text_xs().text_color(m_col))
                                            .when_some(dur_lbl, |r, d| {
                                                r.child(Label::new(d).text_xs().text_color(theme.muted_foreground))
                                            })
                                            .when(is_reg, |r| {
                                                r.child(Label::new("REGRESSION").text_xs().font_semibold().text_color(danger_col()))
                                            })
                                            .when_some(err_info, |r, (kind_lbl, msg, (loc_target, loc_ln))| {
                                                r.child(
                                                    Button::new(("ts-jump-err", s_ix * 1000 + m_ix))
                                                        .xsmall()
                                                        .ghost()
                                                        .label(format!("[{kind_lbl}] {msg} (L{loc_ln})"))
                                                        .tooltip("Click to jump to failing line")
                                                        .on_click(move |_, window, cx| {
                                                            if let Some(ref cb) = on_jump_m {
                                                                (cb)(loc_target.clone(), loc_ln, window, cx);
                                                            }
                                                        }),
                                                )
                                            }),
                                    )
                                    .when(is_apex_suite, |row| {
                                        let mt1 = method_target.clone();
                                        let mt2 = method_target.clone();
                                        row.child(
                                            h_flex()
                                                .gap_1()
                                                .when_some(on_run_m, |r, cb| {
                                                    r.child(
                                                        Button::new(("ts-run-m", s_ix * 1000 + m_ix))
                                                            .xsmall()
                                                            .ghost()
                                                            .icon(IconName::Play)
                                                            .tooltip(format!("Run {}", t.name))
                                                            .on_click(move |_, window, cx| {
                                                                (cb)(mt1.clone(), false, window, cx);
                                                            }),
                                                    )
                                                })
                                                .when_some(on_dbg_m, |r, cb| {
                                                    r.child(
                                                        Button::new(("ts-dbg-m", s_ix * 1000 + m_ix))
                                                            .xsmall()
                                                            .ghost()
                                                            .label("Debug")
                                                            .tooltip(format!("Debug {}", t.name))
                                                            .on_click(move |_, window, cx| {
                                                                (cb)(mt2.clone(), true, window, cx);
                                                            }),
                                                    )
                                                }),
                                        )
                                    })
                            }))
                    })),
            )
    }
}

pub struct AgentChatPanel {
    pub workspace_root: PathBuf,
    pub selected_org: String,
    pub sessions: SessionStore,
    pub llm_config: LlmConfig,
    pub prompt_input: Entity<InputState>,
    pub tx: Sender<BridgeEvent>,
    pub busy: bool,
    pub run_started: Option<std::time::Instant>,
    pub models: Vec<(AiProvider, String)>,
    pub models_loading: bool,
    pub models_error: Option<String>,
    scroll_handle: ScrollHandle,
    last_scroll_key: (usize, usize, bool),
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl AgentChatPanel {
    /// Query the provider for the models that are really available.
    pub fn fetch_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.models_loading = true;
        self.models_error = None;
        cx.notify();
        // Probe every provider; only those that are set up and respond are kept.
        let current = self.llm_config.clone();
        let cfgs: Vec<LlmConfig> = AiProvider::all()
            .into_iter()
            .filter(|p| *p != AiProvider::CliHarness)
            .map(|p| {
                if p == current.provider {
                    current.clone()
                } else {
                    LlmConfig {
                        provider: p,
                        model: p.default_model().to_string(),
                        base_url: p.default_base_url().to_string(),
                        api_key_env: p.default_key_env().to_string(),
                        session_api_key: String::new(),
                    }
                }
            })
            .collect();
        cx.spawn_in(window, async move |weak_this, window| {
            let found = window
                .background_executor()
                .spawn(async move {
                    let handles: Vec<_> = cfgs
                        .into_iter()
                        .map(|c| std::thread::spawn(move || (c.provider, LlmClient::list_models(&c))))
                        .collect();
                    let mut out: Vec<(AiProvider, String)> = Vec::new();
                    for h in handles {
                        if let Ok((p, Ok(list))) = h.join() {
                            out.extend(list.into_iter().map(|m| (p, m)));
                        }
                    }
                    out
                })
                .await;
            let _ = weak_this.update(window, |this, cx| {
                this.models_loading = false;
                this.models = found;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn new(
        workspace_root: PathBuf,
        selected_org: String,
        llm_config: LlmConfig,
        tx: Sender<BridgeEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sessions = SessionStore::load_for_workspace(&workspace_root);
        let prompt_input = cx.new(|cx| InputState::new(window, cx).placeholder("Ask or instruct Bille's Agent (Enter to send)..."));
        let sub = cx.subscribe_in(&prompt_input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.dispatch(window, cx);
            }
        });
        let mut this = Self {
            workspace_root,
            selected_org,
            sessions,
            llm_config,
            prompt_input,
            tx,
            busy: false,
            run_started: None,
            models: Vec::new(),
            models_loading: false,
            models_error: None,
            scroll_handle: ScrollHandle::new(),
            last_scroll_key: (0, 0, false),
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        };
        this.fetch_models(window, cx);
        this
    }

    pub fn dispatch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.prompt_input.read(cx).value().trim().to_string();
        if prompt.is_empty() || self.busy {
            return;
        }
        self.prompt_input.update(cx, |st, cx| st.set_value("", window, cx));
        self.sessions.active_mut().messages.push(("User".to_string(), prompt.clone()));
        self.sessions.save_for_workspace(&self.workspace_root);
        self.busy = true;
        self.run_started = Some(std::time::Instant::now());
        cx.notify();
        // Tick so the elapsed timer / thinking indicator stays live.
        cx.spawn_in(window, async move |weak_this, window| {
            loop {
                window
                    .background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                let keep = weak_this
                    .update(window, |this, cx| {
                        cx.notify();
                        this.busy
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();

        let cfg = self.llm_config.clone();
        let tx = self.tx.clone();
        let sys = ChatMessage::system("You are Bille's IDE Agent, an expert Salesforce Apex, LWC, SOQL, and Rust assistant.");
        let usr = ChatMessage::user(prompt);
        std::thread::spawn(move || {
            let reply = match LlmClient::complete(&cfg, &[sys, usr], &[]) {
                Ok(resp) => resp.text,
                Err(err) => format!("Agent error: {err}"),
            };
            let _ = tx.send(BridgeEvent::AgentStreamDelta {
                session_id: String::new(),
                delta: reply,
            });
            let _ = tx.send(BridgeEvent::CommandFinished);
        });
    }
}

impl EventEmitter<PanelEvent> for AgentChatPanel {}
impl Focusable for AgentChatPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for AgentChatPanel {
    fn panel_name(&self) -> &'static str {
        "AgentChatPanel"
    }
}
impl Panel for AgentChatPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Agent Chat"
    }
}

fn render_inline_line(line: &str, mono_font: &SharedString, t: &UiTheme) -> AnyElement {
    if !line.contains('`') {
        return div()
            .text_size(t.body_size)
            .line_height(t.body_line_height)
            .font_weight(t.body_weight)
            .text_color(t.text_primary)
            .child(line.to_string())
            .into_any_element();
    }
    let mut row = h_flex().flex_wrap().items_baseline().gap_x(px(4.0)).gap_y(px(2.0));
    for (idx, part) in line.split('`').enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx % 2 == 1 {
            row = row.child(
                div()
                    .bg(t.inline_code_bg)
                    .rounded(px(4.0))
                    .px(px(5.0))
                    .py(px(1.0))
                    .font_family(mono_font.clone())
                    .text_size(t.mono_size)
                    .line_height(t.mono_line_height)
                    .text_color(t.text_primary)
                    .child(part.to_string()),
            );
        } else {
            for word in part.split_whitespace() {
                row = row.child(
                    div()
                        .text_size(t.body_size)
                        .line_height(t.body_line_height)
                        .font_weight(t.body_weight)
                        .text_color(t.text_primary)
                        .child(word.to_string()),
                );
            }
        }
    }
    row.into_any_element()
}

fn render_chat_prose(text: &str, mono_font: &SharedString, t: &UiTheme) -> AnyElement {
    let mut col = v_flex().gap(px(8.0));
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();
    let mut para_lines: Vec<&str> = Vec::new();

    let flush_para = |col: Div, lines: &mut Vec<&str>| -> Div {
        if lines.is_empty() {
            return col;
        }
        let mut next = col;
        for line in lines.drain(..) {
            let trimmed = line.trim_end();
            if !trimmed.is_empty() {
                next = next.child(render_inline_line(trimmed, mono_font, t));
            }
        }
        next
    };

    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if in_code {
                let code_body = code_lines.join("\n");
                let mut block = v_flex()
                    .bg(t.bg_base)
                    .border_1()
                    .border_color(t.border_subtle)
                    .rounded(px(6.0))
                    .p(px(12.0))
                    .gap(px(6.0))
                    .overflow_x_scrollbar();
                if !code_lang.is_empty() {
                    block = block.child(
                        div()
                            .text_size(t.tertiary_size)
                            .line_height(t.tertiary_line_height)
                            .text_color(t.text_muted)
                            .child(code_lang.clone()),
                    );
                }
                block = block.child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(t.mono_size)
                        .line_height(t.mono_line_height)
                        .text_color(t.text_primary)
                        .child(code_body),
                );
                col = col.child(block);
                code_lines.clear();
                code_lang.clear();
                in_code = false;
            } else {
                col = flush_para(col, &mut para_lines);
                code_lang = rest.trim().to_string();
                in_code = true;
            }
        } else if in_code {
            code_lines.push(line);
        } else {
            para_lines.push(line);
        }
    }

    if in_code && !code_lines.is_empty() {
        col = col.child(
            v_flex()
                .bg(t.bg_base)
                .border_1()
                .border_color(t.border_subtle)
                .rounded(px(6.0))
                .p(px(12.0))
                .overflow_x_scrollbar()
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(t.mono_size)
                        .line_height(t.mono_line_height)
                        .text_color(t.text_primary)
                        .child(code_lines.join("\n")),
                ),
        );
    } else {
        col = flush_para(col, &mut para_lines);
    }

    col.into_any_element()
}

impl Render for AgentChatPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = ui_theme();
        let mono_font = theme.mono_font_family.clone();
        let mode = self.sessions.active().mode;
        let messages = self.sessions.active().messages.clone();
        let input_focused = self.prompt_input.read(cx).focus_handle(cx).is_focused(window);
        let scroll_key = (
            messages.len(),
            messages.last().map(|(_, t)| t.len()).unwrap_or(0),
            self.busy,
        );
        if scroll_key != self.last_scroll_key {
            self.last_scroll_key = scroll_key;
            self.scroll_handle.scroll_to_bottom();
        }

        v_flex()
            .size_full()
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .child(
                h_flex()
                    .px(t.pad_x)
                    .py(t.pad_y)
                    .gap_2()
                    .flex_wrap()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(t.header_size)
                            .font_weight(t.header_weight)
                            .line_height(t.header_line_height)
                            .text_color(t.text_primary)
                            .child("Agent Chat"),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .children([
                                (AgentMode::Ask, "Ask"),
                                (AgentMode::Agent, "Agent"),
                                (AgentMode::Harness, "Harness"),
                            ].into_iter().map(|(m, lbl)| {
                                Button::new(SharedString::from(format!("mode-{lbl}")))
                                    .xsmall()
                                    .when(mode == m, |b| b.primary())
                                    .when(mode != m, |b| b.ghost())
                                    .label(lbl)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.sessions.active_mut().mode = m;
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("agent-chat-scroll")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .p(px(12.0))
                    .gap(px(16.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll_handle)
                    .vertical_scrollbar(&self.scroll_handle)
                    .when(messages.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .py(px(24.0))
                                .px(t.pad_x)
                                .gap(px(12.0))
                                .items_center()
                                .child(
                                    div()
                                        .text_size(t.secondary_size)
                                        .line_height(t.secondary_line_height)
                                        .text_color(t.text_secondary)
                                        .child("Ready for Apex, LWC, SOQL, or Flow tasks"),
                                )
                                .child(
                                    h_flex()
                                        .gap(px(8.0))
                                        .child(
                                            Button::new("qa-explain")
                                                .xsmall()
                                                .label("Explain Active File")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.prompt_input.update(cx, |st, cx| {
                                                        st.set_value("Explain what the active file does and highlight any risks.", window, cx);
                                                    });
                                                })),
                                        )
                                        .child(
                                            Button::new("qa-test")
                                                .xsmall()
                                                .label("Write Apex Test")
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.prompt_input.update(cx, |st, cx| {
                                                        st.set_value("Create Apex unit tests with positive, negative, and bulk assertions.", window, cx);
                                                    });
                                                })),
                                        ),
                                ),
                        )
                    })
                    .children(messages.iter().enumerate().map(|(idx, (role, text))| {
                        let is_user = role == "User";
                        if is_user {
                            v_flex()
                                .bg(t.bg_elevated)
                                .rounded(px(8.0))
                                .px(px(14.0))
                                .py(px(10.0))
                                .gap(px(6.0))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(t.secondary_size)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .line_height(t.secondary_line_height)
                                                .text_color(t.text_secondary)
                                                .child("You"),
                                        )
                                        .child(
                                            div()
                                                .text_size(t.tertiary_size)
                                                .line_height(t.tertiary_line_height)
                                                .text_color(t.text_muted)
                                                .child(format!("#{}", idx + 1)),
                                        ),
                                )
                                .child(render_chat_prose(text, &mono_font, &t))
                        } else {
                            v_flex()
                                .bg(t.bg_panel)
                                .px(px(4.0))
                                .py(px(4.0))
                                .gap(px(8.0))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(t.secondary_size)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .line_height(t.secondary_line_height)
                                                .text_color(t.text_secondary)
                                                .child(role.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(t.tertiary_size)
                                                .line_height(t.tertiary_line_height)
                                                .text_color(t.text_muted)
                                                .child(self.llm_config.effective_model().to_string()),
                                        ),
                                )
                                .child(render_chat_prose(text, &mono_font, &t))
                        }
                    }))
                    .when(self.busy, |el| {
                        let secs = self.run_started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
                        let dots = ".".repeat(((secs * 2.5) as usize % 3) + 1);
                        let phase = if secs < 1.0 {
                            "Sending request".to_string()
                        } else if secs < 90.0 {
                            format!("Waiting for {}", self.llm_config.effective_model())
                        } else {
                            "Still waiting (request may time out)".to_string()
                        };
                        el.child(
                            v_flex()
                                .bg(t.bg_elevated)
                                .rounded(px(8.0))
                                .px(px(14.0))
                                .py(px(10.0))
                                .border_1()
                                .border_color(t.border_subtle)
                                .gap(px(6.0))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(t.secondary_size)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .line_height(t.secondary_line_height)
                                                .text_color(t.accent_teal)
                                                .child(format!("Agent is thinking{dots}")),
                                        )
                                        .child(
                                            div()
                                                .text_size(t.tertiary_size)
                                                .line_height(t.tertiary_line_height)
                                                .text_color(t.text_muted)
                                                .child(format!("{secs:.0}s")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(t.secondary_size)
                                        .line_height(t.secondary_line_height)
                                        .text_color(t.text_secondary)
                                        .child(format!("{phase} · {} · {:?}", self.llm_config.provider.label(), mode)),
                                ),
                        )
                    }),
            )
            .child(
                v_flex()
                    .p(px(12.0))
                    .gap(px(10.0))
                    .border_t_1()
                    .border_color(t.border_subtle)
                    .child(
                        div()
                            .bg(t.bg_elevated)
                            .rounded(px(8.0))
                            .px(px(12.0))
                            .py(px(10.0))
                            .border_1()
                            .border_color(if input_focused { t.border_focus } else { t.border_subtle })
                            .child(Input::new(&self.prompt_input).appearance(false)),
                    )
                    .child({
                        let weak = cx.weak_entity();
                        let models = self.models.clone();
                        let cur_p = self.llm_config.provider;
                        let cur_m = self.llm_config.model.clone();
                        let trigger = if self.models_loading {
                            "Loading models...".to_string()
                        } else if models.is_empty() {
                            "No models available".to_string()
                        } else {
                            format!("{} · {} ▾", cur_p.label(), cur_m)
                        };
                        h_flex()
                            .min_w_0()
                            .flex_wrap()
                            .gap_2()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        Button::new("model-dropdown")
                                            .xsmall()
                                            .ghost()
                                            .max_w_full()
                                            .overflow_hidden()
                                            .label(trigger)
                                            .dropdown_menu(move |menu, _, _| {
                                                let mut menu = menu.min_w(px(280.)).max_h(px(320.)).scrollable(true);
                                                let mut last: Option<AiProvider> = None;
                                                for (p, m) in models.iter() {
                                                    if last != Some(*p) {
                                                        menu = menu.item(PopupMenuItem::label(p.label()));
                                                        last = Some(*p);
                                                    }
                                                    let prov = *p;
                                                    let name = m.clone();
                                                    let weak = weak.clone();
                                                    menu = menu.item(
                                                        PopupMenuItem::new(m.clone())
                                                            .checked(prov == cur_p && *m == cur_m)
                                                            .on_click(move |_, _, cx| {
                                                                let name = name.clone();
                                                                let _ = weak.update(cx, |this, cx| {
                                                                    if this.llm_config.provider != prov {
                                                                        this.llm_config.provider = prov;
                                                                        this.llm_config.base_url = prov.default_base_url().to_string();
                                                                        this.llm_config.api_key_env = prov.default_key_env().to_string();
                                                                        this.llm_config.session_api_key.clear();
                                                                    }
                                                                    this.llm_config.model = name;
                                                                    cx.notify();
                                                                });
                                                            }),
                                                    );
                                                }
                                                menu
                                            }),
                                    )
                                    .child(
                                        Button::new("models-refresh")
                                            .xsmall()
                                            .ghost()
                                            .label("Refresh")
                                            .on_click(cx.listener(|this, _, window, cx| this.fetch_models(window, cx))),
                                    ),
                            )
                            .child(
                                Button::new("agent-send")
                                    .small()
                                    .primary()
                                    .label(if self.busy { "Running..." } else { "Run Agent" })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dispatch(window, cx);
                                    })),
                            )
                    }),
            )
    }
}
