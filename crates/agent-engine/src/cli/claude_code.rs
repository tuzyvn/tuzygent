use crate::traits::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Instant;
use tracing::{debug, info};

pub struct ClaudeCodeEngine {
    pub binary_path: String,
    pub model: Option<String>,
    pub env_vars: HashMap<String, String>,
    /// Passed as `--permission-mode`. `None` keeps Claude Code's default, which
    /// refuses file edits in `-p` mode.
    pub permission_mode: Option<String>,
    pub account_name: Option<String>,
    pub account_dir: Option<std::path::PathBuf>,
}

fn resolve_claude_binary(binary_path: Option<String>) -> String {
    if let Some(p) = binary_path {
        if !p.trim().is_empty() {
            return p;
        }
    }
    if let Ok(env_bin) = std::env::var("CLAUDE_BIN") {
        if !env_bin.trim().is_empty() {
            return env_bin;
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    if !home.is_empty() {
        let candidates = [
            std::path::Path::new(&home)
                .join(".local")
                .join("bin")
                .join("claude"),
            std::path::Path::new(&home)
                .join(".npm-global")
                .join("bin")
                .join("claude"),
        ];
        for candidate in &candidates {
            if candidate.exists() {
                return candidate.to_string_lossy().to_string();
            }
        }
    }
    "claude".to_string()
}

impl ClaudeCodeEngine {
    pub fn new(binary_path: Option<String>, model: Option<String>) -> Self {
        Self {
            binary_path: resolve_claude_binary(binary_path),
            model,
            env_vars: HashMap::new(),
            permission_mode: None,
            account_name: None,
            account_dir: None,
        }
    }

    pub fn with_permission_mode(mut self, mode: Option<String>) -> Self {
        self.permission_mode = mode.filter(|m| !m.trim().is_empty());
        self
    }

    pub fn with_env(mut self, env: HashMap<String, String>) -> Self {
        self.env_vars = env;
        self
    }

    pub fn with_account(mut self, name: String, dir: std::path::PathBuf) -> Self {
        self.account_name = Some(name);
        self.account_dir = Some(dir);
        self
    }
}

/// Claude Code reports refused tool calls in `permission_denials` while still
/// exiting 0. Surface them so callers do not mistake a refused write for success.
fn permission_denial_note(json: &Value) -> Option<String> {
    let denials = json.get("permission_denials")?.as_array()?;
    if denials.is_empty() {
        return None;
    }
    let tools: Vec<&str> = denials
        .iter()
        .map(|d| {
            d.get("tool_name")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
        })
        .collect();
    Some(format!(
        "\n\n[claude_code] permission denied for {} tool call(s): {}. Set permission_mode in engines.toml to allow them.",
        tools.len(),
        tools.join(", ")
    ))
}

#[async_trait]
impl ComputeEngine for ClaudeCodeEngine {
    async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let start = Instant::now();

        let prompt = if !input.system_context.is_empty() {
            format!("{}\n\n{}", input.system_context, input.prompt_or_command)
        } else {
            input.prompt_or_command.clone()
        };

        info!("Spawning Claude Code CLI at {}", self.binary_path);

        let mut args = vec!["-p".into(), prompt, "--output-format".into(), "json".into()];
        if let Some(model) = &self.model {
            args.extend(["--model".into(), model.clone()]);
        }
        if let Some(mode) = &self.permission_mode {
            args.extend(["--permission-mode".into(), mode.clone()]);
        }
        let (effective_env, env_removes) = crate::accounts::prepare_account_env(
            crate::accounts::AccountProvider::Claude,
            self.account_dir.as_deref(),
            &self.env_vars,
            input.command_sandbox.is_some(),
        );
        let output = crate::process::run_command_with_env_removes(
            input,
            &self.binary_path,
            &args,
            &effective_env,
            &env_removes,
            None,
        )
        .await?;

        let duration = start.elapsed().as_millis();
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        // Extract clean text from JSON output if available
        let mut final_text = if let Ok(json) = serde_json::from_str::<Value>(&stdout) {
            let mut text = if let Some(result_text) = json.get("result").and_then(|r| r.as_str()) {
                result_text.to_string()
            } else if let Some(content) = json.get("content").and_then(|c| c.as_str()) {
                content.to_string()
            } else {
                stdout.clone()
            };
            if let Some(note) = permission_denial_note(&json) {
                text.push_str(&note);
            }
            text
        } else {
            stdout
        };

        if !output.status.success() && final_text.trim().is_empty() && !stderr.is_empty() {
            final_text = stderr;
        }

        debug!("Claude Code finished in {}ms", duration);

        Ok(EngineOutput {
            stdout_content: final_text,
            exit_code: output.status.code().unwrap_or(-1),
            execution_duration_ms: duration,
            engine_used: EngineKind::ClaudeCode,
            session_id: None,
        })
    }

    fn engine_kind(&self) -> EngineKind {
        EngineKind::ClaudeCode
    }

    fn account_credential_dir(&self) -> Option<std::path::PathBuf> {
        self.account_dir.clone()
    }

    fn account_name(&self) -> Option<&str> {
        self.account_name.as_deref()
    }
}

#[cfg(test)]
mod permission_tests {
    use super::*;

    #[test]
    fn permission_denials_are_reported() {
        let json: Value = serde_json::json!({
            "result": "ok",
            "permission_denials": [{"tool_name": "Write"}, {"tool_name": "Bash"}]
        });
        let note = permission_denial_note(&json).expect("denials must produce a note");
        assert!(note.contains("2 tool call(s): Write, Bash"));
        assert!(permission_denial_note(&serde_json::json!({"permission_denials": []})).is_none());
        assert!(permission_denial_note(&serde_json::json!({"result": "ok"})).is_none());
    }

    #[test]
    fn empty_permission_mode_is_ignored() {
        let engine = ClaudeCodeEngine::new(Some("/bin/true".into()), None)
            .with_permission_mode(Some("  ".into()));
        assert!(engine.permission_mode.is_none());
        let engine = ClaudeCodeEngine::new(Some("/bin/true".into()), None)
            .with_permission_mode(Some("acceptEdits".into()));
        assert_eq!(engine.permission_mode.as_deref(), Some("acceptEdits"));
    }
}
