use agent_core::prelude::*;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};

use crate::state::AppState;

#[derive(Debug, Serialize, Deserialize)]
pub struct RunTaskReq {
    pub agent_id: String,
    pub goal: String,
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    pub sandbox: Option<String>,
    pub persona_path: Option<String>,
    /// Required when `sandbox` is `host` and the workspace config has not set
    /// `allow_host_sandbox`. Omitted from JSON when false so older clients stay compatible.
    #[serde(default, skip_serializing_if = "is_false")]
    pub allow_host: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Deserialize)]
pub struct SubmitTaskReq {
    pub title: String,
    pub goal: String,
    pub priority: Option<String>,
    pub engine: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ReviewTaskReq {
    pub revision: String,
    pub reviewer: String,
    pub approved: bool,
}

pub async fn run_task_handler(
    State(state): State<AppState>,
    Json(payload): Json<RunTaskReq>,
) -> impl IntoResponse {
    let ws_path = std::path::Path::new(&state.workspace);
    let config = EnginesConfig::load_hierarchical(Some(ws_path));

    let (persona_profile, persona_defaults) = match &payload.persona_path {
        Some(path) => match PersonaLoader::load_with_defaults_from_dir(path).await {
            Ok((profile, defaults)) => (Some(profile), defaults),
            Err(error) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": error.to_string()})),
                )
            }
        },
        None => (None, PersonaEngineDefaults::default()),
    };

    let selection = match resolve_engine_for_run(
        &config,
        payload.engine.as_deref(),
        payload.model.as_deref(),
        &persona_defaults,
    ) {
        Ok(selection) => selection,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": error.to_string()})),
            )
        }
    };

    let mut task = Task::new(&payload.goal, &payload.goal, Priority::High);
    task.assigned_agent = Some(AgentId::from_str(&payload.agent_id));
    let scratchpad = ScratchpadManager::for_task(&state.workspace, &task.id.0);
    let durable = DurableMemoryStore::new(&state.workspace);
    let guardrails = GuardrailPolicy::default_enterprise();

    let sandbox_cfg = (|| -> anyhow::Result<SandboxConfig> {
        let mut config = SandboxConfig::from_engines_config(&config)?;
        if let Some(driver) = &payload.sandbox {
            config.driver = SandboxDriverKind::parse(driver)?;
        }
        if payload.allow_host {
            config.allow_host_execution = true;
        }
        config.ensure_host_execution_allowed()?;
        Ok(config)
    })();
    let sandbox_cfg = match sandbox_cfg {
        Ok(config) => config,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": error.to_string()})),
            )
        }
    };

    let mut ooda = AutonomousOodaLoop::new(
        selection.engine,
        guardrails,
        scratchpad,
        durable,
        &state.workspace,
    )
    .with_timeout_seconds(config.defaults.timeout_seconds)
    .with_max_parallel_subtasks(config.defaults.max_parallel_subtasks)
    .with_sandbox_config(sandbox_cfg)
    .with_bus(state.bus.clone());

    if let Some(router) = selection.model_router {
        ooda = ooda.with_model_router(router);
    }
    if let Some(profile) = persona_profile {
        ooda = ooda.with_persona(profile);
    }
    if let Some(ref project_id) = payload.project_id {
        ooda = ooda.with_project_id(project_id);
    }

    match ooda.run_goal(&mut task).await {
        Ok(final_status) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": format!("{:?}", final_status),
                "task_id": task.id.to_string(),
                "goal": payload.goal,
                "agent_id": payload.agent_id,
                "engine_used": selection.engine_name,
                "model": selection.model,
                "project_id": payload.project_id,
                "subtasks_count": task.subtasks.len(),
            })),
        ),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "status": "failed",
                "error": err.to_string(),
            })),
        ),
    }
}

