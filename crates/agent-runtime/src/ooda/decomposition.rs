use crate::sandbox::{SandboxConfig, SandboxDriverKind};
use agent_domain::{GuardrailPolicy, SubTask};
use agent_engine::{ComputeEngine, EngineError, EngineInput, EngineOutput};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use tracing::{info, info_span, Instrument};

/// Dynamic goal planning and subtask decomposition.
#[derive(Clone)]
pub struct GoalDecomposer {
    engine: Arc<dyn ComputeEngine>,
    guardrail: GuardrailPolicy,
    workspace_dir: String,
    sandbox_config: Option<SandboxConfig>,
    timeout_seconds: u64,
    backoff_policy: Option<agent_engine::BackoffPolicy>,
}

impl GoalDecomposer {
    pub fn new(
        engine: Arc<dyn ComputeEngine>,
        guardrail: GuardrailPolicy,
        workspace_dir: impl Into<String>,
        sandbox_config: Option<SandboxConfig>,
        timeout_seconds: u64,
    ) -> Self {
        Self {
            engine,
            guardrail,
            workspace_dir: workspace_dir.into(),
            sandbox_config,
            timeout_seconds,
            backoff_policy: None,
        }
    }

    pub fn with_backoff_policy(mut self, policy: agent_engine::BackoffPolicy) -> Self {
        self.backoff_policy = Some(policy);
        self
    }

    pub fn backoff_policy(&self) -> Option<&agent_engine::BackoffPolicy> {
        self.backoff_policy.as_ref()
    }

    pub async fn execute_engine(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let mut service = crate::execution::ExecutionService::new(
            &self.workspace_dir,
            self.sandbox_config.clone(),
            Some(self.guardrail.clone()),
        );
        if let Some(ref policy) = self.backoff_policy {
            service = service
                .with_backoff_policy(policy.clone())
                .with_max_retries(3);
        }
        service.execute(self.engine.clone(), input).await
    }

    /// Tự động phân rã Goal thành cây SubTasks động qua ComputeEngine (không gán cứng)
    pub async fn decompose_goal(
        &self,
        task_title: &str,
        goal_description: &str,
        workdir: &Path,
        system_context: &str,
    ) -> Result<Vec<SubTask>, String> {
        let span = info_span!(
            "ooda_phase",
            task_id = "",
            subtask_id = "",
            execution_phase = super::OODA_PHASE_DECIDE,
        );
        async move {
            // Antigravity only takes whole tasks as a subagent: asking it for a JSON plan would
            // use it as a raw model for Tuzygent's loop, which its terms forbid.
            let engine_kind = self.engine.engine_kind();
            if !agent_engine::policy::allows_text_only_calls(&engine_kind) {
                info!("🧠 [OODA Planner] {engine_kind}: không lập kế hoạch bằng LLM, giao cả mục tiêu thành một bước");
                return Ok(vec![Self::whole_goal_subtask(task_title, goal_description)]);
            }
            info!("🧠 [OODA Planner] Phân tích mục tiêu và phân rã Subtasks động qua LLM...");

        let planning_prompt = format!(
            "You are an Autonomous AI System Architect and Planner.\n\
            Goal Title: {title}\n\
            Goal Description: {desc}\n\
            Workspace Directory: {workdir}\n\n\
            Analyze the requirement and decompose it into 2 to 5 concrete, actionable subtasks.\n\
            For each subtask, specify:\n\
            - \"id\": Unique ID (e.g. \"ST-1\", \"ST-2\")\n\
            - \"title\": Brief action title\n\
            - \"command_or_prompt\": Exact command or concrete instruction to execute\n\
            - \"expected_verification\": Specific condition or metric to verify completion\n\n\
            Include \"work_type\" (analysis, summary, or implementation) and \"required_tools\" (array: file_write and/or command; [] only for text-only work).\n\
            Include \"depends_on\": the ids of earlier subtasks that must finish first, or [] if it can start right away. \
            Subtasks with no dependency between them run in parallel, so only leave a dependency out when the two steps \
            neither read each other's results nor change the same files.\n\
            Output ONLY a valid JSON array of objects conforming to the schema above. Do not include markdown preamble or conversational text.",
            title = task_title,
            desc = goal_description,
            workdir = if self.sandbox_config.as_ref().is_some_and(|config| config.driver == SandboxDriverKind::Docker) {
                "/workspace".to_string()
            } else { workdir.display().to_string() },
        );

        let input = EngineInput {
            prompt_or_command: planning_prompt,
            system_context: system_context.to_string(),
            working_dir: workdir.to_string_lossy().to_string(),
            timeout_seconds: self.timeout_seconds,
            on_stream_chunk: None,
            command_sandbox: None,
            on_event: None,
            temperature: None,
            max_tokens: None,
            max_output_bytes: Some(self.guardrail.max_output_bytes),
        };

        let mut input = input;
        let mut last_error = String::new();
        for attempt in 0..2 {
            match self.execute_engine(&input).await {
                Ok(out) if out.exit_code == 0 => {
                    match Self::parse_plan(&out.stdout_content, self.guardrail.max_subtasks_per_goal) {
                        Ok(subtasks) => return Ok(subtasks),
                        Err(error) => last_error = error,
                    }
                }
                Ok(out) => {
                    last_error = format!(
                        "Planner exited with code {} | stdout: {}",
                        out.exit_code,
                        excerpt(&out.stdout_content, 500)
                    )
                }
                Err(error) => last_error = format!("Planner failed: {error}"),
            }
            // A second attempt cannot fix an exhausted quota or a bad credential.
            if crate::ooda::execution::runner::step::is_auth_or_quota_message(&last_error) {
                return Err(format!("Planning failed: {last_error}"));
            }
            if attempt == 0 {
                input.prompt_or_command.push_str(&format!(
                    "\nYour previous plan was rejected: {last_error}. Return a complete corrected plan."
                ));
            }
        }
        Err(format!("Planning failed after two attempts: {last_error}"))
        }
        .instrument(span)
        .await
    }

