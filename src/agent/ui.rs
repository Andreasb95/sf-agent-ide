use crate::agent::client::{AiProvider, LlmConfig};
use crate::agent::context::{
    ContextBudget, extract_active_mention_query, has_context_mention, suggest_mentions_with_schema,
    toggle_context_mention,
};
use crate::agent::session::{AgentMode, AgentSession, SessionStore};
use crate::sf_schema_cache::OrgSchemaCache;
use crate::editor::CodeSymbol;
use crate::harness_bridge::{HarnessSpecSummary, RoutingConfigSummary};
use crate::theme::CobaltForgePalette;
use crate::workspace::WorkspaceFile;
use eframe::egui::{self, CornerRadius, Margin, RichText, Stroke};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

#[derive(Default)]
pub struct AiPanelActions {
    pub dispatch: bool,
    pub stop_agent: bool,
    pub toggle_pause: bool,
    pub new_thread: bool,
    pub switch_thread_idx: Option<usize>,
    pub rename_thread: Option<String>,
    pub clear_thread: bool,
    pub delete_thread: bool,
    pub rollback_checkpoint: bool,
    pub tool_approval: Option<(String, bool)>,
    pub accept_patch_idx: Option<usize>,
    pub reject_patch_idx: Option<usize>,
    pub accept_all_patches: bool,
    pub reject_all_patches: bool,
    pub open_diff_review: bool,
    pub selected_profile_changed: Option<String>,
    pub send_last_ask_to_agent: bool,
    pub copy_text: Option<String>,
    pub insert_code_to_editor: Option<String>,
    pub regenerate_last: bool,
    pub edit_and_resend_idx: Option<usize>,
    pub provider_changed: Option<AiProvider>,
    pub model_changed: bool,
    pub require_approval_changed: bool,
    pub refresh_harness_specs: bool,
    pub focus_harness_gate: bool,
    pub open_file_rel: Option<String>,
    pub queue_prompt: Option<String>,
    pub remove_queued_idx: Option<usize>,
    pub edit_queued_idx: Option<usize>,
    pub promote_queued_idx: Option<usize>,
    pub clear_queued: bool,
    pub run_next_queued: bool,
    pub run_soql_code: Option<String>,
    pub run_anon_apex_code: Option<String>,
    pub run_terminal_cmd: Option<String>,
    pub fork_at_idx: Option<usize>,
    pub compact_thread: bool,
}

pub struct AiPanelViewState<'a> {
    pub p: CobaltForgePalette,
    pub divider: egui::Color32,
    pub store: &'a mut SessionStore,
    pub prompt: &'a mut String,
    pub attach_active_file: &'a mut bool,
    pub attach_diagnostics: &'a mut bool,
    pub attach_git_diff: &'a mut bool,
    pub attach_org: &'a mut bool,
    pub pinned_sobjects: &'a mut Vec<String>,
    pub schema_cache: &'a OrgSchemaCache,
    pub diags_count: usize,
    pub git_changes_count: usize,
    pub selected_org: &'a str,
    pub budget: &'a ContextBudget,
    pub busy: bool,
    pub paused: bool,
    pub routing_config: Option<&'a RoutingConfigSummary>,
    pub selected_profile: &'a mut String,
    pub files: &'a [WorkspaceFile],
    pub active_symbols: &'a [CodeSymbol],
    pub ai_config: &'a mut LlmConfig,
    pub ai_require_approval: &'a mut bool,
    pub selected_flow: &'a mut String,
    pub harness_role: &'a mut String,
    pub harness_resume_spec: &'a mut String,
    pub harness_skip_tests: &'a mut bool,
    pub harness_specs: &'a [HarnessSpecSummary],
    pub pending_harness_gate_title: Option<&'a str>,
    pub renaming_thread: &'a mut bool,
    pub rename_draft: &'a mut String,
    pub file_picker_open: &'a mut bool,
    pub file_picker_query: &'a mut String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ChatRoleFilter {
    #[default]
    All,
    User,
    Agent,
    Code,
}

impl ChatRoleFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::User => "User",
            Self::Agent => "Agent",
            Self::Code => "Code",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ChatSearchEval {
    key: u64,
    matched_msgs: usize,
    total_hits: usize,
    per_message_hits: Arc<[Option<usize>]>,
}

#[derive(Clone, Default)]
struct ChatSearchState {
    open: bool,
    query: String,
    role_filter: ChatRoleFilter,
    focus_requested: bool,
    cached_eval: Option<Arc<ChatSearchEval>>,
}

impl ChatSearchState {
    fn is_filter_active(&self) -> bool {
        self.open && (!self.query.trim().is_empty() || self.role_filter != ChatRoleFilter::All)
    }

    fn reset_filter(&mut self) {
        self.query.clear();
        self.role_filter = ChatRoleFilter::All;
        self.cached_eval = None;
    }

    fn evaluate_messages(&mut self, messages: &[(String, String)]) -> Arc<ChatSearchEval> {
        let key = chat_search_cache_key(messages, &self.query, self.role_filter);
        if let Some(cached) = &self.cached_eval
            && cached.key == key
            && cached.per_message_hits.len() == messages.len()
        {
            return cached.clone();
        }
        let eval = Arc::new(build_chat_search_eval(
            key,
            messages,
            &self.query,
            self.role_filter,
        ));
        self.cached_eval = Some(eval.clone());
        eval
    }
}

