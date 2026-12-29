use std::path::PathBuf;
use std::sync::mpsc::Sender;

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Editor, EditorState, Input, InputState},
    label::Label,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::git_cockpit::{
    CommitGraphNode, ReflogEntry, WorktreeEntry, compute_branch_salesforce_delta,
    load_commit_graph, load_reflog, load_worktrees, suggest_conventional_commit,
};
use crate::harness_bridge::{
    BridgeEvent, SoqlResultData, spawn_git_command, spawn_sf_describe_sobject,
    spawn_sf_soql_query_with_api,
};
use crate::sf_schema_cache::OrgSchemaCache;
use crate::workspace::GitSummary;

use super::theme::{cobalt, success_col, teal, warning_col};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfToolTab {
    Soql,
    AnonApex,
    Describe,
}

pub struct SfDevToolsPanel {
    pub workspace_root: PathBuf,
    pub selected_org: String,
    pub tx: Sender<BridgeEvent>,
    pub active_tab: SfToolTab,
    pub soql_editor: Entity<EditorState>,
    pub soql_tooling: bool,
    pub soql_result: Option<SoqlResultData>,
    pub anon_editor: Entity<EditorState>,
    pub describe_input: Entity<InputState>,
    pub schema_cache: OrgSchemaCache,
    pub status_msg: String,
    focus_handle: FocusHandle,
}

impl SfDevToolsPanel {
    pub fn new(
        workspace_root: PathBuf,
        selected_org: String,
        tx: Sender<BridgeEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let soql_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("sql")
                .line_number(true)
                .default_value("SELECT Id, Name, Industry FROM Account LIMIT 10")
        });
        let anon_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("java")
                .line_number(true)
                .default_value("// Anonymous Apex\nSystem.debug('Hello from Bille\\'s IDE');\n")
        });
        let describe_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("SObject API name (e.g. Account)")
                .default_value("Account")
        });
        let schema_cache = if selected_org.is_empty() {
            OrgSchemaCache::default()
        } else {
            OrgSchemaCache::load_for_org(&selected_org)
        };
        Self {
            workspace_root,
            selected_org,
            tx,
            active_tab: SfToolTab::Soql,
            soql_editor,
            soql_tooling: false,
            soql_result: None,
            anon_editor,
            describe_input,
            schema_cache,
            status_msg: String::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_org(&mut self, org: String, cx: &mut Context<Self>) {
        self.selected_org = org.clone();
        if !org.is_empty() {
            self.schema_cache = OrgSchemaCache::load_for_org(&org);
        }
        cx.notify();
    }
}

impl EventEmitter<PanelEvent> for SfDevToolsPanel {}
impl Focusable for SfDevToolsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for SfDevToolsPanel {
    fn panel_name(&self) -> &'static str {
        "SfDevToolsPanel"
    }
}
impl Panel for SfDevToolsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "SF DevTools"
    }
}

impl Render for SfDevToolsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let org_disp = if self.selected_org.is_empty() {
            "No Org".to_string()
        } else {
            self.selected_org.clone()
        };

        v_flex()
            .size_full()
            .bg(theme.background)
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .bg(theme.title_bar)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("SF DEVTOOLS").font_semibold())
                            .child(
                                Button::new("sf-tab-soql")
                                    .small()
                                    .when(self.active_tab == SfToolTab::Soql, |b| b.primary())
                                    .when(self.active_tab != SfToolTab::Soql, |b| b.ghost())
                                    .label("SOQL Workbench")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = SfToolTab::Soql;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("sf-tab-anon")
                                    .small()
                                    .when(self.active_tab == SfToolTab::AnonApex, |b| b.primary())
                                    .when(self.active_tab != SfToolTab::AnonApex, |b| b.ghost())
                                    .label("Anon Apex")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = SfToolTab::AnonApex;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("sf-tab-desc")
                                    .small()
                                    .when(self.active_tab == SfToolTab::Describe, |b| b.primary())
                                    .when(self.active_tab != SfToolTab::Describe, |b| b.ghost())
                                    .label("Describe SObject")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = SfToolTab::Describe;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        Label::new(format!("Target: {org_disp}"))
                            .text_color(teal())
                            .text_xs(),
                    ),
            )
            .child(match self.active_tab {
                SfToolTab::Soql => self.render_soql(cx, &theme).into_any_element(),
                SfToolTab::AnonApex => self.render_anon_apex(cx, &theme).into_any_element(),
                SfToolTab::Describe => self.render_describe(cx, &theme).into_any_element(),
            })
    }
}