    /// One subtask carrying the whole goal, for engines that only accept complete tasks.
    pub fn whole_goal_subtask(task_title: &str, goal_description: &str) -> SubTask {
        let instruction = if goal_description.trim().is_empty() {
            task_title
        } else {
            goal_description
        };
        let mut step = SubTask::new("ST-1", task_title, instruction, "");
        step.work_type = Some("implementation".into());
        step
    }

    fn parse_plan(raw: &str, max_subtasks: usize) -> Result<Vec<SubTask>, String> {
        let subtasks = Self::parse_subtasks(raw, true)
            .ok_or("Invalid plan JSON or missing required fields")?;
        if subtasks.is_empty() || subtasks.len() > max_subtasks {
            return Err(format!(
                "Plan must contain between 1 and {max_subtasks} subtasks"
            ));
        }
        let mut ids = HashSet::new();
        for step in &subtasks {
            // Dependencies may only name earlier subtasks, which also rules out cycles.
            if let Some(dependency) = step
                .depends_on
                .iter()
                .flatten()
                .find(|dependency| !ids.contains(dependency))
            {
                return Err(format!(
                    "Subtask {} depends on {dependency}, which is not an earlier subtask",
                    step.id
                ));
            }
            if !ids.insert(&step.id) {
                return Err("Plan contains duplicate subtask IDs".into());
            }
        }
        Ok(subtasks)
    }

    /// Trích xuất và parse mảng JSON SubTask từ văn bản LLM
    pub fn parse_subtasks_json(raw: &str) -> Option<Vec<SubTask>> {
        Self::parse_subtasks(raw, false)
    }