pub fn render_ai_panel(ui: &mut egui::Ui, state: AiPanelViewState<'_>) -> AiPanelActions {
    let mut actions = AiPanelActions::default();
    let p = state.p;
    let divider = state.divider;
    let search_id = ui.id().with("agent_chat_search_state");
    let mut search_state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<ChatSearchState>(search_id).unwrap_or_default());
    let history_id = ui.id().with("agent_prompt_history_state");
    let mut history_state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<PromptHistoryState>(history_id).unwrap_or_default());

    if ui.rect_contains_pointer(ui.max_rect())
        && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F))
    {
        search_state.open = true;
        search_state.focus_requested = true;
    }

    // 1. Header: Title + Segmented Mode Switch + Thread Bar
    egui::Frame::new()
        .fill(p.surface_low)
        .inner_margin(Margin::symmetric(12, 8))
        .stroke(Stroke::NONE)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Sparkles, 14.0, p.secondary);
                ui.label(RichText::new("AGENT CHAT").color(p.on_surface).strong().size(11.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let session = state.store.active_mut();
                    crate::ui_widgets::render_segmented_control(
                        ui,
                        &mut session.mode,
                        &[
                            (AgentMode::Ask, "Ask"),
                            (AgentMode::Agent, "Agent"),
                            (AgentMode::Harness, "Harness"),
                        ],
                        p,
                    );
                    if crate::ui::components::icon_text_button(
                        ui,
                        crate::ui::icons::UiIcon::Search,
                        "Find",
                        search_state.open,
                        p,
                    )
                    .on_hover_text("Search & filter messages in current thread (Ctrl+F)")
                    .clicked()
                    {
                        search_state.open = !search_state.open;
                        if search_state.open {
                            search_state.focus_requested = true;
                        } else {
                            search_state.reset_filter();
                        }
                    }
                });
            });
            ui.add_space(4.0);

            // Thread controls (compact tonal row)
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if *state.renaming_thread {
                    let resp = ui.add(
                        egui::TextEdit::singleline(state.rename_draft)
                            .desired_width(130.0)
                            .hint_text("Thread title..."),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        actions.rename_thread = Some(state.rename_draft.clone());
                        *state.renaming_thread = false;
                    }
                    if ui.small_button("Save").clicked() {
                        actions.rename_thread = Some(state.rename_draft.clone());
                        *state.renaming_thread = false;
                    }
                    if ui.small_button("Cancel").clicked() {
                        *state.renaming_thread = false;
                    }
                } else {
                    let active_title = state.store.active().title.clone();
                    let current_idx = state.store.active_idx;
                    egui::ComboBox::from_id_salt("ai_thread_selector")
                        .selected_text(RichText::new(&active_title).color(p.on_surface).size(10.8))
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for (idx, sess) in state.store.sessions.iter().enumerate() {
                                if ui.selectable_label(idx == current_idx, &sess.title).clicked() {
                                    actions.switch_thread_idx = Some(idx);
                                }
                            }
                        });
                    if crate::ui::components::icon_text_button(
                        ui,
                        crate::ui::icons::UiIcon::Plus,
                        "New",
                        false,
                        p,
                    )
                    .on_hover_text("New thread")
                    .clicked()
                    {
                        actions.new_thread = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if state.store.sessions.len() > 1
                            && ui.add(egui::Button::new(RichText::new("Del").color(p.on_surface_variant).size(10.5)).frame(false))
                                .on_hover_text("Delete current thread")
                                .clicked()
                        {
                            actions.delete_thread = true;
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("Clear").color(p.on_surface_variant).size(10.5)).frame(false))
                            .on_hover_text("Clear messages in thread")
                            .clicked()
                        {
                            actions.clear_thread = true;
                        }
                        if ui
                            .add(egui::Button::new(RichText::new("Rename").color(p.on_surface_variant).size(10.5)).frame(false))
                            .on_hover_text("Rename current thread")
                            .clicked()
                        {
                            *state.rename_draft = active_title;
                            *state.renaming_thread = true;
                        }
                        if !state.store.active().checkpoints.is_empty()
                            && ui
                                .small_button("↺ Rollback")
                                .on_hover_text("Revert last applied agent checkpoint")
                                .clicked()
                        {
                            actions.rollback_checkpoint = true;
                        }
                    });
                }
            });

            // Integrated Bille's Agent Harness Launch Bar
            if state.store.active().mode == AgentMode::Harness {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(p.surface_low)
                    .stroke(Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.35)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("BILLE'S AGENT HARNESS").color(p.secondary).strong().size(10.0));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if !state.busy
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("▶ Start Harness")
                                                    .color(p.on_secondary_container)
                                                    .strong()
                                                    .size(10.0),
                                            )
                                            .fill(p.secondary_container)
                                            .corner_radius(CornerRadius::same(4)),
                                        )
                                        .on_hover_text("Launch Bille's Agent Harness directly with current prompt/spec")
                                        .clicked()
                                {
                                    actions.dispatch = true;
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt("harness_flow_combo")
                                .selected_text(format!("Flow: {}", state.selected_flow))
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for flow in ["SDD", "System Design", "Build on the Go"] {
                                        ui.selectable_value(state.selected_flow, flow.to_string(), flow);
                                    }
                                });

                            egui::ComboBox::from_id_salt("harness_role_combo")
                                .selected_text(format!("Role: {}", state.harness_role))
                                .width(105.0)
                                .show_ui(ui, |ui| {
                                    for role in ["auto", "planner", "architect", "developer", "tester", "reviewer"] {
                                        ui.selectable_value(state.harness_role, role.to_string(), role);
                                    }
                                });

                            ui.checkbox(state.harness_skip_tests, "Skip Tests");
                        });
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            let resume_lbl = if state.harness_resume_spec.is_empty() {
                                "Resume Spec: None (New Run)".to_string()
                            } else {
                                format!("Resume: {}", state.harness_resume_spec)
                            };
                            egui::ComboBox::from_id_salt("harness_resume_spec")
                                .selected_text(RichText::new(resume_lbl).size(9.8))
                                .width(205.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        state.harness_resume_spec,
                                        String::new(),
                                        "None (New Run)",
                                    );
                                    for spec in state.harness_specs {
                                        ui.selectable_value(
                                            state.harness_resume_spec,
                                            spec.id.clone(),
                                            format!("{} [{}] — {}", spec.id, spec.status, spec.title),
                                        );
                                    }
                                });
                            if ui
                                .small_button("↻")
                                .on_hover_text("Refresh saved specs from Bille's Agent Harness")
                                .clicked()
                            {
                                actions.refresh_harness_specs = true;
                            }
                        });
                    });
            }

            // Pending Harness Gate inline banner
            if let Some(gate_title) = state.pending_harness_gate_title {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(p.surface_high)
                    .stroke(Stroke::new(1.0_f32, p.warning))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("⚠ Gate Waiting: {gate_title}"))
                                    .color(p.warning)
                                    .strong()
                                    .size(10.0),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Open Gate").clicked() {
                                    actions.focus_harness_gate = true;
                                }
                            });
                        });
                    });
            }

            if search_state.open {
                ui.add_space(4.0);
                render_chat_search_bar(ui, p, divider, &state.store.active().messages, &mut search_state);
            }
        });

    // 2. Bottom Docked Composer (flush tonal layer with 1px top hairline)
    egui::TopBottomPanel::bottom("agent_composer_dock")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(p.surface_low)
                .inner_margin(Margin::symmetric(12, 8))
                .stroke(Stroke::NONE),
        )
        .show_inside(ui, |ui| {
            let comp_r = ui.max_rect().expand2(egui::vec2(12.0, 8.0));
            ui.painter().line_segment(
                [egui::pos2(comp_r.left(), comp_r.top()), egui::pos2(comp_r.right(), comp_r.top())],
                Stroke::new(1.0_f32, divider),
            );
            let composer_id = ui.make_persistent_id("ai_floating_composer_focused");
            let popup_sel_id = ui.make_persistent_id("ai_composer_popup_selected");
            let popup_dismiss_id = ui.make_persistent_id("ai_composer_popup_dismissed");
            let was_focused = ui.ctx().data(|d| d.get_temp::<bool>(composer_id).unwrap_or(false));
            let mut selected_idx = ui.ctx().data(|d| d.get_temp::<usize>(popup_sel_id).unwrap_or(0));
            let mut dismissed_prompt = ui
                .ctx()
                .data(|d| d.get_temp::<Option<String>>(popup_dismiss_id).unwrap_or(None));

            let slash_candidates = match_slash_commands(state.prompt);
            let mention_match = if slash_candidates.is_empty() {
                extract_active_mention_query(state.prompt).and_then(|(at_byte, query)| {
                    let cands: Vec<_> = suggest_mentions_with_schema(
                        &query,
                        state.files,
                        state.active_symbols,
                        Some(state.schema_cache),
                    )
                        .into_iter()
                        .take(6)
                        .collect();
                    if cands.is_empty() {
                        None
                    } else {
                        Some((at_byte, cands))
                    }
                })
            } else {
                None
            };

            let is_dismissed = dismissed_prompt.as_deref() == Some(state.prompt.as_str());
            if !is_dismissed && dismissed_prompt.is_some() {
                dismissed_prompt = None;
            }

            let popup_len = if is_dismissed {
                0
            } else if !slash_candidates.is_empty() {
                slash_candidates.len()
            } else if let Some((_, cands)) = &mention_match {
                cands.len()
            } else {
                0
            };

            let mut popup_active = popup_len > 0;
            selected_idx = clamp_popup_selection(selected_idx, popup_len);
            let mut accepted_via_key = false;

            if was_focused && popup_active {
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
                    selected_idx = step_popup_selection(selected_idx, popup_len, 1);
                }
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
                    selected_idx = step_popup_selection(selected_idx, popup_len, -1);
                }
                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    dismissed_prompt = Some(state.prompt.clone());
                    popup_active = false;
                    selected_idx = 0;
                } else if ui.ctx().input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                }) {
                    if !slash_candidates.is_empty() {
                        let cmd = slash_candidates[selected_idx].0;
                        apply_slash_command(cmd, state.prompt, state.store.active_mut(), &mut actions);
                    } else if let Some((at_byte, cands)) = &mention_match {
                        apply_mention_candidate(state.prompt, *at_byte, &cands[selected_idx].insert_text);
                    }
                    selected_idx = 0;
                    popup_active = false;
                    accepted_via_key = true;
                }
            }

            // Slash command autocomplete popup
            if popup_active && !slash_candidates.is_empty() {
                egui::Frame::new()
                    .fill(p.surface_high)
                    .stroke(Stroke::new(1.0_f32, p.accent_cyan.gamma_multiply(0.45)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.label(RichText::new("SLASH COMMANDS (/)").color(p.accent_cyan).strong().size(9.5));
                        for (idx, (cmd, desc)) in slash_candidates.iter().enumerate() {
                            let is_sel = idx == selected_idx;
                            let row_fill = if is_sel {
                                p.accent_cyan.gamma_multiply(0.16)
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let row_stroke = if is_sel {
                                Stroke::new(1.0_f32, p.accent_cyan.gamma_multiply(0.55))
                            } else {
                                Stroke::NONE
                            };
                            egui::Frame::new()
                                .fill(row_fill)
                                .stroke(row_stroke)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(4, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let label = if is_sel {
                                            format!("▸ {cmd}")
                                        } else {
                                            (*cmd).to_string()
                                        };
                                        let btn = ui.small_button(label);
                                        if btn.hovered() {
                                            selected_idx = idx;
                                        }
                                        if btn.clicked() {
                                            apply_slash_command(cmd, state.prompt, state.store.active_mut(), &mut actions);
                                            selected_idx = 0;
                                        }
                                        ui.label(RichText::new(*desc).color(p.on_surface_variant).size(9.5));
                                    });
                                });
                        }
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("↑↓ navigate · Tab/Enter select · Esc dismiss")
                                .color(p.on_surface_variant)
                                .size(9.0),
                        );
                    });
                ui.add_space(4.0);
            }

            // @-mention autocomplete popup
            if popup_active && let Some((at_byte, candidates)) = &mention_match {
                egui::Frame::new()
                    .fill(p.surface_high)
                    .stroke(Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.45)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.label(RichText::new("MENTION CONTEXT (@)").color(p.secondary).strong().size(9.5));
                        for (idx, cand) in candidates.iter().enumerate() {
                            let is_sel = idx == selected_idx;
                            let row_fill = if is_sel {
                                p.secondary.gamma_multiply(0.16)
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            let row_stroke = if is_sel {
                                Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.55))
                            } else {
                                Stroke::NONE
                            };
                            egui::Frame::new()
                                .fill(row_fill)
                                .stroke(row_stroke)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(4, 2))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let prefix = if is_sel { "▸ " } else { "" };
                                        let btn = ui.small_button(format!("{prefix}{}  {}", cand.insert_text, cand.label));
                                        if btn.hovered() {
                                            selected_idx = idx;
                                        }
                                        if btn.clicked() {
                                            apply_mention_candidate(state.prompt, *at_byte, &cand.insert_text);
                                            selected_idx = 0;
                                        }
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(cand.category).color(p.on_surface_variant).size(9.5));
                                        });
                                    });
                                });
                        }
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("↑↓ navigate · Tab/Enter select · Esc dismiss")
                                .color(p.on_surface_variant)
                                .size(9.0),
                        );
                    });
                ui.add_space(4.0);
            }

            ui.ctx().data_mut(|d| {
                d.insert_temp(popup_sel_id, selected_idx);
                d.insert_temp(popup_dismiss_id, dismissed_prompt);
            });

            // Workspace File Picker popup
            if *state.file_picker_open {
                egui::Frame::new()
                    .fill(p.surface_high)
                    .stroke(Stroke::new(1.0_f32, p.primary.gamma_multiply(0.45)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(state.file_picker_query)
                                    .desired_width(180.0)
                                    .hint_text("Filter workspace files..."),
                            );
                            if ui.small_button("Close").clicked() {
                                *state.file_picker_open = false;
                            }
                        });
                        let q = state.file_picker_query.trim().to_lowercase();
                        let attached = &mut state.store.active_mut().attached_files;
                        let mut shown = 0usize;
                        for f in state.files {
                            if !q.is_empty() && !f.rel_path.to_lowercase().contains(&q) {
                                continue;
                            }
                            if attached.contains(&f.rel_path) {
                                continue;
                            }
                            if ui.small_button(format!("+ {}", f.rel_path)).clicked() {
                                attached.push(f.rel_path.clone());
                                *state.file_picker_open = false;
                                break;
                            }
                            shown += 1;
                            if shown >= 6 {
                                break;
                            }
                        }
                    });
                ui.add_space(4.0);
            }

            // Unified Context Chips + Quick @mention toggles on one compact wrapped strip
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(5.0, 4.0);
                if crate::ui::components::ghost_button(ui, "+ File", p)
                    .on_hover_text("Attach a workspace file")
                    .clicked()
                {
                    *state.file_picker_open = !*state.file_picker_open;
                }
                let org_lbl = if state.selected_org.is_empty() {
                    "Org".to_string()
                } else {
                    state.selected_org.to_string()
                };
                for (flag, label, active_col) in [
                    (state.attach_active_file, "Active File".to_string(), p.primary),
                    (
                        state.attach_diagnostics,
                        if state.diags_count > 0 {
                            format!("Diag ({})", state.diags_count)
                        } else {
                            "Diag".to_string()
                        },
                        p.warning,
                    ),
                    (
                        state.attach_git_diff,
                        if state.git_changes_count > 0 {
                            format!("Git ({})", state.git_changes_count)
                        } else {
                            "Git".to_string()
                        },
                        p.secondary,
                    ),
                    (state.attach_org, org_lbl, p.accent_cyan),
                ] {
                    let chip_txt = if *flag {
                        format!("{label} ×")
                    } else {
                        format!("+ {label}")
                    };
                    let txt_col = if *flag { active_col } else { p.on_surface_variant };
                    let fill_col = if *flag {
                        egui::Color32::from_rgba_unmultiplied(active_col.r(), active_col.g(), active_col.b(), 26)
                    } else {
                        p.surface_high
                    };
                    let resp = egui::Frame::new()
                        .fill(fill_col)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(7, 3))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(chip_txt).color(txt_col).size(9.8).strong())
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.clicked() {
                        *flag = !*flag;
                    }
                }
                for (mention, label, active_col, hint) in [
                    ("@diagnostics", "@diag", p.warning, "Insert or remove @diagnostics in your prompt"),
                    ("@git-diff", "@diff", p.secondary, "Insert or remove @git-diff in your prompt"),
                ] {
                    let active = has_context_mention(state.prompt, mention);
                    let txt_col = if active { active_col } else { p.on_surface_variant };
                    let fill_col = if active {
                        egui::Color32::from_rgba_unmultiplied(active_col.r(), active_col.g(), active_col.b(), 26)
                    } else {
                        p.surface_container
                    };
                    let resp = egui::Frame::new()
                        .fill(fill_col)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(7, 3))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(label).color(txt_col).size(9.5).monospace())
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(hint);
                    if resp.clicked() {
                        toggle_context_mention(state.prompt, mention);
                    }
                }
            });

            // Pinned SObject schema contracts + quick pin selector
            if !state.pinned_sobjects.is_empty() || !state.schema_cache.sobjects.is_empty() {
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Schema:")
                            .color(p.on_surface_variant)
                            .size(9.5),
                    );
                    let mut remove_idx: Option<usize> = None;
                    for (idx, sobj) in state.pinned_sobjects.iter().enumerate() {
                        let field_cnt = state
                            .schema_cache
                            .get_case_insensitive(sobj)
                            .map(|s| s.fields.len());
                        let chip_lbl = match field_cnt {
                            Some(n) => format!("@SObject:{sobj} ({n}) ×"),
                            None => format!("@SObject:{sobj} ×"),
                        };
                        if ui
                            .small_button(chip_lbl)
                            .on_hover_text("Click to unpin SObject schema from AI context")
                            .clicked()
                        {
                            remove_idx = Some(idx);
                        }
                    }
                    if let Some(idx) = remove_idx {
                        state.pinned_sobjects.remove(idx);
                    }
                    if !state.schema_cache.sobjects.is_empty() {
                        ui.menu_button("+ Pin SObject", |ui| {
                            for name in state.schema_cache.cached_sobject_names() {
                                let already = state
                                    .pinned_sobjects
                                    .iter()
                                    .any(|s| s.eq_ignore_ascii_case(&name));
                                let lbl = if already {
                                    format!("✓ {name}")
                                } else {
                                    name.clone()
                                };
                                if ui.button(lbl).clicked() {
                                    if let Some(pos) = state
                                        .pinned_sobjects
                                        .iter()
                                        .position(|s| s.eq_ignore_ascii_case(&name))
                                    {
                                        state.pinned_sobjects.remove(pos);
                                    } else {
                                        state.pinned_sobjects.push(name);
                                    }
                                    ui.close_menu();
                                }
                            }
                        });
                    }
                });
            }

            // Explicitly attached files
            let attached_files = &mut state.store.active_mut().attached_files;
            if !attached_files.is_empty() {
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    let mut remove_idx: Option<usize> = None;
                    for (idx, rel) in attached_files.iter().enumerate() {
                        if ui
                            .small_button(format!("📎 {rel} ×"))
                            .on_hover_text("Click to detach")
                            .clicked()
                        {
                            remove_idx = Some(idx);
                        }
                    }
                    if let Some(idx) = remove_idx {
                        attached_files.remove(idx);
                    }
                });
            }

            if !state.store.active().queued_prompts.is_empty() {
                ui.add_space(6.0);
                let queued_count = state.store.active().queued_prompts.len();
                egui::Frame::new()
                    .fill(p.surface_low)
                    .stroke(Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.35)))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("QUEUED FOLLOW-UPS ({queued_count})"))
                                    .color(p.secondary)
                                    .strong()
                                    .size(9.5),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if queued_count > 1
                                    && ui
                                        .small_button("Clear")
                                        .on_hover_text("Clear all queued follow-ups")
                                        .clicked()
                                {
                                    actions.clear_queued = true;
                                }
                                if !state.busy
                                    && ui
                                        .small_button("▶ Run Next")
                                        .on_hover_text("Dispatch the next queued follow-up now")
                                        .clicked()
                                {
                                    actions.run_next_queued = true;
                                }
                            });
                        });
                        ui.add_space(3.0);
                        for (idx, q) in state.store.active().queued_prompts.iter().enumerate() {
                            let preview = queued_prompt_preview(q, 54);
                            ui.horizontal(|ui| {
                                ui.monospace(
                                    RichText::new(format!("{}.", idx + 1))
                                        .color(p.on_surface_variant)
                                        .size(9.5),
                                );
                                ui.label(RichText::new(preview).color(p.on_surface).size(10.0))
                                    .on_hover_text(q);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .small_button("×")
                                        .on_hover_text("Remove from queue")
                                        .clicked()
                                    {
                                        actions.remove_queued_idx = Some(idx);
                                    }
                                    if ui
                                        .small_button("Edit")
                                        .on_hover_text("Move back to composer to edit")
                                        .clicked()
                                    {
                                        actions.edit_queued_idx = Some(idx);
                                    }
                                    if idx > 0
                                        && ui
                                            .small_button("↑")
                                            .on_hover_text("Move up in queue")
                                            .clicked()
                                    {
                                        actions.promote_queued_idx = Some(idx);
                                    }
                                });
                            });
                        }
                    });
            }

            ui.add_space(6.0);
            let mode = state.store.active().mode;
            let enter_send = !accepted_via_key
                && ui.input(|i| {
                    let enter = i.key_pressed(egui::Key::Enter);
                    let shift = i.modifiers.shift;
                    let ctrl = i.modifiers.ctrl || i.modifiers.mac_cmd;
                    (enter && !shift && !popup_active) || (enter && ctrl)
                });

            let composer_id = ui.make_persistent_id("ai_floating_composer_focused");
            let was_focused = ui.ctx().data(|d| d.get_temp::<bool>(composer_id).unwrap_or(false));
            history_state.sync_with_thread_and_prompt(&state.store.active().id, state.prompt);
            if was_focused && !popup_active {
                let (arrow_up, arrow_down, alt_up, alt_down) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowUp) && i.modifiers.is_none(),
                        i.key_pressed(egui::Key::ArrowDown) && i.modifiers.is_none(),
                        i.key_pressed(egui::Key::ArrowUp) && i.modifiers.alt,
                        i.key_pressed(egui::Key::ArrowDown) && i.modifiers.alt,
                    )
                });
                let wants_up =
                    alt_up || (arrow_up && (state.prompt.is_empty() || history_state.active_idx.is_some()));
                let wants_down = alt_down || (arrow_down && history_state.active_idx.is_some());
                if wants_up || wants_down {
                    let history = collect_user_prompt_history(&state.store.active().messages);
                    if wants_up {
                        history_state.step_up(state.prompt, &history);
                    } else if wants_down {
                        history_state.step_down(state.prompt, &history);
                    }
                }
            }
            let rim_col = if was_focused { p.primary } else { p.outline_variant };
            let mut composer_focused = false;
            egui::Frame::new()
                .fill(p.surface_lowest)
                .stroke(Stroke::new(if was_focused { 1.2_f32 } else { 0.75_f32 }, rim_col))
                .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_LG))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    let hint = if state.busy {
                        "Agent is running — type a follow-up to queue (Enter to queue, Shift+Enter newline)..."
                    } else {
                        match mode {
                            AgentMode::Ask => "Ask Agent Chat (Enter send, ↑ history, / commands)...",
                            AgentMode::Agent => "Instruct Agent (Enter send, ↑ history, @file, /harness)...",
                            AgentMode::Harness => "Describe feature for Bille's Agent Harness (or pick Resume Spec)...",
                        }
                    };
                    let te = ui.add(
                        egui::TextEdit::multiline(state.prompt)
                            .desired_rows(2)
                            .desired_width(f32::INFINITY)
                            .frame(false)
                            .hint_text(hint),
                    );
                    if te.changed() {
                        history_state.sync_with_thread_and_prompt(&state.store.active().id, state.prompt);
                    }
                    composer_focused = te.has_focus();
                    ui.ctx().data_mut(|d| d.insert_temp(composer_id, composer_focused));

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let sess_tok = state.store.active().total_tokens as usize;
                        let total_tok = sess_tok.max(state.budget.total_tokens());
                        let tok_display = format!(
                            "{:.1}k / {}k tok",
                            total_tok as f64 / 1000.0,
                            state.budget.max_tokens / 1000
                        );
                        ui.monospace(RichText::new(tok_display).color(p.on_surface_variant).size(10.0))
                            .on_hover_text(format!(
                                "Rules: {} | Files: {} | Schema: {} | Diags: {} | Git/Org: {} | History: {}",
                                state.budget.rules_tokens,
                                state.budget.files_tokens,
                                state.budget.schema_tokens,
                                state.budget.diagnostics_tokens,
                                state.budget.git_tokens,
                                state.budget.history_tokens
                            ));

                        if let Some(hist_idx) = history_state.active_idx {
                            let hist_total =
                                collect_user_prompt_history(&state.store.active().messages).len();
                            ui.monospace(
                                RichText::new(format!("History {}/{}", hist_idx + 1, hist_total.max(1)))
                                    .color(p.accent_cyan)
                                    .size(9.5),
                            );
                            if ui
                                .small_button("Draft")
                                .on_hover_text("Restore unsent draft (↓)")
                                .clicked()
                            {
                                history_state.restore_draft(state.prompt);
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if state.busy {
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new("■ Stop").color(p.on_primary).strong().size(11.0))
                                            .fill(p.error)
                                            .stroke(Stroke::NONE)
                                            .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_MD)),
                                    )
                                    .clicked()
                                {
                                    actions.stop_agent = true;
                                }
                                let can_queue = !state.prompt.trim().is_empty();
                                let q_btn = egui::Button::new(
                                    RichText::new("+ Queue")
                                        .color(if can_queue { p.on_secondary_container } else { p.on_surface_variant })
                                        .strong()
                                        .size(11.0),
                                )
                                .fill(if can_queue { p.secondary_container } else { p.surface_high })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_MD));
                                if ui
                                    .add_enabled(can_queue, q_btn)
                                    .on_hover_text("Queue follow-up prompt to run automatically when this turn finishes")
                                    .clicked()
                                {
                                    actions.queue_prompt = Some(std::mem::take(state.prompt));
                                    history_state.clear();
                                }
                            } else {
                                let btn_lbl = match mode {
                                    AgentMode::Ask => "Send",
                                    AgentMode::Agent => "→ Run Agent",
                                    AgentMode::Harness => "▶ Start Harness",
                                };
                                let btn = egui::Button::new(
                                    RichText::new(btn_lbl).color(p.on_secondary_container).strong().size(11.0),
                                )
                                .fill(p.secondary_container)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(crate::theme::ForgeDesignTokens::RADIUS_MD));
                                if ui.add(btn).clicked()
                                    && !handle_instant_slash_command(state.prompt, state.store.active_mut(), &mut actions)
                                {
                                    actions.dispatch = true;
                                    history_state.clear();
                                }
                            }
                        });
                    });
                });

            if composer_focused && enter_send {
                // Trim trailing newline added by Enter key press
                while state.prompt.ends_with('\n') || state.prompt.ends_with('\r') {
                    state.prompt.pop();
                }
                if state.busy {
                    if !state.prompt.trim().is_empty() {
                        actions.queue_prompt = Some(std::mem::take(state.prompt));
                        history_state.clear();
                    }
                } else if !handle_instant_slash_command(state.prompt, state.store.active_mut(), &mut actions) {
                    actions.dispatch = true;
                    history_state.clear();
                }
            }

            ui.add_space(6.0);
            // Unified Model / Provider / Approval Footer Pill Row
            let subtle = p.subtle_divider(true);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, subtle))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.scope(|ui| {
                            let vis = ui.visuals_mut();
                            vis.widgets.inactive.bg_fill = egui::Color32::TRANSPARENT;
                            vis.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                            vis.widgets.inactive.bg_stroke = Stroke::NONE;
                            vis.widgets.hovered.bg_stroke = Stroke::NONE;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                let prev_prov = state.ai_config.provider;
                                egui::ComboBox::from_id_salt("agent_chat_provider")
                                    .selected_text(RichText::new(state.ai_config.provider.label()).color(p.on_surface).size(10.5).strong())
                                    .width(74.0)
                                    .show_ui(ui, |ui| {
                                        for prov in AiProvider::all() {
                                            ui.selectable_value(&mut state.ai_config.provider, prov, prov.label());
                                        }
                                    });
                                if state.ai_config.provider != prev_prov {
                                    actions.provider_changed = Some(state.ai_config.provider);
                                }
                                let (div_r, _) = ui.allocate_exact_size(egui::vec2(1.0, 14.0), egui::Sense::hover());
                                ui.painter().line_segment([div_r.center_top(), div_r.center_bottom()], Stroke::new(1.0_f32, subtle));
                                let model_resp = ui.add(
                                    egui::TextEdit::singleline(&mut state.ai_config.model)
                                        .frame(false)
                                        .desired_width(106.0)
                                        .font(egui::TextStyle::Monospace)
                                        .hint_text("model"),
                                );
                                if model_resp.changed() {
                                    actions.model_changed = true;
                                }
                            });
                        });
                    });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let lbl = if *state.ai_require_approval { "Ask Edits" } else { "Auto-Apply" };
                    let active = !*state.ai_require_approval;
                    let btn = egui::Button::new(
                        RichText::new(lbl)
                            .color(if active { p.accent_cyan } else { p.on_surface_variant })
                            .size(10.0)
                            .strong(),
                    )
                    .fill(if active { p.surface_highest } else { p.surface_high })
                    .stroke(Stroke::new(0.75_f32, if active { p.accent_cyan } else { subtle }))
                    .corner_radius(CornerRadius::same(6));
                    if ui
                        .add(btn)
                        .on_hover_text("Toggle whether Agent edits require manual approval")
                        .clicked()
                    {
                        *state.ai_require_approval = !*state.ai_require_approval;
                        actions.require_approval_changed = true;
                    }
                });
            });
        });

    // 3. Main Scrollable Body
    egui::Frame::new()
        .fill(p.surface_low)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("agent_roles_scroll")
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let session = state.store.active_mut();
                    render_session_body(
                        ui,
                        p,
                        divider,
                        session,
                        state.prompt,
                        state.files,
                        state.paused,
                        state.busy,
                        state.diags_count,
                        state.git_changes_count,
                        state.routing_config,
                        state.selected_profile,
                        &mut search_state,
                        &mut actions,
                    );
                });
        });

    ui.ctx()
        .data_mut(|d| d.insert_temp(search_id, search_state));
    ui.ctx()
        .data_mut(|d| d.insert_temp(history_id, history_state));

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_session_body(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    divider: egui::Color32,
    session: &mut AgentSession,
    prompt_buf: &mut String,
    files: &[WorkspaceFile],
    paused: bool,
    busy: bool,
    diags_count: usize,
    git_changes_count: usize,
    _routing_config: Option<&RoutingConfigSummary>,
    _selected_profile: &mut String,
    search_state: &mut ChatSearchState,
    actions: &mut AiPanelActions,
) {
    // 0. Context-Aware Empty State & Starter Prompts when thread only has welcome message
    if session.messages.is_empty() && session.timeline.is_empty() && !busy {
        egui::Frame::new()
            .fill(p.surface_container)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("QUICK ACTIONS")
                            .color(p.secondary)
                            .strong()
                            .size(10.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mode_hint = match session.mode {
                            AgentMode::Ask => "Read-only Q&A",
                            AgentMode::Agent => "Edits & tools",
                            AgentMode::Harness => "SDD multi-agent",
                        };
                        ui.label(
                            RichText::new(mode_hint)
                                .color(p.on_surface_variant)
                                .size(9.5),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                    let tonal_chip = |ui: &mut egui::Ui, label: &str| {
                        ui.add(
                            egui::Button::new(RichText::new(label).color(p.on_surface).size(11.0))
                                .fill(p.surface_high)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(6)),
                        )
                    };
                    if diags_count > 0
                        && tonal_chip(ui, &format!("Fix {diags_count} Diagnostics")).clicked()
                    {
                        session.mode = AgentMode::Agent;
                        *prompt_buf =
                            "Inspect @diagnostics and propose minimal fixes for the active errors."
                                .to_string();
                        actions.dispatch = true;
                    }
                    if git_changes_count > 0
                        && tonal_chip(ui, &format!("Review {git_changes_count} Git Changes")).clicked()
                    {
                        session.mode = AgentMode::Ask;
                        *prompt_buf =
                            "Review @git-diff and summarize risks, edge cases, or missing tests."
                                .to_string();
                        actions.dispatch = true;
                    }
                    for (label, text, target_mode) in [
                        (
                            "Explain Active File",
                            "Explain what the active file does and highlight any risks.",
                            AgentMode::Ask,
                        ),
                        (
                            "Fix Diagnostics",
                            "Inspect @diagnostics and propose minimal fixes.",
                            AgentMode::Agent,
                        ),
                        (
                            "Write Apex Test",
                            "Create or improve Apex unit tests for the active class.",
                            AgentMode::Agent,
                        ),
                        (
                            "Start Bille's Agent Harness",
                            "Implement the requested Salesforce/IDE feature using SDD.",
                            AgentMode::Harness,
                        ),
                    ] {
                        if diags_count > 0 && label == "Fix Diagnostics" {
                            continue;
                        }
                        if tonal_chip(ui, label).clicked() {
                            session.mode = target_mode;
                            *prompt_buf = text.to_string();
                            if target_mode != AgentMode::Harness {
                                actions.dispatch = true;
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Tips: use @diagnostics, @git-diff, @file:..., @symbol:... or /harness")
                        .color(p.on_surface_variant)
                        .size(9.5),
                );
            });
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Sparkles, 18.0, p.outline);
            ui.add_space(6.0);
            ui.label(
                RichText::new("Ready for Apex, LWC, SOQL, or Flow tasks")
                    .color(p.on_surface_variant)
                    .size(11.5),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Type below or attach @file, @diag, or @git-diff")
                    .color(p.outline)
                    .size(10.0),
            );
        });
    }

    // 1. Timeline
    if !session.timeline.is_empty() {
        egui::Frame::new()
            .fill(p.surface_container)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("TASK: {}", session.title)).color(p.secondary).strong().size(10.5));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = if paused { "Resume" } else { "Pause" };
                        if ui.small_button(lbl).clicked() {
                            actions.toggle_pause = true;
                        }
                    });
                });
                ui.add_space(3.0);
                for (step_name, status) in &session.timeline {
                    let (sym, col) = match status.as_str() {
                        "done" => ("✓", p.success),
                        "running" => (if paused { "❚❚" } else { "●" }, p.secondary),
                        "failed" => ("✗", p.error),
                        _ => ("○", p.on_surface_variant),
                    };
                    ui.monospace(RichText::new(format!("{sym} {step_name}")).color(col).size(10.2));
                }
            });
        ui.add_space(6.0);
    }

    // 1b. Live Bille's Agent Harness Cycle & Package Cards
    if session.harness_cycle.is_some() || !session.harness_packages.is_empty() {
        egui::Frame::new()
            .fill(p.surface_low)
            .stroke(Stroke::new(1.0_f32, p.accent_cyan.gamma_multiply(0.35)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("HARNESS EXECUTION").color(p.accent_cyan).strong().size(10.2));
                    if let Some((cycle, max_cycles)) = session.harness_cycle {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.monospace(
                                RichText::new(format!("Cycle {cycle}/{max_cycles}"))
                                    .color(p.secondary)
                                    .size(10.0),
                            );
                        });
                    }
                });
                ui.add_space(4.0);
                for pkg in &session.harness_packages {
                    let (badge, col) = match pkg.status.as_str() {
                        "passed" => ("PASS", p.success),
                        "failed" => ("FAIL", p.error),
                        "running" => ("RUN", p.secondary),
                        _ => ("WAIT", p.on_surface_variant),
                    };
                    ui.horizontal(|ui| {
                        ui.monospace(RichText::new(format!("[{badge}]")).color(col).strong().size(9.8));
                        ui.label(
                            RichText::new(format!("{} ({})", pkg.title, pkg.kind))
                                .color(p.on_surface)
                                .size(10.2),
                        );
                    });
                    if let Some(err) = &pkg.error_summary
                        && !err.trim().is_empty() {
                            ui.monospace(RichText::new(format!("  ↳ {err}")).color(p.error).size(9.5));
                        }
                }
            });
        ui.add_space(6.0);
    }

    // 2. Pending Tool Execution Approval
    if let Some(pending) = &session.pending_tool_approval {
        egui::Frame::new()
            .fill(p.surface_high)
            .stroke(Stroke::new(1.0_f32, p.warning))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.label(RichText::new("TOOL APPROVAL REQUIRED").color(p.warning).strong().size(10.0));
                ui.monospace(RichText::new(format!("{}({})", pending.tool_name, pending.args_summary)).color(p.on_surface).size(10.2));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("Approve Command").color(p.on_primary).strong()).fill(p.success))
                        .clicked()
                    {
                        actions.tool_approval = Some((pending.call_id.clone(), true));
                    }
                    if ui.button("Deny").clicked() {
                        actions.tool_approval = Some((pending.call_id.clone(), false));
                    }
                });
            });
        ui.add_space(6.0);
    }

    // 3. Multi-File Diff Review & Approval Gate
    if let Some(cs) = &mut session.pending_changeset {
        egui::Frame::new()
            .fill(p.surface_high)
            .stroke(Stroke::new(1.0_f32, p.warning))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("PROPOSED CHANGES ({} file(s))", cs.patches.len())).color(p.warning).strong().size(10.2));
                    if let Some(cmd) = &cs.verify_command {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.monospace(RichText::new(cmd).color(p.on_surface_variant).size(9.5));
                        });
                    }
                });
                ui.label(RichText::new(&cs.title).color(p.on_surface).strong().size(11.0));
                ui.add_space(4.0);

                for (idx, patch) in cs.patches.iter().enumerate() {
                    let expanded = cs.expanded_files.contains(&patch.file_path) || cs.patches.len() == 1;
                    egui::Frame::new()
                        .fill(p.surface_lowest)
                        .stroke(Stroke::new(1.0_f32, divider))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let arrow = if expanded { "▾" } else { "▸" };
                                if ui.small_button(format!("{arrow} {}", patch.file_path)).clicked() {
                                    if cs.expanded_files.contains(&patch.file_path) {
                                        cs.expanded_files.remove(&patch.file_path);
                                    } else {
                                        cs.expanded_files.insert(patch.file_path.clone());
                                    }
                                }
                                if ui.small_button("Open").on_hover_text("Open file in editor").clicked() {
                                    actions.open_file_rel = Some(patch.file_path.clone());
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    match patch.accepted {
                                        Some(true) => {
                                            ui.label(RichText::new("Applied").color(p.success).size(10.0));
                                        }
                                        Some(false) => {
                                            ui.label(RichText::new("Rejected").color(p.error).size(10.0));
                                        }
                                        None => {
                                            if ui.small_button("Reject").clicked() {
                                                actions.reject_patch_idx = Some(idx);
                                            }
                                            if ui.small_button("Accept").clicked() {
                                                actions.accept_patch_idx = Some(idx);
                                            }
                                        }
                                    }
                                });
                            });
                            if expanded {
                                for line in patch.unified_diff.lines().take(18) {
                                    let col = if line.starts_with('+') && !line.starts_with("+++") {
                                        p.success
                                    } else if line.starts_with('-') && !line.starts_with("---") {
                                        p.error
                                    } else {
                                        p.on_surface_variant
                                    };
                                    ui.monospace(RichText::new(line).color(col).size(9.8));
                                }
                            }
                        });
                    ui.add_space(3.0);
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("✓ Accept All & Verify").color(p.on_primary).strong()).fill(p.success))
                        .clicked()
                    {
                        actions.accept_all_patches = true;
                    }
                    if ui.button("Reject All").clicked() {
                        actions.reject_all_patches = true;
                    }
                    if ui.button("🔍 Full Diff Review").clicked() {
                        actions.open_diff_review = true;
                    }
                });
            });
        ui.add_space(6.0);
    }

    // 4. Activity Rail (collapsible compact tool-call group)
    if !session.tool_activities.is_empty() {
        let ok_cnt = session.tool_activities.iter().filter(|t| t.status == "ok").count();
        let err_cnt = session.tool_activities.iter().filter(|t| t.status == "err").count();
        let rail_lbl = if busy {
            format!("● Activity Rail: {} tool call(s) running...", session.tool_activities.len())
        } else {
            format!(
                "Activity Rail: {} tool call(s) ({ok_cnt} ok, {err_cnt} err)",
                session.tool_activities.len()
            )
        };
        egui::CollapsingHeader::new(
            RichText::new(rail_lbl)
                .color(if busy { p.secondary } else { p.on_surface_variant })
                .size(10.2)
                .strong(),
        )
        .default_open(false)
        .show(ui, |ui| {
            for t in session.tool_activities.iter().rev().take(12) {
                let col = match t.status.as_str() {
                    "ok" => p.success,
                    "err" => p.error,
                    _ => p.secondary,
                };
                ui.monospace(RichText::new(format!("• {} [{}]: {}", t.tool_name, t.status, t.args_summary)).color(col).size(9.8));
            }
        });
        ui.add_space(4.0);
    }

    // 5. Conversation Messages + Streaming Buffer
    let has_any_messages =
        !session.messages.is_empty() || !session.streaming_buffer.trim().is_empty();
    let files_fingerprint = if has_any_messages && !files.is_empty() {
        Some(workspace_files_fingerprint(files))
    } else {
        None
    };
    let filter_active = search_state.is_filter_active();
    let search_eval = if filter_active {
        Some(search_state.evaluate_messages(&session.messages))
    } else {
        None
    };
    let msg_count = session.messages.len();
    let mut shown_count = 0usize;
    for (idx, (role, text)) in session.messages.iter().enumerate() {
        let query_hits = if let Some(eval) = &search_eval {
            match eval.per_message_hits.get(idx).copied().flatten() {
                Some(hits) => hits,
                None => continue,
            }
        } else {
            0
        };
        shown_count += 1;
        let is_user = role == "User";
        let frame_stroke = if query_hits > 0 {
            Stroke::new(1.0_f32, p.accent_cyan.gamma_multiply(0.55))
        } else if is_user {
            Stroke::new(1.0_f32, divider)
        } else {
            Stroke::NONE
        };
        let frame_resp = egui::Frame::new()
            .fill(if is_user { p.surface_high } else { egui::Color32::TRANSPARENT })
            .stroke(frame_stroke)
            .corner_radius(CornerRadius::same(if is_user { 6 } else { 0 }))
            .inner_margin(Margin::symmetric(if is_user { 10 } else { 4 }, if is_user { 8 } else { 4 }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if is_user { "You" } else { role.as_str() })
                            .color(if is_user { p.primary } else { p.secondary })
                            .strong()
                            .size(10.5),
                    );
                    if query_hits > 0 {
                        let hit_lbl = if query_hits == 1 {
                            "1 hit".to_string()
                        } else {
                            format!("{query_hits} hits")
                        };
                        ui.monospace(RichText::new(hit_lbl).color(p.accent_cyan).size(9.5));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Copy").on_hover_text("Copy message").clicked() {
                            actions.copy_text = Some(text.clone());
                        }
                        if !is_user && !busy
                            && ui.small_button("Fork").on_hover_text("Fork a new thread from this reply").clicked()
                        {
                            actions.fork_at_idx = Some(idx);
                        }
                        if is_user && !busy {
                            if ui.small_button("Edit").on_hover_text("Edit & resend").clicked() {
                                actions.edit_and_resend_idx = Some(idx);
                            }
                        } else if !is_user && idx + 1 == msg_count && idx > 0 && !busy
                            && ui.small_button("Retry").on_hover_text("Regenerate response").clicked() {
                                actions.regenerate_last = true;
                            }
                    });
                });
                ui.add_space(2.0);
                render_markdown_message(ui, p, divider, text, actions);
                render_mentioned_file_chips(ui, p, text, files, files_fingerprint, actions);
            });
        if is_user {
            let r = frame_resp.response.rect;
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.min, egui::vec2(2.5, r.height())),
                1.0,
                p.primary,
            );
        }
        ui.add_space(6.0);
    }

    if filter_active && shown_count == 0 && !session.messages.is_empty() {
        egui::Frame::new()
            .fill(p.surface_container)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("No messages match the current search or filter.")
                            .color(p.on_surface_variant)
                            .size(10.5),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Reset Filter").clicked() {
                            search_state.reset_filter();
                        }
                    });
                });
            });
        ui.add_space(6.0);
    }

    if !session.streaming_buffer.trim().is_empty() {
        egui::Frame::new()
            .fill(p.surface_low)
            .stroke(Stroke::new(1.0_f32, p.secondary.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.label(RichText::new("Agent Chat (streaming)").color(p.secondary).strong().size(10.5));
                ui.add_space(2.0);
                render_markdown_message(ui, p, divider, &session.streaming_buffer, actions);
                render_mentioned_file_chips(
                    ui,
                    p,
                    &session.streaming_buffer,
                    files,
                    files_fingerprint,
                    actions,
                );
            });
        ui.add_space(6.0);
    }

    if session.mode == AgentMode::Ask
        && !session.messages.is_empty()
        && ui.small_button("Send Last Question to Agent Mode").clicked()
    {
        actions.send_last_ask_to_agent = true;
    }
}

