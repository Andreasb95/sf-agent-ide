use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Editor, EditorState, Input, InputState},
    label::Label,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::cli::{
    JiraCliStatus, JiraStory, build_ai_spec_prompt, build_spec_markdown, detect_jira_cli,
    fetch_jira_stories_with_workspace, fetch_jira_story_detail_with_workspace, sample_jira_stories,
};
use crate::agent::client::{ChatMessage, LlmClient, LlmConfig};
use crate::gpui_app::theme::{cobalt, danger_col, success_col, teal, warning_col};
use crate::workspace::WorkspaceFile;

pub struct JiraStoriesPanel {
    pub workspace_root: PathBuf,
    pub llm_config: LlmConfig,
    pub factory_bridge_enabled: bool,
    pub cli_status: JiraCliStatus,
    pub project_input: Entity<InputState>,
    pub jql_input: Entity<InputState>,
    pub search_input: Entity<InputState>,
    pub spec_editor: Entity<EditorState>,
    pub stories: Vec<JiraStory>,
    pub selected_key: Option<String>,
    pub loading: bool,
    pub ai_generating: bool,
    pub status_msg: String,
    pub error_msg: Option<String>,
    on_open_spec_file: Rc<dyn Fn(WorkspaceFile, &mut Window, &mut App)>,
    on_start_spec_run: Rc<dyn Fn(String, &mut App)>,
    on_save_prefs: Rc<dyn Fn(Option<String>, Option<String>, &mut App)>,
    focus_handle: FocusHandle,
}

