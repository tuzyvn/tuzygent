use serde::{Deserialize, Serialize};

use super::types::{
    WorkflowDefinition, WorkflowEdge, WorkflowNode, WorkflowNodeData, WorkflowPortType,
};
use agent_domain::{GroundingPolicy, RefinementPolicy};

/// Definition for one concurrent worker branch spawned after blueprint generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParallelBranchSpec {
    pub id: String,
    pub label: String,
    pub role: String,
    pub prompt_template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Configuration for building a 5-stage PaperOrchestra-inspired synthesis DAG.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrchestratedSynthesisConfig {
    pub workflow_id: String,
    pub name: String,
    pub goal_prompt: String,
    pub outline_required_keys: Vec<String>,
    pub parallel_branches: Vec<ParallelBranchSpec>,
    pub outline_engine: Option<String>,
    pub writer_engine: Option<String>,
    pub critic_engine: Option<String>,
    pub refiner_engine: Option<String>,
    pub rubric_axes: Vec<String>,
    pub refinement_policy: RefinementPolicy,
    pub grounding_policy: Option<GroundingPolicy>,
}

impl Default for OrchestratedSynthesisConfig {
    fn default() -> Self {
        Self {
            workflow_id: "paper-orchestra-synthesis".to_string(),
            name: "Orchestrated 5-Stage Synthesis Pipeline".to_string(),
            goal_prompt: "Synthesize a verified, high-rigor artifact from the trigger materials"
                .to_string(),
            outline_required_keys: vec!["sections".to_string(), "research_hints".to_string()],
            parallel_branches: vec![
                ParallelBranchSpec {
                    id: "evidence_grounding".to_string(),
                    label: "Evidence & Literature Grounding".to_string(),
                    role: "Evidence Researcher".to_string(),
                    prompt_template: "Using the JSON outline and trigger input, gather and verify supporting references.\n{{input}}".to_string(),
                    engine: None,
                    model: None,
                },
                ParallelBranchSpec {
                    id: "visual_analysis".to_string(),
                    label: "Quantitative & Visual Analysis".to_string(),
                    role: "Quantitative Analyst".to_string(),
                    prompt_template: "Using the JSON outline and trigger input, structure metrics, tables, and visual artifacts.\n{{input}}".to_string(),
                    engine: None,
                    model: None,
                },
            ],
            outline_engine: None,
            writer_engine: None,
            critic_engine: None,
            refiner_engine: None,
            rubric_axes: vec![
                "soundness".to_string(),
                "clarity".to_string(),
                "completeness".to_string(),
            ],
            refinement_policy: RefinementPolicy::default(),
            grounding_policy: Some(GroundingPolicy::default()),
        }
    }
}