pub async fn submit_task_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<SubmitTaskReq>,
) -> impl IntoResponse {
    let ws_path = std::path::Path::new(&state.workspace);
    let config = EnginesConfig::load_hierarchical(Some(ws_path));
    let selection = match resolve_engine_for_run(
        &config,
        payload.engine.as_deref(),
        payload.model.as_deref(),
        &PersonaEngineDefaults::default(),
    ) {
        Ok(selection) => selection,
        Err(error) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": error.to_string()})),
            )
                .into_response()
        }
    };
    let engine_name = selection.engine_name.as_str();
    let engine = selection.engine;
    let priority = match payload.priority.as_deref().unwrap_or("normal") {
        "low" => Priority::Low,
        "high" => Priority::High,
        "critical" => Priority::Critical,
        _ => Priority::Normal,
    };

    let key = match headers.get("idempotency-key") {
        None => None,
        Some(value) => match value.to_str() {
            Ok(key)
                if !key.is_empty()
                    && key.len() <= 128
                    && key.bytes().all(|b| b.is_ascii_graphic()) =>
            {
                Some(key)
            }
            _ => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": "Invalid Idempotency-Key"})),
                )
                    .into_response()
            }
        },
    };
    let submission = if let Some(key) = key {
        state
            .task_service
            .submit_task_idempotent(&payload.title, &payload.goal, priority, engine_name, key)
            .await
    } else {
        state
            .task_service
            .submit_task_with_engine(&payload.title, &payload.goal, priority, engine_name)
            .await
            .map(agent_runtime::IdempotentSubmission::Created)
    };
    match submission {
        Ok(agent_runtime::IdempotentSubmission::Conflict) => (StatusCode::CONFLICT, Json(serde_json::json!({"error": "Idempotency-Key was already used for a different request"}))).into_response(),
        Ok(submission) => {
            let (task_id, replayed) = match submission {
                agent_runtime::IdempotentSubmission::Created(id) => (id, false),
                agent_runtime::IdempotentSubmission::Existing(id) => (id, true),
                agent_runtime::IdempotentSubmission::Conflict => unreachable!(),
            };
            if !replayed { state.task_service.dispatch(task_id.clone(), engine); }
            let status = match state.task_service.get_task(&task_id).await {
                Ok(Some(task)) => task.status,
                Ok(None) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": "Submitted task not found"}))).into_response(),
                Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error": err.to_string()}))).into_response(),
            };

            (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({
                    "task_id": task_id.to_string(),
                    "status": if replayed { serde_json::to_value(status).unwrap_or(serde_json::Value::Null) } else { serde_json::json!("queued") },
                    "replayed": replayed,
                    "tracking_url": format!("/api/v1/tasks/{}", task_id),
                })),
            ).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        ).into_response(),
    }
}

pub async fn list_tasks_handler(State(state): State<AppState>) -> impl IntoResponse {
    match state.task_service.list_tasks(50, 0).await {
        Ok(tasks) => Json(serde_json::json!({ "tasks": tasks })),
        Err(err) => Json(serde_json::json!({ "error": err.to_string(), "tasks": [] })),
    }
}

pub async fn get_task_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let task_id = TaskId(id);
    match state.task_service.get_task_and_result(&task_id).await {
        Ok(Some((task, result))) => {
            let review_revision = match state.task_service.review_revision(&task) {
                Ok(revision) => revision,
                Err(err) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(serde_json::json!({ "error": err.to_string() })),
                    )
                        .into_response()
                }
            };
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "task": task,
                    "result": result,
                    "review_revision": review_revision,
                })),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Task not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn review_task_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(payload): Json<ReviewTaskReq>,
) -> impl IntoResponse {
    match state
        .task_service
        .review_task(
            &TaskId(id),
            &payload.revision,
            &payload.reviewer,
            payload.approved,
        )
        .await
    {
        Ok(true) => (StatusCode::OK, Json(serde_json::json!({"reviewed": true}))).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Task not found"})),
        )
            .into_response(),
        Err(err) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({"error": err.to_string()})),
        )
            .into_response(),
    }
}

pub async fn cancel_task_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let task_id = TaskId(id);
    match state.task_service.cancel_task(&task_id).await {
        Ok(true) => (
            StatusCode::OK,
            Json(serde_json::json!({ "canceled": true })),
        )
            .into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Task not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

pub async fn approve_task_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let task_id = TaskId(id);
    let ws_path = std::path::Path::new(&state.workspace);
    let config = EnginesConfig::load_hierarchical(Some(ws_path));
    let engine = match agent_engine::configured_engine(&config, &config.defaults.engine, None) {
        Ok(e) => e,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": err.to_string() })),
            )
                .into_response()
        }
    };

    match state.task_service.approve_task(&task_id, engine).await {
        Ok(true) => (StatusCode::OK, Json(serde_json::json!({ "resumed": true }))).into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Task not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}