impl JiraStoriesPanel {
    pub fn new(
        workspace_root: PathBuf,
        llm_config: LlmConfig,
        factory_bridge_enabled: bool,
        saved_project: Option<String>,
        saved_jql: Option<String>,
        on_open_spec_file: impl Fn(WorkspaceFile, &mut Window, &mut App) + 'static,
        on_start_spec_run: impl Fn(String, &mut App) + 'static,
        on_save_prefs: impl Fn(Option<String>, Option<String>, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let project_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Project (e.g. SF)");
            if let Some(p) = saved_project.as_deref().filter(|s| !s.is_empty()) {
                st = st.default_value(p);
            }
            st
        });
        let jql_input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("Optional JQL filter...");
            if let Some(q) = saved_jql.as_deref().filter(|s| !s.is_empty()) {
                st = st.default_value(q);
            }
            st
        });
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter loaded stories..."));
        let spec_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("markdown")
                .line_number(true)
                .default_value("# Select a Jira User Story to draft or edit its Spec\n")
        });

        let mut panel = Self {
            workspace_root,
            llm_config,
            factory_bridge_enabled,
            cli_status: JiraCliStatus {
                installed: false,
                binary_path: None,
                version: None,
                detail: "Checking jira CLI...".to_string(),
            },
            project_input,
            jql_input,
            search_input,
            spec_editor,
            stories: Vec::new(),
            selected_key: None,
            loading: false,
            ai_generating: false,
            status_msg: "Ready — click 'Fetch Stories' or 'Load Demo Stories'".to_string(),
            error_msg: None,
            on_open_spec_file: Rc::new(on_open_spec_file),
            on_start_spec_run: Rc::new(on_start_spec_run),
            on_save_prefs: Rc::new(on_save_prefs),
            focus_handle: cx.focus_handle(),
        };
        panel.refresh_cli_status(window, cx);
        panel
    }

    pub fn refresh_cli_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded::<JiraCliStatus>();
        std::thread::spawn(move || {
            let _ = tx.send_blocking(detect_jira_cli());
        });
        cx.spawn_in(window, async move |weak_this, window| {
            if let Ok(status) = rx.recv().await {
                let _ = weak_this.update_in(window, |this, _, cx| {
                    this.cli_status = status;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn fetch_stories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        let project = self.project_input.read(cx).value().trim().to_string();
        let jql = self.jql_input.read(cx).value().trim().to_string();
        (self.on_save_prefs)(
            if project.is_empty() {
                None
            } else {
                Some(project.clone())
            },
            if jql.is_empty() {
                None
            } else {
                Some(jql.clone())
            },
            cx,
        );

        self.loading = true;
        self.error_msg = None;
        self.status_msg = "Fetching Jira User Stories via jira CLI...".to_string();
        cx.notify();

        let (tx, rx) = async_channel::unbounded::<Result<Vec<JiraStory>, String>>();
        let ws_root = self.workspace_root.clone();
        std::thread::spawn(move || {
            let res = fetch_jira_stories_with_workspace(
                Some(&ws_root),
                if project.is_empty() {
                    None
                } else {
                    Some(project.as_str())
                },
                if jql.is_empty() {
                    None
                } else {
                    Some(jql.as_str())
                },
            );
            let _ = tx.send_blocking(res);
        });

        cx.spawn_in(window, async move |weak_this, window| {
            if let Ok(res) = rx.recv().await {
                let _ = weak_this.update_in(window, |this, window, cx| {
                    this.loading = false;
                    match res {
                        Ok(stories) => {
                            let count = stories.len();
                            this.stories = stories;
                            this.status_msg = format!("Loaded {count} Jira User Stories");
                            if let Some(first) = this.stories.first().cloned() {
                                this.select_story(first, false, window, cx);
                            }
                        }
                        Err(err) => {
                            this.error_msg = Some(err.clone());
                            this.status_msg = "Jira fetch failed".to_string();
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn load_demo_stories(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error_msg = None;
        self.stories = sample_jira_stories();
        self.status_msg = format!("Loaded {} sample User Stories", self.stories.len());
        if let Some(first) = self.stories.first().cloned() {
            self.select_story(first, false, window, cx);
        }
        cx.notify();
    }

    fn selected_story(&self) -> Option<&JiraStory> {
        let key = self.selected_key.as_deref()?;
        self.stories.iter().find(|s| s.key == key)
    }

    fn select_story(
        &mut self,
        story: JiraStory,
        fetch_detail: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = story.key.clone();
        self.selected_key = Some(key.clone());
        let md = build_spec_markdown(&story);
        self.spec_editor.update(cx, |ed, cx| {
            ed.set_value(md, window, cx);
        });

        if fetch_detail && self.cli_status.installed && story.description.trim().is_empty() {
            let (tx, rx) = async_channel::unbounded::<Result<JiraStory, String>>();
            let key_bg = key.clone();
            let ws_root = self.workspace_root.clone();
            std::thread::spawn(move || {
                let _ = tx.send_blocking(fetch_jira_story_detail_with_workspace(
                    Some(&ws_root),
                    &key_bg,
                ));
            });
            cx.spawn_in(window, async move |weak_this, window| {
                if let Ok(Ok(detailed)) = rx.recv().await {
                    let _ = weak_this.update_in(window, |this, window, cx| {
                        if let Some(slot) = this.stories.iter_mut().find(|s| s.key == detailed.key) {
                            if !detailed.description.is_empty() {
                                slot.description = detailed.description.clone();
                            }
                            if detailed.acceptance_criteria.is_some() {
                                slot.acceptance_criteria = detailed.acceptance_criteria.clone();
                            }
                            if this.selected_key.as_deref() == Some(&detailed.key) {
                                let md = build_spec_markdown(slot);
                                this.spec_editor.update(cx, |ed, cx| {
                                    ed.set_value(md, window, cx);
                                });
                            }
                        }
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        cx.notify();
    }

    fn draft_spec_with_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai_generating {
            return;
        }
        let Some(story) = self.selected_story().cloned() else {
            return;
        };
        self.ai_generating = true;
        self.error_msg = None;
        self.status_msg = format!("Drafting spec for {} with AI...", story.key);
        cx.notify();

        let cfg = self.llm_config.clone();
        let prompt = build_ai_spec_prompt(&story);
        let (tx, rx) = async_channel::unbounded::<Result<String, String>>();
        std::thread::spawn(move || {
            let sys = ChatMessage::system(
                "You are a senior Salesforce & software architect. Write clear, structured SDD Markdown specs.",
            );
            let usr = ChatMessage::user(prompt);
            let res = LlmClient::complete(&cfg, &[sys, usr], &[]).map(|r| r.text);
            let _ = tx.send_blocking(res);
        });

        cx.spawn_in(window, async move |weak_this, window| {
            if let Ok(res) = rx.recv().await {
                let _ = weak_this.update_in(window, |this, window, cx| {
                    this.ai_generating = false;
                    match res {
                        Ok(spec_md) => {
                            this.spec_editor.update(cx, |ed, cx| {
                                ed.set_value(spec_md, window, cx);
                            });
                            this.status_msg = format!("AI drafted spec for {}", story.key);
                        }
                        Err(err) => {
                            this.error_msg = Some(format!("AI spec draft failed: {err}"));
                            this.status_msg = "AI spec draft failed".to_string();
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn save_spec_and_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.selected_story().cloned() else {
            return;
        };
        let content = self.spec_editor.read(cx).value().to_string();
        let specs_dir = self.workspace_root.join("specs");
        if let Err(err) = std::fs::create_dir_all(&specs_dir) {
            self.error_msg = Some(format!("Could not create specs directory: {err}"));
            cx.notify();
            return;
        }
        let safe_key: String = story
            .key
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let file_name = format!("{safe_key}.md");
        let abs_path = specs_dir.join(&file_name);
        if let Err(err) = std::fs::write(&abs_path, &content) {
            self.error_msg = Some(format!("Failed to write {}: {err}", abs_path.display()));
            cx.notify();
            return;
        }

        self.status_msg = format!("Saved spec to specs/{file_name}");
        let wf = WorkspaceFile {
            name: file_name.clone(),
            rel_path: format!("specs/{file_name}"),
            abs_path,
            kind: crate::workspace::SfFileKind::Markdown,
        };
        (self.on_open_spec_file)(wf, window, cx);
        cx.notify();
    }

    fn send_to_spec_run(&mut self, cx: &mut Context<Self>) {
        let Some(story) = self.selected_story() else {
            return;
        };
        let spec_text = self.spec_editor.read(cx).value().to_string();
        let req = format!("{}: {}\n\n{}", story.key, story.summary, spec_text);
        self.status_msg = format!("Sent {} to Software Factory Spec Run", story.key);
        (self.on_start_spec_run)(req, cx);
        cx.notify();
    }
}

impl EventEmitter<PanelEvent> for JiraStoriesPanel {}

impl Focusable for JiraStoriesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for JiraStoriesPanel {
    fn panel_name(&self) -> &'static str {
        "JiraStoriesPanel"
    }
}

impl Panel for JiraStoriesPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Jira Stories"
    }
}

impl Render for JiraStoriesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let filter = self.search_input.read(cx).value().trim().to_lowercase();
        let visible_stories: Vec<JiraStory> = self
            .stories
            .iter()
            .filter(|s| {
                filter.is_empty()
                    || s.key.to_lowercase().contains(&filter)
                    || s.summary.to_lowercase().contains(&filter)
                    || s.status.to_lowercase().contains(&filter)
            })
            .cloned()
            .collect();
        let selected = self.selected_story().cloned();

        v_flex()
            .size_full()
            .bg(theme.background)
            .p_3()
            .gap_3()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(gpui_kit::assets::IconName::Ticket).text_color(cobalt()))
                            .child(Label::new("Jira User Stories").text_base().font_semibold())
                            .child(
                                Label::new(if self.cli_status.installed {
                                    self.cli_status
                                        .version
                                        .clone()
                                        .unwrap_or_else(|| "CLI Ready".to_string())
                                } else {
                                    "jira CLI not detected".to_string()
                                })
                                .text_xs()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(theme.secondary)
                                .text_color(if self.cli_status.installed {
                                    success_col()
                                } else {
                                    warning_col()
                                }),
                            ),
                    )
                    .child(
                        Label::new(self.status_msg.clone())
                            .text_xs()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(140.0)).child(Input::new(&self.project_input)))
                    .child(div().flex_1().child(Input::new(&self.jql_input)))
                    .child(div().w(px(180.0)).child(Input::new(&self.search_input)))
                    .child(
                        Button::new("jira-fetch-btn")
                            .small()
                            .primary()
                            .label(if self.loading {
                                "Fetching..."
                            } else {
                                "Fetch Stories"
                            })
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.fetch_stories(window, cx);
                            })),
                    )
                    .child(
                        Button::new("jira-demo-btn")
                            .small()
                            .label("Load Demo Stories")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.load_demo_stories(window, cx);
                            })),
                    ),
            )
            .when_some(self.error_msg.clone(), |this, err| {
                this.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(theme.secondary)
                        .border_1()
                        .border_color(danger_col().opacity(0.6))
                        .child(Label::new(err).text_xs().text_color(danger_col())),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        v_flex()
                            .w(px(280.0))
                            .h_full()
                            .min_h_0()
                            .rounded_lg()
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .p_2()
                            .gap_2()
                            .child(
                                Label::new(format!("Stories ({})", visible_stories.len()))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div().flex_1().min_h_0().overflow_y_scrollbar().child(
                                    v_flex().gap_2().when(visible_stories.is_empty(), |el| {
                                        el.child(
                                            Label::new(
                                                "No stories loaded yet. Click 'Fetch Stories' (requires jira CLI) or 'Load Demo Stories'.",
                                            )
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .p_2(),
                                        )
                                    }).children(visible_stories.into_iter().map(|story| {
                                        let is_selected = self.selected_key.as_deref() == Some(&story.key);
                                        let story_click = story.clone();
                                        let key_id = story.key.clone();
                                        v_flex()
                                            .id(SharedString::from(format!("jira-story-{key_id}")))
                                            .w_full()
                                            .p_2p5()
                                            .gap_1()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .bg(if is_selected {
                                                cobalt().opacity(0.16)
                                            } else {
                                                theme.background
                                            })
                                            .border_1()
                                            .border_color(if is_selected {
                                                cobalt()
                                            } else {
                                                theme.border
                                            })
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.select_story(story_click.clone(), true, window, cx);
                                            }))
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        Label::new(story.key.clone())
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(cobalt()),
                                                    )
                                                    .child(
                                                        Label::new(story.status.clone())
                                                            .text_xs()
                                                            .text_color(teal()),
                                                    ),
                                            )
                                            .child(
                                                Label::new(story.summary.clone())
                                                    .text_xs()
                                                    .font_semibold(),
                                            )
                                            .child(
                                                Label::new(format!(
                                                    "{} · {}",
                                                    story.priority, story.assignee
                                                ))
                                                .text_xs()
                                                .text_color(theme.muted_foreground),
                                            )
                                    })),
                                ),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .min_h_0()
                            .rounded_lg()
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .p_3()
                            .gap_2()
                            .when_some(selected.clone(), |el, st| {
                                el.child(
                                    v_flex()
                                        .w_full()
                                        .gap_2()
                                        .child(
                                            v_flex()
                                                .gap_0p5()
                                                .child(
                                                    Label::new(format!("{} — {}", st.key, st.summary))
                                                        .text_sm()
                                                        .font_semibold(),
                                                )
                                                .child(
                                                    Label::new(format!(
                                                        "{} · {} · Priority: {} · Assignee: {}",
                                                        st.issue_type, st.status, st.priority, st.assignee
                                                    ))
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .flex_wrap()
                                                .gap_2()
                                                .child(
                                                    Button::new("jira-draft-ai-spec")
                                                        .small()
                                                        .label(if self.ai_generating {
                                                            "Drafting..."
                                                        } else {
                                                            "Draft Spec with AI"
                                                        })
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.draft_spec_with_ai(window, cx);
                                                        })),
                                                )
                                                .child(
                                                    Button::new("jira-save-open-spec")
                                                        .small()
                                                        .primary()
                                                        .label("Save Spec (.md) & Open")
                                                        .on_click(cx.listener(|this, _, window, cx| {
                                                            this.save_spec_and_open(window, cx);
                                                        })),
                                                )
                                                .when(self.factory_bridge_enabled, |el| {
                                                    el.child(
                                                        Button::new("jira-start-spec-run")
                                                            .small()
                                                            .label("Start Spec Run")
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.send_to_spec_run(cx);
                                                            })),
                                                    )
                                                }),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .rounded_md()
                                    .overflow_hidden()
                                    .border_1()
                                    .border_color(theme.border)
                                    .child(Editor::new(&self.spec_editor).h_full()),
                            ),
                    ),
            )
    }
}