const MENTION_CACHE_CAP: usize = 128;

fn fnv1a_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn workspace_files_fingerprint(files: &[WorkspaceFile]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    hash = fnv1a_bytes(hash, &files.len().to_le_bytes());
    for f in files {
        hash = fnv1a_bytes(hash, &f.rel_path.len().to_le_bytes());
        hash = fnv1a_bytes(hash, f.rel_path.as_bytes());
    }
    hash
}

fn text_fingerprint(text: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    hash = fnv1a_bytes(hash, &text.len().to_le_bytes());
    fnv1a_bytes(hash, text.as_bytes())
}

struct KnownPathsCacheEntry {
    fingerprint: u64,
    len: usize,
    paths: HashSet<Box<str>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MentionCacheKey {
    text_hash: u64,
    text_len: usize,
    files_fingerprint: u64,
    files_len: usize,
    limit: usize,
}

struct MentionCacheEntry {
    key: MentionCacheKey,
    last_used: u64,
    files: Arc<[Box<str>]>,
}

#[derive(Default)]
struct AgentFileMentionCache {
    known_paths: Option<KnownPathsCacheEntry>,
    entries: Vec<MentionCacheEntry>,
    clock: u64,
    #[cfg(test)]
    known_rebuilds: usize,
    #[cfg(test)]
    hits: usize,
    #[cfg(test)]
    misses: usize,
}

impl AgentFileMentionCache {
    fn get_or_extract(
        &mut self,
        text: &str,
        files: &[WorkspaceFile],
        files_fingerprint: u64,
        limit: usize,
    ) -> Arc<[Box<str>]> {
        if files.is_empty() || text.is_empty() || limit == 0 {
            return Arc::from([]);
        }
        let key = MentionCacheKey {
            text_hash: text_fingerprint(text),
            text_len: text.len(),
            files_fingerprint,
            files_len: files.len(),
            limit,
        };
        self.clock = self.clock.wrapping_add(1);
        let stamp = self.clock;
        if let Some(entry) = self.entries.iter_mut().find(|e| e.key == key) {
            entry.last_used = stamp;
            #[cfg(test)]
            {
                self.hits += 1;
            }
            return Arc::clone(&entry.files);
        }

        #[cfg(test)]
        {
            self.misses += 1;
        }

        let needs_rebuild = self
            .known_paths
            .as_ref()
            .is_none_or(|k| k.fingerprint != files_fingerprint || k.len != files.len());
        if needs_rebuild {
            let paths: HashSet<Box<str>> = files
                .iter()
                .map(|f| f.rel_path.as_str().into())
                .collect();
            self.known_paths = Some(KnownPathsCacheEntry {
                fingerprint: files_fingerprint,
                len: files.len(),
                paths,
            });
            #[cfg(test)]
            {
                self.known_rebuilds += 1;
            }
        }

        let known_set = &self.known_paths.as_ref().expect("populated above").paths;
        let extracted: Arc<[Box<str>]> =
            extract_mentioned_with_lookup(text, limit, |s| known_set.get(s).map(|b| b.as_ref()))
                .into_iter()
                .map(Box::<str>::from)
                .collect::<Vec<_>>()
                .into();

        if self.entries.len() >= MENTION_CACHE_CAP
            && let Some((evict_idx, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.last_used)
        {
            self.entries.swap_remove(evict_idx);
        }
        self.entries.push(MentionCacheEntry {
            key,
            last_used: stamp,
            files: Arc::clone(&extracted),
        });
        extracted
    }
}

thread_local! {
    static FILE_MENTION_CACHE: RefCell<AgentFileMentionCache> =
        RefCell::new(AgentFileMentionCache::default());
}

fn cached_mentioned_workspace_files(
    text: &str,
    files: &[WorkspaceFile],
    files_fingerprint: Option<u64>,
    limit: usize,
) -> Arc<[Box<str>]> {
    let Some(fp) = files_fingerprint else {
        return Arc::from([]);
    };
    if files.is_empty() || text.is_empty() || limit == 0 {
        return Arc::from([]);
    }
    FILE_MENTION_CACHE.with(|cache| {
        cache
            .borrow_mut()
            .get_or_extract(text, files, fp, limit)
    })
}

fn render_mentioned_file_chips(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    text: &str,
    files: &[WorkspaceFile],
    files_fingerprint: Option<u64>,
    actions: &mut AiPanelActions,
) {
    let mentioned = cached_mentioned_workspace_files(text, files, files_fingerprint, 6);
    if mentioned.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Files:").color(p.on_surface_variant).size(9.5));
        for rel in mentioned.iter() {
            let rel_str = rel.as_ref();
            let display_name = rel_str.rsplit('/').next().unwrap_or(rel_str);
            let btn = egui::Button::new(
                RichText::new(format!("📄 {display_name}"))
                    .color(p.accent_cyan)
                    .size(9.8),
            )
            .fill(p.surface_container)
            .stroke(Stroke::new(1.0_f32, p.accent_cyan.gamma_multiply(0.35)))
            .corner_radius(CornerRadius::same(4));
            if ui
                .add(btn)
                .on_hover_ui(|ui| {
                    ui.label(format!("Open {rel_str} in editor"));
                })
                .clicked()
            {
                actions.open_file_rel = Some(rel_str.to_string());
            }
        }
    });
}

