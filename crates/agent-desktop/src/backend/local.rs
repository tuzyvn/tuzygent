use crate::messages::BackendEvent;
use crate::model::{LiveEventEntry, OverviewSnapshot};
use agent_domain::{discover_workspace_roster, GuardrailPolicy, Priority, Task, TaskId};
use agent_engine::{configured_engine, ComputeEngine, EnginesConfig};
use agent_memory::{DurableMemoryStore, PersonaLoader, ScratchpadManager, SkillRegistry};
use agent_runtime::ooda::routing::ModelRouter;
use agent_runtime::{
    AutonomousOodaLoop, IdempotentSubmission, InterAgentBus, SandboxConfig, SqliteTaskStore,
    TaskService, TaskStore,
};
use chrono::Utc;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

pub fn open_task_service(workspace: &Path) -> anyhow::Result<(Arc<SqliteTaskStore>, TaskService)> {
    let store = Arc::new(SqliteTaskStore::new(workspace)?);
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let sandbox = SandboxConfig::from_engines_config(&cfg).ok();
    let svc = TaskService::new(store.clone(), workspace, 4, None, sandbox);
    Ok((store, svc))
}

pub fn resolve_engine(
    workspace: &Path,
    engine_name: Option<&str>,
    route_hint: Option<&str>,
) -> anyhow::Result<Arc<dyn ComputeEngine>> {
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    if let Some(name) = engine_name.map(str::trim).filter(|s| !s.is_empty()) {
        return configured_engine(&cfg, name, None).map_err(|e| anyhow::anyhow!("{e}"));
    }
    if let Some(hint) = route_hint.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(eng) = ModelRouter::new(cfg.clone(), None).select(hint, false) {
            return Ok(eng);
        }
    }
    configured_engine(&cfg, &cfg.defaults.engine, None).map_err(|e| anyhow::anyhow!("{e}"))
}

fn status_bucket(task: &Task) -> &'static str {
    use agent_domain::TaskStatus;
    match &task.status {
        TaskStatus::Scheduled { .. } => "scheduled",
        TaskStatus::Queued => "queued",
        TaskStatus::Dispatched { .. } | TaskStatus::PreparingSandbox => "dispatched",
        TaskStatus::Executing | TaskStatus::Supplementing { .. } | TaskStatus::SelfChecking => "executing",
        TaskStatus::WaitingApproval { .. } => "waiting_approval",
        TaskStatus::Completed => "completed",
        TaskStatus::Failed { .. } => "failed",
        TaskStatus::Canceled { .. } => "canceled",
        TaskStatus::Quarantined { .. } => "quarantined",
    }
}

pub fn live_log(event_type: &str, source: &str, summary: impl Into<String>) -> BackendEvent {
    BackendEvent::LiveEvent(LiveEventEntry {
        time: Utc::now().format("%H:%M:%S").to_string(),
        event_type: event_type.to_string(),
        source: source.to_string(),
        from_agent: source.to_string(),
        to_agent: String::new(),
        summary: summary.into(),
        payload_json: "{}".to_string(),
    })
}

pub async fn refresh_overview(workspace: &Path) -> BackendEvent {
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let mut available_engines: Vec<String> = cfg.engines.keys().cloned().collect();
    available_engines.sort();

    let mut task_counts = BTreeMap::new();
    let mut total_tasks = 0usize;
    if let Ok(store) = SqliteTaskStore::new(workspace) {
        if let Ok(tasks) = store.list_tasks(500, 0).await {
            total_tasks = tasks.len();
            for t in &tasks {
                *task_counts.entry(status_bucket(t).to_string()).or_insert(0) += 1;
            }
        }
    }

    let (rig_name, seats_count, targets_count) = match discover_workspace_roster(workspace) {
        Ok((specs, rig)) => (Some(rig.rig.name), rig.seats.len(), specs.len()),
        Err(_) => (None, 0, 0),
    };

    let lessons_count = DurableMemoryStore::new(workspace)
        .load_structured_lessons()
        .await
        .map(|v| v.len())
        .unwrap_or(0);
    let skills_count = SkillRegistry::new(workspace.join("skills"))
        .list_available_skills()
        .await
        .map(|v| v.len())
        .unwrap_or(0);

    BackendEvent::OverviewLoaded(OverviewSnapshot {
        workspace: workspace.to_string_lossy().into_owned(),
        engine_default: cfg.defaults.engine,
        available_engines,
        task_counts,
        total_tasks,
        rig_name,
        seats_count,
        targets_count,
        lessons_count,
        skills_count,
        health_ok: Some(true),
        health_version: "local-sdk".to_string(),
    })
}

