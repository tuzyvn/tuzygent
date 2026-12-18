use agent_engine::{config::EnginesConfig, ComputeEngine, EngineError};
use agent_memory::PersonaEngineDefaults;
use std::sync::Arc;

/// Resolved engine instance, active alias/model, and optional `ModelRouter`.
pub struct EngineSelection {
    pub engine_name: String,
    pub model: Option<String>,
    pub pinned_engine: bool,
    pub engine: Arc<dyn ComputeEngine>,
    pub model_router: Option<ModelRouter>,
}

/// Resolves `(engine_name, model_override, pinned_engine)` using priority:
/// explicit request > persona defaults > workspace `[defaults]`.
pub fn resolve_engine_and_model(
    requested_engine: Option<&str>,
    requested_model: Option<&str>,
    persona_defaults: &PersonaEngineDefaults,
    config: &EnginesConfig,
) -> (String, Option<String>, bool) {
    let trimmed_engine = requested_engine.map(str::trim).filter(|s| !s.is_empty());
    let (engine_name, pinned) = if let Some(eng) = trimmed_engine {
        (eng.to_string(), true)
    } else if let Some(ref p_eng) = persona_defaults.engine {
        (p_eng.clone(), true)
    } else {
        (config.defaults.engine.clone(), false)
    };
    let model = requested_model
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(ToString::to_string)
        .or_else(|| persona_defaults.model.clone());
    (engine_name, model, pinned)
}

/// Builds the selected `ComputeEngine` (and `ModelRouter` when `model_routing.enabled`)
/// shared by `agent-core`, `agent-server`, and `agent-cli`.
pub fn resolve_engine_for_run(
    config: &EnginesConfig,
    requested_engine: Option<&str>,
    requested_model: Option<&str>,
    persona_defaults: &PersonaEngineDefaults,
) -> Result<EngineSelection, EngineError> {
    resolve_engine_for_run_with_account(
        config,
        requested_engine,
        requested_model,
        None,
        persona_defaults,
    )
}

/// Builds the selected `ComputeEngine` (and `ModelRouter` when `model_routing.enabled`)
/// with an optional subscription account override.
pub fn resolve_engine_for_run_with_account(
    config: &EnginesConfig,
    requested_engine: Option<&str>,
    requested_model: Option<&str>,
    requested_account: Option<&str>,
    persona_defaults: &PersonaEngineDefaults,
) -> Result<EngineSelection, EngineError> {
    let (engine_name, model_override, pinned_engine) =
        resolve_engine_and_model(requested_engine, requested_model, persona_defaults, config);
    let account_override = requested_account
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let model_router = if config.model_routing.enabled {
        Some(
            ModelRouter::new(
                config.clone(),
                if pinned_engine {
                    Some(engine_name.clone())
                } else {
                    None
                },
            )
            .with_model_override(model_override.clone())
            .with_account_override(account_override.clone()),
        )
    } else {
        None
    };

    let engine = if let Some(router) = &model_router {
        router.select("planner", false)?
    } else {
        agent_engine::configured_engine_with_account(
            config,
            &engine_name,
            model_override.as_deref(),
            account_override.as_deref(),
        )?
    };

    let model = model_override.or_else(|| {
        config
            .engines
            .get(&engine_name)
            .and_then(|e| e.model.clone())
    });

    Ok(EngineSelection {
        engine_name,
        model,
        pinned_engine,
        engine,
        model_router,
    })
}

#[derive(Clone)]
pub struct ModelRouter {
    config: EnginesConfig,
    pinned: Option<String>,
    model_override: Option<String>,
    account_override: Option<String>,
}

impl ModelRouter {
    pub fn new(config: EnginesConfig, pinned: Option<String>) -> Self {
        Self {
            config,
            pinned,
            model_override: None,
            account_override: None,
        }
    }

    pub fn with_model_override(mut self, model: Option<String>) -> Self {
        self.model_override = model.filter(|m| !m.trim().is_empty());
        self
    }

    pub fn with_account_override(mut self, account: Option<String>) -> Self {
        self.account_override = account.filter(|a| !a.trim().is_empty());
        self
    }

    pub fn select(
        &self,
        work_type: &str,
        needs_tools: bool,
    ) -> Result<Arc<dyn ComputeEngine>, EngineError> {
        let aliases = if let Some(pinned) = &self.pinned {
            vec![pinned.clone()]
        } else {
            self.config
                .model_routing
                .routes
                .get(work_type)
                .cloned()
                .unwrap_or_default()
        };
        let mut reasons = Vec::new();
        for alias in &aliases {
            let Some(spec) = self.config.engines.get(alias) else {
                reasons.push(format!("{alias}: alias not configured"));
                continue;
            };
            let can_use_tools = match spec.kind.as_str() {
                "codex" | "claude" | "claude_code" | "claude-code" | "antigravity" | "agy" => true,
                "generic" => self.config.model_routing.tool_engines.contains(alias),
                _ => false,
            };
            if needs_tools && !can_use_tools {
                reasons.push(format!("{alias}: no declared tool capability"));
                continue;
            }
            let effective_model = self.model_override.as_deref();
            match agent_engine::configured_engine_with_account(
                &self.config,
                alias,
                effective_model,
                self.account_override.as_deref(),
            ) {
                Ok(engine) => {
                    tracing::info!(
                        work_type,
                        alias,
                        model = effective_model
                            .or(spec.model.as_deref())
                            .unwrap_or("unknown"),
                        reason = if self.pinned.is_some() {
                            "explicit --engine"
                        } else {
                            "first eligible configured candidate"
                        },
                        "Selected model"
                    );
                    return Ok(engine);
                }
                Err(error) => reasons.push(format!("{alias}: {error}")),
            }
        }
        Err(EngineError::PolicyRejected(format!(
            "No eligible model for {work_type}: {}",
            if reasons.is_empty() {
                "no candidates configured".into()
            } else {
                reasons.join("; ")
            }
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> EnginesConfig {
        let mut config = EnginesConfig::default();
        config
            .merge_toml(
                r#"
            [model_routing.routes]
            planner = ["bad", "text"]
            implementation = ["local", "generic", "text"]
            [engines.bad]
            kind = "openai_compatible"
            base_url = "http://127.0.0.1:1/v1"
            [engines.text]
            kind = "openai_compatible"
            base_url = "http://127.0.0.1:1/v1"
            model = "model-id"
            [engines.local]
            kind = "local"
            [engines.generic]
            kind = "generic"
            binary_path = "echo"
        "#,
            )
            .unwrap();
        config
    }

    #[test]
    fn skips_invalid_candidates_and_enforces_capabilities_and_pin() {
        let config = config();
        let router = ModelRouter::new(config.clone(), None);
        assert!(router.select("planner", false).is_ok());
        let err = match router.select("implementation", true) {
            Ok(_) => panic!("text engines accepted"),
            Err(e) => e.to_string(),
        };
        assert!(err.contains("local") && err.contains("generic") && err.contains("text"));
        let pinned = ModelRouter::new(config.clone(), Some("text".into()));
        assert!(pinned.select("unconfigured", false).is_ok());
        assert!(pinned.select("implementation", true).is_err());
        let mut declared = config;
        declared.model_routing.tool_engines.push("generic".into());
        assert!(ModelRouter::new(declared, None)
            .select("implementation", true)
            .is_ok());
    }
}
