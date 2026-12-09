use super::traits::{ArtifactEvaluator, ArtifactRefiner};
use super::types::{RefinementOutcome, RefinementRoundRecord, RefinementStopReason};
use crate::bus::InterAgentBus;
use agent_domain::{
    evaluate_monotonic_gate, AgentId, EvidenceRegistry, GroundingPolicy, InterAgentEvent,
    PanelRubricScore, RefinementPolicy,
};
use std::sync::Arc;
use std::time::Instant;
use tracing::{info, warn};

/// Orchestrates an iterative multi-critic monotonic refinement loop with rollback on regression.
pub struct MonotonicRefinementEngine {
    evaluator: Arc<dyn ArtifactEvaluator>,
    refiner: Arc<dyn ArtifactRefiner>,
    policy: RefinementPolicy,
    axes: Vec<String>,
    grounding: Option<(EvidenceRegistry, GroundingPolicy)>,
    bus: Option<InterAgentBus>,
}

impl MonotonicRefinementEngine {
    pub fn new(
        evaluator: Arc<dyn ArtifactEvaluator>,
        refiner: Arc<dyn ArtifactRefiner>,
        policy: RefinementPolicy,
    ) -> Self {
        Self {
            evaluator,
            refiner,
            policy,
            axes: vec![
                "soundness".to_string(),
                "clarity".to_string(),
                "completeness".to_string(),
            ],
            grounding: None,
            bus: None,
        }
    }

    pub fn with_axes(mut self, axes: Vec<String>) -> Self {
        if !axes.is_empty() {
            self.axes = axes;
        }
        self
    }

    pub fn with_grounding(
        mut self,
        registry: EvidenceRegistry,
        policy: GroundingPolicy,
    ) -> Self {
        self.grounding = Some((registry, policy));
        self
    }

    pub fn with_bus(mut self, bus: InterAgentBus) -> Self {
        self.bus = Some(bus);
        self
    }

    fn apply_grounding_check(&self, artifact: &str, score: &mut PanelRubricScore) {
        let Some((ref registry, ref g_policy)) = self.grounding else {
            return;
        };
        let report = registry.audit_artifact(artifact, g_policy);
        if !report.passed {
            for reason in report.failure_reasons {
                if !score.hard_violations.contains(&reason) {
                    score.hard_violations.push(reason);
                }
            }
        }
    }

    fn publish_event(&self, event_type: &str, payload: serde_json::Value) {
        if let Some(ref bus) = self.bus {
            let event = InterAgentEvent::new(
                AgentId::from_str("monotonic-refiner"),
                None,
                event_type,
                payload,
            );
            let _ = bus.publish(event);
        }
    }

    fn target_reached(&self, score: &PanelRubricScore) -> bool {
        self.policy
            .target_overall_score
            .is_some_and(|target| score.overall >= target && score.hard_violations.is_empty())
    }

