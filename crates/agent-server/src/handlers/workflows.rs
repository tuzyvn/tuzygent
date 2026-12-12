use agent_core::prelude::*;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde::Deserialize;

use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct RunWorkflowReq {
    #[serde(default)]
    pub workflow: Option<WorkflowDefinition>,
    #[serde(default)]
    pub synthesis: Option<OrchestratedSynthesisConfig>,
    #[serde(default)]
    pub trigger_payload: Option<serde_json::Value>,
    #[serde(default)]
    pub persona_dir: Option<String>,
    #[serde(default)]
    pub max_parallelism: Option<usize>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub triggered_by: Option<String>,
}

pub async fn run_workflow_handler(
    State(state): State<AppState>,
    Json(payload): Json<RunWorkflowReq>,
) -> impl IntoResponse {
    let definition = match (payload.workflow, payload.synthesis) {
        (Some(wf), None) => wf,
        (None, Some(cfg)) => WorkflowDefinition::orchestrated_synthesis(cfg),
        (Some(_), Some(_)) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "Provide either 'workflow' or 'synthesis', not both"
                })),
            )
                .into_response();
        }
        (None, None) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "Missing required 'workflow' or 'synthesis' payload"
                })),
            )
                .into_response();
        }
    };

    let persona_dir = payload.persona_dir.as_deref().unwrap_or("personas");
    let mut orchestrator = WorkflowOrchestrator::new(&state.workspace, persona_dir);
    if let Some(limit) = payload.max_parallelism {
        orchestrator = orchestrator.with_max_parallelism(limit);
    }

    let guardrail = GuardrailPolicy::default_enterprise();
    let dry_report = orchestrator.dry_run(&definition, Some(&guardrail));
    if !dry_report.valid {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "valid": false,
                "dry_run": dry_report,
            })),
        )
            .into_response();
    }

    if payload.dry_run {
        return (
            StatusCode::OK,
            Json(serde_json::json!({
                "valid": true,
                "dry_run": dry_report,
            })),
        )
            .into_response();
    }

    let triggered_by = payload.triggered_by.as_deref().unwrap_or("api-server");
    match orchestrator
        .execute_workflow(&definition, payload.trigger_payload, triggered_by)
        .await
    {
        Ok(report) => (
            StatusCode::OK,
            Json(serde_json::json!({ "report": report })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}
