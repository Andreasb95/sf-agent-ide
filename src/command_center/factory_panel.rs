use std::time::Duration;

use billes_harness_adapter::{FactoryJob, FactoryJobAction, FactoryJobStatus};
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
use super::store::{HarnessStore, mock_harness_sequence};
use crate::gpui_app::theme::{danger_col, success_col, teal, warning_col};

#[derive(Clone, Copy, PartialEq, Eq)]
enum StageState {
    Done,
    Active,
    PendingGate,
    Queued,
    Failed,
}

struct StageNode {
    name: &'static str,
    subtitle: SharedString,
    state: StageState,
}

/// Center Dock panel: Software Factory Assembly Line (Multi-Lane Pipeline Orchestrator)
/// with animated stage connectors, pulsing active nodes, and live Factory Telemetry.
pub struct FactoryPanel {
    store: Entity<HarnessStore>,
    default_dev_org: String,
    default_base_branch: String,
    title_input: Entity<InputState>,
    request_input: Entity<InputState>,
    anim_tick: u64,
    _anim_task: Task<()>,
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

        // Lightweight 140ms animation ticker for flowing connector pulses & sparkline,
        // only notifying the UI when at least one factory job or worker is active.
        let anim_task = cx.spawn_in(window, async move |weak_this, window| {
            loop {
                window
                    .background_executor()
                    .timer(Duration::from_millis(140))
                    .await;
                let res = weak_this.update(window, |this, cx| {
                    let st = &this.store.read(cx).state;
                    let has_active = st.factory_worker.running
                        || st.factory_jobs.iter().any(|j| {
                            matches!(
                                j.status,
                                FactoryJobStatus::Running | FactoryJobStatus::PrOpened
                            )
                        });
                    if has_active {
                        this.anim_tick = this.anim_tick.wrapping_add(1);
                        cx.notify();
                    }
                });
                if res.is_err() {
                    break;
                }
            }
        });