    /// Execute the baseline evaluation followed by up to `policy.max_rounds` revise/score cycles.
    pub async fn refine(&self, goal: &str, seed_artifact: &str) -> Result<RefinementOutcome, String> {
        let started = Instant::now();
        let mut initial_score = self
            .evaluator
            .evaluate(seed_artifact, goal, &self.axes, 0)
            .await?;
        self.apply_grounding_check(seed_artifact, &mut initial_score);

        let mut best_artifact = seed_artifact.to_string();
        let mut best_score = initial_score.clone();
        let mut best_round = 0usize;
        let mut accepted_revisions = 0usize;
        let mut reverted_revisions = 0usize;
        let mut consecutive_reverts = 0usize;
        let mut history = Vec::new();
        let mut stop_reason = RefinementStopReason::MaxRoundsReached;

        if self.target_reached(&best_score) {
            stop_reason = RefinementStopReason::TargetScoreReached;
            self.publish_event(
                "refinement.completed",
                serde_json::json!({
                    "best_round": best_round,
                    "best_overall": best_score.overall,
                    "rounds_executed": 0,
                    "stop_reason": stop_reason,
                }),
            );
            return Ok(RefinementOutcome {
                final_artifact: best_artifact,
                initial_score,
                best_score,
                best_round,
                rounds_executed: 0,
                accepted_revisions,
                reverted_revisions,
                stop_reason,
                history,
                total_duration_ms: started.elapsed().as_millis(),
            });
        }

        for round in 1..=self.policy.max_rounds {
            let round_started = Instant::now();
            let candidate = match self
                .refiner
                .refine(&best_artifact, goal, &best_score, round)
                .await
            {
                Ok(text) => text,
                Err(err) => {
                    warn!("Refiner error at round {round}; keeping best from round {best_round}: {err}");
                    stop_reason = RefinementStopReason::RefinerError(err);
                    break;
                }
            };

            let mut candidate_score = match self
                .evaluator
                .evaluate(&candidate, goal, &self.axes, round)
                .await
            {
                Ok(score) => score,
                Err(err) => {
                    warn!("Evaluator error at round {round}; keeping best from round {best_round}: {err}");
                    stop_reason = RefinementStopReason::EvaluatorError(err);
                    break;
                }
            };
            self.apply_grounding_check(&candidate, &mut candidate_score);

            let decision = evaluate_monotonic_gate(&best_score, &candidate_score, &self.policy);
            let accepted = decision.is_accepted();
            let reverted = !accepted;

            if accepted {
                info!(
                    "Monotonic refinement round {round} accepted (overall {:.3} -> {:.3})",
                    best_score.overall, candidate_score.overall
                );
                best_artifact = candidate.clone();
                best_score = candidate_score.clone();
                best_round = round;
                accepted_revisions += 1;
                consecutive_reverts = 0;
                self.publish_event(
                    "refinement.round.accepted",
                    serde_json::json!({
                        "round": round,
                        "overall": best_score.overall,
                        "decision": decision,
                    }),
                );
            } else {
                warn!(
                    "Monotonic refinement round {round} reverted (best {:.3} vs candidate {:.3})",
                    best_score.overall, candidate_score.overall
                );
                reverted_revisions += 1;
                consecutive_reverts += 1;
                self.publish_event(
                    "refinement.round.reverted",
                    serde_json::json!({
                        "round": round,
                        "best_overall": best_score.overall,
                        "candidate_overall": candidate_score.overall,
                        "decision": decision,
                    }),
                );
            }

            history.push(RefinementRoundRecord {
                round,
                candidate_score,
                decision,
                reverted,
                artifact_excerpt: truncate_excerpt(&candidate, 240),
                duration_ms: round_started.elapsed().as_millis(),
            });

            if accepted {
                if self.target_reached(&best_score) {
                    stop_reason = RefinementStopReason::TargetScoreReached;
                    break;
                }
            } else if self.policy.halt_on_regression {
                stop_reason = RefinementStopReason::RegressionHalt;
                break;
            } else if self.policy.max_consecutive_reverts > 0
                && consecutive_reverts >= self.policy.max_consecutive_reverts
            {
                stop_reason = RefinementStopReason::MaxConsecutiveReverts;
                break;
            }
        }

        let rounds_executed = history.len();
        self.publish_event(
            "refinement.completed",
            serde_json::json!({
                "best_round": best_round,
                "best_overall": best_score.overall,
                "rounds_executed": rounds_executed,
                "accepted_revisions": accepted_revisions,
                "reverted_revisions": reverted_revisions,
                "stop_reason": stop_reason,
            }),
        );

        Ok(RefinementOutcome {
            final_artifact: best_artifact,
            initial_score,
            best_score,
            best_round,
            rounds_executed,
            accepted_revisions,
            reverted_revisions,
            stop_reason,
            history,
            total_duration_ms: started.elapsed().as_millis(),
        })
    }
}

fn truncate_excerpt(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push('…');
    out
}
