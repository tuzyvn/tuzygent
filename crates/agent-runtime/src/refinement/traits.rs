use agent_domain::PanelRubricScore;
use async_trait::async_trait;

/// Evaluates an artifact against a goal and rubric axes, returning an aggregated panel score.
#[async_trait]
pub trait ArtifactEvaluator: Send + Sync {
    async fn evaluate(
        &self,
        artifact: &str,
        goal: &str,
        axes: &[String],
        round: usize,
    ) -> Result<PanelRubricScore, String>;
}

/// Rewrites/improves the current best artifact given an aggregated panel critique.
#[async_trait]
pub trait ArtifactRefiner: Send + Sync {
    async fn refine(
        &self,
        current_best: &str,
        goal: &str,
        critique: &PanelRubricScore,
        round: usize,
    ) -> Result<String, String>;
}