    fn parse_subtasks(raw: &str, strict: bool) -> Option<Vec<SubTask>> {
        let json_text = if let Some(start) = raw.find("```json") {
            let after = raw.get(start + 7..).unwrap_or("");
            if let Some(end) = after.find("```") {
                after.get(..end).unwrap_or(after).trim()
            } else {
                after.trim()
            }
        } else if let Some(start) = raw.find("```") {
            let after = raw.get(start + 3..).unwrap_or("");
            if let Some(end) = after.find("```") {
                after.get(..end).unwrap_or(after).trim()
            } else {
                after.trim()
            }
        } else if let (Some(start), Some(end)) = (raw.find('['), raw.rfind(']')) {
            if end >= start {
                raw.get(start..=end).unwrap_or(raw)
            } else {
                raw
            }
        } else {
            raw
        };

        let val: Value = serde_json::from_str(json_text).ok()?;
        let arr = match val.as_array() {
            Some(a) => a,
            None => val
                .get("subtasks")
                .or_else(|| val.get("tasks"))
                .or_else(|| val.get("plan"))
                .and_then(|v| v.as_array())?,
        };
        let mut subtasks = Vec::new();

        for (idx, item) in arr.iter().enumerate() {
            if strict
                && [
                    item.get("id"),
                    item.get("title"),
                    item.get("command_or_prompt")
                        .or_else(|| item.get("command"))
                        .or_else(|| item.get("prompt")),
                    item.get("expected_verification")
                        .or_else(|| item.get("verification")),
                ]
                .iter()
                .any(|field| {
                    field
                        .and_then(Value::as_str)
                        .is_none_or(|value| value.trim().is_empty())
                })
            {
                return None;
            }
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("ST-{}", idx + 1));
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Execute subtask")
                .to_string();
            let command_or_prompt = item
                .get("command_or_prompt")
                .or_else(|| item.get("command"))
                .or_else(|| item.get("prompt"))
                .and_then(|v| v.as_str())
                .unwrap_or(&title)
                .to_string();
            let expected_verification = item
                .get("expected_verification")
                .or_else(|| item.get("verification"))
                .and_then(|v| v.as_str())
                .unwrap_or("Status code 0")
                .to_string();

            let mut subtask = SubTask::new(&id, &title, &command_or_prompt, &expected_verification);
            subtask.work_type = item
                .get("work_type")
                .and_then(Value::as_str)
                .map(str::to_owned);
            subtask.required_tools = item
                .get("required_tools")
                .and_then(Value::as_array)
                .and_then(|a| a.iter().map(|v| v.as_str().map(str::to_owned)).collect());
            subtask.depends_on = item
                .get("depends_on")
                .and_then(Value::as_array)
                .and_then(|a| a.iter().map(|v| v.as_str().map(str::to_owned)).collect());
            subtasks.push(subtask);
        }

        Some(subtasks)
    }
}

