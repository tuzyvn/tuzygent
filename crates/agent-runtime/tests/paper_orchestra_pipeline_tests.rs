use agent_domain::{
    CandidateReference, EvidenceItem, EvidenceRegistry, GroundingPolicy, GuardrailPolicy,
    RefinementPolicy, VerificationMatchPolicy,
};
use agent_engine::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use agent_runtime::{
    validate_workflow, OrchestratedSynthesisConfig, ParallelBranchSpec, WorkflowDefinition,
    WorkflowOrchestrator,
};
use async_trait::async_trait;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Barrier;

struct TempWorkspace(std::path::PathBuf);
impl TempWorkspace {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create temp workspace");
        Self(dir)
    }
    fn path(&self) -> &str {
        self.0.to_str().expect("utf8 workspace path")
    }
}
impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct BarrierEngine {
    barrier: Arc<Barrier>,
    tag: &'static str,
}

#[async_trait]
impl ComputeEngine for BarrierEngine {
    async fn execute(&self, _input: &EngineInput) -> Result<EngineOutput, EngineError> {
        tokio::time::timeout(Duration::from_secs(2), self.barrier.wait())
            .await
            .map_err(|_| EngineError::ProcessFailed("branches did not execute concurrently".into()))?;
        Ok(EngineOutput {
            session_id: None,
            stdout_content: format!("branch-output:{}", self.tag),
            exit_code: 0,
            execution_duration_ms: 5,
            engine_used: EngineKind::Mock,
        })
    }
    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}

struct StaticEngine {
    stdout: String,
}

#[async_trait]
impl ComputeEngine for StaticEngine {
    async fn execute(&self, _input: &EngineInput) -> Result<EngineOutput, EngineError> {
        Ok(EngineOutput {
            session_id: None,
            stdout_content: self.stdout.clone(),
            exit_code: 0,
            execution_duration_ms: 1,
            engine_used: EngineKind::Mock,
        })
    }
    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}

struct ScriptedRefinementCritic;
#[async_trait]
impl ComputeEngine for ScriptedRefinementCritic {
    async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let json_score = if input.prompt_or_command.contains("REGRESSED_V2") {
            r#"{"overall": 7.2, "sub_axes": {"soundness": 7.0, "clarity": 7.4}, "feedback": ["Lost rigor"], "hard_violations": []}"#
        } else if input.prompt_or_command.contains("IMPROVED_V1") {
            r#"{"overall": 8.4, "sub_axes": {"soundness": 8.5, "clarity": 8.3}, "feedback": ["Polish conclusion"], "hard_violations": []}"#
        } else {
            r#"{"overall": 6.0, "sub_axes": {"soundness": 6.0, "clarity": 6.0}, "feedback": ["Expand methodology"], "hard_violations": []}"#
        };
        Ok(EngineOutput {
            session_id: None,
            stdout_content: json_score.to_string(),
            exit_code: 0,
            execution_duration_ms: 1,
            engine_used: EngineKind::Mock,
        })
    }
    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}

struct ScriptedRefinementEditor {
    calls: AtomicUsize,
}
#[async_trait]
impl ComputeEngine for ScriptedRefinementEditor {
    async fn execute(&self, _input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let draft = if call == 0 {
            "IMPROVED_V1 grounded in [@ev1]."
        } else {
            "REGRESSED_V2 grounded in [@ev1]."
        };
        Ok(EngineOutput {
            session_id: None,
            stdout_content: draft.to_string(),
            exit_code: 0,
            execution_duration_ms: 1,
            engine_used: EngineKind::Mock,
        })
    }
    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}

