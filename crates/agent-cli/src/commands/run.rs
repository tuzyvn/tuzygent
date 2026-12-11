use crate::cli::{exit_codes, Commands, RunOptions};
use agent_domain::{
    redact_configured_secrets, AgentId, GuardrailPolicy, Priority, SubTask, Task, TaskStatus,
    VerificationSpec,
};
use agent_engine::config::EnginesConfig;
use agent_memory::{DurableMemoryStore, PersonaEngineDefaults, PersonaLoader, ScratchpadManager};
use agent_runtime::ooda::execution::runner::step::is_auth_or_quota_message;
use agent_runtime::{AutonomousOodaLoop, InterAgentBus, SandboxConfig, SandboxDriverKind};
use std::io::Write;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct RunArgs {
    pub agent_id: String,
    pub goal: String,
    pub workspace: String,
    pub engine: String,
    pub sandbox: Option<String>,
    pub persona_path: Option<String>,
    pub timeout: Option<u64>,
    pub auto_approve: bool,
    pub dangerously_allow_host: bool,
    pub options: RunOptions,
}

impl RunArgs {
    /// `Some` for `Commands::Run`, `None` for every other command.
    pub fn from_command(command: &Commands) -> Option<Self> {
        match command {
            Commands::Run {
                agent_id,
                goal,
                workspace,
                engine,
                sandbox,
                persona_path,
                timeout,
                auto_approve,
                dangerously_allow_host,
                options,
            } => Some(Self {
                agent_id: agent_id.clone(),
                goal: goal.clone(),
                workspace: workspace.clone(),
                engine: engine.clone(),
                sandbox: sandbox.clone(),
                persona_path: persona_path.clone(),
                timeout: *timeout,
                auto_approve: *auto_approve,
                dangerously_allow_host: *dangerously_allow_host,
                options: options.clone(),
            }),
            _ => None,
        }
    }
}

/// Why a run did not complete. Each kind has its own exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunFailureKind {
    /// The mission failed (engine error, failed check, no plan...).
    Failed,
    /// Quota, rate limit or credential problem reported by the engine.
    AuthOrQuota,
    /// An engine call ran past `--timeout`.
    Timeout,
    /// A step was blocked by a safety policy and waits for approval.
    NeedsApproval,
    /// The run was canceled.
    Canceled,
    /// Bad arguments, persona or engine config. Nothing was run.
    Usage,
}

