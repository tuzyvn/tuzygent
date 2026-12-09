use anyhow::Result;
use chrono::Utc;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

use super::paper_orchestra_ctx::{extract_artifact_text, resolve_evidence_registry};
use super::types::{NodeExecutionContext, NodeExecutionOutcome};
use crate::execution::ExecutionService;
use crate::refinement::{
    EngineArtifactRefiner, EngineCriticPanel, MonotonicRefinementEngine, RefinementStopReason,
};
use crate::workflow_dag::orchestrator::WorkflowOrchestrator;
use crate::workflow_dag::types::{WorkflowDefinition, WorkflowNode, WorkflowTimelineEvent};
use agent_domain::{EvidenceRegistry, GroundingPolicy, RefinementPolicy};

/// Execute a PaperOrchestra-style 3x3 monotonic critic-refine loop (`refinementNode`).
pub async fn execute_refinement_node(
    orchestrator: &WorkflowOrchestrator,
    workflow: &WorkflowDefinition,
    node: &WorkflowNode,
    current_id: &str,
    node_label: &str,
    ctx: &mut NodeExecutionContext<'_>,
) -> Result<NodeExecutionOutcome> {
    let Some(seed_artifact) =
        extract_artifact_text(workflow, node, current_id, ctx.context_state)
    else {
        return Ok(failed_outcome(
            "refinementNode could not locate seed artifact in context_state or predecessors",
        ));
    };

    let policy: RefinementPolicy = node.data.refinement_policy.clone().unwrap_or_default();
    let axes = node.data.rubric_axes.clone().unwrap_or_else(|| {
        vec![
            "soundness".to_string(),
            "clarity".to_string(),
            "completeness".to_string(),
        ]
    });
    let goal = node
        .data
        .goal_prompt
        .as_deref()
        .or(node.data.prompt_template.as_deref())
        .or(node.data.label.as_deref())
        .unwrap_or("Refine artifact monotonically against rubric axes without regressions")
        .to_string();

    let critic_name = node
        .data
        .critic_engine
        .as_deref()
        .or(node.data.engine.as_deref());
    let critic_model = node
        .data
        .critic_model
        .as_deref()
        .or(node.data.model.as_deref());
    let refiner_name = node
        .data
        .refiner_engine
        .as_deref()
        .or(node.data.engine.as_deref());
    let refiner_model = node
        .data
        .refiner_model
        .as_deref()
        .or(node.data.model.as_deref());

    let critic_engine = orchestrator.resolve_engine(critic_name, critic_model)?;
    let refiner_engine = orchestrator.resolve_engine(refiner_name, refiner_model)?;
    let exec_service = ExecutionService::from_workspace(&orchestrator.workspace_dir)?;

    let panel = EngineCriticPanel::from_single_engine(
        critic_engine.clone(),
        &orchestrator.workspace_dir,
        policy.reviewers_per_round,
    )
    .with_execution_service(exec_service.clone());
    let refiner = EngineArtifactRefiner::new(refiner_engine.clone(), &orchestrator.workspace_dir)
        .with_execution_service(exec_service);

    let mut refinement_engine =
        MonotonicRefinementEngine::new(Arc::new(panel), Arc::new(refiner), policy)
            .with_axes(axes);

    if let Some(ref g_policy) = node.data.grounding_policy {
        match resolve_evidence_registry(node, ctx.context_state) {
            Ok(Some(registry)) => {
                refinement_engine = refinement_engine.with_grounding(registry, g_policy.clone());
            }
            Ok(None) => {}
            Err(err) => return Ok(failed_outcome(err)),
        }
    }

    let engine_used = Some(format!(
        "critic:{}, refiner:{}",
        critic_name
            .map(ToString::to_string)
            .unwrap_or_else(|| critic_engine.engine_kind().to_string()),
        refiner_name
            .map(ToString::to_string)
            .unwrap_or_else(|| refiner_engine.engine_kind().to_string()),
    ));

    match refinement_engine.refine(&goal, &seed_artifact).await {
        Ok(outcome) => {
            ctx.timeline.push(WorkflowTimelineEvent {
                timestamp: Utc::now().format("%H:%M:%S").to_string(),
                level: "info".to_string(),
                message: format!(
                    "🔁 [Refinement '{}'] seed={:.2} -> best={:.2} (best_round={}, accepted={}, reverted={}, stop={:?})",
                    node_label,
                    outcome.initial_score.overall,
                    outcome.best_score.overall,
                    outcome.best_round,
                    outcome.accepted_revisions,
                    outcome.reverted_revisions,
                    outcome.stop_reason
                ),
            });

            if matches!(
                outcome.stop_reason,
                RefinementStopReason::RegressionHalt | RefinementStopReason::MaxConsecutiveReverts
            ) {
                ctx.timeline.push(WorkflowTimelineEvent {
                    timestamp: Utc::now().format("%H:%M:%S").to_string(),
                    level: "warn".to_string(),
                    message: format!(
                        "↩️ [Refinement '{}'] Rolled back regressed candidate and preserved round {} snapshot",
                        node_label, outcome.best_round
                    ),
                });
            }

            let final_artifact = outcome.final_artifact.clone();
            let node_output = serde_json::json!({
                "artifact": outcome.final_artifact,
                "stdout": final_artifact,
                "best_round": outcome.best_round,
                "rounds_executed": outcome.rounds_executed,
                "accepted_revisions": outcome.accepted_revisions,
                "reverted_revisions": outcome.reverted_revisions,
                "initial_score": outcome.initial_score,
                "best_score": outcome.best_score,
                "stop_reason": outcome.stop_reason,
                "history": outcome.history,
            });
            *ctx.last_agent_execution = Some((
                engine_used.clone().unwrap_or_else(|| "refinement".into()),
                final_artifact,
            ));

            Ok(NodeExecutionOutcome {
                node_output,
                node_error: None,
                engine_used,
                status: "completed".to_string(),
                healed: Some(outcome.reverted_revisions > 0),
                healing_attempts: Some(outcome.rounds_executed as u32),
                lesson_learned: None,
            })
        }
        Err(err) => Ok(NodeExecutionOutcome {
            node_output: serde_json::json!({}),
            node_error: Some(format!("Refinement failed: {err}")),
            engine_used,
            status: "failed".to_string(),
            healed: None,
            healing_attempts: None,
            lesson_learned: None,
        }),
    }
}