#[tokio::test]
async fn wave_parallel_dag_executes_sibling_branches_concurrently() {
    let ws = TempWorkspace::new("tuzygent-wave-parallel");
    let barrier = Arc::new(Barrier::new(2));

    let orchestrator = WorkflowOrchestrator::new(ws.path(), ws.path())
        .with_max_parallelism(2)
        .with_engine(
            "branch_a",
            Arc::new(BarrierEngine {
                barrier: barrier.clone(),
                tag: "A",
            }),
        )
        .with_engine(
            "branch_b",
            Arc::new(BarrierEngine {
                barrier,
                tag: "B",
            }),
        );

    let wf: WorkflowDefinition = serde_json::from_value(json!({
        "id": "parallel-fork-join",
        "name": "Parallel Fork/Join",
        "nodes": [
            {"id": "root", "type": "triggerNode", "data": {}},
            {"id": "branch_a", "type": "agentNode", "data": {"engine": "branch_a", "promptTemplate": "A"}},
            {"id": "branch_b", "type": "agentNode", "data": {"engine": "branch_b", "promptTemplate": "B"}},
            {"id": "join", "type": "triggerNode", "data": {}}
        ],
        "edges": [
            {"id": "e1", "source": "root", "target": "branch_a"},
            {"id": "e2", "source": "root", "target": "branch_b"},
            {"id": "e3", "source": "branch_a", "target": "join"},
            {"id": "e4", "source": "branch_b", "target": "join"}
        ]
    }))
    .expect("valid parallel workflow");

    let report = orchestrator
        .execute_workflow(&wf, None, "parallel-test")
        .await
        .expect("concurrent branches must clear barrier without deadlock");
    assert_eq!(report.status, "Completed");
    assert_eq!(report.node_results["join"].status, "completed");
    assert!(report
        .timeline
        .iter()
        .any(|e| e.message.contains("Thực thi song song 2 nhánh độc lập")));
}

#[tokio::test]
async fn runtime_json_blueprint_contract_validates_and_blocks_missing_keys() {
    let ws = TempWorkspace::new("tuzygent-contract");
    let wf: WorkflowDefinition = serde_json::from_value(json!({
        "id": "blueprint-contract",
        "name": "Blueprint Contract",
        "nodes": [
            {
                "id": "outline",
                "type": "agentNode",
                "data": {
                    "engine": "planner",
                    "outputContract": { "json_object": { "required_keys": ["sections", "research_hints"] } }
                }
            },
            {
                "id": "downstream",
                "type": "triggerNode",
                "data": {}
            }
        ],
        "edges": [
            {"id": "e1", "source": "outline", "target": "downstream"}
        ]
    }))
    .expect("valid contract workflow");

    // 1. Valid fenced JSON blueprint passes and populates parsed_json
    let ok_orch = WorkflowOrchestrator::new(ws.path(), ws.path()).with_engine(
        "planner",
        Arc::new(StaticEngine {
            stdout: "```json\n{\"sections\": [\"Intro\", \"Method\"], \"research_hints\": [\"Transformer\"]}\n```".into(),
        }),
    );
    let ok_report = ok_orch.execute_workflow(&wf, None, "test").await.unwrap();
    assert_eq!(ok_report.status, "Completed");
    assert_eq!(
        ok_report.node_results["outline"].output["parsed_json"]["sections"][0],
        "Intro"
    );
    assert_eq!(ok_report.node_results["downstream"].status, "completed");

    // 2. Missing required key fails contract and skips downstream
    let bad_orch = WorkflowOrchestrator::new(ws.path(), ws.path()).with_engine(
        "planner",
        Arc::new(StaticEngine {
            stdout: "{\"sections\": [\"Intro\"]}".into(),
        }),
    );
    let bad_report = bad_orch.execute_workflow(&wf, None, "test").await.unwrap();
    assert_eq!(bad_report.status, "Failed");
    assert_eq!(bad_report.node_results["outline"].status, "failed");
    assert!(bad_report.node_results["outline"]
        .error
        .as_deref()
        .is_some_and(|e| e.contains("RuntimeContractViolation") && e.contains("research_hints")));
    assert_eq!(bad_report.node_results["downstream"].status, "skipped");
}

