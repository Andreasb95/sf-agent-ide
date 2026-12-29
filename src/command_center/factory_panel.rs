use billes_harness_adapter::{FactoryJobAction, FactoryJobStatus};
use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::{Button, ButtonVariants as _},
    dock::{Panel, PanelEvent},
    h_flex,
    input::{Input, InputState},
    label::Label,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::protocol::HarnessCommand;
use super::store::HarnessStore;
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

/// Center Dock panel for Software Factory: Worker Pool control, KPI counts,
/// Enqueue Job form, and autonomous Factory Job queue with Retry/Cancel/Delete.
pub struct FactoryPanel {
    store: Entity<HarnessStore>,
    default_dev_org: String,
    default_base_branch: String,
    title_input: Entity<InputState>,
    request_input: Entity<InputState>,
    focus_handle: FocusHandle,
    _sub: Subscription,
}

impl FactoryPanel {
    pub fn new(
        store: Entity<HarnessStore>,
        default_dev_org: String,
        default_base_branch: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Job title (optional)..."));
        let request_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Feature request to enqueue into Software Factory...")
        });
        let sub = cx.observe(&store, |_, _, cx| cx.notify());
        Self {
            store,
            default_dev_org,
            default_base_branch,
            title_input,
            request_input,
            focus_handle: cx.focus_handle(),
            _sub: sub,
        }
    }
}

impl EventEmitter<PanelEvent> for FactoryPanel {}

impl Focusable for FactoryPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui_kit::base::dock::Panel for FactoryPanel {
    fn panel_name(&self) -> &'static str {
        "FactoryPanel"
    }
}

impl Panel for FactoryPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.store.read(cx).state.state_at_replay();
        let active = state
            .factory_jobs
            .iter()
            .filter(|j| matches!(j.status, FactoryJobStatus::Queued | FactoryJobStatus::Running))
            .count();
        if active > 0 {
            SharedString::from(format!("Software Factory ({active})"))
        } else {
            SharedString::from("Software Factory")
        }
    }
}

fn job_status_badge(status: FactoryJobStatus, muted: Hsla) -> (&'static str, Hsla) {
    match status {
        FactoryJobStatus::Queued => ("QUEUED", warning_col()),
        FactoryJobStatus::Running => ("RUNNING", teal()),
        FactoryJobStatus::PrOpened => ("PR OPENED", success_col()),
        FactoryJobStatus::DraftPr => ("DRAFT PR", teal()),
        FactoryJobStatus::Completed => ("COMPLETED", success_col()),
        FactoryJobStatus::Failed => ("FAILED", danger_col()),
        FactoryJobStatus::Cancelled => ("CANCELLED", muted),
        FactoryJobStatus::Unknown => ("UNKNOWN", muted),
    }
}

