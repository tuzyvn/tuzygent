use agent_engine::{config::EnginesConfig, ComputeEngine, EngineError};
use std::sync::Arc;

#[derive(Clone)]
pub struct ModelRouter {
    config: EnginesConfig,
    pinned: Option<String>,
    model_override: Option<String>,
}

impl ModelRouter {
    pub fn new(config: EnginesConfig, pinned: Option<String>) -> Self {
        Self {
            config,
            pinned,
            model_override: None,
        }
    }

    pub fn with_model_override(mut self, model: Option<String>) -> Self {
        self.model_override = model.filter(|m| !m.trim().is_empty());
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
            match agent_engine::configured_engine(&self.config, alias, effective_model) {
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