impl SfDevToolsPanel {
    fn render_soql(&mut self, cx: &mut Context<Self>, theme: &gpui_kit::component::Theme) -> impl IntoElement {
        let mut results_box = v_flex()
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .bg(theme.title_bar)
            .overflow_y_scrollbar();

        if let Some(res) = &self.soql_result {
            let header = h_flex()
                .w_full()
                .px_3()
                .py_2()
                .gap_4()
                .bg(theme.muted)
                .border_b_1()
                .border_color(theme.border)
                .children(res.columns.iter().map(|c| {
                    div().flex_1().child(Label::new(c.clone()).font_semibold().text_xs())
                }))
                .child(Label::new(format!("{} rows", res.total_size)).text_xs().text_color(success_col()));

            results_box = results_box.child(header).children(res.rows.iter().take(120).map(|row| {
                h_flex()
                    .w_full()
                    .px_3()
                    .py_1()
                    .gap_4()
                    .border_b_1()
                    .border_color(theme.border)
                    .children(row.iter().map(|cell| {
                        div().flex_1().child(Label::new(cell.clone()).text_xs())
                    }))
            }));
        } else {
            results_box = results_box
                .child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_4()
                        .bg(theme.muted)
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().flex_1().child(Label::new("Id").text_xs().font_semibold()))
                        .child(div().flex_1().child(Label::new("Name").text_xs().font_semibold()))
                        .child(div().flex_1().child(Label::new("Industry").text_xs().font_semibold()))
                        .child(Label::new("0 rows").text_xs().text_color(theme.muted_foreground)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .py_8()
                        .gap_1()
                        .child(Label::new("Run query to inspect live Salesforce records").text_color(theme.muted_foreground))
                        .child(Label::new("Uses authenticated `sf data query` for the selected org.").text_xs().text_color(theme.muted_foreground)),
                );
        }

