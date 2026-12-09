use crate::traits::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use async_trait::async_trait;

pub struct MockEngine {
    pub response_template: String,
}

impl MockEngine {
    pub fn new(template: &str) -> Self {
        Self {
            response_template: template.to_string(),
        }
    }
}

/// Return the goal when `prompt` is the OODA planner prompt.
fn planning_goal(prompt: &str) -> Option<&str> {
    if !prompt.contains("Autonomous AI System Architect and Planner") {
        return None;
    }
    prompt
        .lines()
        .find_map(|line| line.trim().strip_prefix("Goal Description:"))
        .map(str::trim)
        .filter(|goal| !goal.is_empty())
        .or(Some("Execute the mock mission"))
}

#[async_trait]
impl ComputeEngine for MockEngine {
    async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let stdout_content = planning_goal(&input.prompt_or_command)
            .map(|goal| {
                // The OODA planner only accepts a JSON plan, so answer it with one step
                // that carries the goal.
                serde_json::json!([{
                    "id": "ST-1",
                    "title": "Mock step",
                    "command_or_prompt": goal,
                    "expected_verification": "Execution completed with zero errors",
                }])
                .to_string()
            })
            .unwrap_or_else(|| format!("{}: {}", self.response_template, input.prompt_or_command));
        Ok(EngineOutput {
            stdout_content,
            exit_code: 0,
            execution_duration_ms: 10,
            engine_used: EngineKind::Mock,
            session_id: None,
        })
    }

    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}