impl RunFailureKind {
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Failed => exit_codes::GENERAL_ERROR,
            Self::AuthOrQuota => exit_codes::AUTH_OR_QUOTA,
            Self::Timeout => exit_codes::TIMEOUT,
            Self::NeedsApproval => exit_codes::NEEDS_APPROVAL,
            Self::Canceled => exit_codes::TERMINATED_SIGNAL,
            Self::Usage => exit_codes::USAGE_ERROR,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Failed => "failed",
            Self::AuthOrQuota => "auth_or_quota",
            Self::Timeout => "timeout",
            Self::NeedsApproval => "needs_approval",
            Self::Canceled => "canceled",
            Self::Usage => "usage_error",
        }
    }

    /// Only plain failures and timeouts may succeed when the mission is rerun.
    pub fn is_retryable(self) -> bool {
        matches!(self, Self::Failed | Self::Timeout)
    }

    /// Classify a failure message. Quota and credential messages win over timeouts.
    pub fn classify(message: &str) -> Self {
        let lower = message.to_lowercase();
        if is_auth_or_quota_message(message) {
            Self::AuthOrQuota
        } else if lower.contains("timed out") || lower.contains("timeout") {
            Self::Timeout
        } else {
            Self::Failed
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunFailure {
    pub kind: RunFailureKind,
    pub message: String,
}

impl RunFailure {
    fn new(kind: RunFailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    fn usage(message: impl Into<String>) -> Self {
        Self::new(RunFailureKind::Usage, message)
    }
}

impl std::fmt::Display for RunFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RunFailure {}

/// Result of a completed run.
#[derive(Debug, Clone, Default)]
pub struct RunOutcome {
    pub engine: String,
    pub model: Option<String>,
    pub checks_passed: usize,
    /// Checks a machine could not run ("manual review required").
    pub checks_needing_review: usize,
}

/// One attempt, for library callers. Errors carry a [`RunFailure`].
pub async fn handle(args: RunArgs) -> anyhow::Result<()> {
    execute(args).await.map(|_| ()).map_err(anyhow::Error::new)
}

/// Entry point of `agent-ctl run`: reruns the mission up to `--max-retries` times
/// for retryable failures, prints the error and the optional summary line, and
/// returns the process exit code.
pub async fn run_with_retries(args: RunArgs) -> i32 {
    let started = Instant::now();
    let max_retries = args.options.max_retries;
    let summary_json = args.options.summary_json;
    let mut attempt = 0;
    let result = loop {
        attempt += 1;
        match execute(args.clone()).await {
            Ok(outcome) => break Ok(outcome),
            Err(failure) if failure.kind.is_retryable() && attempt <= max_retries => {
                eprintln!(
                    "Attempt {attempt} failed ({}): {}. Rerunning the mission ({attempt}/{max_retries}).",
                    failure.kind.as_str(),
                    failure.message
                );
            }
            Err(failure) => break Err(failure),
        }
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    let (code, summary) = match &result {
        Ok(outcome) => (
            exit_codes::SUCCESS,
            serde_json::json!({
                "status": "completed",
                "exit_code": exit_codes::SUCCESS,
                "attempts": attempt,
                "duration_ms": duration_ms,
                "engine": outcome.engine,
                "model": outcome.model,
                "checks_passed": outcome.checks_passed,
                "checks_needing_review": outcome.checks_needing_review,
                "error": null,
            }),
        ),
        Err(failure) => {
            eprintln!("Error: {}", failure.message);
            let code = failure.kind.exit_code();
            (
                code,
                serde_json::json!({
                    "status": failure.kind.as_str(),
                    "exit_code": code,
                    "attempts": attempt,
                    "duration_ms": duration_ms,
                    "error": failure.message,
                }),
            )
        }
    };
    if summary_json {
        println!("\nTUZYGENT_RUN_SUMMARY {summary}");
    }
    let _ = std::io::stdout().flush();
    code
}

const PERSONA_FILES: [&str; 3] = ["profile.yaml", "profile.json", "IDENTITY.md"];

fn check_persona_dir(path: &str) -> Result<(), RunFailure> {
    let dir = Path::new(path);
    if !dir.is_dir() {
        return Err(RunFailure::usage(format!(
            "Persona directory not found: {path}"
        )));
    }
    if !PERSONA_FILES.iter().any(|file| dir.join(file).is_file()) {
        return Err(RunFailure::usage(format!(
            "Persona directory {path} has none of {}",
            PERSONA_FILES.join(", ")
        )));
    }
    Ok(())
}

fn single_step_subtask(goal: &str, verify: &[String]) -> SubTask {
    let mut step = SubTask::new("ST-1", "Single step", goal, &verify.join("\n"));
    step.work_type = Some("implementation".into());
    step
}

/// Run the mission once.
pub async fn execute(args: RunArgs) -> Result<RunOutcome, RunFailure> {
    let RunArgs {
        agent_id,
        goal,
        workspace,
        engine,
        sandbox,
        persona_path,
        timeout,
        auto_approve,
        dangerously_allow_host,
        options,
    } = args;

    // Check inputs before touching the workspace.
    if let Some(path) = &persona_path {
        check_persona_dir(path)?;
    }
    let ws_path = Path::new(&workspace);
    if !ws_path.is_dir() {
        return Err(RunFailure::usage(format!(
            "Workspace directory not found: {workspace}"
        )));
    }
    let config = match &options.engines_config {
        Some(file) => EnginesConfig::load_with_file(file).map_err(RunFailure::usage)?,
        None => EnginesConfig::load_hierarchical(Some(ws_path)),
    };

    println!("🚀 Dispatching goal to Agent [{}]: {}", agent_id, goal);

    let (profile, persona_defaults) = match persona_path {
        Some(path) => {
            let (profile, defaults) = PersonaLoader::load_with_defaults_from_dir(path)
                .await
                .map_err(|e| RunFailure::usage(e.to_string()))?;
            (Some(profile), defaults)
        }
        None => (None, PersonaEngineDefaults::default()),
    };
    if let Some(profile) = &profile {
        if profile.identity.id.0 != agent_id {
            eprintln!(
                "WARNING: --agent-id {agent_id} does not match persona id {}",
                profile.identity.id
            );
        }
    }

    let (engine_name, effective_model, explicit_or_persona_engine) = resolve_engine_and_model(
        &engine,
        options.model.as_deref(),
        &persona_defaults,
        &config,
    );

    let model_router = if config.model_routing.enabled {
        Some(
            agent_runtime::ooda::routing::ModelRouter::new(
                config.clone(),
                if explicit_or_persona_engine {
                    Some(engine_name.clone())
                } else {
                    None
                },
            )
            .with_model_override(effective_model.clone()),
        )
    } else {
        None
    };
    let compute_engine = if let Some(router) = &model_router {
        router
            .select("planner", false)
            .map_err(|e| RunFailure::usage(e.to_string()))?
    } else {
        agent_engine::configured_engine(&config, &engine_name, effective_model.as_deref())
            .map_err(|e| RunFailure::usage(e.to_string()))?
    };
    let engine_label = compute_engine.engine_kind().to_string();
    let reported_model = effective_model.clone().or_else(|| {
        config
            .engines
            .get(&engine_name)
            .and_then(|e| e.model.clone())
    });
    if let Some(ref model) = reported_model {
        println!("⚡ Using engine: {engine_label} (model: {model})");
    } else {
        println!("⚡ Using engine: {engine_label}");
    }

    let guardrail = GuardrailPolicy::default_enterprise();
    let scratchpad = ScratchpadManager::new(&workspace);
    let durable = DurableMemoryStore::new(&workspace);

    let mut sandbox_cfg = SandboxConfig::from_engines_config(&config)
        .map_err(|e| RunFailure::usage(e.to_string()))?;
    if let Some(ref driver) = sandbox {
        sandbox_cfg.driver =
            SandboxDriverKind::parse(driver).map_err(|e| RunFailure::usage(e.to_string()))?;
    }
    if dangerously_allow_host {
        sandbox_cfg.allow_host_execution = true;
    }
    sandbox_cfg
        .ensure_host_execution_allowed()
        .map_err(|e| RunFailure::usage(e.to_string()))?;
    if sandbox_cfg.driver == SandboxDriverKind::Host {
        if !options.readonly_paths.is_empty() {
            return Err(RunFailure::usage(
                "--readonly-path needs the bubblewrap or docker sandbox; the host driver cannot enforce it",
            ));
        }
        eprintln!(
            "WARNING: host sandbox acknowledged. Agent commands run directly on this machine with no isolation."
        );
    }
    if !options.readonly_paths.is_empty() {
        sandbox_cfg = sandbox_cfg.with_readonly_paths(options.readonly_paths.clone());
        let run_dir = std::fs::canonicalize(ws_path).unwrap_or_else(|_| ws_path.to_path_buf());
        let protected =
            agent_runtime::sandbox::command::resolve_readonly_paths(&sandbox_cfg, &run_dir);
        if protected.len() != options.readonly_paths.len() {
            return Err(RunFailure::usage(
                "Every --readonly-path must be an existing relative path inside the workspace (no '..', no symlink out)",
            ));
        }
    }

    println!("🛡️  Active Sandbox Driver: {}", sandbox_cfg.driver);

    let cli_bus = InterAgentBus::new(200);
    let mut cli_rx = cli_bus.subscribe();
    let stream_secrets = sandbox_cfg.redact_literals.snapshot();
    let printer_secrets = stream_secrets.clone();

    // Background streaming printer for live terminal updates
    let stream_printer = tokio::spawn(async move {
        while let Ok(evt) = cli_rx.recv().await {
            match evt.event_type.as_str() {
                "task.subtask_executing" => {
                    if let Some(title) = evt.payload.get("title").and_then(|t| t.as_str()) {
                        let title = redact_configured_secrets(title, &printer_secrets);
                        println!("\n🔹 [Executing Step]: {title}");
                    }
                }
                "task.stream_delta" => {
                    if let Some(delta) = evt.payload.get("delta").and_then(|d| d.as_str()) {
                        let delta = redact_configured_secrets(delta, &printer_secrets);
                        print!("{delta}");
                        let _ = std::io::stdout().flush();
                    }
                }
                "task.git_diff" => {
                    if let Some(diff) = evt.payload.get("diff").and_then(|d| d.as_str()) {
                        let diff = redact_configured_secrets(diff, &printer_secrets);
                        println!("\n📊 [Code Diff Detected]:\n{diff}");
                    }
                }
                _ => {}
            }
        }
    });

    let timeout_secs = timeout.unwrap_or(config.defaults.timeout_seconds);
    let ooda = AutonomousOodaLoop::new(compute_engine, guardrail, scratchpad, durable, &workspace)
        .with_timeout_seconds(timeout_secs)
        .with_max_parallel_subtasks(config.defaults.max_parallel_subtasks)
        .with_sandbox_config(sandbox_cfg)
        .with_bus(cli_bus)
        .with_auto_approve(auto_approve);
    let ooda = if let Some(router) = model_router {
        ooda.with_model_router(router)
    } else {
        ooda
    };
    let ooda = if let Some(profile) = profile {
        ooda.with_persona(profile)
    } else {
        ooda
    };

    let mut task = Task::new(&goal, &goal, Priority::High);
    task.assigned_agent = Some(AgentId::from_str(&agent_id));
    if options.single_step {
        // A task that already has subtasks skips the planner.
        task.subtasks = vec![single_step_subtask(&goal, &options.verify)];
    }

    let redact = |text: &str| redact_configured_secrets(text, &stream_secrets);
    let run_result = ooda.run_goal_detailed(&mut task).await;
    stream_printer.abort();
    let task_result = run_result.map_err(|e| {
        let message = redact(&format!("Mission did not complete: {e}"));
        RunFailure::new(RunFailureKind::classify(&message), message)
    })?;

    println!(
        "\n🏁 Mission Finished with Status: {}",
        redact(&format!("{:?}", task_result.status))
    );
    println!(
        "⏱️  Duration: {}ms | Engine: {}",
        task_result.duration_ms,
        task_result.engine_used.as_deref().unwrap_or("unknown")
    );
    let mut outcome = RunOutcome {
        engine: task_result
            .engine_used
            .clone()
            .unwrap_or_else(|| engine_label.clone()),
        model: reported_model,
        ..RunOutcome::default()
    };
    if !task_result.verifications.is_empty() {
        println!(
            "\n🔍 Verification Report ({} checks):",
            task_result.verifications.len()
        );
        for (idx, v) in task_result.verifications.iter().enumerate() {
            let manual = matches!(v.spec, VerificationSpec::Custom { .. });
            let mark = if v.passed && !manual {
                outcome.checks_passed += 1;
                "✅ PASS"
            } else if manual {
                outcome.checks_needing_review += 1;
                "📝 NEEDS REVIEW"
            } else {
                "❌ FAIL"
            };
            println!("  [#{} {}] {}", idx + 1, mark, redact(&v.details));
        }
    }

    match &task_result.status {
        TaskStatus::Completed => Ok(outcome),
        TaskStatus::WaitingApproval { reason } => Err(RunFailure::new(
            RunFailureKind::NeedsApproval,
            redact(&format!("Mission waits for approval: {reason}")),
        )),
        TaskStatus::Canceled { reason } => Err(RunFailure::new(
            RunFailureKind::Canceled,
            redact(&format!("Mission canceled: {reason}")),
        )),
        TaskStatus::Failed { error } => {
            let message = redact(&format!("Mission failed: {error}"));
            Err(RunFailure::new(RunFailureKind::classify(&message), message))
        }
        other => Err(RunFailure::new(
            RunFailureKind::Failed,
            redact(&format!("Mission did not complete: {other:?}")),
        )),
    }
}

fn resolve_engine_and_model(
    cli_engine: &str,
    cli_model: Option<&str>,
    persona_defaults: &PersonaEngineDefaults,
    config: &EnginesConfig,
) -> (String, Option<String>, bool) {
    let trimmed_engine = cli_engine.trim();
    let (engine_name, pinned) = if !trimmed_engine.is_empty() {
        (trimmed_engine.to_string(), true)
    } else if let Some(ref p_eng) = persona_defaults.engine {
        (p_eng.clone(), true)
    } else {
        (config.defaults.engine.clone(), false)
    };
    let model = cli_model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(ToString::to_string)
        .or_else(|| persona_defaults.model.clone());
    (engine_name, model, pinned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_prefers_quota_over_timeout() {
        assert_eq!(
            RunFailureKind::classify(
                "Exit code non-zero: 1 | stdout: 429 rate limit, request timed out"
            ),
            RunFailureKind::AuthOrQuota
        );
        assert_eq!(
            RunFailureKind::classify(
                "Planning failed: Planner exited with code 1 | stdout: Claude AI usage limit reached"
            ),
            RunFailureKind::AuthOrQuota
        );
        assert_eq!(
            RunFailureKind::classify(
                "Exit code non-zero: 1 | stdout: authentication failed or timed out"
            ),
            RunFailureKind::AuthOrQuota
        );
        assert_eq!(
            RunFailureKind::classify("Timeout exceeded during computation"),
            RunFailureKind::Timeout
        );
        assert_eq!(
            RunFailureKind::classify("Verification failed: file missing"),
            RunFailureKind::Failed
        );
    }

    #[test]
    fn exit_codes_are_distinct() {
        let kinds = [
            RunFailureKind::Failed,
            RunFailureKind::AuthOrQuota,
            RunFailureKind::Timeout,
            RunFailureKind::NeedsApproval,
            RunFailureKind::Canceled,
            RunFailureKind::Usage,
        ];
        let mut codes: Vec<i32> = kinds.iter().map(|k| k.exit_code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), kinds.len());
        assert!(codes.iter().all(|c| *c != 0));
        assert!(!RunFailureKind::AuthOrQuota.is_retryable());
        assert!(!RunFailureKind::Usage.is_retryable());
        assert!(RunFailureKind::Timeout.is_retryable());
    }

    #[test]
    fn persona_dir_must_exist_and_hold_a_profile() {
        let dir = std::env::temp_dir().join(format!(
            "tz-persona-check-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let missing = check_persona_dir(dir.to_str().unwrap()).unwrap_err();
        assert_eq!(missing.kind, RunFailureKind::Usage);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(check_persona_dir(dir.to_str().unwrap()).is_err());
        std::fs::write(dir.join("profile.json"), "{}").unwrap();
        assert!(check_persona_dir(dir.to_str().unwrap()).is_ok());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn single_step_carries_goal_and_checks() {
        let step = single_step_subtask(
            "write the reply",
            &[
                "file: conversation/tra-loi.md".into(),
                "contains: conversation/yeu-cau.md | YC-1".into(),
            ],
        );
        assert_eq!(step.command_or_prompt, "write the reply");
        assert_eq!(
            step.expected_verification,
            "file: conversation/tra-loi.md\ncontains: conversation/yeu-cau.md | YC-1"
        );
    }

    #[test]
    fn resolves_engine_and_model_priority_cli_over_persona_over_config() {
        let mut cfg = EnginesConfig::default();
        cfg.defaults.engine = "antigravity".into();
        let persona = PersonaEngineDefaults {
            engine: Some("codex".into()),
            model: Some("gpt-6.2-sol".into()),
        };

        // 1. Persona provides engine + model when CLI flags omitted
        let (eng, mdl, pinned) = resolve_engine_and_model("", None, &persona, &cfg);
        assert_eq!(eng, "codex");
        assert_eq!(mdl.as_deref(), Some("gpt-6.2-sol"));
        assert!(pinned);

        // 2. CLI --engine and --model override persona defaults
        let (eng, mdl, pinned) = resolve_engine_and_model("claude", Some("opus"), &persona, &cfg);
        assert_eq!(eng, "claude");
        assert_eq!(mdl.as_deref(), Some("opus"));
        assert!(pinned);

        // 3. No persona defaults falls back to config default engine
        let (eng, mdl, pinned) =
            resolve_engine_and_model("", None, &PersonaEngineDefaults::default(), &cfg);
        assert_eq!(eng, "antigravity");
        assert_eq!(mdl, None);
        assert!(!pinned);
    }
}