fn match_workspace_rel_path_with<'a, F>(token: &str, mut lookup: F) -> Option<&'a str>
where
    F: FnMut(&str) -> Option<&'a str>,
{
    const TRIM_CHARS: &[char] = &[
        '`', '(', ')', '[', ']', '{', '}', '<', '>', '"', '\'', ',', ';', '.', ':', '*', '~',
    ];
    let mut s = token.trim_matches(TRIM_CHARS);
    if let Some((before_anchor, _)) = s.split_once('#') {
        s = before_anchor;
    }
    // Strip up to two trailing :digits suffixes (e.g. :42 or :42:10).
    for _ in 0..2 {
        if let Some((head, tail)) = s.rsplit_once(':')
            && !tail.is_empty()
            && tail.bytes().all(|b| b.is_ascii_digit())
        {
            s = head;
        } else {
            break;
        }
    }
    let s = s.trim_matches(TRIM_CHARS);
    if s.is_empty() {
        return None;
    }
    let normalized: Cow<'_, str> = if s.contains('\\') {
        Cow::Owned(s.replace('\\', "/"))
    } else {
        Cow::Borrowed(s)
    };
    let candidate = normalized.as_ref();
    if let Some(exact) = lookup(candidate) {
        return Some(exact);
    }
    for prefix in ["./", "a/", "b/"] {
        if let Some(stripped) = candidate.strip_prefix(prefix)
            && let Some(matched) = lookup(stripped)
        {
            return Some(matched);
        }
    }
    None
}

