pub mod daemon;
pub mod daemon_mission;
pub mod daemon_ws;
pub mod local;
pub mod local_ops;
pub mod local_security;
pub mod local_workflow;
pub mod managed_daemon;
pub mod mcp_helper;
pub mod mission;
pub mod mission_ooda;
pub mod mission_store;

use crate::messages::{BackendCommand, BackendEvent};
use crate::model::{ConnectionMode, DaemonConfig, LiveEventEntry};
use crate::prefs::save_default_prefs;
use agent_runtime::InterAgentBus;
use eframe::egui;
use mission::ActiveMissions;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use tokio::process::Child;
use tokio::sync::mpsc as tokio_mpsc;
use tokio::task::AbortHandle;

/// Asynchronous backend controller executing Local SDK calls and Daemon REST+WS streams.
pub struct DesktopBackend {
    cmd_tx: tokio_mpsc::UnboundedSender<BackendCommand>,
    pub event_rx: Receiver<BackendEvent>,
}

impl DesktopBackend {
    pub fn spawn(
        workspace: PathBuf,
        mode: ConnectionMode,
        daemon: DaemonConfig,
        ctx: Option<egui::Context>,
    ) -> Self {
        let (cmd_tx, mut cmd_rx) = tokio_mpsc::unbounded_channel::<BackendCommand>();
        let (event_tx, event_rx) = mpsc::channel::<BackendEvent>();

        let _ = std::thread::Builder::new()
            .name("tuzygent-backend".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .worker_threads(4)
                    .build()
                else {
                    return;
                };

                rt.block_on(async move {
                    let bus = InterAgentBus::new(256);
                    let mut bus_rx = bus.subscribe();
                    let ev_bus_tx = event_tx.clone();
                    let ctx_bus = ctx.clone();
                    tokio::spawn(async move {
                        while let Ok(evt) = bus_rx.recv().await {
                            let entry = LiveEventEntry {
                                time: evt.time.format("%H:%M:%S").to_string(),
                                event_type: evt.event_type.clone(),
                                source: evt.source,
                                from_agent: evt.from_agent.0,
                                to_agent: evt.to_agent.map(|a| a.0).unwrap_or_default(),
                                summary: evt.event_type,
                                payload_json: serde_json::to_string_pretty(&evt.payload).unwrap_or_default(),
                            };
                            let _ = ev_bus_tx.send(BackendEvent::LiveEvent(entry));
                            if let Some(ref c) = ctx_bus {
                                c.request_repaint();
                            }
                        }
                    });

                    let client = reqwest::Client::builder()
                        .timeout(std::time::Duration::from_secs(60))
                        .build()
                        .unwrap_or_default();
                    let mut cur_ws = workspace;
                    let mut cur_mode = mode;
                    let mut cur_daemon = daemon;
                    let mut ws_abort: Option<AbortHandle> = None;
                    let mut managed_child: Option<Child> = None;
                    let active_missions: ActiveMissions = Arc::new(Mutex::new(HashMap::new()));

                    if cur_mode == ConnectionMode::Daemon {
                        ws_abort = Some(spawn_ws(cur_daemon.clone(), event_tx.clone(), ctx.clone()));
                    } else {
                        emit(&event_tx, &ctx, BackendEvent::WsStateChanged {
                            connected: true,
                            detail: "Local SDK sẵn sàng".into(),
                        });
                    }

                    while let Some(cmd) = cmd_rx.recv().await {
                        match cmd {
                            BackendCommand::SetConfig { workspace, mode, daemon } => {
                                cur_ws = workspace;
                                save_default_prefs(&cur_ws, &daemon.base_url);
                                let changed_ws = mode == ConnectionMode::Daemon
                                    && (cur_mode != ConnectionMode::Daemon
                                        || cur_daemon.base_url != daemon.base_url
                                        || cur_daemon.api_token != daemon.api_token);
                                cur_mode = mode;
                                cur_daemon = daemon;
                                sync_ws(cur_mode, changed_ws, &cur_daemon, &mut ws_abort, &event_tx, &ctx);
                                emit(&event_tx, &ctx, mission_store::load_workspace_missions(&cur_ws));
                            }
                            BackendCommand::ReconnectWs if cur_mode == ConnectionMode::Daemon => {
                                sync_ws(cur_mode, true, &cur_daemon, &mut ws_abort, &event_tx, &ctx);
                            }
                            BackendCommand::StartManagedDaemon => {
                                if managed_daemon::handle_start_daemon(&cur_ws, &mut cur_mode, &mut cur_daemon, &mut managed_child, &event_tx).await {
                                    sync_ws(cur_mode, true, &cur_daemon, &mut ws_abort, &event_tx, &ctx);
                                } else if let Some(ref c) = ctx {
                                    c.request_repaint();
                                }
                            }
                            BackendCommand::StopManagedDaemon => {
                                managed_daemon::handle_stop_daemon(&mut cur_mode, &mut managed_child, &event_tx).await;
                                sync_ws(cur_mode, false, &cur_daemon, &mut ws_abort, &event_tx, &ctx);
                            }
                            BackendCommand::SendMission { mission_id, mode: m_mode, prompt, engine, persona_id, auto_approve, use_sandbox, history_context } => {
                                let (ws, dcfg, cli, b, act, etx, copt) = (cur_ws.clone(), cur_daemon.clone(), client.clone(), bus.clone(), active_missions.clone(), event_tx.clone(), ctx.clone());
                                tokio::spawn(async move {
                                    daemon_mission::dispatch_mission(cur_mode, &cli, &dcfg, &ws, &b, &act, mission_id, m_mode, prompt, engine, persona_id, auto_approve, use_sandbox, history_context, move |ev| emit(&etx, &copt, ev)).await;
                                });
                            }
                            BackendCommand::SupplementMission { mission_id, content } => {
                                let (act, etx, copt) = (active_missions.clone(), event_tx.clone(), ctx.clone());
                                tokio::spawn(async move {
                                    emit(&etx, &copt, mission::inject_supplement(&act, &mission_id, content).await);
                                });
                            }
                            BackendCommand::CancelMission { mission_id } => {
                                emit(&event_tx, &ctx, mission::cancel_active_mission(&active_missions, &mission_id));
                            }
                            other => {
                                let (ws, dcfg, cli, b, etx, copt) = (cur_ws.clone(), cur_daemon.clone(), client.clone(), bus.clone(), event_tx.clone(), ctx.clone());
                                tokio::spawn(async move {
                                    for ev in dispatch_cmd(other, &ws, cur_mode, &dcfg, &cli, &b).await {
                                        emit(&etx, &copt, ev);
                                    }
                                });
                            }
                        }
                    }
                });
            });