        v_flex()
            .flex_1()
            .min_h_0()
            .p_4()
            .gap_3()
            .child(
                div()
                    .h(px(120.0))
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .child(Editor::new(&self.soql_editor).size_full()),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        Button::new("soql-run")
                            .primary()
                            .small()
                            .icon(IconName::Play)
                            .label("Run Query")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let query = this.soql_editor.read(cx).value().to_string();
                                if !query.trim().is_empty() && !this.selected_org.is_empty() {
                                    this.status_msg = "Running SOQL query...".to_string();
                                    spawn_sf_soql_query_with_api(
                                        this.tx.clone(),
                                        this.workspace_root.clone(),
                                        this.selected_org.clone(),
                                        query,
                                        this.soql_tooling,
                                    );
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Checkbox::new("soql-tooling")
                            .label("Tooling API")
                            .checked(self.soql_tooling)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.soql_tooling = *checked;
                                cx.notify();
                            })),
                    )
                    .when(!self.status_msg.is_empty(), |el| {
                        el.child(Label::new(self.status_msg.clone()).text_xs().text_color(cobalt()))
                    }),
            )
            .child(results_box)
    }

    fn render_anon_apex(&mut self, cx: &mut Context<Self>, theme: &gpui_kit::component::Theme) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_h_0()
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .child(Editor::new(&self.anon_editor).size_full()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("anon-run")
                            .primary()
                            .small()
                            .icon(IconName::Play)
                            .label("Execute Anonymous Apex")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let code = this.anon_editor.read(cx).value().to_string();
                                if !code.trim().is_empty() && !this.selected_org.is_empty() {
                                    crate::harness_bridge::spawn_sf_anon_apex(
                                        this.tx.clone(),
                                        this.workspace_root.clone(),
                                        this.selected_org.clone(),
                                        code,
                                    );
                                    this.status_msg = "Executing Anonymous Apex...".to_string();
                                    cx.notify();
                                }
                            })),
                    ),
            )
    }

    fn render_describe(&mut self, cx: &mut Context<Self>, theme: &gpui_kit::component::Theme) -> impl IntoElement {
        let sobj = self.describe_input.read(cx).value().to_string();
        let schema_opt = self.schema_cache.get_case_insensitive(sobj.trim()).cloned();
        let mut fields_list = v_flex().flex_1().min_h_0().overflow_y_scrollbar().gap_1();
        if let Some(schema) = schema_opt {
            for f in schema.fields.iter().take(120) {
                fields_list = fields_list.child(
                    h_flex()
                        .px_3()
                        .py_1()
                        .justify_between()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(Label::new(f.name.clone()).text_xs().font_semibold())
                        .child(Label::new(f.field_type.clone()).text_xs().text_color(teal())),
                );
            }
        } else {
            fields_list = fields_list.child(
                div()
                    .p_4()
                    .child(Label::new("Click Describe to fetch SObject fields from org.").text_color(theme.muted_foreground)),
            );
        }

        v_flex()
            .flex_1()
            .min_h_0()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(260.0)).child(Input::new(&self.describe_input)))
                    .child(
                        Button::new("describe-btn")
                            .primary()
                            .small()
                            .label("Describe")
                            .on_click(cx.listener(|this, _, _, cx| {
                                let name = this.describe_input.read(cx).value().to_string();
                                if !name.trim().is_empty() && !this.selected_org.is_empty() {
                                    spawn_sf_describe_sobject(
                                        this.tx.clone(),
                                        this.workspace_root.clone(),
                                        this.selected_org.clone(),
                                        name.trim().to_string(),
                                    );
                                }
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .child(fields_list),
            )
    }
}

pub struct SourceControlPanel {
    pub workspace_root: PathBuf,
    pub tx: Sender<BridgeEvent>,
    pub git: GitSummary,
    pub commit_input: Entity<InputState>,
    focus_handle: FocusHandle,
}

impl SourceControlPanel {
    pub fn new(
        workspace_root: PathBuf,
        tx: Sender<BridgeEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let commit_input = cx.new(|cx| InputState::new(window, cx).placeholder("Commit message..."));
        Self {
            workspace_root,
            tx,
            git: GitSummary::default(),
            commit_input,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl EventEmitter<PanelEvent> for SourceControlPanel {}
impl Focusable for SourceControlPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for SourceControlPanel {
    fn panel_name(&self) -> &'static str {
        "SourceControlPanel"
    }
}
impl Panel for SourceControlPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Source Control"
    }
}

impl Render for SourceControlPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let staged: Vec<_> = self.git.changes.iter().filter(|c| c.staged).cloned().collect();
        let unstaged: Vec<_> = self.git.changes.iter().filter(|c| !c.staged).cloned().collect();

        v_flex()
            .size_full()
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(Icon::new(gpui_kit::assets::IconName::GitBranch).small())
                            .child(Label::new(self.git.branch.clone()).font_semibold()),
                    )
                    .child(
                        Button::new("git-stage-all")
                            .small()
                            .label("Stage All")
                            .on_click(cx.listener(|this, _, _, _| {
                                spawn_git_command(
                                    this.tx.clone(),
                                    this.workspace_root.clone(),
                                    vec!["add".into(), "-A".into()],
                                );
                            })),
                    ),
            )
            .child(Input::new(&self.commit_input))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("git-commit")
                            .primary()
                            .small()
                            .label("Commit Staged")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let msg = this.commit_input.read(cx).value().to_string();
                                if !msg.trim().is_empty() {
                                    spawn_git_command(
                                        this.tx.clone(),
                                        this.workspace_root.clone(),
                                        vec!["commit".into(), "-m".into(), msg.trim().to_string()],
                                    );
                                    this.commit_input.update(cx, |st, cx| st.set_value("", window, cx));
                                }
                            })),
                    )
                    .child(
                        Button::new("git-suggest")
                            .small()
                            .label("Suggest")
                            .tooltip("Suggest conventional commit message from staged files")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let staged_paths: Vec<String> = this
                                    .git
                                    .changes
                                    .iter()
                                    .filter(|c| c.staged)
                                    .map(|c| c.path.clone())
                                    .collect();
                                let suggestion = suggest_conventional_commit(&staged_paths, &this.git.branch);
                                this.commit_input.update(cx, |st, cx| st.set_value(suggestion, window, cx));
                            })),
                    )
                    .child(
                        Button::new("git-push")
                            .small()
                            .label("Push")
                            .on_click(cx.listener(|this, _, _, _| {
                                spawn_git_command(
                                    this.tx.clone(),
                                    this.workspace_root.clone(),
                                    vec!["push".into()],
                                );
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .gap_2()
                    .child(Label::new(format!("Staged ({})", staged.len())).text_xs().text_color(success_col()))
                    .children(staged.into_iter().map(|c| {
                        h_flex()
                            .px_2()
                            .py_1()
                            .justify_between()
                            .child(Label::new(format!("{}  {}", c.status, c.path)).text_xs())
                    }))
                    .child(Label::new(format!("Changes ({})", unstaged.len())).text_xs().text_color(warning_col()))
                    .children(unstaged.into_iter().map(|c| {
                        let path = c.path.clone();
                        h_flex()
                            .px_2()
                            .py_1()
                            .justify_between()
                            .child(Label::new(format!("{}  {}", c.status, c.path)).text_xs())
                            .child(
                                Button::new(SharedString::from(format!("stage-{path}")))
                                    .xsmall()
                                    .ghost()
                                    .label("+")
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        spawn_git_command(
                                            this.tx.clone(),
                                            this.workspace_root.clone(),
                                            vec!["add".into(), "--".into(), path.clone()],
                                        );
                                    })),
                            )
                    }))
                    .child(Label::new(format!("Commit History ({})", self.git.commits.len())).text_xs().text_color(theme.muted_foreground))
                    .children(self.git.commits.iter().take(20).map(|c| {
                        v_flex()
                            .px_2()
                            .py_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(Label::new(format!("{}  {}", c.hash, c.message)).text_xs())
                            .child(Label::new(format!("{} · {}", c.author, c.when)).text_xs().text_color(theme.muted_foreground))
                    })),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitCockpitTab {
    Graph,
    SfDelta,
    Worktrees,
    Reflog,
}

pub struct GitCockpitPanel {
    pub workspace_root: PathBuf,
    pub tx: Sender<BridgeEvent>,
    pub active_tab: GitCockpitTab,
    pub graph: Vec<CommitGraphNode>,
    pub base_ref_input: Entity<InputState>,
    pub target_ref_input: Entity<InputState>,
    pub sf_delta_files: Vec<String>,
    pub worktrees: Vec<WorktreeEntry>,
    pub reflog: Vec<ReflogEntry>,
    focus_handle: FocusHandle,
}

impl GitCockpitPanel {
    pub fn new(
        workspace_root: PathBuf,
        tx: Sender<BridgeEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let base_ref_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Base ref (e.g. master)")
                .default_value("master")
        });
        let target_ref_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Target ref (e.g. HEAD)")
                .default_value("HEAD")
        });
        let mut panel = Self {
            workspace_root,
            tx,
            active_tab: GitCockpitTab::Graph,
            graph: Vec::new(),
            base_ref_input,
            target_ref_input,
            sf_delta_files: Vec::new(),
            worktrees: Vec::new(),
            reflog: Vec::new(),
            focus_handle: cx.focus_handle(),
        };
        panel.refresh();
        panel
    }

    pub fn refresh(&mut self) {
        if let Ok(nodes) = load_commit_graph(&self.workspace_root, 60) {
            self.graph = nodes;
        }
        if let Ok(wts) = load_worktrees(&self.workspace_root) {
            self.worktrees = wts;
        }
        if let Ok(rl) = load_reflog(&self.workspace_root, 30) {
            self.reflog = rl;
        }
        if let Ok(delta) = compute_branch_salesforce_delta(&self.workspace_root, "master", "HEAD") {
            self.sf_delta_files = delta;
        }
    }

    fn compute_delta(&mut self, cx: &mut Context<Self>) {
        let base = self.base_ref_input.read(cx).value().trim().to_string();
        let target = self.target_ref_input.read(cx).value().trim().to_string();
        let base_ref = if base.is_empty() { "master" } else { base.as_str() };
        let target_ref = if target.is_empty() { "HEAD" } else { target.as_str() };
        self.sf_delta_files = compute_branch_salesforce_delta(&self.workspace_root, base_ref, target_ref)
            .unwrap_or_default();
        cx.notify();
    }
}

