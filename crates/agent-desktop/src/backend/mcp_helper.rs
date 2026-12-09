use agent_domain::{discover_workspace_roster, GuardrailPolicy};
use agent_runtime::{
    FnMcpToolHandler, McpPropertyType, McpServerConfig, McpToolCallResult, McpToolDefinition,
    McpToolGateway, McpToolSchema, WorkflowDefinition, WorkflowOrchestrator,
};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

/// Build an embedded `McpToolGateway` exposing core Tuzygent workspace tools.
pub fn build_desktop_mcp_gateway(workspace: &Path) -> McpToolGateway {
    let mut gateway = McpToolGateway::new(GuardrailPolicy::default_enterprise());
    gateway.register_server(McpServerConfig::new(
        "tuzygent",
        "Tuzygent Autonomous Multi-Agent Runtime",
        "stdio://agent-desktop",
    ));

    let ws_targets = workspace.to_path_buf();
    gateway.register_tool_with_handler(
        McpToolDefinition::new(
            "tuzygent",
            "tuzygent_rig_list_targets",
            "List discovered Markdown subagent targets in the workspace",
            McpToolSchema::new(),
        ),
        Arc::new(FnMcpToolHandler(move |_| {
            let (roster, _rig) = discover_workspace_roster(&ws_targets)?;
            let snapshot_id = format!("snap_{}", chrono::Utc::now().format("%Y%m%d_%H%M%S"));
            let targets: Vec<_> = roster
                .iter()
                .map(|spec| {
                    json!({
                        "id": spec.id,
                        "name": spec.name,
                        "description": spec.description,
                        "capabilities": spec.capabilities,
                        "ref": format!("@{}:{}", snapshot_id, spec.id),
                    })
                })
                .collect();
            let payload = json!({
                "snapshot_id": snapshot_id,
                "targets": targets,
            });
            Ok(McpToolCallResult::success_text(payload.to_string()))
        })),
    );

    let ws_dry = workspace.to_string_lossy().into_owned();
    gateway.register_tool_with_handler(
        McpToolDefinition::new(
            "tuzygent",
            "tuzygent_workflow_dry_run",
            "Validate a workflow DAG (typed edges, topological order, guardrail policy) without side effects",
            McpToolSchema::new()
                .with_required_property("workflow", McpPropertyType::Object)
                .with_strict_properties(true),
        ),
        Arc::new(FnMcpToolHandler(move |params| {
            let wf_val = params
                .arguments
                .get("workflow")
                .cloned()
                .ok_or_else(|| "Missing 'workflow' object".to_string())?;
            let wf: WorkflowDefinition = serde_json::from_value(wf_val)
                .map_err(|e| format!("Invalid WorkflowDefinition: {e}"))?;
            let orchestrator = WorkflowOrchestrator::new(&ws_dry, &ws_dry);
            let policy = GuardrailPolicy::default_enterprise();
            let report = orchestrator.dry_run(&wf, Some(&policy));
            let text = serde_json::to_string(&report)
                .map_err(|e| format!("Failed to serialize DryRunReport: {e}"))?;
            Ok(McpToolCallResult::success_text(text))
        })),
    );

    gateway
}
