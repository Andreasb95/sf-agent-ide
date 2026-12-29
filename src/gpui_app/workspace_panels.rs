use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Editor, EditorState, Input, InputEvent, InputState, TabSize},
    label::Label,
    scroll::ScrollableElement,
    tree::{TreeItem, TreeState, tree},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::agent::client::{AiProvider, ChatMessage, LlmClient, LlmConfig};
use crate::agent::session::{AgentMode, SessionStore};
use crate::harness_bridge::{BridgeEvent, spawn_run_unit_tests};
use crate::lsp_dap::{DiagnosticItem, run_local_diagnostics};
use crate::sf_devtools::run_local_metadata_preflight;
use crate::sf_schema_cache::{OrgSchemaCache, SoqlSuggestionResult, apply_soql_suggestion, suggest_soql_at_end};
use crate::terminal::PtyTerminalSession;
use crate::test_suite::{TestFramework, TestStatus, TestSuiteGroup, discover_workspace_tests};
use crate::workspace::{
    ExplorerNode, SfFileKind, WorkspaceFile, build_explorer_tree_with_options,
};

use super::theme::{cobalt, danger_col, success_col, teal, warning_col};

pub struct ExplorerPanel {
    pub workspace_root: PathBuf,
    pub files: Vec<WorkspaceFile>,
    file_index: Rc<HashMap<String, WorkspaceFile>>,
    pub filter_input: Entity<InputState>,
    pub show_internal: bool,
    pub sf_mode: bool,
    pub tree_state: Entity<TreeState>,
    pub on_open_file: std::rc::Rc<dyn Fn(WorkspaceFile, &mut Window, &mut App) + 'static>,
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
        let file_index = Rc::clone(&self.file_index);
        let on_open_file = std::rc::Rc::clone(&self.on_open_file);

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Label::new("EXPLORER").text_xs().font_semibold().text_color(theme.muted_foreground))
                    .child(
                        h_flex()
                            .gap_1()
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
    pub diagnostics: Vec<DiagnosticItem>,
    pub schema_cache: Arc<OrgSchemaCache>,
    soql_suggestions: Option<SoqlSuggestionResult>,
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

impl EditorPanel {
    pub fn new(
        workspace_root: &PathBuf,
        file: WorkspaceFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let content = std::fs::read_to_string(&file.abs_path).unwrap_or_default();
        let lang = language_for_file(&file);
        let mut diagnostics = run_local_diagnostics(&file.rel_path, &content);
        diagnostics.extend(run_local_metadata_preflight(workspace_root, &file.rel_path, &content));
        let schema_cache = Arc::new(OrgSchemaCache::default());
        let soql_suggestions = if is_soql_capable_path(&file.rel_path) {
            Some(suggest_soql_at_end(&content, &schema_cache))
        } else {
            None
        };

        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(lang)
                .searchable(true)
                .line_number(true)
                .indent_guides(true)
                .tab_size(TabSize { tab_size: 4, hard_tabs: false })
                .default_value(content)
        });

        let ws_root = workspace_root.clone();
        let rel_path = file.rel_path.clone();
        let sub = cx.subscribe_in(&editor, window, move |this, ed, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.dirty = true;
                let text = ed.read(cx).value().to_string();
                let mut diags = run_local_diagnostics(&rel_path, &text);
                diags.extend(run_local_metadata_preflight(&ws_root, &rel_path, &text));
                this.diagnostics = diags;
                this.soql_suggestions = if is_soql_capable_path(&rel_path) {
                    Some(suggest_soql_at_end(&text, &this.schema_cache))
                } else {
                    None
                };
                cx.notify();
            }
        });

        Self {
            file,
            editor,
            dirty: false,
            diagnostics,
            schema_cache,
            soql_suggestions,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        }
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let text = self.editor.read(cx).value().to_string();
        std::fs::write(&self.file.abs_path, text).map_err(|e| e.to_string())?;
        self.dirty = false;
        cx.notify();
        Ok(())
    }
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
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let _ = this.save(cx);
                                        })),
                                )
                            }),
                    ),
            )
            .child(div().flex_1().min_h_0().child(Editor::new(&self.editor).size_full()))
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .p_3()
            .gap_1()
            .overflow_y_scrollbar()
            .when(self.items.is_empty(), |el| {
                el.child(Label::new("No problems detected in open buffers.").text_color(success_col()).text_xs())
            })
            .children(self.items.iter().map(|d| {
                let col = if d.severity == "error" { danger_col() } else { warning_col() };
                Label::new(format!("[{}] {}:{} — {}", d.severity, d.file, d.line, d.message))
                    .text_xs()
                    .text_color(col)
            }))
            .bg(theme.sidebar)
    }
}

