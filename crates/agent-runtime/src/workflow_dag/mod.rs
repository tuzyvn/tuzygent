mod contract;
mod node_executor;
mod orchestrator;
mod templates;
mod types;
mod validation;

#[cfg(test)]
mod tests;

pub use contract::enforce_runtime_output_contract;
pub use node_executor::{
    execute_agent_node, execute_approval_node, execute_consensus_gate_node,
    execute_grounding_gate_node, execute_node, execute_refinement_node, execute_router_node,
    execute_sub_workflow_node, execute_tool_node, execute_trigger_node, NodeExecutionContext,
    NodeExecutionOutcome,
};
pub use orchestrator::WorkflowOrchestrator;
pub use templates::{OrchestratedSynthesisConfig, ParallelBranchSpec};
pub use types::{
    DryRunReport, WorkflowDag, WorkflowDefinition, WorkflowEdge, WorkflowNode, WorkflowNodeData,
    WorkflowNodeExecutionResult, WorkflowPortType, WorkflowRunReport, WorkflowTimelineEvent,
};
pub use validation::validate_workflow;