pub async fn refresh_tasks(workspace: &Path, filter_status: &str) -> BackendEvent {
    match SqliteTaskStore::new(workspace) {
        Ok(store) => {
            let res = if filter_status.is_empty() || filter_status == "all" {
                store.list_tasks(200, 0).await
            } else {
                store.list_tasks_by_status(filter_status, 200, 0)
            };
            match res {
                Ok(list) => BackendEvent::TasksLoaded(list),
                Err(e) => BackendEvent::StatusMessage { ok: false, text: format!("Lỗi tải tasks: {e}") },
            }
        }
        Err(e) => BackendEvent::StatusMessage { ok: false, text: format!("Không mở được SQLite store: {e}") },
    }
}

pub async fn inspect_task(workspace: &Path, task_id: &str) -> Vec<BackendEvent> {
    let Ok((store, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };
    let id = TaskId(task_id.to_string());
    match svc.get_task_and_result(&id).await {
        Ok(Some((task, result))) => {
            let checkpoint = store.get_task_checkpoint(&id).await.ok().flatten();
            let review_revision = svc.review_revision(&task).ok();
            vec![BackendEvent::TaskInspected {
                task: Box::new(task),
                result,
                checkpoint,
                review_revision,
            }]
        }
        Ok(None) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Không tìm thấy task {task_id}") }],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi inspect task: {e}") }],
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn submit_task(
    workspace: &Path,
    bus: &InterAgentBus,
    title: String,
    goal: String,
    priority: Priority,
    engine_opt: Option<String>,
    persona_opt: Option<String>,
    idem_opt: Option<String>,
    run_immediately: bool,
) -> Vec<BackendEvent> {
    let Ok((store, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };

    if !run_immediately {
        let eng_name = engine_opt.as_deref().unwrap_or("default");
        let outcome = if let Some(key) = idem_opt.as_deref().filter(|s| !s.trim().is_empty()) {
            svc.submit_task_idempotent(&title, &goal, priority, eng_name, key)
                .await
                .and_then(|sub| match sub {
                    IdempotentSubmission::Created(id) | IdempotentSubmission::Existing(id) => Ok(id),
                    IdempotentSubmission::Conflict => Err(anyhow::anyhow!("Idempotency conflict for key '{key}'")),
                })
        } else {
            svc.submit_task_with_engine(&title, &goal, priority, eng_name).await
        };
        return match outcome {
            Ok(id) => vec![
                BackendEvent::StatusMessage { ok: true, text: format!("Đã tạo task {}", id.0) },
                live_log("task.queued", "desktop", format!("Queued '{}'", title)),
                refresh_tasks(workspace, "all").await,
            ],
            Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi tạo task: {e}") }],
        };
    }

    let engine = match resolve_engine(workspace, engine_opt.as_deref(), Some("planner")) {
        Ok(e) => e,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Không chọn được engine: {e}") }],
    };

    let mut task = Task::new(&title, &goal, priority);
    task.engine_name = Some(engine.engine_kind().to_string());
    if let Err(e) = store.save_task(&task).await {
        return vec![BackendEvent::StatusMessage { ok: false, text: format!("Không lưu được task: {e}") }];
    }

    let scratchpad = ScratchpadManager::for_task(workspace, &task.id.0);
    let durable = DurableMemoryStore::new(workspace);
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let mut ooda = AutonomousOodaLoop::new(
        engine,
        GuardrailPolicy::default_enterprise(),
        scratchpad,
        durable,
        &workspace.to_string_lossy(),
    )
    .with_bus(bus.clone())
    .with_checkpoint_store(store.clone())
    .with_max_parallel_subtasks(cfg.defaults.max_parallel_subtasks)
    .with_model_router(ModelRouter::new(cfg.clone(), engine_opt));

    if let Ok(sandbox) = SandboxConfig::from_engines_config(&cfg) {
        ooda = ooda.with_sandbox_config(sandbox);
    }

    if let Some(pid) = persona_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(profile) = PersonaLoader::load_from_dir(workspace.join("personas").join(pid)).await {
            ooda = ooda.with_persona(profile);
        }
    }

    let mut events = Vec::new();
    match ooda.run_goal_detailed(&mut task).await {
        Ok(res) => {
            let _ = store.save_task(&task).await;
            let _ = store.save_result(&res).await;
            let _ = store.save_checkpoint(&task.id, &task.subtasks).await;
            events.push(BackendEvent::StatusMessage {
                ok: true,
                text: format!("OODA hoàn tất task {} ({:?})", task.id.0, res.status),
            });
            events.push(BackendEvent::TaskInspected {
                task: Box::new(task),
                result: Some(res),
                checkpoint: None,
                review_revision: None,
            });
        }
        Err(e) => {
            let _ = store.save_task(&task).await;
            events.push(BackendEvent::StatusMessage { ok: false, text: format!("OODA lỗi: {e}") });
        }
    }
    events.push(refresh_tasks(workspace, "all").await);
    events
}