/// Execute a deterministic zero-hallucination citation/evidence gate (`groundingGateNode`).
pub fn execute_grounding_gate_node(
    workflow: &WorkflowDefinition,
    node: &WorkflowNode,
    current_id: &str,
    context_state: &HashMap<String, Value>,
) -> NodeExecutionOutcome {
    let Some(artifact) = extract_artifact_text(workflow, node, current_id, context_state) else {
        return failed_outcome(
            "groundingGateNode could not locate artifact text in context_state or predecessors",
        );
    };

    let registry = match resolve_evidence_registry(node, context_state) {
        Ok(Some(reg)) => reg,
        Ok(None) => EvidenceRegistry::new(),
        Err(err) => return failed_outcome(err),
    };

    let policy: GroundingPolicy = node.data.grounding_policy.clone().unwrap_or_default();
    let report = registry.audit_artifact(&artifact, &policy);
    let node_output = serde_json::json!({
        "passed": report.passed,
        "artifact": artifact,
        "total_verified_items": report.total_verified_items,
        "cited_verified_keys": report.cited_verified_keys,
        "uncited_verified_keys": report.uncited_verified_keys,
        "unverified_cited_keys": report.unverified_cited_keys,
        "coverage_ratio": report.coverage_ratio,
        "failure_reasons": report.failure_reasons,
    });

    if report.passed {
        NodeExecutionOutcome {
            node_output,
            node_error: None,
            engine_used: None,
            status: "completed".to_string(),
            healed: None,
            healing_attempts: None,
            lesson_learned: None,
        }
    } else {
        NodeExecutionOutcome {
            node_output,
            node_error: Some(format!(
                "Grounding gate failed: {}",
                report.failure_reasons.join("; ")
            )),
            engine_used: None,
            status: "failed".to_string(),
            healed: None,
            healing_attempts: None,
            lesson_learned: None,
        }
    }
}

fn failed_outcome(msg: impl Into<String>) -> NodeExecutionOutcome {
    NodeExecutionOutcome {
        node_output: serde_json::json!({}),
        node_error: Some(msg.into()),
        engine_used: None,
        status: "failed".to_string(),
        healed: None,
        healing_attempts: None,
        lesson_learned: None,
    }
}