impl EventEmitter<PanelEvent> for GitCockpitPanel {}
impl Focusable for GitCockpitPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::base::dock::Panel for GitCockpitPanel {
    fn panel_name(&self) -> &'static str {
        "GitCockpitPanel"
    }
}
impl Panel for GitCockpitPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Git Cockpit"
    }
}

impl Render for GitCockpitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new("GIT COCKPIT").font_semibold())
                            .child(
                                Button::new("gc-tab-graph")
                                    .small()
                                    .when(self.active_tab == GitCockpitTab::Graph, |b| b.primary())
                                    .label("Commit Graph")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = GitCockpitTab::Graph;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("gc-tab-delta")
                                    .small()
                                    .when(self.active_tab == GitCockpitTab::SfDelta, |b| b.primary())
                                    .label(format!("SF Delta ({})", self.sf_delta_files.len()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = GitCockpitTab::SfDelta;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("gc-tab-wt")
                                    .small()
                                    .when(self.active_tab == GitCockpitTab::Worktrees, |b| b.primary())
                                    .label(format!("Worktrees ({})", self.worktrees.len()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = GitCockpitTab::Worktrees;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("gc-tab-reflog")
                                    .small()
                                    .when(self.active_tab == GitCockpitTab::Reflog, |b| b.primary())
                                    .label("Reflog")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = GitCockpitTab::Reflog;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("cockpit-refresh")
                                    .small()
                                    .label("Refresh")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("cockpit-undo")
                                    .small()
                                    .label("Undo Last Git (Reflog)")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        spawn_git_command(
                                            this.tx.clone(),
                                            this.workspace_root.clone(),
                                            vec!["reset".into(), "--soft".into(), "HEAD@{1}".into()],
                                        );
                                    })),
                            ),
                    ),
            )
            .child(match self.active_tab {
                GitCockpitTab::Graph => self.render_graph(&theme).into_any_element(),
                GitCockpitTab::SfDelta => self.render_sf_delta(cx, &theme).into_any_element(),
                GitCockpitTab::Worktrees => self.render_worktrees(&theme).into_any_element(),
                GitCockpitTab::Reflog => self.render_reflog(cx, &theme).into_any_element(),
            })
    }
}