#[tokio::test]
async fn grounding_gate_node_verifies_catalog_and_blocks_hallucinated_citations() {
    let ws = TempWorkspace::new("tuzygent-grounding-dag");
    let wf: WorkflowDefinition = serde_json::from_value(json!({
        "id": "grounding-dag",
        "name": "Grounding Gate DAG",
        "nodes": [
            {"id": "trigger", "type": "triggerNode", "data": {}},
            {"id": "draft", "type": "agentNode", "data": {"engine": "writer"}},
            {
                "id": "gate",
                "type": "groundingGateNode",
                "data": {
                    "sourceNode": "draft",
                    "groundingPolicy": { "min_coverage_ratio": 1.0, "max_unverified_refs": 0 }
                }
            },
            {"id": "publish", "type": "triggerNode", "data": {}}
        ],
        "edges": [
            {"id": "e1", "source": "trigger", "target": "draft"},
            {"id": "e2", "source": "draft", "target": "gate"},
            {"id": "e3", "source": "gate", "target": "publish"}
        ]
    }))
    .expect("valid grounding workflow");

    let trigger_payload = json!({
        "catalog": [
            EvidenceItem::new("smith2024", "Multi-Agent Verification Loops").with_published_year(2024),
            EvidenceItem::new("future2027", "Post-Cutoff Preprint").with_published_year(2027)
        ],
        "candidates": [
            CandidateReference::new("multi-agent verification loop"),
            CandidateReference::new("Post-Cutoff Preprint")
        ],
        "match_policy": VerificationMatchPolicy {
            min_title_similarity: 0.85,
            max_published_year: Some(2025),
        }
    });

    // Pass when draft cites verified smith2024
    let ok_orch = WorkflowOrchestrator::new(ws.path(), ws.path()).with_engine(
        "writer",
        Arc::new(StaticEngine {
            stdout: "Verified approach [@smith2024].".into(),
        }),
    );
    let ok_report = ok_orch
        .execute_workflow(&wf, Some(trigger_payload.clone()), "test")
        .await
        .unwrap();
    assert_eq!(ok_report.status, "Completed");
    assert_eq!(ok_report.node_results["publish"].status, "completed");

    // Fail and skip publish when draft cites future2027 or hallucinated key
    let bad_orch = WorkflowOrchestrator::new(ws.path(), ws.path()).with_engine(
        "writer",
        Arc::new(StaticEngine {
            stdout: "Approach [@smith2024; @future2027].".into(),
        }),
    );
    let bad_report = bad_orch
        .execute_workflow(&wf, Some(trigger_payload), "test")
        .await
        .unwrap();
    assert_eq!(bad_report.status, "Failed");
    assert_eq!(bad_report.node_results["gate"].status, "failed");
    assert_eq!(bad_report.node_results["publish"].status, "skipped");
}

#[tokio::test]
async fn refinement_node_rolls_back_regression_in_dag() {
    let ws = TempWorkspace::new("tuzygent-refine-dag");
    let orch = WorkflowOrchestrator::new(ws.path(), ws.path())
        .with_engine("critic", Arc::new(ScriptedRefinementCritic))
        .with_engine(
            "refiner",
            Arc::new(ScriptedRefinementEditor {
                calls: AtomicUsize::new(0),
            }),
        );

    let wf: WorkflowDefinition = serde_json::from_value(json!({
        "id": "refine-dag",
        "name": "Refinement DAG",
        "nodes": [
            {"id": "trigger", "type": "triggerNode", "data": {}},
            {
                "id": "refine",
                "type": "refinementNode",
                "data": {
                    "criticEngine": "critic",
                    "refinerEngine": "refiner",
                    "rubricAxes": ["soundness", "clarity"],
                    "refinementPolicy": {
                        "max_rounds": 3,
                        "reviewers_per_round": 3,
                        "halt_on_regression": true
                    }
                }
            }
        ],
        "edges": [{"id": "e1", "source": "trigger", "target": "refine"}]
    }))
    .expect("valid refinement DAG");

    let report = orch
        .execute_workflow(&wf, Some(json!({ "artifact": "SEED_V0 [@ev1]." })), "test")
        .await
        .unwrap();
    assert_eq!(report.status, "Completed");
    let refine_out = &report.node_results["refine"].output;
    assert_eq!(refine_out["artifact"], "IMPROVED_V1 grounded in [@ev1].");
    assert_eq!(refine_out["best_round"], 1);
    assert_eq!(refine_out["reverted_revisions"], 1);
    assert_eq!(refine_out["stop_reason"], "regression_halt");
}