fn extract_mentioned_with_lookup<'a, F>(text: &str, limit: usize, mut lookup: F) -> Vec<&'a str>
where
    F: FnMut(&str) -> Option<&'a str>,
{
    if text.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for raw_tok in text.split_whitespace() {
        let mut try_push = |slice: &str| {
            if out.len() < limit
                && let Some(matched) = match_workspace_rel_path_with(slice, &mut lookup)
                && !out.contains(&matched)
            {
                out.push(matched);
            }
        };
        if let Some((_, target)) = raw_tok.split_once("](") {
            try_push(target);
        } else {
            try_push(raw_tok);
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Extracts up to `limit` unique workspace-relative file paths mentioned in `text`,
/// preserving order of first appearance.
#[cfg(test)]
pub fn extract_mentioned_workspace_files<'a>(
    text: &str,
    known_rel_paths: &HashSet<&'a str>,
    limit: usize,
) -> Vec<&'a str> {
    if known_rel_paths.is_empty() {
        return Vec::new();
    }
    extract_mentioned_with_lookup(text, limit, |s| known_rel_paths.get(s).copied())
}

#[derive(Debug, PartialEq, Eq)]
pub enum MessageSegment<'a> {
    Text(&'a str),
    Code { lang: &'a str, code: &'a str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SegmentRange {
    Text { start: usize, end: usize },
    Code {
        lang_start: usize,
        lang_end: usize,
        code_start: usize,
        code_end: usize,
    },
}

impl SegmentRange {
    fn to_segment(self, input: &str) -> MessageSegment<'_> {
        match self {
            Self::Text { start, end } => MessageSegment::Text(&input[start..end]),
            Self::Code {
                lang_start,
                lang_end,
                code_start,
                code_end,
            } => MessageSegment::Code {
                lang: &input[lang_start..lang_end],
                code: &input[code_start..code_end],
            },
        }
    }
}

fn split_markdown_segment_ranges(input: &str) -> Vec<SegmentRange> {
    let mut out = Vec::new();
    let mut offset = 0;
    while let Some(start) = input[offset..].find("```") {
        let before_end = offset + start;
        if !input[offset..before_end].trim().is_empty() {
            out.push(SegmentRange::Text {
                start: offset,
                end: before_end,
            });
        }
        let after_fence_offset = before_end + 3;
        let after_fence = &input[after_fence_offset..];
        let (lang_start, lang_end, body_offset) = match after_fence.find('\n') {
            Some(nl) => {
                let raw_lang = &after_fence[..nl];
                let trimmed = raw_lang.trim();
                let leading_ws = raw_lang.len() - raw_lang.trim_start().len();
                let l_start = after_fence_offset + leading_ws;
                (l_start, l_start + trimmed.len(), after_fence_offset + nl + 1)
            }
            None => (after_fence_offset, after_fence_offset, after_fence_offset),
        };
        let body = &input[body_offset..];
        if let Some(end) = body.find("```") {
            let trimmed_code = body[..end].trim_end_matches(['\r', '\n']);
            out.push(SegmentRange::Code {
                lang_start,
                lang_end,
                code_start: body_offset,
                code_end: body_offset + trimmed_code.len(),
            });
            offset = body_offset + end + 3;
        } else {
            let trimmed_code = body.trim_end_matches(['\r', '\n']);
            out.push(SegmentRange::Code {
                lang_start,
                lang_end,
                code_start: body_offset,
                code_end: body_offset + trimmed_code.len(),
            });
            offset = input.len();
            break;
        }
    }
    if !input[offset..].trim().is_empty() {
        out.push(SegmentRange::Text {
            start: offset,
            end: input.len(),
        });
    }
    out
}

#[cfg(test)]
pub fn split_markdown_segments(input: &str) -> Vec<MessageSegment<'_>> {
    split_markdown_segment_ranges(input)
        .into_iter()
        .map(|range| range.to_segment(input))
        .collect()
}

const MARKDOWN_CACHE_CAPACITY: usize = 128;

struct MarkdownCacheEntry {
    text: Box<str>,
    segments: Vec<SegmentRange>,
    last_used: u64,
}

#[derive(Default)]
struct MarkdownSegmentCache {
    entries: HashMap<(u64, usize), MarkdownCacheEntry>,
    tick: u64,
    hits: u64,
    misses: u64,
}

fn hash_markdown_input(input: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    input.hash(&mut hasher);
    hasher.finish()
}

impl MarkdownSegmentCache {
    fn get_or_insert(&mut self, input: &str) -> &[SegmentRange] {
        let key = (hash_markdown_input(input), input.len());
        self.tick = self.tick.wrapping_add(1);

        if self
            .entries
            .get(&key)
            .is_some_and(|entry| entry.text.as_ref() == input)
        {
            self.hits += 1;
            let entry = self.entries.get_mut(&key).expect("checked entry exists");
            entry.last_used = self.tick;
            return &entry.segments;
        }

        self.misses += 1;
        if !self.entries.contains_key(&key) && self.entries.len() >= MARKDOWN_CACHE_CAPACITY
            && let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(k, _)| *k)
        {
            self.entries.remove(&oldest_key);
        }

        let segments = split_markdown_segment_ranges(input);
        self.entries.insert(
            key,
            MarkdownCacheEntry {
                text: input.into(),
                segments,
                last_used: self.tick,
            },
        );
        &self.entries[&key].segments
    }
}

