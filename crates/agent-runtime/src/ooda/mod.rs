mod context;
mod decomposition;
pub mod execution;
mod hindsight;
mod lifecycle;
pub mod routing;

pub use decomposition::GoalDecomposer;
pub use execution::{
    QueueExecutionOutcome, SubtaskExecutor, MAX_SUBTASK_RETRIES, MAX_TOTAL_REMEDIATIONS,
};
pub use routing::{
    resolve_engine_and_model, resolve_engine_for_run, resolve_engine_for_run_with_account,
    EngineSelection, ModelRouter,
};

pub const OODA_PHASE_OBSERVE: &str = "Observe";
pub const OODA_PHASE_ORIENT: &str = "Orient";
pub const OODA_PHASE_DECIDE: &str = "Decide";
pub const OODA_PHASE_ACT: &str = "Act";
pub const OODA_PHASE_REMEDIATE: &str = "Remediate";

use crate::bus::InterAgentBus;
use crate::sandbox::SandboxConfig;
use crate::supplement::InFlightSupplementController;
use agent_domain::GuardrailPolicy;
use agent_engine::ComputeEngine;
use agent_memory::{DurableMemoryStore, ScratchpadManager};
use std::sync::Arc;

pub(crate) async fn wait_for_cancellation(token: &Option<Arc<std::sync::atomic::AtomicBool>>) {
    if let Some(token) = token {
        while !token.load(std::sync::atomic::Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    } else {
        std::future::pending::<()>().await;
    }
}

/// Autonomous OODA Loop Facade
///
/// Coordinates sandbox preparation, agent briefing, memory retrieval,
/// goal decomposition (`GoalDecomposer`), subtask execution & dynamic
/// backtracking (`SubtaskExecutor`), and episode recording.
pub struct AutonomousOodaLoop {
    pub(crate) engine: Arc<dyn ComputeEngine>,
    pub(crate) model_router: Option<routing::ModelRouter>,
    pub(crate) guardrail: GuardrailPolicy,
    pub(crate) scratchpad: ScratchpadManager,
    pub(crate) durable: DurableMemoryStore,
    pub(crate) workspace_dir: String,
    pub(crate) supplement_ctrl: InFlightSupplementController,
    pub(crate) sandbox_config: Option<SandboxConfig>,
    pub(crate) bus: Option<InterAgentBus>,
    pub(crate) timeout_seconds: u64,
    pub(crate) persona: Option<agent_domain::AgentPersonaProfile>,
    pub(crate) cancellation_token: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) checkpoint_store: Option<Arc<dyn crate::task_store::TaskStore>>,
    pub(crate) auto_approve: bool,
    pub(crate) backoff_policy: Option<agent_engine::BackoffPolicy>,
    pub(crate) context_budget: Option<crate::ooda::execution::runner::step::ContextBudget>,
    pub(crate) max_parallel_subtasks: Option<usize>,
    pub(crate) project_id: Option<String>,
    pub(crate) hindsight_config: Option<agent_memory::HindsightConfig>,
}

impl AutonomousOodaLoop {
    pub fn new(
        engine: Arc<dyn ComputeEngine>,
        guardrail: GuardrailPolicy,
        scratchpad: ScratchpadManager,
        durable: DurableMemoryStore,
        workspace_dir: &str,
    ) -> Self {
        Self {
            engine,
            model_router: None,
            guardrail,
            scratchpad,
            durable,
            workspace_dir: workspace_dir.to_string(),
            supplement_ctrl: InFlightSupplementController::new(16),
            sandbox_config: None,
            bus: None,
            timeout_seconds: 300,
            persona: None,
            cancellation_token: None,
            checkpoint_store: None,
            auto_approve: false,
            backoff_policy: None,
            context_budget: None,
            max_parallel_subtasks: None,
            project_id: None,
            hindsight_config: None,
        }
    }

    /// Scopes Hindsight project/persona memory banks explicitly without touching global env vars.
    pub fn with_project_id(mut self, project_id: impl Into<String>) -> Self {
        let trimmed = project_id.into().trim().to_string();
        self.project_id = (!trimmed.is_empty()).then_some(trimmed);
        self
    }

    /// Provides an explicit `HindsightConfig` for embedded multi-tenant callers.
    pub fn with_hindsight_config(mut self, config: agent_memory::HindsightConfig) -> Self {
        self.hindsight_config = Some(config);
        self
    }