impl Render for FactoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = self.store.read(cx).state.state_at_replay();
        let worker = state.factory_worker;
        let jobs = state.factory_jobs;

        let queued_cnt = jobs.iter().filter(|j| j.status == FactoryJobStatus::Queued).count();
        let running_cnt = jobs.iter().filter(|j| j.status == FactoryJobStatus::Running).count();
        let pr_cnt = jobs
            .iter()
            .filter(|j| matches!(j.status, FactoryJobStatus::PrOpened | FactoryJobStatus::DraftPr))
            .count();
        let done_cnt = jobs.iter().filter(|j| j.status == FactoryJobStatus::Completed).count();
        let fail_cnt = jobs.iter().filter(|j| j.status == FactoryJobStatus::Failed).count();
        let total_cost: f64 = jobs.iter().filter_map(|j| j.cost_usd).sum();

        let worker_col = if worker.running { success_col() } else { theme.muted_foreground };
        let worker_label = if worker.running { "RUNNING" } else { "STOPPED" };

        let store_worker = self.store.clone();
        let store_refresh = self.store.clone();
        let store_ingest = self.store.clone();
        let store_enqueue = self.store.clone();
        let dev_org_for_worker = if self.default_dev_org.is_empty() {
            None
        } else {
            Some(self.default_dev_org.clone())
        };
        let dev_org_for_job = dev_org_for_worker.clone();
        let base_branch_for_job = if self.default_base_branch.is_empty() {
            None
        } else {
            Some(self.default_base_branch.clone())
        };
        let title_in = self.title_input.clone();
        let req_in = self.request_input.clone();
        let _ = window;

        v_flex()
            .size_full()
            .bg(theme.background)
            // Worker Pool Header
            .child(
                h_flex()
                    .px_4()
                    .py_2p5()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(theme.sidebar)
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                h_flex()
                                    .px_2p5()
                                    .py_1()
                                    .gap_1p5()
                                    .items_center()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(worker_col)
                                    .child(div().size(px(7.0)).rounded_full().bg(worker_col))
                                    .child(
                                        Label::new(format!("WORKER POOL: {worker_label}"))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(worker_col),
                                    ),
                            )
                            .child(
                                Label::new(format!(
                                    "Concurrency: {} · Processed: {}",
                                    worker.concurrency.max(1),
                                    worker.processed_count
                                ))
                                .text_xs()
                                .text_color(theme.muted_foreground),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("factory-refresh")
                                    .xsmall()
                                    .ghost()
                                    .label("Refresh")
                                    .on_click(move |_, _, cx| {
                                        let _ = store_refresh
                                            .read(cx)
                                            .send_command(HarnessCommand::FactoryRefresh);
                                    }),
                            )
                            .child(
                                Button::new("factory-ingest")
                                    .xsmall()
                                    .ghost()
                                    .label("Ingest Inbox")
                                    .on_click(move |_, _, cx| {
                                        let _ = store_ingest
                                            .read(cx)
                                            .send_command(HarnessCommand::FactoryIngestInbox);
                                    }),
                            )
                            .child(if worker.running {
                                Button::new("factory-toggle-worker")
                                    .xsmall()
                                    .danger()
                                    .label("Stop Worker")
                                    .on_click(move |_, _, cx| {
                                        let _ = store_worker
                                            .read(cx)
                                            .send_command(HarnessCommand::FactoryStopWorker);
                                    })
                            } else {
                                Button::new("factory-toggle-worker")
                                    .xsmall()
                                    .primary()
                                    .label("Start Worker")
                                    .on_click(move |_, _, cx| {
                                        let _ = store_worker.read(cx).send_command(
                                            HarnessCommand::FactoryStartWorker {
                                                concurrency: Some(2),
                                                dev_org: dev_org_for_worker.clone(),
                                            },
                                        );
                                    })
                            }),
                    ),
            )
            // KPI Strip + Enqueue Bar
            .child(
                v_flex()
                    .p_3()
                    .gap_2p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(kpi_tile("QUEUED", format!("{queued_cnt}"), warning_col(), &theme))
                            .child(kpi_tile("RUNNING", format!("{running_cnt}"), teal(), &theme))
                            .child(kpi_tile("PR OPENED", format!("{pr_cnt}"), success_col(), &theme))
                            .child(kpi_tile("COMPLETED", format!("{done_cnt}"), success_col(), &theme))
                            .child(kpi_tile("FAILED", format!("{fail_cnt}"), danger_col(), &theme))
                            .child(kpi_tile("COST", format!("${total_cost:.2}"), theme.foreground, &theme)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().w(px(220.0)).child(Input::new(&self.title_input).xsmall()))
                            .child(div().flex_1().child(Input::new(&self.request_input).xsmall()))
                            .child(
                                Button::new("factory-enqueue-btn")
                                    .xsmall()
                                    .primary()
                                    .label("Enqueue Job")
                                    .on_click(move |_, window, cx| {
                                        let req = req_in.read(cx).value().to_string();
                                        if req.trim().is_empty() {
                                            return;
                                        }
                                        let title_raw = title_in.read(cx).value().to_string();
                                        let title = if title_raw.trim().is_empty() {
                                            None
                                        } else {
                                            Some(title_raw)
                                        };
                                        let _ = store_enqueue.read(cx).send_command(
                                            HarnessCommand::FactoryEnqueue {
                                                title,
                                                feature_request: req,
                                                dev_org: dev_org_for_job.clone(),
                                                base_branch: base_branch_for_job.clone(),
                                                auto_approve_spec: true,
                                            },
                                        );
                                        title_in.update(cx, |i, cx| i.set_value(String::new(), window, cx));
                                        req_in.update(cx, |i, cx| i.set_value(String::new(), window, cx));
                                    }),
                            ),
                    ),
            )
            // Job Queue List
            .child(
                v_flex()
                    .flex_1()
                    .p_3()
                    .gap_2()
                    .overflow_y_scrollbar()
                    .when(jobs.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .p_4()
                                .gap_1()
                                .rounded_md()
                                .border_1()
                                .border_color(theme.border)
                                .bg(theme.sidebar)
                                .child(
                                    Label::new("Software Factory Queue Empty")
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(theme.foreground),
                                )
                                .child(
                                    Label::new("Enqueue a feature request above or click 'Simulate Full SDD Run' in Human Gate Studio to preview factory jobs.")
                                        .text_xs()
                                        .text_color(theme.muted_foreground),
                                ),
                        )
                    })
                    .children(jobs.into_iter().map(|job| {
                        let (badge_txt, badge_col) = job_status_badge(job.status, theme.muted_foreground);
                        let store_retry = self.store.clone();
                        let store_cancel = self.store.clone();
                        let store_del = self.store.clone();
                        let id_retry = job.id.clone();
                        let id_cancel = job.id.clone();
                        let id_del = job.id.clone();
                        let meta_line = format!(
                            "id: {} · branch: {} · cost: ${:.2}",
                            job.id,
                            job.branch_name.as_deref().unwrap_or("-"),
                            job.cost_usd.unwrap_or(0.0)
                        );

                        h_flex()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.sidebar)
                            .items_stretch()
                            .child(div().w(px(3.0)).bg(badge_col))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .p_2p5()
                                    .gap_3()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .gap_0p5()
                                            .child(
                                                h_flex()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        Label::new(job.title)
                                                            .text_xs()
                                                            .font_semibold()
                                                            .text_color(theme.foreground),
                                                    )
                                                    .child(
                                                        div()
                                                            .px_1p5()
                                                            .rounded_sm()
                                                            .border_1()
                                                            .border_color(badge_col)
                                                            .child(
                                                                Label::new(badge_txt)
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(badge_col),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                Label::new(job.feature_request)
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground),
                                            )
                                            .child(
                                                Label::new(meta_line)
                                                    .text_xs()
                                                    .text_color(teal()),
                                            )
                                            .when_some(job.pr_url, |el, url| {
                                                el.child(
                                                    Label::new(format!("PR: {url}"))
                                                        .text_xs()
                                                        .text_color(success_col()),
                                                )
                                            })
                                            .when_some(job.error, |el, err| {
                                                el.child(
                                                    Label::new(format!("Error: {err}"))
                                                        .text_xs()
                                                        .text_color(danger_col()),
                                                )
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .child(
                                                Button::new(SharedString::from(format!("f-retry-{}", job.id)))
                                                    .xsmall()
                                                    .ghost()
                                                    .label("Retry")
                                                    .on_click(move |_, _, cx| {
                                                        let _ = store_retry.read(cx).send_command(
                                                            HarnessCommand::FactoryJobAction {
                                                                job_id: id_retry.clone(),
                                                                action: FactoryJobAction::Retry,
                                                            },
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!("f-cancel-{}", job.id)))
                                                    .xsmall()
                                                    .ghost()
                                                    .label("Cancel")
                                                    .on_click(move |_, _, cx| {
                                                        let _ = store_cancel.read(cx).send_command(
                                                            HarnessCommand::FactoryJobAction {
                                                                job_id: id_cancel.clone(),
                                                                action: FactoryJobAction::Cancel,
                                                            },
                                                        );
                                                    }),
                                            )
                                            .child(
                                                Button::new(SharedString::from(format!("f-del-{}", job.id)))
                                                    .xsmall()
                                                    .danger()
                                                    .label("Delete")
                                                    .on_click(move |_, _, cx| {
                                                        let _ = store_del.read(cx).send_command(
                                                            HarnessCommand::FactoryJobAction {
                                                                job_id: id_del.clone(),
                                                                action: FactoryJobAction::Delete,
                                                            },
                                                        );
                                                    }),
                                            ),
                                    ),
                            )
                    })),
            )
    }
}

fn kpi_tile(
    label: &'static str,
    value: String,
    val_col: Hsla,
    theme: &gpui_kit::component::Theme,
) -> Div {
    v_flex()
        .flex_1()
        .p_2()
        .rounded_sm()
        .bg(theme.sidebar)
        .border_1()
        .border_color(theme.border)
        .child(Label::new(label).text_xs().text_color(theme.muted_foreground))
        .child(Label::new(value).text_sm().font_semibold().text_color(val_col))
}