thread_local! {
    static MARKDOWN_SEGMENT_CACHE: RefCell<MarkdownSegmentCache> =
        RefCell::new(MarkdownSegmentCache::default());
}

fn with_cached_markdown_segments<R>(input: &str, f: impl FnOnce(&[SegmentRange]) -> R) -> R {
    MARKDOWN_SEGMENT_CACHE.with(|cache| {
        if let Ok(mut cache) = cache.try_borrow_mut() {
            let segments = cache.get_or_insert(input);
            f(segments)
        } else {
            let segments = split_markdown_segment_ranges(input);
            f(&segments)
        }
    })
}

fn render_markdown_message(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    divider: egui::Color32,
    text: &str,
    actions: &mut AiPanelActions,
) {
    with_cached_markdown_segments(text, |segments| {
        if segments.is_empty() {
            ui.label(RichText::new(text).color(p.on_surface).size(11.0));
            return;
        }
        for &range in segments {
            match range.to_segment(text) {
                MessageSegment::Text(t) => {
                    for line in t.lines() {
                        let trimmed = line.trim_start();
                        if let Some(h) = trimmed.strip_prefix("### ") {
                            ui.label(RichText::new(h).color(p.secondary).strong().size(11.2));
                        } else if let Some(h) = trimmed.strip_prefix("## ") {
                            ui.label(RichText::new(h).color(p.secondary).strong().size(11.8));
                        } else if let Some(h) = trimmed.strip_prefix("# ") {
                            ui.label(RichText::new(h).color(p.primary).strong().size(12.2));
                        } else {
                            ui.label(RichText::new(line).color(p.on_surface).size(10.8));
                        }
                    }
                }
                MessageSegment::Code { lang, code } => {
                    ui.add_space(3.0);
                    egui::Frame::new()
                        .fill(p.surface_lowest)
                        .stroke(Stroke::new(1.0_f32, divider))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let lang_lbl = if lang.is_empty() { "code" } else { lang };
                                ui.monospace(RichText::new(lang_lbl).color(p.accent_cyan).size(9.5));
                                let lang_lower = lang_lbl.to_ascii_lowercase();
                                if matches!(lang_lower.as_str(), "apex" | "cls" | "trigger") {
                                    let diag_n = crate::lsp_dap::run_local_diagnostics("snippet.cls", code).len();
                                    if diag_n == 0 {
                                        ui.monospace(RichText::new("✓ SF OK").color(p.success).size(9.0));
                                    } else {
                                        ui.monospace(RichText::new(format!("⚠ {diag_n}")).color(p.warning).size(9.0));
                                    }
                                }
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Insert").on_hover_text("Insert at cursor in active editor").clicked() {
                                        actions.insert_code_to_editor = Some(code.to_string());
                                    }
                                    if ui.small_button("Copy").on_hover_text("Copy code block").clicked() {
                                        actions.copy_text = Some(code.to_string());
                                    }
                                    let lang_lower = lang_lbl.to_ascii_lowercase();
                                    if matches!(lang_lower.as_str(), "soql" | "sql")
                                        && ui.small_button("Run SOQL").on_hover_text("Open in SOQL Workbench").clicked()
                                    {
                                        actions.run_soql_code = Some(code.to_string());
                                    }
                                    if matches!(lang_lower.as_str(), "apex" | "cls")
                                        && ui.small_button("Scratchpad").on_hover_text("Load in Anonymous Apex Scratchpad").clicked()
                                    {
                                        actions.run_anon_apex_code = Some(code.to_string());
                                    }
                                    if matches!(lang_lower.as_str(), "bash" | "sh" | "pwsh" | "powershell" | "shell")
                                        && ui.small_button("Run").on_hover_text("Run in integrated PTY terminal").clicked()
                                    {
                                        actions.run_terminal_cmd = Some(code.to_string());
                                    }
                                });
                            });
                            ui.add_space(2.0);
                            ui.monospace(RichText::new(code).color(p.on_surface).size(10.2));
                        });
                    ui.add_space(3.0);
                }
            }
        }
    });
}

const SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/harness", "Switch to Bille's Agent Harness mode"),
    ("/sdd", "Switch to Harness mode with SDD flow"),
    ("/fix", "Switch to Agent mode & fix diagnostics"),
    ("/explain", "Switch to Ask mode & explain active file"),
    ("/review", "Switch to Ask mode & review code / diff"),
    ("/refactor", "Switch to Agent mode & refactor active file"),
    ("/test", "Switch to Agent mode & write tests"),
    ("/compact", "Compact older messages in thread to save tokens"),
    ("/clear", "Clear messages in current thread"),
    ("/new", "Start a new chat thread"),
];

pub fn match_slash_commands(prompt: &str) -> Vec<(&'static str, &'static str)> {
    let trimmed = prompt.trim_start();
    if !trimmed.starts_with('/') || trimmed.contains(' ') || trimmed.contains('\n') {
        return Vec::new();
    }
    let lower = trimmed.to_lowercase();
    SLASH_COMMANDS
        .iter()
        .copied()
        .filter(|(cmd, _)| cmd.starts_with(&lower))
        .collect()
}

fn apply_slash_command(
    cmd: &str,
    prompt: &mut String,
    session: &mut AgentSession,
    actions: &mut AiPanelActions,
) {
    match cmd {
        "/harness" | "/sdd" => {
            session.mode = AgentMode::Harness;
            prompt.clear();
        }
        "/fix" => {
            session.mode = AgentMode::Agent;
            *prompt = "Inspect active diagnostics and fix the issues.".to_string();
        }
        "/explain" => {
            session.mode = AgentMode::Ask;
            *prompt = "Explain how the active file works, its key symbols, and any edge cases.".to_string();
        }
        "/review" => {
            session.mode = AgentMode::Ask;
            *prompt = "Review the active file and git diff for bugs, security risks, and performance issues.".to_string();
        }
        "/refactor" => {
            session.mode = AgentMode::Agent;
            *prompt = "Refactor the active file to improve clarity, modularity, and error handling without changing behavior.".to_string();
        }
        "/test" => {
            session.mode = AgentMode::Agent;
            *prompt = "Write or update unit tests for the active file.".to_string();
        }
        "/compact" => {
            prompt.clear();
            actions.compact_thread = true;
        }
        "/clear" => {
            prompt.clear();
            actions.clear_thread = true;
        }
        "/new" => {
            prompt.clear();
            actions.new_thread = true;
        }
        _ => {}
    }
}

fn clamp_popup_selection(current: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        current.min(len - 1)
    }
}

fn step_popup_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let idx = current.min(len - 1) as isize;
    (idx + delta).rem_euclid(len as isize) as usize
}

fn apply_mention_candidate(prompt: &mut String, at_byte: usize, insert_text: &str) {
    if at_byte <= prompt.len() && prompt.is_char_boundary(at_byte) {
        prompt.replace_range(at_byte.., &format!("{insert_text} "));
    }
}

fn handle_instant_slash_command(
    prompt: &mut String,
    session: &mut AgentSession,
    actions: &mut AiPanelActions,
) -> bool {
    let trimmed = prompt.trim().to_string();
    if SLASH_COMMANDS.iter().any(|(c, _)| *c == trimmed) {
        apply_slash_command(&trimmed, prompt, session, actions);
        return true;
    }
    false
}

