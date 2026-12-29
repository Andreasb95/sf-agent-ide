use super::*;

impl SfAgentIdeApp {
    pub(super) fn drain_bridge_events(&mut self, ctx: &egui::Context) {
        let mut needs_fs_refresh = false;
        let mut processed = 0usize;
        while let Ok(ev) = self.rx.try_recv() {
            processed += 1;
            match ev {
                BridgeEvent::LogLine(line) => self.logs.push(line),
                BridgeEvent::OrgsLoaded(orgs) => {
                    let count = orgs.len();
                    let was_manual = self.busy_task.as_deref() == Some("sf org list");
                    let had_none = self.orgs.is_empty();
                    if self.selected_org.is_empty()
                        && let Some(chosen) = orgs
                            .iter()
                            .find(|o| o.is_default_username)
                            .or_else(|| orgs.first())
                    {
                        self.selected_org = chosen.display_name().to_string();
                        self.persisted_state.selected_org = Some(self.selected_org.clone());
                    }
                    self.persisted_state.cached_orgs = orgs.clone();
                    save_ide_state(&self.persisted_state);
                    self.orgs = orgs;
                    if was_manual || had_none {
                        self.toast(ToastKind::Success, "Salesforce Orgs", format!("Discovered {count} org(s)"));
                    }
                }
                BridgeEvent::DeployValidated(job_id) => {
                    self.toast(ToastKind::Success, "Validate OK", format!("Job {job_id} ready for Quick Deploy"));
                    self.validated_job_id = Some(job_id);
                }
                BridgeEvent::DeployWorkflowFinished(record) => {
                    self.deploy_workflow.in_progress = false;
                    self.deploy_workflow.live_output.push(record.output_log.clone());
                    let ok = record.succeeded;
                    let summary = format!("{} {} ({})", record.timestamp_label, record.target_org, if ok { "OK" } else { "Failed" });
                    self.deploy_workflow.active_result = Some(record.clone());
                    self.deploy_workflow.step = DeployStep::Result;
                    self.persisted_state.deployment_history.insert(0, record);
                    if self.persisted_state.deployment_history.len() > 20 {
                        self.persisted_state.deployment_history.truncate(20);
                    }
                    save_ide_state(&self.persisted_state);
                    self.toast(
                        if ok { ToastKind::Success } else { ToastKind::Error },
                        "Deployment Workflow",
                        summary,
                    );
                }
                BridgeEvent::DebugLogsLoaded(entries) => {
                    let count = entries.len();
                    self.sf_debug_logs = entries;
                    let target_org = self
                        .apex_exec_logs_target_org
                        .clone()
                        .unwrap_or_else(|| self.selected_org.clone());
                    let tab_id = "debug-logs-list".to_string();
                    if let Some(existing) = self.apex_exec_tabs.iter_mut().find(|t| t.id == tab_id) {
                        existing.target_org = target_org;
                    } else {
                        self.apex_exec_tabs.push(ApexExecutionTab {
                            id: tab_id.clone(),
                            title: format!("Debug Logs ({count})"),
                            kind: ApexExecutionTabKind::LogsList,
                            source_rel_path: None,
                            target_org,
                            raw_output: String::new(),
                            parsed: None,
                            log_id: None,
                            pinned: false,
                        });
                    }
                    if let Some(existing) = self.apex_exec_tabs.iter_mut().find(|t| t.id == tab_id) {
                        existing.title = format!("Debug Logs ({count})");
                    }
                    self.active_apex_exec_tab = tab_id;
                    self.bottom_tab = BottomTab::ApexExecution;
                    self.show_terminal = true;
                    self.toast(ToastKind::Info, "Debug Logs", format!("Loaded {count} log(s)"));
                }
                BridgeEvent::BlameLoaded { path, lines } => {
                    self.active_blame = Some((path, lines));
                }
                BridgeEvent::CloneFinished { target_dir, ok, message } => {
                    self.toast(if ok { ToastKind::Success } else { ToastKind::Error }, "Git Clone", message);
                    if ok && target_dir.exists() {
                        self.welcome_clone_url.clear();
                        self.switch_workspace(target_dir);
                    }
                }
                BridgeEvent::LspStatusChanged { lang_id, running, message } => {
                    self.language_registry.set_status(
                        &lang_id,
                        if running {
                            LanguageServerStatus::Running
                        } else {
                            LanguageServerStatus::Error(message)
                        },
                    );
                }
                BridgeEvent::SoqlLoaded(res) => {
                    let total = res.total_size;
                    let active_rel = self.open_buffers.get(self.active_tab).map(|b| b.file.rel_path.clone());
                    let title = active_rel
                        .as_deref()
                        .and_then(|r| r.rsplit('/').next())
                        .unwrap_or("SOQL")
                        .to_string();
                    let target_org = self
                        .soql_target_org
                        .clone()
                        .unwrap_or_else(|| self.selected_org.clone());
                    let query = self
                        .open_buffers
                        .get(self.active_tab)
                        .filter(|b| b.file.rel_path.ends_with(".soql") || b.is_scratchpad)
                        .map(|b| b.buf.text_cache.clone())
                        .unwrap_or_else(|| self.soql_query.clone());
                    let mut updated = false;
                    if self.soql_reuse_tab
                        && let Some(tab) = self.soql_result_tabs.iter_mut().find(|t| !t.pinned && (t.id == self.active_soql_tab || t.source_rel_path == active_rel)) {
                            tab.title = title.clone();
                            tab.query = query.clone();
                            tab.result = Some(res.clone());
                            tab.target_org = target_org.clone();
                            tab.is_tooling = self.soql_use_tooling;
                            self.active_soql_tab = tab.id.clone();
                            updated = true;
                        }
                    if !updated {
                        let run_num = self.soql_result_tabs.len() + 1;
                        let id = format!("soql-{run_num}-{}", (self.last_time * 1000.0) as u64);
                        self.soql_result_tabs.push(SoqlResultTab {
                            id: id.clone(),
                            title: format!("{title} (#{run_num})"),
                            source_rel_path: active_rel,
                            query,
                            result: Some(res.clone()),
                            target_org,
                            is_tooling: self.soql_use_tooling,
                            pinned: false,
                        });
                        if self.soql_result_tabs.len() > 20
                            && let Some(pos) = self.soql_result_tabs.iter().position(|t| !t.pinned) {
                                self.soql_result_tabs.remove(pos);
                            }
                        self.active_soql_tab = id;
                    }
                    self.soql_result = Some(res);
                    self.bottom_tab = BottomTab::ApexSoql;
                    self.show_terminal = true;
                    self.toast(ToastKind::Success, "SOQL Query", format!("{total} record(s) returned"));
                }
                BridgeEvent::ApexLineCoverageLoaded(map) => {
                    let count = map.len();
                    self.apex_line_coverage = map;
                    self.toast(
                        ToastKind::Success,
                        "Coverage",
                        format!("Loaded line coverage for {count} Apex class(es)"),
                    );
                }
                BridgeEvent::AsyncJobsLoaded(rows) => {
                    let count = rows.len();
                    self.async_jobs = rows;
                    self.toast(ToastKind::Info, "Async Jobs", format!("Loaded {count} AsyncApexJob(s)"));
                }
                BridgeEvent::AsyncJobAborted { job_id, message } => {
                    self.toast(ToastKind::Success, "Async Job Aborted", message);
                    self.async_jobs.retain(|j| j.id != job_id);
                }
                BridgeEvent::SObjectDescribed { sobject, fields } => {
                    let count = fields.len();
                    self.sync_schema_cache_for_selected_org();
                    self.schema_cache.upsert_from_field_info(&sobject, &fields);
                    let _ = self.schema_cache.save_default();
                    self.cached_context_budget = None;
                    self.described_sobject_name = sobject.clone();
                    self.describe_fields = fields;
                    self.left_tab = LeftTab::SfDevTools;
                    self.sf_devtool_tab = SfDevToolTab::Describe;
                    self.toast(ToastKind::Success, "Describe", format!("{sobject}: {count} field(s) cached"));
                }
                BridgeEvent::AnonApexOutput(out) => {
                    let parsed = crate::sf_debug_center::parse_apex_execution_log(&out);
                    if !parsed.execution_tree.is_empty() {
                        self.anon_log_filter = "Tree".to_string();
                    }
                    self.push_apex_execution_tab(out, Some(parsed));
                    self.toast(ToastKind::Info, "Anonymous Apex", "Execution finished");
                }
                BridgeEvent::WorkspacePicked(path) => {
                    self.switch_workspace(path);
                }
                BridgeEvent::FolderPicked { purpose, path } => {
                    let s = path.to_string_lossy().to_string();
                    match purpose {
                        FolderPickPurpose::NewProjectParent => self.new_project_parent = s,
                        FolderPickPurpose::CloneTarget => self.clone_modal_parent = s,
                    }
                }
                BridgeEvent::ProjectCreated { project_dir, entry_file, note } => {
                    self.new_project_creating = false;
                    self.new_project_open = false;
                    self.new_project_error = None;
                    self.toast(ToastKind::Success, "New Project", note);
                    self.switch_workspace(project_dir.clone());
                    if let Some(entry) = entry_file
                        && entry.exists() {
                            let rel = entry
                                .strip_prefix(&project_dir)
                                .unwrap_or(&entry)
                                .to_string_lossy()
                                .replace('\\', "/");
                            let name = entry
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("file")
                                .to_string();
                            let kind = SfFileKind::from_path(&entry);
                            self.open_file(WorkspaceFile {
                                name,
                                rel_path: rel,
                                abs_path: entry,
                                kind,
                            });
                        }
                }
                BridgeEvent::ProjectCreateFailed(err) => {
                    self.new_project_creating = false;
                    self.new_project_error = Some(err.clone());
                    self.toast(ToastKind::Error, "New Project", err);
                }
                BridgeEvent::GitRefreshed | BridgeEvent::FilesChanged => {
                    needs_fs_refresh = true;
                    for buf in &mut self.open_buffers {
                        if buf.is_scratchpad {
                            continue;
                        }
                        if let Ok(disk) = std::fs::read_to_string(&buf.file.abs_path)
                            && disk != buf.buf.text_cache
                        {
                            if !buf.dirty {
                                let prev = buf.buf.text_cache.clone();
                                buf.buf.text_cache = disk;
                                buf.buf.apply_edit(prev);
                                buf.symbols = crate::editor::extract_symbols(&buf.buf.text_cache, &buf.file.kind);
                            } else {
                                buf.disk_changed_prompt = true;
                            }
                        }
                    }
                }
                BridgeEvent::DiffLoaded { path, diff } => {
                    self.active_diff = Some((path, diff));
                }
                BridgeEvent::SearchResults(results) => {
                    let n = results.len();
                    self.global_results = results;
                    self.toast(ToastKind::Info, "Search", format!("{n} match(es) found"));
                }
                BridgeEvent::TestSuiteUpdated { framework, results, coverage } => {
                    let passed = results.iter().filter(|r| r.status == TestStatus::Passed).count();
                    let failed = results.iter().filter(|r| r.status == TestStatus::Failed).count();
                    for res in results {
                        let mut matched = false;
                        for suite in &mut self.test_suites {
                            if suite.framework != framework {
                                continue;
                            }
                            if let Some(node) = suite.tests.iter_mut().find(|t| {
                                t.id.eq_ignore_ascii_case(&res.id)
                                    || (t.name.eq_ignore_ascii_case(&res.name)
                                        && (suite.name.eq_ignore_ascii_case(&res.suite_name)
                                            || res.rel_path.ends_with(&suite.rel_path)))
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
                            if let Some(suite) = self
                                .test_suites
                                .iter_mut()
                                .find(|s| s.name == res.suite_name && s.framework == framework)
                            {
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
                    self.toast(
                        if failed > 0 { ToastKind::Warning } else { ToastKind::Success },
                        "Test Suite",
                        format!("{passed} passed · {failed} failed"),
                    );
                }
                BridgeEvent::AgentStep(step) => {
                    let sess = self.agent_sessions.active_mut();
                    if let Some(existing) = sess.steps.iter_mut().find(|s| s.role == step.role) {
                        *existing = step;
                    } else {
                        sess.steps.push(step);
                    }
                }
                BridgeEvent::AgentStreamDelta { session_id, delta } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.streaming_buffer.push_str(&delta);
                    }
                }
                BridgeEvent::AgentTimelineUpdate { session_id, title, steps } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.title = title;
                        sess.timeline = steps;
                    }
                }
                BridgeEvent::AgentToolCall {
                    session_id,
                    call_id,
                    tool_name,
                    args_summary,
                    requires_approval,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.tool_activities.push(ToolActivityItem {
                            call_id: call_id.clone(),
                            tool_name: tool_name.clone(),
                            args_summary: args_summary.clone(),
                            status: if requires_approval { "awaiting_approval".to_string() } else { "running".to_string() },
                            result_summary: String::new(),
                        });
                        sess.push_timeline_entry(AgentTimelineEntry {
                            timestamp: String::new(),
                            role: "agent".to_string(),
                            package_id: None,
                            kind: "tool".to_string(),
                            title: tool_name.clone(),
                            detail: args_summary.clone(),
                            status: "running".to_string(),
                            duration_ms: None,
                        });
                        if requires_approval {
                            sess.pending_tool_approval = Some(PendingToolApproval {
                                call_id,
                                tool_name,
                                args_summary,
                            });
                        }
                    }
                }
                BridgeEvent::AgentToolResult {
                    session_id,
                    call_id,
                    tool_name,
                    ok,
                    summary,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        if sess.pending_tool_approval.as_ref().is_some_and(|p| p.call_id == call_id) {
                            sess.pending_tool_approval = None;
                        }
                        if let Some(item) = sess.tool_activities.iter_mut().find(|t| t.call_id == call_id) {
                            item.status = if ok { "ok".to_string() } else { "err".to_string() };
                            item.result_summary = summary.clone();
                        }
                        sess.push_timeline_entry(AgentTimelineEntry {
                            timestamp: String::new(),
                            role: "agent".to_string(),
                            package_id: None,
                            kind: "tool".to_string(),
                            title: tool_name,
                            detail: summary,
                            status: if ok { "done".to_string() } else { "error".to_string() },
                            duration_ms: None,
                        });
                    }
                }
                BridgeEvent::AgentProposedChanges {
                    session_id,
                    title,
                    patches,
                    verify_command,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.pending_changeset = Some(AgentChangeSet {
                            title,
                            patches,
                            verify_command,
                            expanded_files: HashSet::new(),
                        });
                    }
                }
                BridgeEvent::AgentTurnFinished {
                    session_id,
                    ok,
                    reply,
                    error,
                    usage_tokens,
                } => {
                    self.active_agent_handle = None;
                    if self.active_harness_gate.take().is_some() {
                        self.logs.push(
                            "[harness:gate] Cleared pending gate after run finished.".to_string(),
                        );
                    }
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.total_tokens += usage_tokens;
                        let buffered = std::mem::take(&mut sess.streaming_buffer);
                        let final_msg = reply.filter(|s| !s.trim().is_empty()).unwrap_or(buffered);
                        if !final_msg.trim().is_empty() {
                            sess.messages.push(("Agent Chat".to_string(), final_msg));
                        }
                        if let Some(err) = error {
                            sess.messages.push(("Agent Chat (Error)".to_string(), err));
                        }
                        let has_pending = sess.pending_changeset.is_some();
                        for (i, (_, st)) in sess.timeline.iter_mut().enumerate() {
                            if !ok {
                                if *st == "running" {
                                    *st = "failed".to_string();
                                }
                            } else if i <= 1 {
                                *st = "done".to_string();
                            } else if i == 2 {
                                *st = if has_pending { "running".to_string() } else { "done".to_string() };
                            } else if !has_pending {
                                *st = "done".to_string();
                            }
                        }
                        if ok
                            && !has_pending
                            && self.active_harness_gate.is_none()
                            && !sess.queued_prompts.is_empty()
                        {
                            self.pending_queued_dispatch_session = Some(session_id.clone());
                        }
                    }
                    self.agent_sessions.save_for_workspace(&self.workspace_root);
                }
                BridgeEvent::InlineAiReady {
                    target_file,
                    anchor_line,
                    proposed_slice,
                    proposed_full,
                } => {
                    if self.inline_ai.open && self.inline_ai.target_file == target_file && self.inline_ai.anchor_line == anchor_line {
                        self.inline_ai.generating = false;
                        self.inline_ai.proposed_slice = Some(proposed_slice);
                        self.inline_ai.proposed_full = Some(proposed_full);
                    }
                }
                BridgeEvent::GhostSuggestionReady {
                    target_file,
                    char_idx,
                    text,
                } => {
                    if let Some(buf) = self.open_buffers.get(self.active_tab)
                        && buf.file.rel_path == target_file && buf.cursor_char_idx == char_idx {
                            self.ghost_suggestion = Some(GhostSuggestion {
                                target_file,
                                char_idx,
                                text,
                            });
                        }
                }
                BridgeEvent::AiConnectionTestResult { ok, message } => {
                    self.toast(
                        if ok { ToastKind::Success } else { ToastKind::Error },
                        "AI Provider",
                        message,
                    );
                }
                BridgeEvent::SfError { title, message } => {
                    let short: String = message.chars().take(160).collect();
                    self.logs.push(format!("[sf] {title}: {message}"));
                    self.toast(ToastKind::Error, &title, short);
                }
                BridgeEvent::DeployListScanned { items } => {
                    self.deploy_list_items = items;
                }
                BridgeEvent::OrgMetadataListed { rows } => {
                    let n = rows.len();
                    self.org_metadata_rows = rows;
                    self.toast(ToastKind::Info, "Org Metadata", format!("Loaded {n} item(s)."));
                }
                BridgeEvent::OrgDiffLoaded {
                    rel_path,
                    local_content,
                    org_content,
                    org_modified_by,
                    org_modified_date,
                } => {
                    self.org_diff_modal = Some(OrgDiffModalState {
                        rel_path,
                        local_content,
                        org_content,
                        org_modified_by,
                        org_modified_date,
                    });
                }
                BridgeEvent::ConflictDetected(conflict) => {
                    self.active_conflict = Some(conflict);
                }
                BridgeEvent::AnonApexParsed { raw_output, parsed } => {
                    self.push_apex_execution_tab(raw_output, Some(parsed));
                }
                BridgeEvent::TraceFlagsLoaded(flags) => {
                    self.trace_flags = flags;
                }
                BridgeEvent::OrgUsersLoaded(users) => {
                    self.org_users_results = users;
                }
                BridgeEvent::ApexClassesLoaded(_classes) => {}
                BridgeEvent::RestExplorerResult { status_label, body } => {
                    self.rest_status = status_label;
                    self.rest_response = body;
                }
                BridgeEvent::PlatformEventPublished(msg) => {
                    self.platform_event_status = msg;
                }
                BridgeEvent::SObjectNamesLoaded(names) => {
                    let n = names.len();
                    self.cached_sobject_names = names;
                    self.toast(ToastKind::Success, "SObject Index", format!("Cached {n} SObjects."));
                }
                BridgeEvent::RestExplorerDiscovered {
                    sobjects,
                    root_resources,
                    custom_endpoints,
                } => {
                    let n_obj = sobjects.len();
                    let n_cust = custom_endpoints.len();
                    self.rest_sobjects = sobjects;
                    self.rest_root_resources = root_resources;
                    self.rest_custom_endpoints = custom_endpoints;
                    self.toast(
                        ToastKind::Info,
                        "REST Explorer",
                        format!("Loaded {n_obj} SObjects & {n_cust} custom endpoint(s)."),
                    );
                }
                BridgeEvent::RestSampleBodyLoaded { sobject, body } => {
                    self.rest_body = body;
                    self.toast(
                        ToastKind::Success,
                        "SObject Fields",
                        format!("Loaded sample JSON fields for {sobject}"),
                    );
                }
                BridgeEvent::PlatformEventsDiscovered(events) => {
                    let n = events.len();
                    let first_name = events.first().map(|e| e.name.clone());
                    self.pe_events = events;
                    if self.platform_event_name.is_empty()
                        && let Some(ev) = first_name
                    {
                        self.platform_event_name = ev.clone();
                        if !self.selected_org.is_empty() {
                            crate::harness_bridge::spawn_sf_describe_platform_event(
                                self.tx.clone(),
                                self.selected_org.clone(),
                                ev,
                            );
                        }
                    }
                    self.toast(
                        ToastKind::Info,
                        "Platform Events",
                        format!("Discovered {n} Platform Event(s)."),
                    );
                }
                BridgeEvent::PlatformEventDescribed {
                    event_name,
                    fields,
                    json_template,
                    apex_template,
                } => {
                    self.platform_event_name = event_name;
                    self.pe_field_values.clear();
                    for f in &fields {
                        self.pe_field_values.insert(f.name.clone(), String::new());
                    }
                    self.pe_fields = fields;
                    self.platform_event_payload = json_template;
                    self.pe_apex_payload = apex_template;
                }
                BridgeEvent::PrettierFormatted { rel_path, formatted } => {
                    if let Some(buf) = self.open_buffers.iter_mut().find(|b| b.file.rel_path == rel_path) {
                        let before = buf.buf.text_cache.clone();
                        buf.buf.text_cache = formatted;
                        buf.buf.apply_edit(before);
                        buf.dirty = true;
                    }
                    self.toast(ToastKind::Success, "Prettier Apex", format!("Formatted {rel_path}"));
                }
                BridgeEvent::PrettierOutput(msg) => {
                    self.prettier_output = msg;
                }
                BridgeEvent::OrgFieldsLoaded { .. } => {}
                BridgeEvent::HarnessGateRequest(req) => {
                    let input_text = req.default_value.clone().unwrap_or_default();
                    self.logs.push(format!("[harness:gate] {} ({:?})", req.title, req.kind));
                    self.active_harness_gate = Some(HarnessGateModalState {
                        req,
                        input_text,
                        feedback_text: String::new(),
                        minimized: false,
                    });
                }
                BridgeEvent::HarnessGateResolved { gate_id } => {
                    if self.active_harness_gate.as_ref().is_some_and(|g| g.req.gate_id == gate_id) {
                        self.active_harness_gate = None;
                    }
                }
                BridgeEvent::HarnessCycleUpdate {
                    session_id,
                    cycle,
                    max_cycles,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.harness_cycle = Some((cycle, max_cycles));
                    }
                }
                BridgeEvent::HarnessPackageUpdate {
                    session_id,
                    package_id,
                    kind,
                    title,
                    specialty,
                    status,
                    cycle,
                    error_summary,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        if let Some(existing) = sess
                            .harness_packages
                            .iter_mut()
                            .find(|p| p.package_id == package_id)
                        {
                            existing.status = status;
                            existing.cycle = cycle;
                            existing.error_summary = error_summary;
                        } else {
                            sess.harness_packages.push(HarnessPackageItem {
                                package_id,
                                kind,
                                title,
                                specialty,
                                status,
                                cycle,
                                error_summary,
                            });
                        }
                    }
                }
                BridgeEvent::HarnessSpecsLoaded(specs) => {
                    let count = specs.len();
                    self.harness_specs = specs;
                    self.harness_checkpoints = list_harness_checkpoints_local(&self.workspace_root);
                    self.toast(
                        ToastKind::Info,
                        "Bille's Agent Harness",
                        format!("Loaded {count} saved spec(s)."),
                    );
                }
                BridgeEvent::HarnessSpecUpserted(spec) => {
                    if let Some(existing) = self.harness_specs.iter_mut().find(|s| s.id == spec.id) {
                        *existing = spec;
                    } else {
                        self.harness_specs.insert(0, spec);
                    }
                }
                BridgeEvent::HarnessCheckpointsLoaded(cps) => {
                    self.harness_checkpoints = cps;
                }
                BridgeEvent::CodeIndexReady(idx) => {
                    self.code_index = idx;
                }
                BridgeEvent::HarnessStatusUpdate {
                    session_id,
                    stage_index,
                    message,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.harness_stage = Some((stage_index, message));
                    }
                }
                BridgeEvent::HarnessUsageUpdate {
                    session_id,
                    total_tokens,
                    cost_usd,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        if total_tokens > 0 {
                            sess.total_tokens = total_tokens;
                        }
                        if cost_usd > 0.0 {
                            sess.harness_cost_usd = cost_usd;
                        }
                    }
                }
                BridgeEvent::HarnessContextUpdate {
                    session_id,
                    used_tokens,
                    max_tokens,
                    breakdown,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.harness_context_used = used_tokens;
                        sess.harness_context_max = max_tokens;
                        sess.harness_context_breakdown = breakdown;
                    }
                }
                BridgeEvent::HarnessModelUsed {
                    session_id,
                    role,
                    tier,
                    model,
                    decision,
                } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.harness_models.insert(role.clone(), (model, tier));
                        if let Some(dec) = decision {
                            sess.harness_routing_decisions.insert(role, dec);
                        }
                    }
                }
                BridgeEvent::HarnessTimelineEvent { session_id, entry } => {
                    if let Some(sess) = self.agent_sessions.find_by_id_mut(&session_id) {
                        sess.push_timeline_entry(entry);
                    }
                }
                BridgeEvent::UpdateCheckFinished {
                    silent_on_error,
                    result,
                } => {
                    self.update_state.checking = false;
                    match result {
                        Ok(outcome) => {
                            self.update_state.error_message = None;
                            if outcome.update_available {
                                self.update_state.status_message = Some(format!(
                                    "New release {} is available (current v{}).",
                                    outcome.latest_version, outcome.current_version
                                ));
                                self.toast(
                                    ToastKind::Info,
                                    "IDE Update Available",
                                    format!(
                                        "{} is available — click Update in the status bar or Settings.",
                                        outcome.latest_version
                                    ),
                                );
                                self.update_state.available_release = Some(outcome);
                            } else {
                                self.update_state.available_release = None;
                                self.update_state.status_message = Some(format!(
                                    "Bille's IDE v{} is up to date (latest: {}).",
                                    outcome.current_version, outcome.latest_version
                                ));
                                if !silent_on_error {
                                    self.toast(
                                        ToastKind::Success,
                                        "Up to Date",
                                        format!("Bille's IDE v{} is the latest release.", outcome.current_version),
                                    );
                                }
                            }
                        }
                        Err(err) => {
                            self.update_state.error_message = Some(err.clone());
                            self.update_state.status_message = None;
                            if !silent_on_error {
                                self.toast(ToastKind::Error, "Update Check Failed", err);
                            }
                        }
                    }
                }
                BridgeEvent::UpdateDownloadProgress { downloaded, total } => {
                    self.update_state.download_progress = Some((downloaded, total));
                }
                BridgeEvent::UpdateDownloadFinished(res) => {
                    self.update_state.downloading = false;
                    match res {
                        Ok(staged) => {
                            self.update_state.error_message = None;
                            self.update_state.status_message = Some(format!(
                                "Update {} downloaded and staged. Restart to apply.",
                                staged.version_tag
                            ));
                            self.update_state.staged_update = Some(staged);
                            self.toast(
                                ToastKind::Success,
                                "Update Ready",
                                "Click 'Restart & Apply Update' to finish updating.",
                            );
                        }
                        Err(err) => {
                            self.update_state.error_message = Some(err.clone());
                            self.toast(ToastKind::Error, "Update Download Failed", err);
                        }
                    }
                }
                BridgeEvent::CommandFinished => {
                    self.busy_task = None;
                    self.active_agent_handle = None;
                    if let Some(sess_id) = self.pending_queued_dispatch_session.take()
                        && let Some(idx) = self.agent_sessions.sessions.iter().position(|s| s.id == sess_id)
                    {
                        self.agent_sessions.active_idx = idx;
                        if let Some(next_prompt) = self.agent_sessions.active_mut().dequeue_next_prompt() {
                            let saved_draft = std::mem::take(&mut self.agent_prompt);
                            self.agent_prompt = next_prompt;
                            self.dispatch_agent();
                            self.agent_prompt = saved_draft;
                        }
                    }
                }
            }
            ctx.request_repaint();
            if processed >= 64 {
                break;
            }
        }
        if needs_fs_refresh {
            self.git_summary = load_git_summary(&self.workspace_root);
            self.files = scan_workspace_files(&self.workspace_root, 600);
            self.explorer_tree = build_explorer_tree(&self.files, &self.file_filter);
            let discovered = discover_workspace_tests(&self.workspace_root, &self.files);
            let prev_status: HashMap<String, (TestStatus, u64, String, String)> = self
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
            ctx.request_repaint();
        }
    }


}
