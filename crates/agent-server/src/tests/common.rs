use std::sync::Arc;

use agent_core::prelude::*;
use axum::Router;

use crate::{build_app, AppState, AuthState};

pub fn app() -> Result<Router, Box<dyn std::error::Error>> {
    app_with_auth(AuthState::new(
        Arc::new("test-secret".into()),
        vec!["https://dashboard.example".parse()?],
    ))
}

pub fn app_with_auth(auth: AuthState) -> Result<Router, Box<dyn std::error::Error>> {
    let bus = InterAgentBus::new(16);
    let task_store = Arc::new(agent_runtime::SqliteTaskStore::memory()?);
    let task_service = Arc::new(agent_runtime::TaskService::new(
        task_store, "/tmp", 2, None, None,
    ));
    Ok(build_app(
        AppState {
            supervisor: Arc::new(AgentSupervisor::new(bus.clone())),
            bus,
            workspace: "/tmp".into(),
            task_service,
            metrics: Arc::new(crate::metrics::ResilientMetricsService::default()),
        },
        auth,
    ))
}
