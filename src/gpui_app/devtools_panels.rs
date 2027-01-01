use std::path::PathBuf;
use std::sync::mpsc::Sender;

use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Editor, EditorState, Input, InputEvent, InputState},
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
use crate::sf_api::sf_api;
use crate::sf_explorers::{
    ApiEndpointItem, PlatformEventFieldInfo, PlatformEventInfo, build_standard_endpoints,
    describe_platform_event_full, discover_custom_rest_endpoints_full, discover_platform_events_full,
    publish_platform_event,
};
use crate::sf_schema_cache::{OrgSchemaCache, apply_soql_suggestion, suggest_soql_at_end};
use crate::workspace::GitSummary;

use super::theme::{cobalt, danger_col, success_col, teal, warning_col};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SfToolTab {
    Soql,
    AnonApex,
    Describe,
    RestExplorer,
    PlatformEvents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestEndpointTab {
    Standard,
    Tooling,
    Custom,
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
    pub rest_tab: RestEndpointTab,
    pub rest_sort_by_object: bool,
    pub rest_tooling: bool,
    pub rest_sobject_input: Entity<InputState>,
    pub rest_search_input: Entity<InputState>,
    pub rest_method: String,
    pub rest_path_input: Entity<InputState>,
    pub rest_body_editor: Entity<EditorState>,
    pub rest_response: String,
    pub rest_endpoints: Vec<ApiEndpointItem>,
    pub pe_events: Vec<PlatformEventInfo>,
    pub pe_selected: String,
    pub pe_fields: Vec<PlatformEventFieldInfo>,
    pub pe_payload_editor: Entity<EditorState>,
    pub pe_output: String,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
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
        let soql_sub = cx.subscribe_in(&soql_editor, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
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
        let rest_sobject_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("SObject (e.g. Account, Contact, ApexClass)")
                .default_value("Account")
        });
        let rest_sobj_sub = cx.subscribe_in(&rest_sobject_input, window, |this, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                let sobj = this.rest_sobject_input.read(cx).value().trim().to_string();
                this.rebuild_rest_endpoints(&sobj);
                cx.notify();
            }
        });
        let rest_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search API (name, path, object)...")
        });
        let rest_search_sub = cx.subscribe_in(&rest_search_input, window, |_, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        let rest_path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("REST path (e.g. limits, sobjects/Account/describe)")
                .default_value("limits")
        });
        let rest_body_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .line_number(true)
                .default_value("{\n  \"Name\": \"Bille Demo\"\n}")
        });
        let pe_payload_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .line_number(true)
                .default_value("{\n}")
        });
        let mut rest_endpoints = build_rest_endpoints_for_sobject("Account");
        rest_endpoints.extend(discover_custom_rest_endpoints_full(&workspace_root, ""));
        let pe_events = discover_platform_events_full(&workspace_root, "");
        let pe_selected = pe_events.first().map(|e| e.name.clone()).unwrap_or_default();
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
            rest_tab: RestEndpointTab::Standard,
            rest_sort_by_object: true,
            rest_tooling: false,
            rest_sobject_input,
            rest_search_input,
            rest_method: "GET".to_string(),
            rest_path_input,
            rest_body_editor,
            rest_response: String::new(),
            rest_endpoints,
            pe_events,
            pe_selected,
            pe_fields: Vec::new(),
            pe_payload_editor,
            pe_output: String::new(),
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![rest_sobj_sub, rest_search_sub, soql_sub],
        }
    }

    pub fn rebuild_rest_endpoints(&mut self, sobject: &str) {
        let custom: Vec<ApiEndpointItem> = self
            .rest_endpoints
            .iter()
            .filter(|e| e.is_custom)
            .cloned()
            .collect();
        let mut rebuilt = build_rest_endpoints_for_sobject(sobject);
        rebuilt.extend(custom);
        self.rest_endpoints = rebuilt;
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
                            )
                            .child(
                                Button::new("sf-tab-rest")
                                    .small()
                                    .when(self.active_tab == SfToolTab::RestExplorer, |b| b.primary())
                                    .when(self.active_tab != SfToolTab::RestExplorer, |b| b.ghost())
                                    .label("REST Explorer")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = SfToolTab::RestExplorer;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("sf-tab-pe")
                                    .small()
                                    .when(self.active_tab == SfToolTab::PlatformEvents, |b| b.primary())
                                    .when(self.active_tab != SfToolTab::PlatformEvents, |b| b.ghost())
                                    .label("Platform Events")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.active_tab = SfToolTab::PlatformEvents;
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
                SfToolTab::RestExplorer => self.render_rest_explorer(cx, &theme).into_any_element(),
                SfToolTab::PlatformEvents => self.render_platform_events(cx, &theme).into_any_element(),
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

        let soql_text = self.soql_editor.read(cx).value().to_string();
        let suggest = suggest_soql_at_end(&soql_text, &self.schema_cache);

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
            .when(!suggest.items.is_empty() || suggest.missing_cache_for_sobject, |box_| {
                let target_obj = suggest.target_sobject.clone().unwrap_or_default();
                let missing = suggest.missing_cache_for_sobject;
                box_.child(
                    h_flex()
                        .w_full()
                        .px_2()
                        .py_1()
                        .gap_1p5()
                        .flex_wrap()
                        .items_center()
                        .bg(theme.title_bar)
                        .border_1()
                        .border_color(theme.border)
                        .rounded_md()
                        .child(
                            Label::new(if target_obj.is_empty() {
                                "SOQL:".to_string()
                            } else {
                                format!("SOQL ({target_obj}):")
                            })
                            .text_xs()
                            .font_semibold()
                            .text_color(teal()),
                        )
                        .when(missing && !target_obj.is_empty(), |row| {
                            let obj_for_desc = target_obj.clone();
                            row.child(
                                Button::new("soql-desc-missing")
                                    .xsmall()
                                    .label(format!("Describe {obj_for_desc} to load fields"))
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        if !this.selected_org.is_empty() {
                                            spawn_sf_describe_sobject(
                                                this.tx.clone(),
                                                this.workspace_root.clone(),
                                                this.selected_org.clone(),
                                                obj_for_desc.clone(),
                                            );
                                        }
                                    })),
                            )
                        })
                        .children(suggest.items.into_iter().enumerate().map(|(ix, item)| {
                            let ins = item.insert_text.clone();
                            Button::new(SharedString::from(format!("soql-sug-{ix}")))
                                .xsmall()
                                .ghost()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let cur = this.soql_editor.read(cx).value().to_string();
                                    let next = apply_soql_suggestion(&cur, &ins);
                                    this.soql_editor.update(cx, |ed, cx| {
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
            })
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
                    .child(div().flex_1().min_w(px(160.0)).max_w(px(320.0)).child(Input::new(&self.describe_input)))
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

    fn render_rest_explorer(
        &mut self,
        cx: &mut Context<Self>,
        theme: &gpui_kit::component::Theme,
    ) -> impl IntoElement {
        let method = self.rest_method.clone();
        let query = self.rest_search_input.read(cx).value().trim().to_ascii_lowercase();
        let active_tab = self.rest_tab;
        let want_custom = active_tab == RestEndpointTab::Custom;
        let want_tooling = active_tab == RestEndpointTab::Tooling;
        let sort_by_obj = self.rest_sort_by_object;
        let current_sobj = self.rest_sobject_input.read(cx).value().trim().to_string();

        let std_count = self
            .rest_endpoints
            .iter()
            .filter(|e| !e.is_custom && e.category != "tooling")
            .count();
        let tooling_count = self
            .rest_endpoints
            .iter()
            .filter(|e| !e.is_custom && e.category == "tooling")
            .count();
        let custom_count = self.rest_endpoints.iter().filter(|e| e.is_custom).count();

        let mut endpoints: Vec<ApiEndpointItem> = self
            .rest_endpoints
            .iter()
            .filter(|ep| match active_tab {
                RestEndpointTab::Standard => !ep.is_custom && ep.category != "tooling",
                RestEndpointTab::Tooling => !ep.is_custom && ep.category == "tooling",
                RestEndpointTab::Custom => ep.is_custom,
            })
            .filter(|ep| {
                if query.is_empty() {
                    return true;
                }
                ep.name.to_ascii_lowercase().contains(&query)
                    || ep.path.to_ascii_lowercase().contains(&query)
                    || ep.method.to_ascii_lowercase().contains(&query)
                    || ep.category.to_ascii_lowercase().contains(&query)
                    || ep
                        .sobject_name
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&query)
            })
            .cloned()
            .collect();

        if !want_custom && sort_by_obj {
            endpoints.sort_by(|a, b| {
                let oa = a.sobject_name.as_deref().unwrap_or("zzz");
                let ob = b.sobject_name.as_deref().unwrap_or("zzz");
                oa.cmp(ob)
                    .then_with(|| a.category.cmp(&b.category))
                    .then_with(|| a.name.cmp(&b.name))
            });
        }

        let resp_txt = if self.rest_response.is_empty() {
            "Send a request to inspect JSON response from target org.".to_string()
        } else {
            self.rest_response.clone()
        };

        h_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .p_4()
            .child(
                v_flex()
                    .flex_1().min_w(px(180.0)).max_w(px(340.0))
                    .h_full()
                    .gap_2()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .p_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("rest-tab-std")
                                            .xsmall()
                                            .when(active_tab == RestEndpointTab::Standard, |b| b.primary())
                                            .when(active_tab != RestEndpointTab::Standard, |b| b.ghost())
                                            .label(format!("Std ({std_count})"))
                                            .tooltip("Standard REST APIs")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rest_tab = RestEndpointTab::Standard;
                                                this.rest_tooling = false;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("rest-tab-tooling")
                                            .xsmall()
                                            .when(want_tooling, |b| b.primary())
                                            .when(!want_tooling, |b| b.ghost())
                                            .label(format!("Tooling ({tooling_count})"))
                                            .tooltip("Salesforce Tooling APIs")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rest_tab = RestEndpointTab::Tooling;
                                                this.rest_tooling = true;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("rest-tab-custom")
                                            .xsmall()
                                            .when(want_custom, |b| b.primary())
                                            .when(!want_custom, |b| b.ghost())
                                            .label(format!("Custom ({custom_count})"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.rest_tab = RestEndpointTab::Custom;
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .when(!want_custom, |row| {
                                        row.child(
                                            Button::new("rest-sort-obj")
                                                .xsmall()
                                                .when(sort_by_obj, |b| b.primary())
                                                .when(!sort_by_obj, |b| b.ghost())
                                                .label("Obj")
                                                .tooltip("Sort APIs by SObject")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rest_sort_by_object = !this.rest_sort_by_object;
                                                    cx.notify();
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("rest-discover")
                                            .xsmall()
                                            .label("Discover")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let ws = this.workspace_root.clone();
                                                let org = this.selected_org.clone();
                                                let sobj = this.rest_sobject_input.read(cx).value().trim().to_string();
                                                cx.spawn(async move |this, cx| {
                                                    let eps = cx
                                                        .background_executor()
                                                        .spawn(async move {
                                                            let mut all = build_rest_endpoints_for_sobject(&sobj);
                                                            all.extend(discover_custom_rest_endpoints_full(&ws, &org));
                                                            all
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |this, cx| {
                                                        this.rest_endpoints = eps;
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                            })),
                                    ),
                            ),
                    )
                    .when(!want_custom, |panel| {
                        panel
                            .child(
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .child(Label::new("Object:").text_xs().text_color(theme.muted_foreground))
                                    .child(div().flex_1().min_w_0().child(Input::new(&self.rest_sobject_input))),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .flex_wrap()
                                    .children(["Account", "Contact", "Opportunity", "Case", "ApexClass"].into_iter().map(|obj| {
                                        let active = current_sobj.eq_ignore_ascii_case(obj);
                                        let obj_owned = obj.to_string();
                                        Button::new(SharedString::from(format!("rest-obj-{obj}")))
                                            .xsmall()
                                            .when(active, |b| b.primary())
                                            .when(!active, |b| b.ghost())
                                            .label(obj)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.rest_sobject_input.update(cx, |st, cx| {
                                                    st.set_value(obj_owned.clone(), window, cx);
                                                });
                                                this.rebuild_rest_endpoints(&obj_owned);
                                                cx.notify();
                                            }))
                                    })),
                            )
                    })
                    .child(Input::new(&self.rest_search_input))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .gap_1()
                            .when(endpoints.is_empty(), |box_| {
                                box_.p_2().child(
                                    Label::new(if want_custom {
                                        "No custom @RestResource endpoints match."
                                    } else if want_tooling {
                                        "No Tooling API endpoints match."
                                    } else {
                                        "No standard endpoints match."
                                    })
                                    .text_xs()
                                    .text_color(theme.muted_foreground),
                                )
                            })
                            .children(endpoints.into_iter().enumerate().map(|(ix, ep)| {
                                let m = ep.method.clone();
                                let p = ep.path.clone();
                                let is_tooling_ep = ep.category == "tooling";
                                let m_col = match m.as_str() {
                                    "GET" => success_col(),
                                    "POST" => cobalt(),
                                    "PATCH" => warning_col(),
                                    "DELETE" => danger_col(),
                                    _ => teal(),
                                };
                                let obj_tag = ep.sobject_name.clone().unwrap_or_default();
                                Button::new(SharedString::from(format!("rest-ep-{ix}")))
                                    .ghost()
                                    .xsmall()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.rest_method = m.clone();
                                        this.rest_tooling = is_tooling_ep;
                                        this.rest_path_input.update(cx, |st, cx| {
                                            st.set_value(p.clone(), window, cx);
                                        });
                                        cx.notify();
                                    }))
                                    .child(
                                        h_flex()
                                            .w_full()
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
                                                    .child(Label::new(ep.method).text_xs().font_semibold().text_color(m_col))
                                                    .child(Label::new(ep.name).text_xs()),
                                            )
                                            .when(!obj_tag.is_empty(), |row| {
                                                row.child(Label::new(obj_tag).text_xs().text_color(teal()))
                                            }),
                                    )
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .children(["GET", "POST", "PATCH", "DELETE"].into_iter().map(|m| {
                                let active = method == m;
                                let m_owned = m.to_string();
                                Button::new(SharedString::from(format!("rest-m-{m}")))
                                    .small()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.ghost())
                                    .label(m)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.rest_method = m_owned.clone();
                                        cx.notify();
                                    }))
                            }))
                            .child(div().flex_1().min_w_0().child(Input::new(&self.rest_path_input)))
                            .child(
                                Checkbox::new("rest-tooling")
                                    .label("Tooling API")
                                    .checked(self.rest_tooling)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        this.rest_tooling = *checked;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("rest-send")
                                    .primary()
                                    .small()
                                    .label("Send")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let org = this.selected_org.clone();
                                        let m = this.rest_method.clone();
                                        let raw_path = this.rest_path_input.read(cx).value().trim().to_string();
                                        let path = apply_tooling_prefix(&raw_path, this.rest_tooling);
                                        let body_str = this.rest_body_editor.read(cx).value().to_string();
                                        if org.is_empty() || path.is_empty() {
                                            this.rest_response = "Select an org and enter a REST path.".to_string();
                                            cx.notify();
                                            return;
                                        }
                                        this.rest_response = format!("Sending {} {}...", m, path);
                                        cx.notify();
                                        cx.spawn(async move |this, cx| {
                                            let res = cx
                                                .background_executor()
                                                .spawn(async move {
                                                    let body_val = if matches!(m.as_str(), "POST" | "PATCH" | "PUT") {
                                                        serde_json::from_str::<serde_json::Value>(&body_str).ok()
                                                    } else {
                                                        None
                                                    };
                                                    sf_api().rest_json(&org, &m, &path, body_val.as_ref())
                                                })
                                                .await;
                                            let _ = this.update(cx, |this, cx| {
                                                this.rest_response = match res {
                                                    Ok(val) => serde_json::to_string_pretty(&val)
                                                        .unwrap_or_else(|_| val.to_string()),
                                                    Err(err) => format!("REST Error: {err}"),
                                                };
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    })),
                            ),
                    )
                    .when(matches!(method.as_str(), "POST" | "PATCH" | "PUT"), |box_| {
                        box_.child(
                            div()
                                .h(px(120.0))
                                .border_1()
                                .border_color(theme.border)
                                .rounded_md()
                                .child(Editor::new(&self.rest_body_editor).size_full()),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .border_1()
                            .border_color(theme.border)
                            .rounded_md()
                            .p_3()
                            .child(Label::new(resp_txt).text_xs()),
                    ),
            )
    }

    fn render_platform_events(
        &mut self,
        cx: &mut Context<Self>,
        theme: &gpui_kit::component::Theme,
    ) -> impl IntoElement {
        let events = self.pe_events.clone();
        let selected = self.pe_selected.clone();
        let fields = self.pe_fields.clone();
        let out_txt = if self.pe_output.is_empty() {
            "Select a Platform Event, click Describe to load fields, then Publish Event.".to_string()
        } else {
            self.pe_output.clone()
        };

        h_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .p_4()
            .child(
                v_flex()
                    .flex_1().min_w(px(180.0)).max_w(px(320.0))
                    .h_full()
                    .gap_2()
                    .border_1()
                    .border_color(theme.border)
                    .rounded_md()
                    .p_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(Label::new("PLATFORM EVENTS").text_xs().font_semibold().text_color(theme.muted_foreground))
                            .child(
                                Button::new("pe-discover")
                                    .xsmall()
                                    .label("Discover")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let ws = this.workspace_root.clone();
                                        let org = this.selected_org.clone();
                                        cx.spawn(async move |this, cx| {
                                            let evs = cx
                                                .background_executor()
                                                .spawn(async move { discover_platform_events_full(&ws, &org) })
                                                .await;
                                            let _ = this.update(cx, |this, cx| {
                                                if this.pe_selected.is_empty() {
                                                    if let Some(first) = evs.first() {
                                                        this.pe_selected = first.name.clone();
                                                    }
                                                }
                                                this.pe_events = evs;
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    })),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .gap_1()
                            .when(events.is_empty(), |box_| {
                                box_.p_2().child(
                                    Label::new("No __e Platform Events found in workspace. Click Discover with an active org.")
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                )
                            })
                            .children(events.into_iter().enumerate().map(|(ix, ev)| {
                                let name = ev.name.clone();
                                let is_sel = name == selected;
                                Button::new(SharedString::from(format!("pe-ev-{ix}")))
                                    .when(is_sel, |b| b.primary())
                                    .when(!is_sel, |b| b.ghost())
                                    .xsmall()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pe_selected = name.clone();
                                        cx.notify();
                                    }))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .justify_between()
                                            .items_center()
                                            .child(Label::new(ev.name).text_xs())
                                            .child(Label::new(ev.channel).text_xs().text_color(teal())),
                                    )
                            })),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                Label::new(if selected.is_empty() {
                                    "No event selected".to_string()
                                } else {
                                    format!("Event: {selected} (/event/{selected})")
                                })
                                .font_semibold(),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("pe-describe")
                                            .small()
                                            .label("Describe")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                let org = this.selected_org.clone();
                                                let ev_name = this.pe_selected.clone();
                                                if org.is_empty() || ev_name.is_empty() {
                                                    return;
                                                }
                                                let win_handle = window.window_handle();
                                                cx.spawn(async move |this, cx| {
                                                    let res = cx
                                                        .background_executor()
                                                        .spawn(async move {
                                                            describe_platform_event_full(&org, &ev_name)
                                                        })
                                                        .await;
                                                    let _ = cx.update_window(win_handle, |_, window, cx| {
                                                        let _ = this.update(cx, |this, cx| {
                                                            match res {
                                                                Ok((flds, json_tpl, _apex_tpl)) => {
                                                                    this.pe_fields = flds;
                                                                    this.pe_payload_editor.update(cx, |ed, cx| {
                                                                        ed.set_value(json_tpl, window, cx);
                                                                    });
                                                                }
                                                                Err(err) => {
                                                                    this.pe_output = format!("Describe error: {err}");
                                                                }
                                                            }
                                                            cx.notify();
                                                        });
                                                    });
                                                })
                                                .detach();
                                            })),
                                    )
                                    .child(
                                        Button::new("pe-publish")
                                            .primary()
                                            .small()
                                            .label("Publish Event")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let org = this.selected_org.clone();
                                                let ev_name = this.pe_selected.clone();
                                                let payload = this.pe_payload_editor.read(cx).value().to_string();
                                                if org.is_empty() || ev_name.is_empty() {
                                                    this.pe_output = "Select an org and event first.".to_string();
                                                    cx.notify();
                                                    return;
                                                }
                                                cx.spawn(async move |this, cx| {
                                                    let res = cx
                                                        .background_executor()
                                                        .spawn(async move {
                                                            publish_platform_event(&org, &ev_name, &payload)
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |this, cx| {
                                                        this.pe_output = match res {
                                                            Ok(ok) => ok,
                                                            Err(err) => format!("Publish error: {err}"),
                                                        };
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                            })),
                                    ),
                            ),
                    )
                    .when(!fields.is_empty(), |box_| {
                        box_.child(
                            h_flex()
                                .flex_wrap()
                                .gap_2()
                                .children(fields.into_iter().map(|f| {
                                    Label::new(format!(
                                        "{}: {}{}",
                                        f.name,
                                        f.field_type,
                                        if f.required { "*" } else { "" }
                                    ))
                                    .text_xs()
                                    .text_color(teal())
                                })),
                        )
                    })
                    .child(
                        div()
                            .h(px(160.0))
                            .border_1()
                            .border_color(theme.border)
                            .rounded_md()
                            .child(Editor::new(&self.pe_payload_editor).size_full()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .border_1()
                            .border_color(theme.border)
                            .rounded_md()
                            .p_3()
                            .child(Label::new(out_txt).text_xs()),
                    ),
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
                    .child(div().flex_1().min_w(px(120.0)).max_w(px(220.0)).child(Input::new(&self.base_ref_input)))
                    .child(Label::new("..").text_xs().text_color(theme.muted_foreground))
                    .child(div().flex_1().min_w(px(120.0)).max_w(px(220.0)).child(Input::new(&self.target_ref_input)))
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

fn build_rest_endpoints_for_sobject(sobject: &str) -> Vec<ApiEndpointItem> {
    let sobj = if sobject.trim().is_empty() {
        "Account"
    } else {
        sobject.trim()
    };
    let mut eps: Vec<ApiEndpointItem> = build_standard_endpoints("v61.0", sobj, &[], &[])
        .into_iter()
        .flat_map(|(_, items)| items)
        .collect();

    // Add SObject-parameterized Tooling API endpoints alongside the generic Tooling ones.
    let tooling_extras = [
        (
            "t-sobj-1",
            "GET",
            format!("/services/data/v61.0/tooling/sobjects/{sobj}/describe"),
            format!("Tooling Describe {sobj}"),
            format!("Describe Tooling metadata for {sobj}"),
        ),
        (
            "t-sobj-2",
            "GET",
            format!("/services/data/v61.0/tooling/sobjects/{sobj}"),
            format!("Tooling Metadata {sobj}"),
            format!("Get Tooling recent items & URLs for {sobj}"),
        ),
        (
            "t-sobj-3",
            "GET",
            format!("/services/data/v61.0/tooling/query/?q=SELECT+Id,Name+FROM+{sobj}+LIMIT+20"),
            format!("Tooling Query {sobj}"),
            format!("Execute Tooling SOQL query on {sobj}"),
        ),
        (
            "t-sobj-4",
            "GET",
            "/services/data/v61.0/tooling/sobjects/ApexLog".to_string(),
            "Tooling ApexLog List".to_string(),
            "List recent Apex debug logs via Tooling API".to_string(),
        ),
        (
            "t-sobj-5",
            "POST",
            "/services/data/v61.0/tooling/runTestsAsynchronous/".to_string(),
            "Run Tests Async (Tooling)".to_string(),
            "Run Apex unit tests asynchronously via Tooling API".to_string(),
        ),
        (
            "t-sobj-6",
            "GET",
            "/services/data/v61.0/tooling/completions?type=apex".to_string(),
            "Apex Completions (Tooling)".to_string(),
            "Fetch Apex symbol completions from Tooling API".to_string(),
        ),
    ];

    for (id, method, path, name, description) in tooling_extras {
        eps.push(ApiEndpointItem {
            id: id.to_string(),
            is_custom: false,
            category: "tooling".to_string(),
            name,
            method: method.to_string(),
            path,
            description,
            sobject_name: Some(sobj.to_string()),
            class_name: None,
            file_path: None,
            line_number: None,
        });
    }

    eps
}

fn apply_tooling_prefix(raw_path: &str, use_tooling: bool) -> String {
    let trimmed = raw_path.trim();
    if !use_tooling || trimmed.is_empty() {
        return trimmed.to_string();
    }
    if trimmed.contains("/tooling/") || trimmed.starts_with("tooling/") {
        return trimmed.to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("/services/data/")
        && let Some((ver, tail)) = rest.split_once('/')
    {
        return format!("/services/data/{ver}/tooling/{}", tail.trim_start_matches('/'));
    }
    format!("tooling/{}", trimmed.trim_start_matches('/'))
}