        Self { cmd_tx, event_rx }
    }

    pub fn send(&self, cmd: BackendCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

fn sync_ws(
    mode: ConnectionMode,
    force_reconnect: bool,
    cfg: &DaemonConfig,
    ws_abort: &mut Option<AbortHandle>,
    tx: &Sender<BackendEvent>,
    ctx: &Option<egui::Context>,
) {
    if mode == ConnectionMode::Local {
        if let Some(h) = ws_abort.take() {
            h.abort();
        }
        emit(tx, ctx, BackendEvent::WsStateChanged { connected: true, detail: "Local SDK sẵn sàng".into() });
    } else if force_reconnect {
        if let Some(h) = ws_abort.take() {
            h.abort();
        }
        *ws_abort = Some(spawn_ws(cfg.clone(), tx.clone(), ctx.clone()));
    }
}

fn emit(tx: &Sender<BackendEvent>, ctx: &Option<egui::Context>, ev: BackendEvent) {
    let _ = tx.send(ev);
    if let Some(c) = ctx {
        c.request_repaint();
    }
}

fn spawn_ws(cfg: DaemonConfig, tx: Sender<BackendEvent>, ctx: Option<egui::Context>) -> AbortHandle {
    let jh = tokio::spawn(async move {
        daemon_ws::run_ws_listener(cfg, |ev| emit(&tx, &ctx, ev)).await;
    });
    jh.abort_handle()
}

async fn dispatch_cmd(
    cmd: BackendCommand,
    ws: &Path,
    mode: ConnectionMode,
    dcfg: &DaemonConfig,
    cli: &reqwest::Client,
    bus: &InterAgentBus,
) -> Vec<BackendEvent> {
    match cmd {
        BackendCommand::RefreshOverview => match mode {
            ConnectionMode::Local => vec![local::refresh_overview(ws).await],
            ConnectionMode::Daemon => vec![daemon::fetch_overview(cli, dcfg).await],
        },
        BackendCommand::RefreshTasks { filter_status } => match mode {
            ConnectionMode::Local => vec![local::refresh_tasks(ws, &filter_status).await],
            ConnectionMode::Daemon => vec![daemon::refresh_tasks(cli, dcfg).await],
        },
        BackendCommand::InspectTask { task_id } => match mode {
            ConnectionMode::Local => local::inspect_task(ws, &task_id).await,
            ConnectionMode::Daemon => daemon::inspect_task(cli, dcfg, &task_id).await,
        },
        BackendCommand::SubmitTask { title, goal, priority, engine, persona_id, idempotency_key, run_immediately } => {
            match mode {
                ConnectionMode::Local => {
                    local::submit_task(ws, bus, title, goal, priority, engine, persona_id, idempotency_key, run_immediately).await
                }
                ConnectionMode::Daemon => {
                    daemon::submit_task(cli, dcfg, daemon::RemoteTaskSubmit {
                        title: &title,
                        goal: &goal,
                        priority,
                        engine: engine.as_deref(),
                        idem_key: idempotency_key.as_deref(),
                        run_immediately,
                    }).await
                }
            }
        }
        BackendCommand::CancelTask { task_id } => match mode {
            ConnectionMode::Local => local::cancel_task(ws, &task_id).await,
            ConnectionMode::Daemon => daemon::task_action(cli, dcfg, &task_id, "cancel", None).await,
        },
        BackendCommand::ApproveTask { task_id } => match mode {
            ConnectionMode::Local => local::approve_task(ws, &task_id).await,
            ConnectionMode::Daemon => daemon::task_action(cli, dcfg, &task_id, "approve", None).await,
        },
        BackendCommand::ReviewTask { task_id, revision, reviewer, approved } => match mode {
            ConnectionMode::Local => local::review_task(ws, &task_id, &revision, &reviewer, approved).await,
            ConnectionMode::Daemon => daemon::task_action(
                cli, dcfg, &task_id, "review",
                Some(json!({"revision": revision, "reviewer": reviewer, "approved": approved})),
            ).await,
        },
        BackendCommand::ReplayTask { task_id, from_step, dispatch } => local::replay_task(ws, &task_id, from_step, dispatch).await,
        BackendCommand::ForkTask { task_id, from_step, new_title, new_goal, dispatch } => {
            local::fork_task(ws, &task_id, from_step, new_title, new_goal, dispatch).await
        }
        BackendCommand::RefreshRig => vec![local_workflow::refresh_rig(ws)],
        BackendCommand::RigBootSeats => local_workflow::boot_seats(ws),
        BackendCommand::RigShutdownSeats => local_workflow::shutdown_seats(ws),
        BackendCommand::RigExecuteGoal { goal, engine } => local_workflow::execute_rig_goal(ws, &goal, engine.as_deref()).await,
        BackendCommand::RigCoordinate { target_id, goal, max_hops, engine } => {
            local_workflow::coordinate_rig(ws, &target_id, &goal, max_hops, engine.as_deref()).await
        }
        BackendCommand::RigSnapshotCreate => local_workflow::create_snapshot(ws),
        BackendCommand::RigSnapshotRestore { path } => local_workflow::restore_snapshot(ws, &path),
        BackendCommand::WorkflowBuildPaperOrchestra { name, goal, max_rounds, min_delta } => {
            vec![local_workflow::build_paper_orchestra(&name, &goal, max_rounds, min_delta)]
        }
        BackendCommand::WorkflowDryRun { json } => vec![local_workflow::workflow_dry_run(ws, &json)],
        BackendCommand::WorkflowRun { json, max_parallel } => local_workflow::workflow_run(ws, &json, max_parallel).await,
        BackendCommand::RunGroundingCheck { content, evidence_raw } => vec![local_workflow::run_grounding_check(&content, &evidence_raw)],
        BackendCommand::RunRefinementGate { round1_score, round2_score, min_delta, max_rounds } => {
            vec![local_workflow::run_refinement_gate(round1_score, round2_score, min_delta, max_rounds)]
        }
        BackendCommand::RefreshEngines => match mode {
            ConnectionMode::Local => vec![local_ops::refresh_engines(ws)],
            ConnectionMode::Daemon => vec![daemon::refresh_engines_and_models(cli, dcfg).await],
        },
        BackendCommand::RefreshAccounts { probe } => match mode {
            ConnectionMode::Local => vec![local_ops::refresh_accounts(probe).await],
            ConnectionMode::Daemon => daemon::refresh_accounts(cli, dcfg, probe).await,
        },
        BackendCommand::SwitchAccount { provider, name } => match mode {
            ConnectionMode::Local => {
                local_ops::switch_account(ws, &provider, name.as_deref()).await
            }
            ConnectionMode::Daemon => {
                daemon::switch_account(cli, dcfg, &provider, name.as_deref()).await
            }
        },
        BackendCommand::AddAccount {
            provider,
            name,
            config_dir,
            label,
            activate,
        } => match mode {
            ConnectionMode::Local => {
                local_ops::add_account(
                    ws,
                    &provider,
                    &name,
                    config_dir.as_deref(),
                    label.as_deref(),
                    activate,
                )
                .await
            }
            ConnectionMode::Daemon => {
                daemon::add_account(
                    cli,
                    dcfg,
                    &provider,
                    &name,
                    config_dir.as_deref(),
                    label.as_deref(),
                    activate,
                )
                .await
            }
        },
        BackendCommand::RemoveAccount { provider, name } => match mode {
            ConnectionMode::Local => local_ops::remove_account(ws, &provider, &name).await,
            ConnectionMode::Daemon => daemon::remove_account(cli, dcfg, &provider, &name).await,
        },
        BackendCommand::ProbeEngine { engine, prompt, route_hint } => local_ops::probe_engine(ws, &engine, &prompt, &route_hint).await,
        BackendCommand::RunSandboxCheck { mutation } => vec![local_ops::run_sandbox_check(ws, mutation)],
        BackendCommand::RefreshMemory { project, persona, query } => vec![local_ops::refresh_memory(ws, &project, &persona, &query).await],
        BackendCommand::RecordEpisode { project, persona, task_id, content, verified } => {
            local_ops::record_episode(ws, &project, &persona, &task_id, &content, verified).await
        }
        BackendCommand::ProposeLesson { project, persona, episode_id, content, conditions } => {
            local_ops::propose_lesson(ws, &project, &persona, &episode_id, &content, &conditions).await
        }
        BackendCommand::MemoryLifecycleOp { project, persona, id, action } => {
            local_ops::memory_lifecycle_op(ws, &project, &persona, &id, &action).await
        }
        BackendCommand::SaveDurableLesson { lesson, scratchpad_append } => {
            local_ops::save_durable_lesson(ws, &lesson, scratchpad_append).await
        }
        BackendCommand::RefreshPersonas => vec![local_security::refresh_personas(ws).await],
        BackendCommand::RunGuardrailCheck { command, text_to_redact, provenance_who, provenance_what, authority } => {
            vec![local_security::run_guardrail_check(&command, &text_to_redact, &provenance_who, &provenance_what, &authority)]
        }
        BackendCommand::McpSendRaw { json_rpc } => vec![local_security::handle_mcp_raw(ws, &json_rpc)],
        BackendCommand::FetchDaemonDiagnostics => vec![daemon_ws::fetch_diagnostics(cli, dcfg).await],
        BackendCommand::DispatchQueuedTask { task_id, engine } => {
            mission_ooda::dispatch_queued_task(ws, bus, &task_id, engine).await
        }
        BackendCommand::RefreshMissions => vec![mission_store::load_workspace_missions(ws)],
        BackendCommand::ClearMissions => mission_store::clear_workspace_missions(ws),
        BackendCommand::SetConfig { .. }
        | BackendCommand::ReconnectWs
        | BackendCommand::StartManagedDaemon
        | BackendCommand::StopManagedDaemon
        | BackendCommand::SendMission { .. }
        | BackendCommand::SupplementMission { .. }
        | BackendCommand::CancelMission { .. } => Vec::new(),
    }
}
