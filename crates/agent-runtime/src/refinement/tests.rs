use super::*;
use crate::bus::InterAgentBus;
use agent_domain::{
    EvidenceItem, EvidenceRegistry, GroundingPolicy, MonotonicDecision, PanelRubricScore,
    RefinementPolicy, RubricScore,
};
use agent_engine::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use async_trait::async_trait;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

struct ScriptedEvaluator {
    scores: Mutex<VecDeque<Result<PanelRubricScore, String>>>,
}

impl ScriptedEvaluator {
    fn new(scores: Vec<Result<PanelRubricScore, String>>) -> Self {
        Self {
            scores: Mutex::new(VecDeque::from(scores)),
        }
    }
}

#[async_trait]
impl ArtifactEvaluator for ScriptedEvaluator {
    async fn evaluate(
        &self,
        _artifact: &str,
        _goal: &str,
        _axes: &[String],
        _round: usize,
    ) -> Result<PanelRubricScore, String> {
        self.scores
            .lock()
            .map_err(|_| "lock poisoned".to_string())?
            .pop_front()
            .unwrap_or_else(|| Err("no more scripted scores".to_string()))
    }
}

struct ScriptedRefiner {
    revisions: Mutex<VecDeque<Result<String, String>>>,
}

impl ScriptedRefiner {
    fn new(revisions: Vec<Result<String, String>>) -> Self {
        Self {
            revisions: Mutex::new(VecDeque::from(revisions)),
        }
    }
}

#[async_trait]
impl ArtifactRefiner for ScriptedRefiner {
    async fn refine(
        &self,
        _current_best: &str,
        _goal: &str,
        _critique: &PanelRubricScore,
        _round: usize,
    ) -> Result<String, String> {
        self.revisions
            .lock()
            .map_err(|_| "lock poisoned".to_string())?
            .pop_front()
            .unwrap_or_else(|| Err("no more scripted revisions".to_string()))
    }
}

fn panel(overall: f64, soundness: f64, clarity: f64) -> PanelRubricScore {
    PanelRubricScore::aggregate(vec![RubricScore::new(overall)
        .with_axis("soundness", soundness)
        .with_axis("clarity", clarity)
        .with_feedback("refine clarity")])
    .expect("valid test score")
}

#[tokio::test]
async fn monotonic_engine_accepts_improvement_and_tie_then_reverts_and_halts() {
    let evaluator = Arc::new(ScriptedEvaluator::new(vec![
        Ok(panel(6.0, 6.0, 6.0)), // seed (round 0)
        Ok(panel(7.5, 7.5, 7.5)), // round 1: improved -> accept
        Ok(panel(7.5, 7.8, 7.3)), // round 2: tie with +0.1 sub-axis -> accept
        Ok(panel(7.1, 7.0, 7.2)), // round 3: regressed -> revert & halt
    ]));
    let refiner = Arc::new(ScriptedRefiner::new(vec![
        Ok("draft-v1".into()),
        Ok("draft-v2".into()),
        Ok("draft-v3-bad".into()),
    ]));
    let bus = InterAgentBus::new(16);
    let mut rx = bus.subscribe();

    let engine = MonotonicRefinementEngine::new(
        evaluator,
        refiner,
        RefinementPolicy::default().with_max_rounds(3),
    )
    .with_bus(bus);

    let outcome = engine.refine("Write design doc", "draft-v0").await.unwrap();
    assert_eq!(outcome.final_artifact, "draft-v2");
    assert_eq!(outcome.best_round, 2);
    assert_eq!(outcome.rounds_executed, 3);
    assert_eq!(outcome.accepted_revisions, 2);
    assert_eq!(outcome.reverted_revisions, 1);
    assert_eq!(outcome.stop_reason, RefinementStopReason::RegressionHalt);
    assert!(matches!(
        outcome.history[0].decision,
        MonotonicDecision::AcceptImproved { .. }
    ));
    assert!(matches!(
        outcome.history[1].decision,
        MonotonicDecision::AcceptTieNonNegative { .. }
    ));
    assert!(outcome.history[2].reverted);

    let mut events = Vec::new();
    while let Ok(evt) = rx.try_recv() {
        events.push(evt.event_type);
    }
    assert!(events.contains(&"refinement.round.accepted".to_string()));
    assert!(events.contains(&"refinement.round.reverted".to_string()));
    assert!(events.contains(&"refinement.completed".to_string()));
}