impl GitCockpitPanel {
    fn render_graph(&self, theme: &gpui_kit::component::Theme) -> impl IntoElement {
                let graph_rows = build_graph_visual_rows(&self.graph);
                let max_lanes = graph_rows
                    .iter()
                    .map(|r| r.lane_count)
                    .max()
                    .unwrap_or(1)
                    .clamp(1, 6);

                v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .children(self.graph.iter().zip(graph_rows.into_iter()).map(|(node, vis)| {
                        let lane_w = 16.0_f32;
                        let row_h = 28.0_f32;
                        let graph_w = px((max_lanes as f32) * lane_w + 6.0);
                        let bg_col = theme.background;

                        h_flex()
                            .w_full()
                            .h(px(row_h))
                            .px_3()
                            .justify_between()
                            .items_center()
                            .border_b_1()
                            .border_color(theme.border)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .w(graph_w)
                                            .h(px(row_h))
                                            .flex_shrink_0()
                                            .children((0..max_lanes).map(|l| {
                                                let has_top = vis.top_lanes.get(l).copied().flatten();
                                                let has_bot = vis.bot_lanes.get(l).copied().flatten();
                                                let is_node = l == node.lane;
                                                let node_col = lane_color(node.color_idx);
                                                let bridge_col = vis.bridge_to.and_then(|(to_l, c_idx)| {
                                                    let lo = node.lane.min(to_l);
                                                    let hi = node.lane.max(to_l);
                                                    if l >= lo && l <= hi && lo != hi {
                                                        Some((lo, hi, lane_color(c_idx)))
                                                    } else {
                                                        None
                                                    }
                                                });

                                                div()
                                                    .relative()
                                                    .w(px(lane_w))
                                                    .h(px(row_h))
                                                    .when_some(has_top, |cell, c_idx| {
                                                        cell.child(
                                                            div()
                                                                .absolute()
                                                                .left(px(lane_w / 2.0 - 1.0))
                                                                .top_0()
                                                                .w(px(2.0))
                                                                .h(px(row_h / 2.0))
                                                                .bg(lane_color(c_idx)),
                                                        )
                                                    })
                                                    .when_some(has_bot, |cell, c_idx| {
                                                        cell.child(
                                                            div()
                                                                .absolute()
                                                                .left(px(lane_w / 2.0 - 1.0))
                                                                .top(px(row_h / 2.0))
                                                                .w(px(2.0))
                                                                .h(px(row_h / 2.0))
                                                                .bg(lane_color(c_idx)),
                                                        )
                                                    })
                                                    .when_some(bridge_col, |cell, (lo, hi, bcol)| {
                                                        let (left_px, width_px) = if l == lo {
                                                            (lane_w / 2.0, lane_w / 2.0)
                                                        } else if l == hi {
                                                            (0.0, lane_w / 2.0)
                                                        } else {
                                                            (0.0, lane_w)
                                                        };
                                                        cell.child(
                                                            div()
                                                                .absolute()
                                                                .left(px(left_px))
                                                                .top(px(row_h / 2.0 - 1.0))
                                                                .w(px(width_px))
                                                                .h(px(2.0))
                                                                .bg(bcol),
                                                        )
                                                    })
                                                    .when(is_node, |cell| {
                                                        cell.child(
                                                            div()
                                                                .absolute()
                                                                .left(px(lane_w / 2.0 - 4.5))
                                                                .top(px(row_h / 2.0 - 4.5))
                                                                .size(px(9.0))
                                                                .rounded_full()
                                                                .border_1()
                                                                .border_color(bg_col)
                                                                .bg(node_col),
                                                        )
                                                    })
                                            })),
                                    )
                                    .children(node.refs.iter().take(2).map(|r| {
                                        let is_head = r.contains("HEAD");
                                        div()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(if is_head { cobalt() } else { theme.muted })
                                            .child(
                                                Label::new(r.clone())
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(if is_head { gpui_kit::white() } else { teal() }),
                                            )
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .child(Label::new(node.subject.clone()).text_xs()),
                                    ),
                            )
                            .child(
                                div().flex_shrink_0().pl_2().child(
                                    Label::new(format!(
                                        "{} · {} · {}",
                                        node.short_hash, node.author, node.relative_date
                                    ))
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                                ),
                            )
                    }))
    }