/// First `max_chars` characters of engine output, trimmed, for error messages.
fn excerpt(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let mut out: String = trimmed.chars().take(max_chars).collect();
    if trimmed.chars().count() > max_chars {
        out.push_str("...");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_dependencies_must_name_earlier_subtasks() {
        let step = |id: &str, deps: &str| {
            format!(
                r#"{{"id":"{id}","title":"t","command_or_prompt":"c","expected_verification":"v","depends_on":{deps}}}"#
            )
        };
        let valid = format!(
            "[{},{},{}]",
            step("a", "[]"),
            step("b", "[]"),
            step("c", r#"["a","b"]"#)
        );
        let plan = GoalDecomposer::parse_plan(&valid, 5).unwrap();
        assert_eq!(
            plan[2].depends_on.as_deref(),
            Some(&["a".to_string(), "b".to_string()][..])
        );
        assert_eq!(plan[0].depends_on.as_deref(), Some(&[][..]));

        let forward = format!("[{},{}]", step("a", r#"["b"]"#), step("b", "[]"));
        assert!(GoalDecomposer::parse_plan(&forward, 5).is_err());
        let own = format!("[{}]", step("a", r#"["a"]"#));
        assert!(GoalDecomposer::parse_plan(&own, 5).is_err());

        let legacy =
            r#"[{"id":"a","title":"t","command_or_prompt":"c","expected_verification":"v"}]"#;
        assert_eq!(
            GoalDecomposer::parse_plan(legacy, 5).unwrap()[0].depends_on,
            None
        );
    }
    use agent_engine::{EngineKind, EngineOutput};
    use async_trait::async_trait;

    struct StaticPlanningEngine(&'static str);

    #[async_trait]
    impl ComputeEngine for StaticPlanningEngine {
        async fn execute(&self, _input: &EngineInput) -> Result<EngineOutput, EngineError> {
            Ok(EngineOutput {
                session_id: None,
                stdout_content: self.0.to_string(),
                exit_code: 0,
                execution_duration_ms: 0,
                engine_used: EngineKind::Mock,
            })
        }

        fn engine_kind(&self) -> EngineKind {
            EngineKind::Mock
        }
    }

    #[test]
    fn preserves_routing_metadata_and_legacy_subtasks() {
        let parsed = GoalDecomposer::parse_subtasks_json(
            r#"[{"id":"one","work_type":"analysis","required_tools":[]},{"id":"old"}]"#,
        )
        .unwrap();
        assert_eq!(parsed[0].work_type.as_deref(), Some("analysis"));
        assert_eq!(parsed[0].required_tools.as_deref(), Some(&[][..]));
        assert!(parsed[1].work_type.is_none() && parsed[1].required_tools.is_none());
    }

    #[test]
    fn test_parse_subtasks_json_codeblock() {
        let raw = r#"Here is the plan:
```json
[
  {
    "id": "ST-1",
    "title": "Check code formatting",
    "command_or_prompt": "cargo fmt --check",
    "expected_verification": "Zero formatting errors"
  },
  {
    "id": "ST-2",
    "title": "Run tests",
    "command_or_prompt": "cargo test",
    "expected_verification": "Status code 0"
  }
]
```
Done!"#;

        let parsed = GoalDecomposer::parse_subtasks_json(raw).expect("should parse subtasks");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "ST-1");
        assert_eq!(parsed[0].title, "Check code formatting");
        assert_eq!(parsed[0].command_or_prompt, "cargo fmt --check");
        assert_eq!(parsed[0].expected_verification, "Zero formatting errors");
        assert_eq!(parsed[1].id, "ST-2");
    }

    #[test]
    fn test_parse_subtasks_json_fallback_keys() {
        let raw = r#"[
  {
    "command": "npm test",
    "verification": "all pass"
  }
]"#;

        let parsed = GoalDecomposer::parse_subtasks_json(raw).expect("should parse subtasks");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "ST-1");
        assert_eq!(parsed[0].command_or_prompt, "npm test");
        assert_eq!(parsed[0].expected_verification, "all pass");
    }

    #[test]
    fn test_parse_subtasks_json_object_wrapper() {
        let raw = r#"{
  "subtasks": [
    {
      "id": "ST-WRAP-1",
      "title": "Wrapped task",
      "command": "cargo check",
      "verification": "exit 0"
    }
  ]
}"#;

        let parsed =
            GoalDecomposer::parse_subtasks_json(raw).expect("should parse wrapped subtasks");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "ST-WRAP-1");
        assert_eq!(parsed[0].title, "Wrapped task");

        let plan_raw = r#"{
  "plan": [
    {
      "title": "Planned step",
      "command": "cargo test"
    }
  ]
}"#;
        let plan_parsed =
            GoalDecomposer::parse_subtasks_json(plan_raw).expect("should parse plan subtasks");
        assert_eq!(plan_parsed.len(), 1);
        assert_eq!(plan_parsed[0].id, "ST-1");
    }

    #[test]
    fn test_parse_subtasks_json_invalid() {
        let raw = "Not json at all";
        assert!(GoalDecomposer::parse_subtasks_json(raw).is_none());
    }

    #[test]
    fn rejects_incomplete_duplicate_and_oversized_plans() {
        let valid = r#"[{"id":"one","title":"one","command":"run","verification":"check"}]"#;
        assert!(GoalDecomposer::parse_plan(valid, 1).is_ok());
        assert!(GoalDecomposer::parse_plan(r#"[{"id":"one"}]"#, 2).is_err());
        let duplicate = r#"[{"id":"one","title":"a","command":"a","verification":"a"},{"id":"one","title":"b","command":"b","verification":"b"}]"#;
        assert!(GoalDecomposer::parse_plan(duplicate, 3).is_err());
        assert!(GoalDecomposer::parse_plan(duplicate, 1).is_err());
    }

    #[tokio::test]
    async fn invalid_planner_output_fails_instead_of_creating_a_fallback_step() {
        let decomposer = GoalDecomposer::new(
            Arc::new(StaticPlanningEngine("not json")),
            GuardrailPolicy::default(),
            "/tmp",
            None,
            30,
        );
        assert!(decomposer
            .decompose_goal("Plan", "Do work", Path::new("/tmp"), "")
            .await
            .is_err());
    }

    /// Fails the test if the planner sends Antigravity any call.
    struct RefusingAntigravity;

    #[async_trait]
    impl ComputeEngine for RefusingAntigravity {
        async fn execute(&self, _input: &EngineInput) -> Result<EngineOutput, EngineError> {
            panic!("the planner must not call Antigravity for a JSON plan");
        }

        fn engine_kind(&self) -> EngineKind {
            EngineKind::Antigravity
        }
    }

    #[tokio::test]
    async fn antigravity_gets_the_whole_goal_without_a_planning_call() {
        let decomposer = GoalDecomposer::new(
            Arc::new(RefusingAntigravity),
            GuardrailPolicy::default(),
            "/tmp",
            None,
            30,
        );
        let plan = decomposer
            .decompose_goal("Report", "Write report.md", Path::new("/tmp"), "")
            .await
            .unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].command_or_prompt, "Write report.md");
        assert_eq!(plan[0].work_type.as_deref(), Some("implementation"));
    }
}