#[tokio::test]
async fn monotonic_engine_enforces_grounding_and_preserves_best_on_errors() {
    let registry = EvidenceRegistry::from_verified_items(vec![EvidenceItem::new("ev1", "Grounded")]);
    let evaluator = Arc::new(ScriptedEvaluator::new(vec![
        Ok(panel(7.0, 7.0, 7.0)), // seed cites ev1 cleanly
        Ok(panel(9.0, 9.0, 9.0)), // round 1 cites @hallucinated -> hard violation revert
        Err("critic timeout".into()), // round 2 evaluator error
    ]));
    let refiner = Arc::new(ScriptedRefiner::new(vec![
        Ok("Claims [@ev1] and [@hallucinated].".into()),
        Ok("Claims [@ev1] again.".into()),
    ]));
    let policy = RefinementPolicy::default()
        .with_max_rounds(3)
        .with_halt_on_regression(false)
        .with_max_consecutive_reverts(2);

    let engine = MonotonicRefinementEngine::new(evaluator, refiner, policy)
        .with_grounding(registry, GroundingPolicy::default());

    let outcome = engine
        .refine("Grounded report", "Initial grounded [@ev1].")
        .await
        .unwrap();
    assert_eq!(outcome.final_artifact, "Initial grounded [@ev1].");
    assert_eq!(outcome.reverted_revisions, 1);
    assert!(matches!(
        outcome.history[0].decision,
        MonotonicDecision::RevertHardViolation { .. }
    ));
    assert!(matches!(
        outcome.stop_reason,
        RefinementStopReason::EvaluatorError(_)
    ));
}

#[tokio::test]
async fn engine_critic_panel_and_refiner_run_end_to_end_with_mock_engines() {
    struct MockCritic;
    #[async_trait]
    impl ComputeEngine for MockCritic {
        async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
            let score_json = if input.prompt_or_command.contains("REVISED_DRAFT") {
                r#"{"overall": 9.1, "sub_axes": {"soundness": 9.2, "clarity": 9.0}, "feedback": ["Looks great"], "hard_violations": []}"#
            } else {
                r#"{"overall": 6.0, "sub_axes": {"soundness": 6.0, "clarity": 6.0}, "feedback": ["Expand evaluation"], "hard_violations": []}"#
            };
            Ok(EngineOutput {
                session_id: None,
                stdout_content: score_json.to_string(),
                exit_code: 0,
                execution_duration_ms: 1,
                engine_used: EngineKind::Mock,
            })
        }
        fn engine_kind(&self) -> EngineKind {
            EngineKind::Mock
        }
    }

    struct MockRefiner;
    #[async_trait]
    impl ComputeEngine for MockRefiner {
        async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
            assert!(input.prompt_or_command.contains("Expand evaluation"));
            Ok(EngineOutput {
                session_id: None,
                stdout_content: "REVISED_DRAFT with full evaluation".to_string(),
                exit_code: 0,
                execution_duration_ms: 1,
                engine_used: EngineKind::Mock,
            })
        }
        fn engine_kind(&self) -> EngineKind {
            EngineKind::Mock
        }
    }

    let critic = Arc::new(EngineCriticPanel::from_single_engine(
        Arc::new(MockCritic),
        "/tmp",
        3,
    ));
    let refiner = Arc::new(EngineArtifactRefiner::new(Arc::new(MockRefiner), "/tmp"));
    let engine = MonotonicRefinementEngine::new(
        critic,
        refiner,
        RefinementPolicy::default()
            .with_max_rounds(3)
            .with_target_score(9.0),
    )
    .with_axes(vec!["soundness".into(), "clarity".into()]);

    let outcome = engine
        .refine("Write technical summary", "INITIAL_DRAFT")
        .await
        .unwrap();
    assert_eq!(outcome.final_artifact, "REVISED_DRAFT with full evaluation");
    assert_eq!(outcome.best_round, 1);
    assert_eq!(outcome.stop_reason, RefinementStopReason::TargetScoreReached);
    assert!((outcome.best_score.overall - 9.1).abs() < 1e-6);
}
