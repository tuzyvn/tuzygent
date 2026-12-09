pub mod budget;
pub mod parallel;
pub mod context;
pub mod result_handler;
pub mod types;

pub use budget::ContextBudget;
pub use context::{
    compact_working_context_with_budget, estimate_tokens, resolve_active_system_context,
    resolve_active_system_context_with_budget, DEFAULT_WORKING_CONTEXT_TOKEN_BUDGET,
};
pub use result_handler::handle_subtask_execution_result;
pub use types::{is_auth_or_quota_message, QueueExecutionOutcome, StepAction};

use super::helpers::{build_engine_input, publish_subtask_executing};
use crate::ooda::execution::safety::check_and_apply_guardrail_policy;
use crate::ooda::execution::SubtaskExecutor;
use agent_domain::{SubTask, Task, TaskStatus, VerificationResult};
use agent_engine::{EngineError, EngineOutput};
use std::path::Path;
use tracing::{info, info_span, Instrument};

/// Executes a single subtask step including safety check, event emission, execution, and outcome resolution.
#[allow(clippy::too_many_arguments)]
pub async fn execute_single_step(
    executor: &SubtaskExecutor,
    task: &mut Task,
    subtask_index: usize,
    active_workdir: &Path,
    long_term_ctx: &str,
    working_context: &mut String,
    all_verifications: &mut Vec<VerificationResult>,
    total_remediations_spawned: &mut usize,
) -> Result<StepAction, String> {
    execute_prepared_step(
        executor,
        task,
        subtask_index,
        active_workdir,
        long_term_ctx,
        working_context,
        all_verifications,
        total_remediations_spawned,
        None,
    )
    .await
}

/// Same as [`execute_single_step`], but reuses an engine result the runner already
/// fetched in parallel instead of calling the engine again.
#[allow(clippy::too_many_arguments)]
pub async fn execute_prepared_step(
    executor: &SubtaskExecutor,
    task: &mut Task,
    subtask_index: usize,
    active_workdir: &Path,
    long_term_ctx: &str,
    working_context: &mut String,
    all_verifications: &mut Vec<VerificationResult>,
    total_remediations_spawned: &mut usize,
    prefetched: Option<Result<EngineOutput, EngineError>>,
) -> Result<StepAction, String> {
    let mut subtask = match task.subtasks.get(subtask_index) {
        Some(s) => s.clone(),
        None => {
            let err = format!(
                "Subtask index {} out of bounds (subtasks len: {})",
                subtask_index,
                task.subtasks.len()
            );
            task.status = TaskStatus::Failed { error: err.clone() };
            return Err(err);
        }
    };

    info!(
        "⚙️ [OODA] [{}/{}] Executing: {} ({})",
        subtask_index + 1,
        task.subtasks.len(),
        subtask.title,
        subtask.id
    );

    // Safety Guardrail Check (Red-line & Shell policy)
    if let Err(blocked_reason) = check_and_apply_guardrail_policy(
        &executor.guardrail,
        &executor.durable,
        task,
        subtask_index,
    )
    .await
    {
        return Ok(StepAction::Halt(
            QueueExecutionOutcome::BlockedWaitingApproval {
                reason: blocked_reason,
            },
        ));
    }

    subtask.status = TaskStatus::Executing;
    if let Some(slot) = task.subtasks.get_mut(subtask_index) {
        *slot = subtask.clone();
    }

    publish_subtask_executing(executor.bus.as_ref(), &task.id.0, &subtask);

    let active_system_context =
        resolve_active_system_context(executor, long_term_ctx, working_context).await;

    let act_span = info_span!(
        "ooda_phase",
        task_id = %task.id.0,
        subtask_id = %subtask.id,
        execution_phase = crate::ooda::OODA_PHASE_ACT,
    );

    let execution_result = match prefetched {
        Some(result) => result,
        None => {
            run_subtask_engine(executor, task, &subtask, &active_system_context, active_workdir)
                .instrument(act_span.clone())
                .await
        }
    };

    handle_subtask_execution_result(
        executor,
        task,
        subtask_index,
        subtask,
        execution_result,
        active_workdir,
        &active_system_context,
        working_context,
        all_verifications,
        total_remediations_spawned,
    )
    .instrument(act_span)
    .await
}

/// Build the engine input for `subtask`, pick its engine and run it.
pub async fn run_subtask_engine(
    executor: &SubtaskExecutor,
    task: &Task,
    subtask: &SubTask,
    active_system_context: &str,
    active_workdir: &Path,
) -> Result<EngineOutput, EngineError> {
    let engine_input = build_engine_input(
        executor,
        task,
        subtask,
        active_system_context,
        active_workdir,
    );

    let chosen = match &executor.model_router {
        Some(router) => {
            let verifier = crate::verifier::TaskVerifier::with_policy(
                active_workdir,
                executor.sandbox_config.clone().unwrap_or_default(),
                executor.guardrail.clone(),
            );
            let has_structured_check = verifier.parse_specs(&subtask.expected_verification).iter().any(|spec| !matches!(spec, agent_domain::VerificationSpec::Custom { .. }));
            let known = subtask.work_type.as_deref().zip(subtask.required_tools.as_ref());
            let (kind, needs_tools) = match known {
                Some((kind, tools)) => (kind, !matches!(kind, "analysis" | "summary") || !tools.is_empty() || subtask.is_remediation() || subtask.verification_spec.is_some() || has_structured_check),
                None => ("implementation", true),
            };
            router.select(kind, needs_tools)
        }
        None => Ok(executor.engine.clone()),
    };
    match chosen {
        Ok(engine) => executor.execute_selected(&engine_input, engine).await,
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests;