    /// Cap concurrent engine calls for independent subtasks (default 4, `1` = sequential).
    pub fn with_max_parallel_subtasks(mut self, limit: usize) -> Self {
        self.max_parallel_subtasks = Some(limit);
        self
    }

    pub fn with_model_router(mut self, router: routing::ModelRouter) -> Self {
        self.model_router = Some(router);
        self
    }

    pub fn with_context_budget(
        mut self,
        budget: crate::ooda::execution::runner::step::ContextBudget,
    ) -> Self {
        self.context_budget = Some(budget);
        self
    }

    pub fn with_backoff_policy(mut self, policy: agent_engine::BackoffPolicy) -> Self {
        self.backoff_policy = Some(policy);
        self
    }

    pub fn backoff_policy(&self) -> Option<&agent_engine::BackoffPolicy> {
        self.backoff_policy.as_ref()
    }

    pub fn with_auto_approve(mut self, auto_approve: bool) -> Self {
        self.auto_approve = auto_approve;
        self
    }

    pub fn with_persona(mut self, profile: agent_domain::AgentPersonaProfile) -> Self {
        self.persona = Some(profile);
        self
    }

    pub fn with_cancellation_token(mut self, token: Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.cancellation_token = Some(token);
        self
    }

    pub fn with_checkpoint_store(mut self, store: Arc<dyn crate::task_store::TaskStore>) -> Self {
        self.checkpoint_store = Some(store);
        self
    }

    pub fn with_timeout_seconds(mut self, seconds: u64) -> Self {
        self.timeout_seconds = seconds.max(1);
        self
    }

    pub fn with_bus(mut self, bus: InterAgentBus) -> Self {
        self.bus = Some(bus);
        self
    }

    pub fn with_sandbox_config(mut self, config: SandboxConfig) -> Self {
        self.sandbox_config = Some(config);
        self
    }

    pub fn supplement_controller(&self) -> InFlightSupplementController {
        self.supplement_ctrl.clone()
    }

    pub fn decomposer(&self) -> GoalDecomposer {
        let mut decomposer = GoalDecomposer::new(
            self.engine.clone(),
            self.guardrail.clone(),
            &self.workspace_dir,
            self.sandbox_config.clone(),
            self.timeout_seconds,
        );
        if let Some(ref policy) = self.backoff_policy {
            decomposer = decomposer.with_backoff_policy(policy.clone());
        }
        decomposer
    }

    pub fn executor(&self) -> SubtaskExecutor {
        let mut exec = SubtaskExecutor::new(
            self.engine.clone(),
            self.guardrail.clone(),
            self.scratchpad.clone(),
            self.durable.clone(),
            &self.workspace_dir,
            self.supplement_ctrl.clone(),
            self.sandbox_config.clone(),
            self.bus.clone(),
            self.timeout_seconds,
        );
        if let Some(ref router) = self.model_router {
            exec = exec.with_model_router(router.clone());
        }
        if let Some(ref token) = self.cancellation_token {
            exec = exec.with_cancellation_token(token.clone());
        }
        if let Some(ref store) = self.checkpoint_store {
            exec = exec.with_checkpoint_store(store.clone());
        }
        if self.auto_approve {
            exec = exec.with_auto_approve(true);
        }
        if let Some(ref policy) = self.backoff_policy {
            exec = exec.with_backoff_policy(policy.clone());
        }
        if let Some(ref budget) = self.context_budget {
            exec = exec.with_context_budget(*budget);
        }
        if let Some(limit) = self.max_parallel_subtasks {
            exec = exec.with_max_parallel_subtasks(limit);
        }
        exec
    }

    /// Khởi tạo ScopedScratchpad phân cấp cho sub-agent được ủy quyền
    pub fn scoped_scratchpad(
        &self,
        sub_agent_or_subtask_id: &str,
        access: agent_memory::ScopeAccess,
    ) -> agent_memory::ScopedScratchpad {
        self.scratchpad
            .scoped_child(sub_agent_or_subtask_id, access)
    }

    /// Khởi tạo ScopedScratchpad cô lập hoàn toàn cho sub-agent, cấm đọc trộm bộ nhớ cha
    pub fn isolated_scratchpad(
        &self,
        sub_agent_or_subtask_id: &str,
    ) -> agent_memory::ScopedScratchpad {
        self.scratchpad.isolated_child(sub_agent_or_subtask_id)
    }
}

#[cfg(test)]
mod public_api_tests;
