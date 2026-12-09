use agent_domain::{MonotonicDecision, PanelRubricScore};
use serde::{Deserialize, Serialize};

/// Diagnostic record for a single critic-refine round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefinementRoundRecord {
    pub round: usize,
    pub candidate_score: PanelRubricScore,
    pub decision: MonotonicDecision,
    pub reverted: bool,
    pub artifact_excerpt: String,
    pub duration_ms: u128,
}

/// Terminal reason explaining why the monotonic refinement loop stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefinementStopReason {
    TargetScoreReached,
    RegressionHalt,
    MaxConsecutiveReverts,
    MaxRoundsReached,
    EvaluatorError(String),
    RefinerError(String),
}

/// Aggregated result returned by `MonotonicRefinementEngine::refine`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RefinementOutcome {
    pub final_artifact: String,
    pub initial_score: PanelRubricScore,
    pub best_score: PanelRubricScore,
    pub best_round: usize,
    pub rounds_executed: usize,
    pub accepted_revisions: usize,
    pub reverted_revisions: usize,
    pub stop_reason: RefinementStopReason,
    pub history: Vec<RefinementRoundRecord>,
    pub total_duration_ms: u128,
}