    fn render_sf_delta(
        &mut self,
        cx: &mut Context<Self>,
        theme: &gpui_kit::component::Theme,
    ) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(180.0)).child(Input::new(&self.base_ref_input)))
                    .child(Label::new("..").text_xs().text_color(theme.muted_foreground))
                    .child(div().w(px(180.0)).child(Input::new(&self.target_ref_input)))
                    .child(
                        Button::new("gc-compute-delta")
                            .primary()
                            .small()
                            .label("Compute SF Delta")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.compute_delta(cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .when(self.sf_delta_files.is_empty(), |box_| {
                        box_.p_4().child(
                            Label::new("No Salesforce metadata/code changes between these refs.")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        )
                    })
                    .children(self.sf_delta_files.iter().map(|path| {
                        h_flex()
                            .px_3()
                            .py_1p5()
                            .border_b_1()
                            .border_color(theme.border)
                            .gap_2()
                            .items_center()
                            .child(Label::new("SF").text_xs().font_semibold().text_color(teal()))
                            .child(Label::new(path.clone()).text_xs())
                    })),
            )
    }

    fn render_worktrees(&self, theme: &gpui_kit::component::Theme) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .children(self.worktrees.iter().map(|wt| {
                let badge = if wt.is_bare {
                    "bare"
                } else if wt.is_detached {
                    "detached"
                } else {
                    "branch"
                };
                h_flex()
                    .px_3()
                    .py_2()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Label::new(wt.branch.clone()).font_semibold().text_xs())
                            .child(Label::new(badge).text_xs().text_color(teal()))
                            .child(Label::new(wt.path.clone()).text_xs().text_color(theme.muted_foreground)),
                    )
                    .child(Label::new(wt.head.clone()).text_xs().text_color(theme.muted_foreground))
            }))
    }

    fn render_reflog(
        &mut self,
        cx: &mut Context<Self>,
        theme: &gpui_kit::component::Theme,
    ) -> impl IntoElement {
        v_flex()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .border_1()
            .border_color(theme.border)
            .rounded_md()
            .children(self.reflog.iter().map(|entry| {
                let sel = entry.selector.clone();
                h_flex()
                    .px_3()
                    .py_1p5()
                    .justify_between()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Label::new(entry.selector.clone()).text_xs().font_semibold().text_color(cobalt()))
                            .child(Label::new(entry.short_hash.clone()).text_xs().text_color(teal()))
                            .child(Label::new(entry.message.clone()).text_xs()),
                    )
                    .child(
                        Button::new(SharedString::from(format!("reflog-reset-{}", entry.selector)))
                            .xsmall()
                            .label("Soft Reset")
                            .on_click(cx.listener(move |this, _, _, _| {
                                spawn_git_command(
                                    this.tx.clone(),
                                    this.workspace_root.clone(),
                                    vec!["reset".into(), "--soft".into(), sel.clone()],
                                );
                            })),
                    )
            }))
    }
}

