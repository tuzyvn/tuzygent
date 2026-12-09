//! Start the engine calls of independent subtasks together.
//!
//! Only the engine call runs in parallel. The runner still applies each result in plan
//! order, so verification, remediation, checkpoints and events behave exactly as in a
//! sequential run.

use super::context::resolve_active_system_context;
use super::run_subtask_engine;
use crate::ooda::execution::safety::evaluate_command_safety;
use crate::ooda::execution::SubtaskExecutor;
use agent_domain::{Task, TaskStatus};
use agent_engine::{EngineError, EngineOutput};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Engine results fetched ahead of time, keyed by subtask ID.
pub type PrefetchedResults = HashMap<String, Result<EngineOutput, EngineError>>;

/// Indices of the subtasks that may call their engine now, together with the subtask at
/// `current`. Empty when fewer than two qualify.
///
/// A subtask qualifies when it is queued, is not a remediation step, declares
/// `depends_on` explicitly, has every dependency completed, and passes the guardrail.
/// A subtask without `depends_on` waits for every earlier subtask, as before.
pub fn ready_batch(
    executor: &SubtaskExecutor,
    task: &Task,
    current: usize,
    prefetched: &PrefetchedResults,
) -> Vec<usize> {
    let limit = executor.max_parallel_subtasks;
    if limit < 2 {
        return Vec::new();
    }
    let completed: HashSet<&str> = task
        .subtasks
        .iter()
        .filter(|subtask| subtask.status == TaskStatus::Completed)
        .map(|subtask| subtask.id.as_str())
        .collect();
    let is_ready = |index: usize| {
        let subtask = &task.subtasks[index];
        subtask.status == TaskStatus::Queued
            && !subtask.is_remediation()
            && !prefetched.contains_key(&subtask.id)
            && subtask.depends_on.as_ref().is_some_and(|dependencies| {
                dependencies
                    .iter()
                    .all(|dependency| completed.contains(dependency.as_str()))
            })
            && evaluate_command_safety(&executor.guardrail, &subtask.command_or_prompt).is_ok()
    };

    if current >= task.subtasks.len() || !is_ready(current) {
        return Vec::new();
    }
    let mut batch = vec![current];
    batch.extend(
        (current + 1..task.subtasks.len())
            .filter(|&index| is_ready(index))
            .take(limit - 1),
    );
    if batch.len() < 2 {
        batch.clear();
    }
    batch
}

/// Run the engine for every subtask in `batch` at once and keep the results.
///
/// The batch is checkpointed as `Executing` first, so a crash during the calls leaves
/// those steps for reconciliation instead of running them again silently.
pub async fn prefetch_batch(
    executor: &SubtaskExecutor,
    task: &mut Task,
    batch: &[usize],
    active_workdir: &Path,
    long_term_ctx: &str,
    working_context: &str,
    prefetched: &mut PrefetchedResults,
) -> Result<(), String> {
    let context = resolve_active_system_context(executor, long_term_ctx, working_context).await;
    for &index in batch {
        task.subtasks[index].status = TaskStatus::Executing;
    }
    executor.checkpoint(task).await?;

    let snapshot: &Task = task;
    let calls = batch.iter().map(|&index| {
        let subtask = &snapshot.subtasks[index];
        let context = context.as_str();
        async move {
            let result =
                run_subtask_engine(executor, snapshot, subtask, context, active_workdir).await;
            (subtask.id.clone(), result)
        }
    });
    let results = tokio::select! {
        biased;
        _ = crate::ooda::wait_for_cancellation(&executor.cancellation_token) => return Ok(()),
        results = futures::future::join_all(calls) => results,
    };
    prefetched.extend(results);
    Ok(())
}
