use agent_core::prelude::*;
use clap::Parser;
use std::sync::Arc;

use crate::metrics::ResilientMetricsService;

#[derive(Parser, Debug, Clone)]
#[command(name = "agent-server")]
#[command(about = "AgentCore Standalone REST & WebSocket Daemon Server")]
pub struct ServerCli {
    #[arg(short = 'H', long, default_value = "127.0.0.1")]
    pub host: String,

    #[arg(short, long, default_value_t = 8080)]
    pub port: u16,

    #[arg(short, long, default_value = ".")]
    pub workspace: String,

    /// Shared API token. Empty is allowed only for a loopback bind, or with
    /// `--allow-unauthenticated-bind` on any other address.
    #[arg(
        long,
        env = "TUZYGENT_API_TOKEN",
        hide_env_values = true,
        default_value = ""
    )]
    pub api_token: String,

    /// Bind a non-loopback address without an API token. The process logs a warning.
    #[arg(
        long,
        env = "TUZYGENT_ALLOW_UNAUTHENTICATED_BIND",
        default_value_t = false
    )]
    pub allow_unauthenticated_bind: bool,

    #[arg(long, env = "TUZYGENT_ALLOWED_ORIGINS", value_delimiter = ',')]
    pub allowed_origins: Vec<String>,
}

#[derive(Clone)]
pub struct AppState {
    pub supervisor: Arc<AgentSupervisor>,
    pub bus: InterAgentBus,
    pub workspace: String,
    pub vault: Arc<agent_engine::AccountVault>,
    pub task_service: Arc<agent_runtime::TaskService>,
    pub metrics: Arc<ResilientMetricsService>,
}

impl AppState {
    pub fn new(
        supervisor: Arc<AgentSupervisor>,
        bus: InterAgentBus,
        workspace: String,
        vault: Arc<agent_engine::AccountVault>,
        task_service: Arc<agent_runtime::TaskService>,
    ) -> Self {
        Self {
            supervisor,
            bus,
            workspace,
            vault,
            task_service,
            metrics: Arc::new(ResilientMetricsService::default()),
        }
    }
}