#[tokio::test]
async fn orchestrated_synthesis_5_stage_template_executes_end_to_end() {
    let ws = TempWorkspace::new("tuzygent-paper-orchestra-e2e");
    let barrier = Arc::new(Barrier::new(2));

    let config = OrchestratedSynthesisConfig {
        workflow_id: "po-e2e".into(),
        name: "PaperOrchestra 5-Stage E2E".into(),
        goal_prompt: "Produce grounded architecture brief".into(),
        outline_required_keys: vec!["sections".into(), "research_hints".into()],
        parallel_branches: vec![
            ParallelBranchSpec {
                id: "lit_branch".into(),
                label: "Literature Grounding".into(),
                role: "Researcher".into(),
                prompt_template: "Gather refs from {{input}}".into(),
                engine: Some("branch_a".into()),
                model: None,
            },
            ParallelBranchSpec {
                id: "plot_branch".into(),
                label: "Quantitative Plots".into(),
                role: "Analyst".into(),
                prompt_template: "Analyze metrics from {{input}}".into(),
                engine: Some("branch_b".into()),
                model: None,
            },
        ],
        outline_engine: Some("outline".into()),
        writer_engine: Some("writer".into()),
        critic_engine: Some("critic".into()),
        refiner_engine: Some("refiner".into()),
        rubric_axes: vec!["soundness".into(), "clarity".into()],
        refinement_policy: RefinementPolicy::default().with_max_rounds(3),
        grounding_policy: Some(GroundingPolicy::default().with_min_coverage_ratio(1.0)),
    };

    let wf = WorkflowDefinition::orchestrated_synthesis(config);
    assert!(validate_workflow(&wf).is_ok());
    assert!(wf.to_mermaid().contains("grounding_gate"));

    let orch = WorkflowOrchestrator::new(ws.path(), ws.path())
        .with_max_parallelism(4)
        .with_engine(
            "outline",
            Arc::new(StaticEngine {
                stdout: r#"```json
{"sections": ["Architecture", "Evaluation"], "research_hints": ["Monotonic gating"]}
```"#
                    .into(),
            }),
        )
        .with_engine(
            "branch_a",
            Arc::new(BarrierEngine {
                barrier: barrier.clone(),
                tag: "literature",
            }),
        )
        .with_engine(
            "branch_b",
            Arc::new(BarrierEngine {
                barrier,
                tag: "plots",
            }),
        )
        .with_engine(
            "writer",
            Arc::new(StaticEngine {
                stdout: "Draft manuscript grounded in [@ev1].".into(),
            }),
        )
        .with_engine("critic", Arc::new(ScriptedRefinementCritic))
        .with_engine(
            "refiner",
            Arc::new(ScriptedRefinementEditor {
                calls: AtomicUsize::new(0),
            }),
        );

    let dry = orch.dry_run(&wf, Some(&GuardrailPolicy::default_enterprise()));
    assert!(dry.valid, "dry_run errors: {:?}", dry.errors);

    let registry = EvidenceRegistry::from_verified_items(vec![EvidenceItem::new(
        "ev1",
        "Monotonic Refinement Study",
    )]);
    let trigger = json!({
        "idea": "Apply PaperOrchestra workflow",
        "evidence_registry": registry,
    });

    let report = orch
        .execute_workflow(&wf, Some(trigger), "e2e-runner")
        .await
        .unwrap();
    assert_eq!(report.status, "Completed");
    assert_eq!(report.node_results["outline"].status, "completed");
    assert_eq!(report.node_results["lit_branch"].status, "completed");
    assert_eq!(report.node_results["plot_branch"].status, "completed");
    assert_eq!(report.node_results["synthesize"].status, "completed");
    assert_eq!(report.node_results["grounding_gate"].status, "completed");
    assert_eq!(report.node_results["refine"].status, "completed");
    assert_eq!(
        report.node_results["refine"].output["artifact"],
        "IMPROVED_V1 grounded in [@ev1]."
    );
    assert_eq!(report.node_results["refine"].output["reverted_revisions"], 1);
}