pub fn queued_prompt_preview(prompt: &str, max_chars: usize) -> String {
    let single_line: String = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if max_chars == 0 {
        return String::new();
    }
    let count = single_line.chars().count();
    if count <= max_chars {
        single_line
    } else {
        let truncated: String = single_line.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{truncated}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_markdown_code_blocks() {
        let md = "Here is Apex:\n```apex\nSystem.debug('hi');\n```\nDone.";
        let segs = split_markdown_segments(md);
        assert_eq!(segs.len(), 3);
        assert_eq!(
            segs[1],
            MessageSegment::Code {
                lang: "apex",
                code: "System.debug('hi');"
            }
        );
    }

    #[test]
    fn matches_slash_commands() {
        let matches = match_slash_commands("/ha");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].0, "/harness");
        assert!(match_slash_commands("hello /ha").is_empty());
    }

    #[test]
    fn extract_mentioned_workspace_files_handles_backticks_lines_markdown_and_windows_paths() {
        let known: HashSet<&str> = [
            "src/agent/ui.rs",
            "src/app/update.rs",
            "Cargo.toml",
            "force-app/main/default/classes/AccountService.cls",
        ]
        .into_iter()
        .collect();
        let text = "Check `src/agent/ui.rs:42:10`, [update](src/app/update.rs#L1476), \
                    a/Cargo.toml, and src\\agent\\ui.rs. Also see \
                    (force-app/main/default/classes/AccountService.cls).";
        let found = extract_mentioned_workspace_files(text, &known, 3);
        assert_eq!(
            found,
            vec!["src/agent/ui.rs", "src/app/update.rs", "Cargo.toml"]
        );

        let all = extract_mentioned_workspace_files(text, &known, 10);
        assert_eq!(
            all,
            vec![
                "src/agent/ui.rs",
                "src/app/update.rs",
                "Cargo.toml",
                "force-app/main/default/classes/AccountService.cls"
            ]
        );
    }

    #[test]
    fn extract_mentioned_workspace_files_ignores_unknown_and_empty() {
        let known: HashSet<&str> = ["src/main.rs"].into_iter().collect();
        assert!(extract_mentioned_workspace_files("", &known, 6).is_empty());
        assert!(extract_mentioned_workspace_files("src/main.rs", &HashSet::new(), 6).is_empty());
        assert!(extract_mentioned_workspace_files("src/main.rs", &known, 0).is_empty());
        assert!(
            extract_mentioned_workspace_files("Check src/other.rs:12 and README.md.", &known, 6)
                .is_empty()
        );
    }

    #[test]
    fn queued_prompt_preview_normalizes_whitespace_and_truncates() {
        assert_eq!(queued_prompt_preview("  run\n\tcargo   test  ", 40), "run cargo test");
        assert_eq!(queued_prompt_preview("abcdefghij", 5), "abcd…");
        assert_eq!(queued_prompt_preview("abc", 0), "");
    }

    fn make_workspace_file(rel_path: &str) -> WorkspaceFile {
        let name = rel_path.rsplit('/').next().unwrap_or(rel_path).to_string();
        WorkspaceFile {
            name,
            rel_path: rel_path.to_string(),
            abs_path: std::path::PathBuf::from(rel_path),
            kind: crate::workspace::SfFileKind::Other,
        }
    }

    #[test]
    fn agent_file_mention_cache_hits_and_invalidates_on_workspace_change() {
        let mut cache = AgentFileMentionCache::default();
        let files_v1 = vec![
            make_workspace_file("src/agent/ui.rs"),
            make_workspace_file("src/main.rs"),
        ];
        let fp1 = workspace_files_fingerprint(&files_v1);
        let msg_a = "Inspect `src/agent/ui.rs:10` and `src/app/update.rs`.";
        let msg_b = "Also check `src/main.rs`.";

        let first = cache.get_or_extract(msg_a, &files_v1, fp1, 6);
        assert_eq!(first.iter().map(|s| s.as_ref()).collect::<Vec<_>>(), vec!["src/agent/ui.rs"]);
        assert_eq!((cache.hits, cache.misses, cache.known_rebuilds), (0, 1, 1));

        // Repeat lookup for msg_a hits both caches without rebuilding known_paths.
        let second = cache.get_or_extract(msg_a, &files_v1, fp1, 6);
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!((cache.hits, cache.misses, cache.known_rebuilds), (1, 1, 1));

        // New message with same workspace reuses known_paths without rebuilding it.
        let third = cache.get_or_extract(msg_b, &files_v1, fp1, 6);
        assert_eq!(third.iter().map(|s| s.as_ref()).collect::<Vec<_>>(), vec!["src/main.rs"]);
        assert_eq!((cache.hits, cache.misses, cache.known_rebuilds), (1, 2, 1));

        // Adding a file invalidates the fingerprint and picks up the newly added path.
        let files_v2 = vec![
            make_workspace_file("src/agent/ui.rs"),
            make_workspace_file("src/main.rs"),
            make_workspace_file("src/app/update.rs"),
        ];
        let fp2 = workspace_files_fingerprint(&files_v2);
        assert_ne!(fp1, fp2);
        let fourth = cache.get_or_extract(msg_a, &files_v2, fp2, 6);
        assert_eq!(
            fourth.iter().map(|s| s.as_ref()).collect::<Vec<_>>(),
            vec!["src/agent/ui.rs", "src/app/update.rs"]
        );
        assert_eq!((cache.hits, cache.misses, cache.known_rebuilds), (1, 3, 2));
    }

    #[test]
    fn agent_file_mention_cache_evicts_lru_at_capacity() {
        let mut cache = AgentFileMentionCache::default();
        let files = vec![make_workspace_file("src/main.rs")];
        let fp = workspace_files_fingerprint(&files);

        for i in 0..=MENTION_CACHE_CAP {
            let msg = format!("Check src/main.rs item {i}");
            let res = cache.get_or_extract(&msg, &files, fp, 6);
            assert_eq!(res.len(), 1);
        }
        assert_eq!(cache.entries.len(), MENTION_CACHE_CAP);

        // Item 0 was least recently used and should have been evicted; item 1 should still hit.
        let _ = cache.get_or_extract("Check src/main.rs item 1", &files, fp, 6);
        assert_eq!(cache.hits, 1);
        let _ = cache.get_or_extract("Check src/main.rs item 0", &files, fp, 6);
        assert_eq!(cache.misses, MENTION_CACHE_CAP + 2);
    }

    #[test]
    fn chat_search_counts_case_insensitive_hits_without_overlap() {
        assert_eq!(count_case_insensitive_hits("Apex class apex APEX", "apex"), 3);
        assert_eq!(count_case_insensitive_hits("aaaa", "aa"), 2);
        assert_eq!(count_case_insensitive_hits("short", "longer_needle"), 0);
        assert_eq!(count_case_insensitive_hits("Hello world", "   "), 0);
        assert_eq!(count_case_insensitive_hits("Hello world", "missing"), 0);
        assert_eq!(count_case_insensitive_hits("Über über ÜBER", "über"), 3);
    }

    #[test]
    fn chat_search_eval_cache_hits_and_invalidates_on_query_role_or_messages_change() {
        let mut messages = vec![
            ("User".to_string(), "Inspect AccountService.cls".to_string()),
            (
                "Agent".to_string(),
                "```apex\npublic class AccountService {}\n```".to_string(),
            ),
            ("Agent".to_string(), "Done.".to_string()),
        ];
        let mut state = ChatSearchState {
            open: true,
            query: "accountservice".to_string(),
            role_filter: ChatRoleFilter::All,
            ..Default::default()
        };

        let first = state.evaluate_messages(&messages);
        assert_eq!(first.matched_msgs, 2);
        assert_eq!(first.total_hits, 2);
        assert_eq!(first.per_message_hits.as_ref(), &[Some(1), Some(1), None]);

        let second = state.evaluate_messages(&messages);
        assert!(Arc::ptr_eq(&first, &second));

        state.role_filter = ChatRoleFilter::Code;
        let role_changed = state.evaluate_messages(&messages);
        assert!(!Arc::ptr_eq(&first, &role_changed));
        assert_eq!(role_changed.matched_msgs, 1);
        assert_eq!(role_changed.total_hits, 1);
        assert_eq!(role_changed.per_message_hits.as_ref(), &[None, Some(1), None]);

        state.query = "done".to_string();
        state.role_filter = ChatRoleFilter::All;
        let query_changed = state.evaluate_messages(&messages);
        assert_eq!(query_changed.matched_msgs, 1);
        assert_eq!(query_changed.per_message_hits.as_ref(), &[None, None, Some(1)]);

        messages.push(("User".to_string(), "Done again".to_string()));
        let msgs_changed = state.evaluate_messages(&messages);
        assert_eq!(msgs_changed.matched_msgs, 2);
        assert_eq!(msgs_changed.total_hits, 2);
    }

    #[test]
    fn chat_search_filters_by_role_code_and_query() {
        let messages = vec![
            ("User".to_string(), "Please inspect AccountService.cls".to_string()),
            (
                "Agent".to_string(),
                "Here is the fix:\n```apex\npublic class AccountService {}\n```".to_string(),
            ),
            ("Agent".to_string(), "All checks passed.".to_string()),
        ];

        assert!(message_matches_chat_filter(
            &messages[0].0,
            &messages[0].1,
            "accountservice",
            ChatRoleFilter::User
        ));
        assert!(!message_matches_chat_filter(
            &messages[0].0,
            &messages[0].1,
            "",
            ChatRoleFilter::Agent
        ));
        assert!(message_matches_chat_filter(
            &messages[1].0,
            &messages[1].1,
            "public class",
            ChatRoleFilter::Code
        ));
        assert!(!message_matches_chat_filter(
            &messages[2].0,
            &messages[2].1,
            "",
            ChatRoleFilter::Code
        ));

        let (matched, hits) = summarize_chat_filter(&messages, "AccountService", ChatRoleFilter::All);
        assert_eq!((matched, hits), (2, 2));
    }

    #[test]
    fn collect_user_prompt_history_skips_non_user_empty_and_consecutive_dups() {
        let messages = vec![
            ("User".to_string(), "first prompt".to_string()),
            ("Agent".to_string(), "first reply".to_string()),
            ("User".to_string(), "   ".to_string()),
            ("User".to_string(), "second prompt".to_string()),
            ("Agent".to_string(), "second reply".to_string()),
            ("User".to_string(), "second prompt".to_string()),
            ("User".to_string(), "latest prompt".to_string()),
        ];
        let history = collect_user_prompt_history(&messages);
        assert_eq!(history, vec!["latest prompt", "second prompt", "first prompt"]);
    }

    #[test]
    fn prompt_history_steps_up_and_down_and_restores_draft() {
        let history = vec!["newest", "older", "oldest"];
        let mut state = PromptHistoryState::default();
        let mut prompt = "my unsent draft".to_string();

        assert!(state.step_up(&mut prompt, &history));
        assert_eq!(prompt, "newest");
        assert_eq!(state.active_idx, Some(0));

        assert!(state.step_up(&mut prompt, &history));
        assert_eq!(prompt, "older");
        assert_eq!(state.active_idx, Some(1));

        assert!(state.step_up(&mut prompt, &history));
        assert_eq!(prompt, "oldest");
        assert_eq!(state.active_idx, Some(2));

        // Clamped at oldest
        assert!(!state.step_up(&mut prompt, &history));
        assert_eq!(prompt, "oldest");

        // Step down back to newest, then restore draft
        assert!(state.step_down(&mut prompt, &history));
        assert_eq!(prompt, "older");
        assert!(state.step_down(&mut prompt, &history));
        assert_eq!(prompt, "newest");
        assert!(state.step_down(&mut prompt, &history));
        assert_eq!(prompt, "my unsent draft");
        assert_eq!(state.active_idx, None);
    }

    #[test]
    fn prompt_history_exits_on_edit_or_thread_switch() {
        let history = vec!["prev prompt"];
        let mut state = PromptHistoryState::default();
        state.sync_with_thread_and_prompt("thread-1", "");
        let mut prompt = String::new();

        assert!(state.step_up(&mut prompt, &history));
        assert_eq!(prompt, "prev prompt");

        // Editing recalled text exits history browsing
        prompt.push_str(" edited");
        state.sync_with_thread_and_prompt("thread-1", &prompt);
        assert_eq!(state.active_idx, None);

        // Switching threads clears history state
        let mut prompt2 = "draft".to_string();
        assert!(state.step_up(&mut prompt2, &history));
        assert_eq!(state.active_idx, Some(0));
        state.sync_with_thread_and_prompt("thread-2", &prompt2);
        assert_eq!(state.active_idx, None);
        assert_eq!(state.thread_id, "thread-2");
    }
}

fn message_has_code_block(text: &str) -> bool {
    text.contains("```")
}

