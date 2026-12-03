use agent_domain::{is_secret_key_name, RedactLiterals};

use super::engines::EnginesConfig;

const ALWAYS_READ_ENV: &[&str] = &[
    "TUZYGENT_API_TOKEN",
    "TUZYGENT_AUTH_TOKEN",
    "TUZYGENT_MASTER_KEY",
];

/// Collect configured secret values and live environment values whose names look like credentials.
pub fn configured_secret_literals(config: &EnginesConfig) -> RedactLiterals {
    secret_literals_from(config, |key| std::env::var(key).ok())
}

pub fn secret_literals_from(
    config: &EnginesConfig,
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> RedactLiterals {
    let mut literals =
        RedactLiterals::new(config.security.redact_secrets.iter().map(String::as_str));
    let mut keys: Vec<&str> = config
        .security
        .allowed_env_vars
        .iter()
        .map(String::as_str)
        .collect();
    for key in ALWAYS_READ_ENV {
        if !keys.contains(key) {
            keys.push(key);
        }
    }
    for key in keys {
        if is_secret_key_name(key) {
            if let Some(value) = lookup(key) {
                literals.push(&value);
            }
        }
    }
    for engine in config.engines.values() {
        for (key, value) in &engine.env {
            if is_secret_key_name(key) {
                literals.push(value);
            }
        }
    }
    literals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::EnginesConfig;

    #[test]
    fn literals_include_configured_values_and_secret_env_names_only() {
        let mut config = EnginesConfig::default();
        config.security.redact_secrets = vec!["configured-literal-secret".into(), "tiny".into()];
        config.security.allowed_env_vars = vec!["OPENAI_API_KEY".into(), "PATH".into()];
        config
            .engines
            .get_mut("codex")
            .expect("default codex engine")
            .env
            .insert("API_TOKEN".into(), "engine-token-value".into());

        let literals = secret_literals_from(&config, |key| match key {
            "OPENAI_API_KEY" => Some("openai-live-secret".into()),
            "PATH" => Some("/usr/bin".into()),
            "TUZYGENT_API_TOKEN" => Some("daemon-token-value".into()),
            _ => None,
        });
        let values = literals.values();
        assert!(values
            .iter()
            .any(|value| value == "configured-literal-secret"));
        assert!(values.iter().any(|value| value == "openai-live-secret"));
        assert!(values.iter().any(|value| value == "daemon-token-value"));
        assert!(values.iter().any(|value| value == "engine-token-value"));
        assert!(!values
            .iter()
            .any(|value| value == "tiny" || value == "/usr/bin"));
    }
}