pub struct TestSuitePanel {
    pub workspace_root: PathBuf,
    pub selected_org: String,
    pub tx: Sender<BridgeEvent>,
    pub suites: Vec<TestSuiteGroup>,
    focus_handle: FocusHandle,
}

impl TestSuitePanel {
    pub fn new(
        workspace_root: PathBuf,
        selected_org: String,
        tx: Sender<BridgeEvent>,
        files: &[WorkspaceFile],
        cx: &mut Context<Self>,
    ) -> Self {
        let suites = discover_workspace_tests(&workspace_root, files);
        Self {
            workspace_root,
            selected_org,
            tx,
            suites,
            focus_handle: cx.focus_handle(),
        }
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
        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .gap_2()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("tests-run-all")
                            .xsmall()
                            .primary()
                            .icon(IconName::Play)
                            .label("Run All")
                            .on_click(cx.listener(|this, _, _, _| {
                                let fw = this
                                    .suites
                                    .first()
                                    .map(|s| s.framework)
                                    .unwrap_or(TestFramework::Apex);
                                spawn_run_unit_tests(
                                    this.tx.clone(),
                                    this.workspace_root.clone(),
                                    this.selected_org.clone(),
                                    fw,
                                    None,
                                );
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_1()
                    .overflow_y_scrollbar()
                    .children(self.suites.iter().take(40).map(|s| {
                        let (p_cnt, f_cnt, total) = s.counts();
                        let col = if f_cnt > 0 {
                            danger_col()
                        } else if p_cnt == total && total > 0 {
                            success_col()
                        } else {
                            theme.foreground
                        };
                        v_flex()
                            .gap_0p5()
                            .child(Label::new(format!("[{}] {} ({}/{})", s.framework.label(), s.name, p_cnt, total)).text_xs().font_semibold().text_color(col))
                            .children(s.tests.iter().take(12).map(|t| {
                                let mark = match t.status {
                                    TestStatus::Passed => "✓",
                                    TestStatus::Failed => "✕",
                                    TestStatus::Running => "…",
                                    _ => "○",
                                };
                                Label::new(format!("   {mark} {}", t.name))
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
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
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl AgentChatPanel {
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
        Self {
            workspace_root,
            selected_org,
            sessions,
            llm_config,
            prompt_input,
            tx,
            busy: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![sub],
        }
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
        cx.notify();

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

impl Render for AgentChatPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mode = self.sessions.active().mode;
        let messages = self.sessions.active().messages.clone();

        v_flex()
            .size_full()
            .bg(theme.sidebar)
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(Label::new("AGENT CHAT").text_xs().font_semibold())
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
                    .flex_1()
                    .min_h_0()
                    .p_3()
                    .gap_2()
                    .overflow_y_scrollbar()
                    .when(messages.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .py_6()
                                .gap_2()
                                .items_center()
                                .child(Label::new("Ready for Apex, LWC, SOQL, or Flow tasks").text_xs().text_color(theme.muted_foreground))
                                .child(
                                    h_flex()
                                        .gap_1()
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
                    .children(messages.iter().map(|(role, text)| {
                        let is_user = role == "User";
                        v_flex()
                            .p_2()
                            .rounded_md()
                            .bg(if is_user { theme.muted } else { theme.background })
                            .border_1()
                            .border_color(theme.border)
                            .gap_1()
                            .child(Label::new(role.clone()).text_xs().font_semibold().text_color(if is_user { theme.primary } else { teal() }))
                            .child(Label::new(text.clone()).text_xs())
                    })),
            )
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(Input::new(&self.prompt_input))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                Button::new("prov-cycle")
                                    .xsmall()
                                    .ghost()
                                    .label(format!("{} · {}", self.llm_config.provider.label(), self.llm_config.model))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let all = AiProvider::all();
                                        let idx = all.iter().position(|p| *p == this.llm_config.provider).unwrap_or(0);
                                        let next = all[(idx + 1) % all.len()];
                                        this.llm_config.provider = next;
                                        this.llm_config.model = next.default_model().to_string();
                                        this.llm_config.base_url = next.default_base_url().to_string();
                                        this.llm_config.api_key_env = next.default_key_env().to_string();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("agent-send")
                                    .small()
                                    .primary()
                                    .label(if self.busy { "Running..." } else { "Run Agent" })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dispatch(window, cx);
                                    })),
                            ),
                    ),
            )
    }
}