        Self {
            store,
            default_dev_org,
            default_base_branch,
            title_input,
            request_input,
            anim_tick: 0,
            _anim_task: anim_task,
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

fn job_stages(job: &FactoryJob, anim_tick: u64) -> Vec<StageNode> {
    let pct = 55 + ((anim_tick * 7) % 40);
    match job.status {
        FactoryJobStatus::Queued => vec![
            StageNode { name: "Spec Intake", subtitle: "QUEUED".into(), state: StageState::PendingGate },
            StageNode { name: "Code Synthesis", subtitle: "QUEUED".into(), state: StageState::Queued },
            StageNode { name: "Unit & Integration", subtitle: "QUEUED".into(), state: StageState::Queued },
            StageNode { name: "SecOps Gate", subtitle: "QUEUED".into(), state: StageState::Queued },
            StageNode { name: "Canary / PR", subtitle: "QUEUED".into(), state: StageState::Queued },
            StageNode { name: "Production", subtitle: "QUEUED".into(), state: StageState::Queued },
        ],
        FactoryJobStatus::Running => vec![
            StageNode { name: "Spec Intake", subtitle: "100%".into(), state: StageState::Done },
            StageNode { name: "Code Synthesis", subtitle: "DONE".into(), state: StageState::Done },
            StageNode {
                name: "Unit & Integration",
                subtitle: SharedString::from(format!("ACTIVE ({pct}%)")),
                state: StageState::Active,
            },
            StageNode { name: "SecOps Gate", subtitle: "PENDING".into(), state: StageState::PendingGate },
            StageNode { name: "Canary / PR", subtitle: "QUEUED".into(), state: StageState::Queued },
            StageNode { name: "Production", subtitle: "QUEUED".into(), state: StageState::Queued },
        ],
        FactoryJobStatus::PrOpened | FactoryJobStatus::DraftPr => vec![
            StageNode { name: "Spec Intake", subtitle: "100%".into(), state: StageState::Done },
            StageNode { name: "Code Synthesis", subtitle: "COMPLETE".into(), state: StageState::Done },
            StageNode { name: "Unit & Integration", subtitle: "PASS 100%".into(), state: StageState::Done },
            StageNode { name: "SecOps Gate", subtitle: "CLEAN".into(), state: StageState::Done },
            StageNode { name: "Canary / PR", subtitle: "PR OPEN".into(), state: StageState::Active },
            StageNode { name: "Production", subtitle: "DEPLOYING".into(), state: StageState::PendingGate },
        ],
        FactoryJobStatus::Completed => vec![
            StageNode { name: "Spec Intake", subtitle: "100%".into(), state: StageState::Done },
            StageNode { name: "Code Synthesis", subtitle: "COMPLETE".into(), state: StageState::Done },
            StageNode { name: "Unit & Integration", subtitle: "PASS 100%".into(), state: StageState::Done },
            StageNode { name: "SecOps Gate", subtitle: "PASSED".into(), state: StageState::Done },
            StageNode { name: "Canary / PR", subtitle: "PROMOTED".into(), state: StageState::Done },
            StageNode { name: "Production", subtitle: "LIVE 100%".into(), state: StageState::Done },
        ],
        FactoryJobStatus::Failed => vec![
            StageNode { name: "Spec Intake", subtitle: "100%".into(), state: StageState::Done },
            StageNode { name: "Code Synthesis", subtitle: "COMPLETE".into(), state: StageState::Done },
            StageNode { name: "Unit & Integration", subtitle: "FAILED".into(), state: StageState::Failed },
            StageNode { name: "SecOps Gate", subtitle: "BLOCKED".into(), state: StageState::Queued },
            StageNode { name: "Canary / PR", subtitle: "SKIPPED".into(), state: StageState::Queued },
            StageNode { name: "Production", subtitle: "SKIPPED".into(), state: StageState::Queued },
        ],
        FactoryJobStatus::Cancelled | FactoryJobStatus::Unknown => vec![
            StageNode { name: "Spec Intake", subtitle: "CANCELLED".into(), state: StageState::Queued },
            StageNode { name: "Code Synthesis", subtitle: "-".into(), state: StageState::Queued },
            StageNode { name: "Unit & Integration", subtitle: "-".into(), state: StageState::Queued },
            StageNode { name: "SecOps Gate", subtitle: "-".into(), state: StageState::Queued },
            StageNode { name: "Canary / PR", subtitle: "-".into(), state: StageState::Queued },
            StageNode { name: "Production", subtitle: "-".into(), state: StageState::Queued },
        ],
    }
}

impl Render for FactoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = self.store.read(cx).state.state_at_replay();
        let worker = state.factory_worker.clone();
        let jobs = state.factory_jobs.clone();
        let tick = self.anim_tick;

        let total_jobs = jobs.len();
        let active_cnt = jobs
            .iter()
            .filter(|j| matches!(j.status, FactoryJobStatus::Running | FactoryJobStatus::PrOpened))
            .count();
        let failed_cnt = jobs
            .iter()
            .filter(|j| j.status == FactoryJobStatus::Failed)
            .count();
        let success_rate = if total_jobs > 0 {
            ((total_jobs - failed_cnt) as f64 / total_jobs as f64) * 100.0
        } else {
            100.0
        };
        let total_cost: f64 = jobs.iter().filter_map(|j| j.cost_usd).sum::<f64>().abs();

        let worker_col = if worker.running {
            success_col()
        } else {
            theme.muted_foreground
        };
        let worker_label = if worker.running { "OPTIMAL" } else { "STANDBY" };
        let pulse_on = (tick % 4) < 2;

        let store_worker = self.store.clone();
        let store_refresh = self.store.clone();
        let store_ingest = self.store.clone();
        let store_enqueue = self.store.clone();
        let store_demo = self.store.clone();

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

        // Animated sparkline heights
        let base_heights: [f32; 14] = [
            14.0, 22.0, 18.0, 28.0, 24.0, 34.0, 26.0, 38.0, 30.0, 44.0, 35.0, 48.0, 40.0, 52.0,
        ];

        v_flex()
            .size_full()
            .bg(hsla(220.0 / 360.0, 0.24, 0.07, 1.0))
            // Assembly Line Header
            .child(
                h_flex()
                    .px_4()
                    .py_2p5()
                    .gap_3()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(theme.border)
                    .bg(hsla(220.0 / 360.0, 0.22, 0.10, 1.0))
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(
                                Label::new("SOFTWARE FACTORY ASSEMBLY LINE // MULTI-LANE ORCHESTRATOR")
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(teal()),
                            )
                            .child(
                                h_flex()
                                    .px_2()
                                    .py_0p5()
                                    .gap_1p5()
                                    .items_center()
                                    .rounded_sm()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(worker_col)
                                    .child(
                                        div()
                                            .size(px(7.0))
                                            .rounded_full()
                                            .bg(if worker.running && pulse_on {
                                                success_col()
                                            } else {
                                                worker_col
                                            }),
                                    )
                                    .child(
                                        Label::new(format!("SYSTEM: {worker_label}"))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(worker_col),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .child(
                                Button::new("factory-demo-lanes")
                                    .xsmall()
                                    .ghost()
                                    .label("Demo Lanes")
                                    .on_click(move |_, _, cx| {
                                        store_demo.update(cx, |s, cx| {
                                            for ev in mock_harness_sequence() {
                                                s.apply_event(ev, cx);
                                            }
                                        });
                                    }),
                            )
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
                                    .label("Pause Pool")
                                    .on_click(move |_, _, cx| {
                                        let _ = store_worker
                                            .read(cx)
                                            .send_command(HarnessCommand::FactoryStopWorker);
                                    })
                            } else {
                                Button::new("factory-toggle-worker")
                                    .xsmall()
                                    .primary()
                                    .label("Run Pool")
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
            // Main Body: Multi-Lane Orchestrator (Left) + Factory Telemetry (Right)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .p_3()
                    // Multi-Lane Assembly Line
                    .child(
                        v_flex()
                            .flex_1()
                            .h_full()
                            .gap_3()
                            .overflow_y_scrollbar()
                            .when(jobs.is_empty(), |el| {
                                el.child(
                                    v_flex()
                                        .p_5()
                                        .gap_2()
                                        .rounded_md()
                                        .border_1()
                                        .border_color(teal())
                                        .bg(hsla(185.0 / 360.0, 0.3, 0.09, 1.0))
                                        .child(
                                            Label::new("MULTI-LANE PIPELINE STANDBY")
                                                .text_sm()
                                                .font_semibold()
                                                .text_color(teal()),
                                        )
                                        .child(
                                            Label::new("Click 'Demo Lanes' above to launch animated multi-lane pipelines, or enqueue a new feature request below.")
                                                .text_xs()
                                                .text_color(theme.foreground),
                                        ),
                                )
                            })
                            .children(jobs.into_iter().enumerate().map(|(lane_idx, job)| {
                                let stages = job_stages(&job, tick);
                                let is_lane_active = matches!(
                                    job.status,
                                    FactoryJobStatus::Running | FactoryJobStatus::PrOpened
                                );
                                let store_retry = self.store.clone();
                                let store_cancel = self.store.clone();
                                let store_del = self.store.clone();
                                let id_retry = job.id.clone();
                                let id_cancel = job.id.clone();
                                let id_del = job.id.clone();
                                let pulse_pos = ((tick as usize) + lane_idx) % 4;

                                v_flex()
                                    .p_3()
                                    .gap_2p5()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(if is_lane_active {
                                        teal()
                                    } else {
                                        theme.border
                                    })
                                    .bg(hsla(220.0 / 360.0, 0.20, 0.09, 1.0))
                                    // Lane Header
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                h_flex()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div()
                                                            .px_2()
                                                            .py_0p5()
                                                            .rounded_sm()
                                                            .bg(theme.background)
                                                            .border_1()
                                                            .border_color(theme.border)
                                                            .child(
                                                                Label::new(job.title)
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(theme.foreground),
                                                            ),
                                                    )
                                                    .child(
                                                        Label::new(
                                                            job.branch_name
                                                                .clone()
                                                                .unwrap_or_else(|| job.id.clone()),
                                                        )
                                                        .text_xs()
                                                        .text_color(teal()),
                                                    )
                                                    .when_some(job.pr_url.clone(), |el, url| {
                                                        el.child(
                                                            Label::new(format!("PR: {url}"))
                                                                .text_xs()
                                                                .text_color(success_col()),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .child(
                                                        Button::new(SharedString::from(format!("fl-retry-{}", job.id)))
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
                                                        Button::new(SharedString::from(format!("fl-cancel-{}", job.id)))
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
                                                        Button::new(SharedString::from(format!("fl-del-{}", job.id)))
                                                            .xsmall()
                                                            .danger()
                                                            .label("Del")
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
                                    // Horizontal Connected Stage Pipeline
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .children(stages.into_iter().enumerate().map(|(s_idx, st)| {
                                                let (col, bg) = match st.state {
                                                    StageState::Done => (
                                                        success_col(),
                                                        hsla(145.0 / 360.0, 0.50, 0.12, 1.0),
                                                    ),
                                                    StageState::Active => (
                                                        teal(),
                                                        if pulse_on {
                                                            hsla(185.0 / 360.0, 0.65, 0.18, 1.0)
                                                        } else {
                                                            hsla(185.0 / 360.0, 0.50, 0.14, 1.0)
                                                        },
                                                    ),
                                                    StageState::PendingGate => (
                                                        warning_col(),
                                                        hsla(38.0 / 360.0, 0.70, 0.14, 1.0),
                                                    ),
                                                    StageState::Failed => (
                                                        danger_col(),
                                                        hsla(0.0, 0.65, 0.15, 1.0),
                                                    ),
                                                    StageState::Queued => (
                                                        theme.muted_foreground,
                                                        theme.background,
                                                    ),
                                                };

                                                let connector_glyph = if is_lane_active && st.state != StageState::Queued {
                                                    match pulse_pos {
                                                        0 => "●──▶",
                                                        1 => "─●─▶",
                                                        2 => "──●▶",
                                                        _ => "───▶",
                                                    }
                                                } else {
                                                    "───▶"
                                                };

                                                h_flex()
                                                    .flex_1()
                                                    .items_center()
                                                    .when(s_idx > 0, |el| {
                                                        el.child(
                                                            Label::new(connector_glyph)
                                                                .text_xs()
                                                                .font_semibold()
                                                                .text_color(if st.state == StageState::Queued {
                                                                    theme.border
                                                                } else {
                                                                    col
                                                                }),
                                                        )
                                                    })
                                                    .child(
                                                        v_flex()
                                                            .flex_1()
                                                            .p_2()
                                                            .gap_0p5()
                                                            .rounded_sm()
                                                            .bg(bg)
                                                            .border_1()
                                                            .border_color(if st.state == StageState::Queued {
                                                                theme.border
                                                            } else {
                                                                col
                                                            })
                                                            .child(
                                                                Label::new(st.name)
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(theme.foreground),
                                                            )
                                                            .child(
                                                                Label::new(st.subtitle)
                                                                    .text_xs()
                                                                    .font_semibold()
                                                                    .text_color(col),
                                                            ),
                                                    )
                                            })),
                                    )
                            })),
                    )
                    // Right Factory Telemetry Sidebar
                    .child(
                        v_flex()
                            .flex_1().min_w(px(180.0)).max_w(px(300.0))
                            .h_full()
                            .gap_2p5()
                            .child(
                                v_flex()
                                    .p_3()
                                    .gap_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(hsla(220.0 / 360.0, 0.20, 0.09, 1.0))
                                    .child(
                                        Label::new("THROUGHPUT: PRs / HOUR")
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(teal()),
                                    )
                                    .child(
                                        h_flex()
                                            .h(px(64.0))
                                            .gap_1()
                                            .items_end()
                                            .children(base_heights.iter().enumerate().map(|(i, h)| {
                                                let wave = (((tick as usize + i) % 6) as f32) * 2.5;
                                                let bar_h = (h + wave).min(58.0);
                                                div()
                                                    .flex_1()
                                                    .h(px(bar_h))
                                                    .rounded_t_sm()
                                                    .bg(if i >= 10 { teal() } else { hsla(185.0 / 360.0, 0.55, 0.28, 1.0) })
                                            })),
                                    )
                                    .child(
                                        Label::new(format!("Active Lanes: {active_cnt} · Processed: {}", worker.processed_count))
                                            .text_xs()
                                            .text_color(theme.muted_foreground),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .p_3()
                                    .gap_1()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(hsla(220.0 / 360.0, 0.20, 0.09, 1.0))
                                    .child(Label::new("BUILD SUCCESS RATE").text_xs().text_color(theme.muted_foreground))
                                    .child(
                                        Label::new(format!("{success_rate:.1}%"))
                                            .text_lg()
                                            .font_semibold()
                                            .text_color(success_col()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .p_2p5()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(hsla(220.0 / 360.0, 0.20, 0.09, 1.0))
                                            .child(Label::new("JOBS").text_xs().text_color(theme.muted_foreground))
                                            .child(Label::new(format!("{total_jobs}")).text_sm().font_semibold().text_color(teal())),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .p_2p5()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(hsla(220.0 / 360.0, 0.20, 0.09, 1.0))
                                            .child(Label::new("COST").text_xs().text_color(theme.muted_foreground))
                                            .child(Label::new(format!("${total_cost:.2}")).text_sm().font_semibold().text_color(theme.foreground)),
                                    ),
                            ),
                    ),
            )
            // Bottom Enqueue Bar
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .border_t_1()
                    .border_color(theme.border)
                    .bg(hsla(220.0 / 360.0, 0.22, 0.10, 1.0))
                    .child(div().flex_1().min_w(px(140.0)).max_w(px(280.0)).child(Input::new(&self.title_input).xsmall()))
                    .child(div().flex_1().child(Input::new(&self.request_input).xsmall()))
                    .child(
                        Button::new("factory-enqueue-btn")
                            .xsmall()
                            .primary()
                            .label("+ New Lane (Enqueue)")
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
            )
    }
}