struct GraphRowVisual {
    top_lanes: Vec<Option<usize>>,
    bot_lanes: Vec<Option<usize>>,
    bridge_to: Option<(usize, usize)>,
    lane_count: usize,
}

fn lane_color(idx: usize) -> Hsla {
    match idx % 5 {
        0 => cobalt(),
        1 => teal(),
        2 => warning_col(),
        3 => success_col(),
        _ => hsla(0.78, 0.68, 0.62, 1.0),
    }
}

fn build_graph_visual_rows(nodes: &[CommitGraphNode]) -> Vec<GraphRowVisual> {
    let mut rows = Vec::with_capacity(nodes.len());
    // Track (expected_hash, color_idx) per lane
    let mut active: Vec<Option<(String, usize)>> = Vec::new();

    for node in nodes {
        let mut top_lanes: Vec<Option<usize>> = active.iter().map(|s| s.as_ref().map(|(_, c)| *c)).collect();
        while top_lanes.len() <= node.lane {
            top_lanes.push(None);
        }

        // Advance active lanes for this commit
        while active.len() <= node.lane {
            active.push(None);
        }
        if let Some(first_p) = node.parents.first() {
            active[node.lane] = Some((first_p.clone(), node.color_idx));
        } else {
            active[node.lane] = None;
        }

        let mut bridge_to = None;
        if let Some(second_p) = node.parents.get(1) {
            if let Some(existing_l) = active
                .iter()
                .position(|s| s.as_ref().is_some_and(|(h, _)| h == second_p))
            {
                let c = active[existing_l].as_ref().map(|(_, c)| *c).unwrap_or(node.color_idx + 1);
                bridge_to = Some((existing_l, c));
            } else if let Some(empty_l) = active.iter().position(Option::is_none) {
                let c = node.color_idx.wrapping_add(1);
                active[empty_l] = Some((second_p.clone(), c));
                bridge_to = Some((empty_l, c));
            } else {
                let c = node.color_idx.wrapping_add(1);
                let new_l = active.len();
                active.push(Some((second_p.clone(), c)));
                bridge_to = Some((new_l, c));
            }
        }

        // Collapse duplicate lanes pointing to the same parent hash
        for l in 0..active.len() {
            if let Some((h, _)) = active[l].clone() {
                for other in (l + 1)..active.len() {
                    if active[other].as_ref().is_some_and(|(oh, _)| oh == &h) {
                        if other == node.lane {
                            // Keep node.lane, clear duplicate
                        }
                        active[other] = None;
                    }
                }
            }
        }

        let bot_lanes: Vec<Option<usize>> = active.iter().map(|s| s.as_ref().map(|(_, c)| *c)).collect();
        let lane_count = top_lanes.len().max(bot_lanes.len()).max(node.lane + 1);
        rows.push(GraphRowVisual {
            top_lanes,
            bot_lanes,
            bridge_to,
            lane_count,
        });
    }
    rows
}
