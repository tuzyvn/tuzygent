use crate::backend::local::{open_task_service, refresh_overview, refresh_tasks, resolve_engine};
use crate::backend::mission::{resolve_ready_engine, ActiveMissions};
use crate::messages::BackendEvent;
use agent_domain::{GuardrailPolicy, Priority, Task, TaskId};
use agent_engine::EnginesConfig;
use agent_memory::{DurableMemoryStore, PersonaLoader, ScratchpadManager};
use agent_runtime::ooda::routing::ModelRouter;
use agent_runtime::{
    AutonomousOodaLoop, InterAgentBus, SandboxConfig, SandboxDriverKind, TaskStore,
};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[allow(clippy::too_many_arguments)]
pub async fn run_ooda_mission<F>(
    workspace: &Path,
    bus: &InterAgentBus,
    active: &ActiveMissions,
    mission_id: &str,
    prompt: &str,
    engine_opt: Option<String>,
    persona_opt: Option<String>,
    auto_approve: bool,
    use_sandbox: bool,
    cancel: &Arc<AtomicBool>,
    mut emit: F,
) -> (bool, String, Option<String>)
where
    F: FnMut(BackendEvent),
{
    let Ok((store, _svc)) = open_task_service(workspace) else {
        return (false, "Không mở được SqliteTaskStore".into(), None);
    };
    let (engine, chosen_name, note) = match resolve_ready_engine(workspace, engine_opt.as_deref()) {
        Ok(r) => r,
        Err(e) => return (false, format!("Không chọn được engine: {e}"), None),
    };
    if let Some(n) = note {
        emit(BackendEvent::MissionChunk {
            mission_id: mission_id.to_string(),
            chunk: n,
        });
    }

    let title: String = prompt.lines().next().unwrap_or("Nhiệm vụ").chars().take(60).collect();
    let mut task = Task::new(&title, prompt, Priority::Normal);
    task.engine_name = Some(chosen_name.clone());
    if let Err(e) = store.save_task(&task).await {
        return (false, format!("Lưu task lỗi: {e}"), None);
    }

    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let mut ooda = AutonomousOodaLoop::new(
        engine,
        GuardrailPolicy::default_enterprise(),
        ScratchpadManager::for_task(workspace, &task.id.0),
        DurableMemoryStore::new(workspace),
        &workspace.to_string_lossy(),
    )
    .with_bus(bus.clone())
    .with_checkpoint_store(store.clone())
    .with_cancellation_token(cancel.clone())
    .with_auto_approve(auto_approve)
    .with_max_parallel_subtasks(cfg.defaults.max_parallel_subtasks)
    .with_model_router(ModelRouter::new(cfg.clone(), Some(chosen_name)));

    if use_sandbox {
        if let Ok(sandbox) = SandboxConfig::from_engines_config(&cfg) {
            ooda = ooda.with_sandbox_config(sandbox);
        }
    } else {
        ooda = ooda.with_sandbox_config(SandboxConfig {
            driver: SandboxDriverKind::Host,
            // Host execution still needs the workspace's explicit opt-in.
            allow_host_execution: cfg.security.allow_host_sandbox,
            ..SandboxConfig::default()
        });
    }
    if let Some(pid) = persona_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(profile) = PersonaLoader::load_from_dir(workspace.join("personas").join(pid)).await {
            ooda = ooda.with_persona(profile);
        }
    }
    if let Ok(mut guard) = active.lock() {
        if let Some(handle) = guard.get_mut(mission_id) {
            handle.supplement = Some(ooda.supplement_controller());
        }
    }

    let tid = task.id.0.clone();
    match ooda.run_goal_detailed(&mut task).await {
        Ok(res) => {
            let _ = store.save_task(&task).await;
            let _ = store.save_result(&res).await;
            let _ = store.save_checkpoint(&task.id, &task.subtasks).await;
            let ok = !matches!(
                task.status,
                agent_domain::TaskStatus::Failed { .. } | agent_domain::TaskStatus::Canceled { .. }
            );
            let detail = format!("Task {tid} ({} ms): {}", res.duration_ms, res.summary);
            emit(BackendEvent::TaskInspected {
                task: Box::new(task),
                result: Some(res),
                checkpoint: None,
                review_revision: None,
            });
            (ok, detail, Some(tid))
        }
        Err(e) => {
            let _ = store.save_task(&task).await;
            (false, format!("OODA lỗi ({tid}): {e}"), Some(tid))
        }
    }
}

pub async fn dispatch_queued_task(
    workspace: &Path,
    bus: &InterAgentBus,
    task_id: &str,
    engine_opt: Option<String>,
) -> Vec<BackendEvent> {
    let Ok((store, _)) = open_task_service(workspace) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được SqliteTaskStore".into() }];
    };
    let id = TaskId(task_id.to_string());
    let Ok(Some(mut task)) = store.get_task(&id).await else {
        return vec![BackendEvent::StatusMessage { ok: false, text: format!("Không thấy task {task_id}") }];
    };
    let eng_req = engine_opt.or_else(|| task.engine_name.clone());
    let engine = match resolve_engine(workspace, eng_req.as_deref(), Some("planner")) {
        Ok(e) => e,
        Err(_) => match resolve_ready_engine(workspace, None) {
            Ok((e, _, _)) => e,
            Err(err) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Engine lỗi: {err}") }],
        },
    };
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let ooda = AutonomousOodaLoop::new(
        engine,
        GuardrailPolicy::default_enterprise(),
        ScratchpadManager::for_task(workspace, &task.id.0),
        DurableMemoryStore::new(workspace),
        &workspace.to_string_lossy(),
    )
    .with_bus(bus.clone())
    .with_checkpoint_store(store.clone())
    .with_model_router(ModelRouter::new(cfg.clone(), None))
    .with_max_parallel_subtasks(cfg.defaults.max_parallel_subtasks)
    .with_sandbox_config(SandboxConfig {
        driver: SandboxDriverKind::Host,
        // Host execution still needs the workspace's explicit opt-in.
        allow_host_execution: cfg.security.allow_host_sandbox,
        ..SandboxConfig::default()
    });

    let mut events = Vec::new();
    match ooda.run_goal_detailed(&mut task).await {
        Ok(res) => {
            let _ = store.save_task(&task).await;
            let _ = store.save_result(&res).await;
            let _ = store.save_checkpoint(&task.id, &task.subtasks).await;
            events.push(BackendEvent::StatusMessage {
                ok: true,
                text: format!("Đã chạy task {} -> {:?}", task.id.0, res.status),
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
            events.push(BackendEvent::StatusMessage { ok: false, text: format!("Chạy task {task_id} lỗi: {e}") });
        }
    }
    events.push(refresh_tasks(workspace, "all").await);
    events.push(refresh_overview(workspace).await);
    events
}