pub async fn cancel_task(workspace: &Path, task_id: &str) -> Vec<BackendEvent> {
    let Ok((_, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };
    match svc.cancel_task(&TaskId(task_id.to_string())).await {
        Ok(ok) => vec![
            BackendEvent::StatusMessage {
                ok,
                text: if ok { format!("Đã hủy task {task_id}") } else { format!("Task {task_id} không thể hủy") },
            },
            refresh_tasks(workspace, "all").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi hủy task: {e}") }],
    }
}

pub async fn approve_task(workspace: &Path, task_id: &str) -> Vec<BackendEvent> {
    let Ok((_, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };
    let Ok(engine) = resolve_engine(workspace, None, None) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không tìm thấy engine".into() }];
    };
    match svc.approve_task(&TaskId(task_id.to_string()), engine).await {
        Ok(ok) => vec![
            BackendEvent::StatusMessage { ok, text: format!("Approve {task_id}: {ok}") },
            refresh_tasks(workspace, "all").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Từ chối approve: {e}") }],
    }
}

pub async fn review_task(workspace: &Path, task_id: &str, rev: &str, reviewer: &str, approved: bool) -> Vec<BackendEvent> {
    let Ok((_, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };
    match svc.review_task(&TaskId(task_id.to_string()), rev, reviewer, approved).await {
        Ok(ok) => vec![
            BackendEvent::StatusMessage { ok, text: format!("Review task {task_id} => {ok}") },
            refresh_tasks(workspace, "all").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Review lỗi: {e}") }],
    }
}

pub async fn replay_task(workspace: &Path, task_id: &str, from_step: Option<usize>, dispatch: bool) -> Vec<BackendEvent> {
    let Ok((_, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };
    let id = TaskId(task_id.to_string());
    let res = if dispatch {
        let Ok(engine) = resolve_engine(workspace, None, None) else {
            return vec![BackendEvent::StatusMessage { ok: false, text: "Không tìm thấy engine".into() }];
        };
        svc.replay_task_from_checkpoint(&id, from_step, engine).await
    } else {
        svc.prepare_replay_from_checkpoint(&id, from_step).await
    };
    match res {
        Ok(t) => vec![
            BackendEvent::StatusMessage { ok: true, text: format!("Replay task {} sẵn sàng ({:?})", t.id.0, from_step) },
            refresh_tasks(workspace, "all").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Replay lỗi: {e}") }],
    }
}

pub async fn fork_task(
    workspace: &Path,
    task_id: &str,
    from_step: Option<usize>,
    new_title: Option<String>,
    new_goal: Option<String>,
    dispatch: bool,
) -> Vec<BackendEvent> {
    let Ok((_, svc)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được TaskService".into() }];
    };
    let id = TaskId(task_id.to_string());
    let res = if dispatch {
        let Ok(engine) = resolve_engine(workspace, None, None) else {
            return vec![BackendEvent::StatusMessage { ok: false, text: "Không tìm thấy engine".into() }];
        };
        svc.fork_and_dispatch_from_checkpoint(&id, from_step, new_title, new_goal, engine).await
    } else {
        svc.fork_task_from_checkpoint(&id, from_step, new_title, new_goal).await
    };
    match res {
        Ok(forked) => vec![
            BackendEvent::StatusMessage { ok: true, text: format!("Forked {} -> {}", task_id, forked.id.0) },
            live_log("task.forked", "desktop", format!("{} -> {}", task_id, forked.id.0)),
            refresh_tasks(workspace, "all").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Fork lỗi: {e}") }],
    }
}