impl WorkflowDefinition {
    /// Construct a 5-stage PaperOrchestra topology:
    /// `trigger -> outline (JsonObject) -> [parallel branches...] -> synthesize -> [grounding_gate] -> refine`.
    pub fn orchestrated_synthesis(config: OrchestratedSynthesisConfig) -> Self {
        let mut nodes = Vec::new();
        let mut edges = Vec::new();

        nodes.push(WorkflowNode {
            id: "trigger".to_string(),
            node_type: "triggerNode".to_string(),
            data: WorkflowNodeData {
                label: Some("Input Materials Trigger".to_string()),
                trigger_type: Some("manual".to_string()),
                ..Default::default()
            },
        });

        let outline_keys = config.outline_required_keys.clone();
        nodes.push(WorkflowNode {
            id: "outline".to_string(),
            node_type: "agentNode".to_string(),
            data: WorkflowNodeData {
                label: Some("Blueprint Outline Architect".to_string()),
                role: Some("Outline Planner".to_string()),
                engine: config.outline_engine.clone(),
                output_contract: (!outline_keys.is_empty()).then_some(
                    WorkflowPortType::JsonObject {
                        required_keys: outline_keys.clone(),
                    },
                ),
                prompt_template: Some(format!(
                    "Goal: {}\nProduce a strict JSON object blueprint containing keys [{}].\nInput:\n{{{{input}}}}",
                    config.goal_prompt,
                    outline_keys.join(", ")
                )),
                ..Default::default()
            },
        });
        edges.push(WorkflowEdge {
            id: "e_trigger_outline".to_string(),
            source: "trigger".to_string(),
            target: "outline".to_string(),
            source_handle: None,
            label: Some("raw_materials".to_string()),
        });

        let mut upstream_for_synth = Vec::new();
        for branch in &config.parallel_branches {
            nodes.push(WorkflowNode {
                id: branch.id.clone(),
                node_type: "agentNode".to_string(),
                data: WorkflowNodeData {
                    label: Some(branch.label.clone()),
                    role: Some(branch.role.clone()),
                    engine: branch.engine.clone(),
                    model: branch.model.clone(),
                    prompt_template: Some(branch.prompt_template.clone()),
                    ..Default::default()
                },
            });
            edges.push(WorkflowEdge {
                id: format!("e_outline_{}", branch.id),
                source: "outline".to_string(),
                target: branch.id.clone(),
                source_handle: None,
                label: Some("blueprint".to_string()),
            });
            upstream_for_synth.push(branch.id.clone());
        }
        if upstream_for_synth.is_empty() {
            upstream_for_synth.push("outline".to_string());
        }

        nodes.push(WorkflowNode {
            id: "synthesize".to_string(),
            node_type: "agentNode".to_string(),
            data: WorkflowNodeData {
                label: Some("Section Synthesis Writer".to_string()),
                role: Some("Technical Synthesizer".to_string()),
                engine: config.writer_engine.clone(),
                prompt_template: Some(format!(
                    "Goal: {}\nIntegrate the blueprint and all parallel branch outputs into a complete grounded draft.\n{{{{input}}}}",
                    config.goal_prompt
                )),
                ..Default::default()
            },
        });
        for src in upstream_for_synth {
            edges.push(WorkflowEdge {
                id: format!("e_{src}_synthesize"),
                source: src,
                target: "synthesize".to_string(),
                source_handle: None,
                label: Some("join".to_string()),
            });
        }

        let refine_upstream = if let Some(ref g_policy) = config.grounding_policy {
            let mut gate = WorkflowNode::grounding_gate("grounding_gate", g_policy.clone())
                .with_label("Anti-Hallucination Grounding Gate");
            gate.data.source_node = Some("synthesize".to_string());
            nodes.push(gate);
            edges.push(WorkflowEdge {
                id: "e_synthesize_grounding".to_string(),
                source: "synthesize".to_string(),
                target: "grounding_gate".to_string(),
                source_handle: None,
                label: Some("draft".to_string()),
            });
            "grounding_gate".to_string()
        } else {
            "synthesize".to_string()
        };

        let mut refine = WorkflowNode::refinement_loop(
            "refine",
            config.rubric_axes.clone(),
            config.refinement_policy.clone(),
        )
        .with_label("3x3 Monotonic Content Refinement");
        refine.data.source_node = Some("synthesize".to_string());
        refine.data.critic_engine = config.critic_engine;
        refine.data.refiner_engine = config.refiner_engine;
        refine.data.grounding_policy = config.grounding_policy;
        refine.data.goal_prompt = Some(config.goal_prompt);
        nodes.push(refine);
        edges.push(WorkflowEdge {
            id: format!("e_{refine_upstream}_refine"),
            source: refine_upstream,
            target: "refine".to_string(),
            source_handle: None,
            label: Some("verified_draft".to_string()),
        });

        Self {
            id: config.workflow_id,
            name: config.name,
            description: Some(
                "PaperOrchestra 5-stage synthesis pipeline (Outline -> Parallel Branches -> Synthesis -> Grounding Gate -> Monotonic Refinement)".to_string(),
            ),
            version: Some("1.0.0".to_string()),
            nodes,
            edges,
        }
    }
}