fn count_case_insensitive_hits(haystack: &str, needle: &str) -> usize {
    let trimmed = needle.trim();
    if trimmed.is_empty() || haystack.is_empty() {
        return 0;
    }
    if haystack.is_ascii() && trimmed.is_ascii() {
        let hay = haystack.as_bytes();
        let pat = trimmed.as_bytes();
        let plen = pat.len();
        if hay.len() < plen {
            return 0;
        }
        let mut count = 0usize;
        let mut i = 0usize;
        let end = hay.len() - plen;
        while i <= end {
            if hay[i..i + plen].eq_ignore_ascii_case(pat) {
                count += 1;
                i += plen;
            } else {
                i += 1;
            }
        }
        return count;
    }
    let hay_lower = haystack.to_lowercase();
    let needle_lower = trimmed.to_lowercase();
    hay_lower.match_indices(&needle_lower).count()
}

fn evaluate_chat_message_filter(
    role: &str,
    text: &str,
    query: &str,
    role_filter: ChatRoleFilter,
) -> Option<usize> {
    let role_ok = match role_filter {
        ChatRoleFilter::All => true,
        ChatRoleFilter::User => role == "User",
        ChatRoleFilter::Agent => role != "User",
        ChatRoleFilter::Code => message_has_code_block(text),
    };
    if !role_ok {
        return None;
    }
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    let text_hits = count_case_insensitive_hits(text, trimmed);
    if text_hits > 0 || count_case_insensitive_hits(role, trimmed) > 0 {
        Some(text_hits)
    } else {
        None
    }
}

#[cfg(test)]
fn message_matches_chat_filter(
    role: &str,
    text: &str,
    query: &str,
    role_filter: ChatRoleFilter,
) -> bool {
    evaluate_chat_message_filter(role, text, query, role_filter).is_some()
}

fn chat_search_cache_key(
    messages: &[(String, String)],
    query: &str,
    role_filter: ChatRoleFilter,
) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let role_tag: u8 = match role_filter {
        ChatRoleFilter::All => 0,
        ChatRoleFilter::User => 1,
        ChatRoleFilter::Agent => 2,
        ChatRoleFilter::Code => 3,
    };
    hash = fnv1a_bytes(hash, &[role_tag]);
    let trimmed = query.trim();
    hash = fnv1a_bytes(hash, &trimmed.len().to_le_bytes());
    hash = fnv1a_bytes(hash, trimmed.as_bytes());
    hash = fnv1a_bytes(hash, &messages.len().to_le_bytes());
    for (role, text) in messages {
        hash = fnv1a_bytes(hash, &role.len().to_le_bytes());
        hash = fnv1a_bytes(hash, role.as_bytes());
        hash = fnv1a_bytes(hash, &text.len().to_le_bytes());
        hash = fnv1a_bytes(hash, text.as_bytes());
    }
    hash
}

fn build_chat_search_eval(
    key: u64,
    messages: &[(String, String)],
    query: &str,
    role_filter: ChatRoleFilter,
) -> ChatSearchEval {
    let mut matched_msgs = 0usize;
    let mut total_hits = 0usize;
    let mut per_message_hits = Vec::with_capacity(messages.len());
    for (role, text) in messages {
        let res = evaluate_chat_message_filter(role, text, query, role_filter);
        if let Some(hits) = res {
            matched_msgs += 1;
            total_hits += hits;
        }
        per_message_hits.push(res);
    }
    ChatSearchEval {
        key,
        matched_msgs,
        total_hits,
        per_message_hits: Arc::from(per_message_hits),
    }
}

#[cfg(test)]
fn summarize_chat_filter(
    messages: &[(String, String)],
    query: &str,
    role_filter: ChatRoleFilter,
) -> (usize, usize) {
    let mut matched_msgs = 0usize;
    let mut total_hits = 0usize;
    for (role, text) in messages {
        if let Some(hits) = evaluate_chat_message_filter(role, text, query, role_filter) {
            matched_msgs += 1;
            total_hits += hits;
        }
    }
    (matched_msgs, total_hits)
}

fn render_chat_search_bar(
    ui: &mut egui::Ui,
    p: CobaltForgePalette,
    divider: egui::Color32,
    messages: &[(String, String)],
    search_state: &mut ChatSearchState,
) {
    egui::Frame::new()
        .fill(p.surface_low)
        .stroke(Stroke::new(1.0_f32, divider))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                crate::ui::icons::icon(ui, crate::ui::icons::UiIcon::Search, 12.0, p.accent_cyan);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut search_state.query)
                        .desired_width((ui.available_width() - 32.0).max(120.0))
                        .hint_text("Search messages, code, or paths..."),
                );
                if search_state.focus_requested {
                    resp.request_focus();
                    search_state.focus_requested = false;
                }
                if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    if !search_state.query.is_empty() {
                        search_state.query.clear();
                    } else {
                        search_state.open = false;
                        search_state.reset_filter();
                    }
                }
                if ui
                    .small_button("×")
                    .on_hover_text(if search_state.query.is_empty() {
                        "Close search bar (Esc)"
                    } else {
                        "Clear search query (Esc)"
                    })
                    .clicked()
                {
                    if search_state.query.is_empty() {
                        search_state.open = false;
                        search_state.reset_filter();
                    } else {
                        search_state.query.clear();
                    }
                }
            });

            ui.add_space(3.0);
            ui.horizontal(|ui| {
                for filter in [
                    ChatRoleFilter::All,
                    ChatRoleFilter::User,
                    ChatRoleFilter::Agent,
                    ChatRoleFilter::Code,
                ] {
                    let selected = search_state.role_filter == filter;
                    if ui.selectable_label(selected, filter.label()).clicked() {
                        search_state.role_filter = filter;
                    }
                }

                if search_state.is_filter_active() {
                    let eval = search_state.evaluate_messages(messages);
                    let matched = eval.matched_msgs;
                    let hits = eval.total_hits;
                    let total = messages.len();
                    let summary = if hits > 0 {
                        format!("{matched}/{total} · {hits} hits")
                    } else {
                        format!("{matched}/{total} msgs")
                    };
                    let col = if matched > 0 { p.accent_cyan } else { p.warning };
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.monospace(RichText::new(summary).color(col).size(9.5));
                    });
                }
            });
        });
}

#[derive(Clone, Debug, Default)]
struct PromptHistoryState {
    thread_id: String,
    active_idx: Option<usize>,
    saved_draft: String,
    recalled_text: String,
}

impl PromptHistoryState {
    fn clear(&mut self) {
        self.active_idx = None;
        self.saved_draft.clear();
        self.recalled_text.clear();
    }

    fn sync_with_thread_and_prompt(&mut self, thread_id: &str, current_prompt: &str) {
        if self.thread_id != thread_id {
            self.thread_id = thread_id.to_string();
            self.clear();
            return;
        }
        if self.active_idx.is_some() && current_prompt != self.recalled_text {
            self.clear();
        }
    }

    fn step_up(&mut self, current_prompt: &mut String, history: &[&str]) -> bool {
        if history.is_empty() {
            return false;
        }
        let next_idx = match self.active_idx {
            None => {
                self.saved_draft = current_prompt.clone();
                0
            }
            Some(i) => (i + 1).min(history.len() - 1),
        };
        if self.active_idx == Some(next_idx) {
            return false;
        }
        let recalled = history[next_idx];
        self.active_idx = Some(next_idx);
        self.recalled_text = recalled.to_string();
        *current_prompt = self.recalled_text.clone();
        true
    }

    fn step_down(&mut self, current_prompt: &mut String, history: &[&str]) -> bool {
        let Some(i) = self.active_idx else {
            return false;
        };
        if i == 0 {
            *current_prompt = std::mem::take(&mut self.saved_draft);
            self.active_idx = None;
            self.recalled_text.clear();
            return true;
        }
        let next_idx = i - 1;
        if let Some(&recalled) = history.get(next_idx) {
            self.active_idx = Some(next_idx);
            self.recalled_text = recalled.to_string();
            *current_prompt = self.recalled_text.clone();
            true
        } else {
            self.clear();
            false
        }
    }

    fn restore_draft(&mut self, current_prompt: &mut String) -> bool {
        if self.active_idx.is_some() {
            *current_prompt = std::mem::take(&mut self.saved_draft);
            self.active_idx = None;
            self.recalled_text.clear();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod cycle_9_11_tests {
    use super::*;

    #[test]
    fn split_markdown_segment_ranges_handles_edge_cases() {
        let cases = [
            "",
            "   \n\t  ",
            "Plain text without any fences.\nSecond line.",
            "Intro æøå\r\n``` rust \r\nfn main() {}\r\n```\r\nMiddle\n```\nunlabeled\n```\nEnd",
            "Unclosed fence:\n```apex\nSystem.debug(1);\n",
            "```singleline```",
        ];

        for input in cases {
            let segs = split_markdown_segments(input);
            let ranges = split_markdown_segment_ranges(input);
            let reconstructed: Vec<_> = ranges.iter().map(|r| r.to_segment(input)).collect();
            assert_eq!(reconstructed, segs, "mismatch for input: {input:?}");
        }
    }

    #[test]
    fn markdown_segment_cache_hits_and_evicts_lru() {
        let mut cache = MarkdownSegmentCache::default();
        let msg = "Header\n```rust\nlet x = 1;\n```\nFooter";

        let first = cache.get_or_insert(msg).to_vec();
        assert_eq!(cache.misses, 1);
        assert_eq!(cache.hits, 0);

        let second = cache.get_or_insert(msg).to_vec();
        assert_eq!(cache.misses, 1);
        assert_eq!(cache.hits, 1);
        assert_eq!(first, second);

        // Fill cache beyond capacity while keeping `msg` hot at the end.
        for i in 0..MARKDOWN_CACHE_CAPACITY {
            let item = format!("Message #{i}\n```txt\nline {i}\n```");
            let _ = cache.get_or_insert(&item);
            if i == 10 {
                // Touch `msg` so it is newer than the earliest inserted items and survives eviction.
                let _ = cache.get_or_insert(msg);
            }
        }

        assert_eq!(cache.entries.len(), MARKDOWN_CACHE_CAPACITY);
        let hits_before = cache.hits;
        let _ = cache.get_or_insert(msg);
        assert_eq!(cache.hits, hits_before + 1, "hot entry should remain cached");
    }

    #[test]
    fn step_popup_selection_wraps_and_handles_empty() {
        assert_eq!(step_popup_selection(0, 0, 1), 0);
        assert_eq!(step_popup_selection(0, 0, -1), 0);
        assert_eq!(step_popup_selection(0, 4, 1), 1);
        assert_eq!(step_popup_selection(3, 4, 1), 0);
        assert_eq!(step_popup_selection(0, 4, -1), 3);
        assert_eq!(step_popup_selection(2, 4, -1), 1);
        assert_eq!(step_popup_selection(99, 4, 1), 0);
    }

    #[test]
    fn clamp_popup_selection_bounds_index() {
        assert_eq!(clamp_popup_selection(5, 0), 0);
        assert_eq!(clamp_popup_selection(0, 3), 0);
        assert_eq!(clamp_popup_selection(5, 3), 2);
    }

    #[test]
    fn apply_mention_candidate_replaces_active_token() {
        let mut prompt = "Inspect @prob".to_string();
        let at_byte = prompt.rfind('@').unwrap();
        apply_mention_candidate(&mut prompt, at_byte, "@problems");
        assert_eq!(prompt, "Inspect @problems ");

        // Out-of-bounds byte offset is safely ignored
        let before = prompt.clone();
        apply_mention_candidate(&mut prompt, 999, "@diff");
        assert_eq!(prompt, before);
    }
}

fn collect_user_prompt_history(messages: &[(String, String)]) -> Vec<&str> {
    let mut history = Vec::new();
    for (role, text) in messages.iter().rev() {
        if role != "User" || text.trim().is_empty() {
            continue;
        }
        if history.last().copied() == Some(text.as_str()) {
            continue;
        }
        history.push(text.as_str());
    }
    history
}
