use super::driver::{SandboxDriverKind, DEFAULT_SANDBOX_IMAGE};
use agent_domain::RedactLiterals;
use agent_engine::config::{CredentialMount, SecurityConfig};
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};

static HOST_EXECUTION_WARNED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsolationMode {
    LocalDirectory,
    Worktree,
    Ephemeral,
}

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub mode: IsolationMode,
    pub driver: SandboxDriverKind,
    pub docker_image: String,
    pub ro_credentials: Vec<CredentialMount>,
    pub env_whitelist: Vec<String>,
    pub memory_limit_mb: Option<u64>,
    pub ephemeral_overlay: bool,
    /// Set only after the operator passes `--dangerously-allow-host` or
    /// `[security] allow_host_sandbox = true`.
    pub allow_host_execution: bool,
    pub redact_literals: RedactLiterals,
    /// Paths relative to the working directory that the sandboxed process may read
    /// but not change (for example `inputs`). Ignored by the host driver.
    pub readonly_paths: Vec<String>,
}

/// Type alias for SandboxConfig according to system specification.
pub type SandboxSpec = SandboxConfig;

impl Default for SandboxConfig {
    fn default() -> Self {
        let sec = SecurityConfig::default();
        Self {
            mode: IsolationMode::LocalDirectory,
            driver: if cfg!(target_os = "linux") {
                SandboxDriverKind::Bubblewrap
            } else {
                SandboxDriverKind::Docker
            },
            docker_image: DEFAULT_SANDBOX_IMAGE.to_string(),
            ro_credentials: sec.mount_credentials,
            env_whitelist: sec.allowed_env_vars,
            memory_limit_mb: Some(4096),
            ephemeral_overlay: false,
            allow_host_execution: false,
            redact_literals: RedactLiterals::default(),
            readonly_paths: Vec::new(),
        }
    }
}

impl SandboxConfig {
    pub fn from_engines_config(config: &agent_engine::EnginesConfig) -> Result<Self> {
        Ok(Self {
            mode: IsolationMode::LocalDirectory,
            driver: SandboxDriverKind::parse(&config.defaults.sandbox_driver)?,
            docker_image: config.defaults.sandbox_image.clone(),
            ro_credentials: config.security.mount_credentials.clone(),
            env_whitelist: config.security.allowed_env_vars.clone(),
            memory_limit_mb: Some(4096),
            ephemeral_overlay: false,
            allow_host_execution: config.security.allow_host_sandbox,
            redact_literals: agent_engine::configured_secret_literals(config),
            readonly_paths: Vec::new(),
        })
    }

    /// Keep only the login mounts and environment variables that belong to `engine`.
    ///
    /// `None` is for commands Tuzygent runs itself (verification checks). Antigravity's
    /// login (`~/.gemini`) and keys never reach another engine's sandbox, as its terms
    /// forbid using them in other software. See [`agent_engine::policy`].
    pub fn for_engine(&self, engine: Option<&agent_engine::EngineKind>) -> Self {
        let mut scoped = self.clone();
        scoped
            .ro_credentials
            .retain(|mount| agent_engine::policy::mount_applies_to(mount, engine));
        scoped
            .env_whitelist
            .retain(|name| agent_engine::policy::env_var_applies_to(name, engine));
        scoped
    }

    /// Scope sandbox mounts and env whitelist for `engine` and an optional subscription `account_dir`.
    pub fn for_engine_with_account(
        &self,
        engine: Option<&agent_engine::EngineKind>,
        account_dir: Option<&std::path::Path>,
    ) -> Self {
        let mut scoped = self.for_engine(engine);
        if let (Some(kind), Some(dir)) = (engine, account_dir) {
            if let Some(provider) = agent_engine::AccountProvider::from_engine_kind(kind) {
                let target = provider.sandbox_target_dir();
                let target_prefix = format!("{target}/");
                scoped.ro_credentials.retain(|mount| {
                    mount.target != target && !mount.target.starts_with(&target_prefix)
                });
                scoped.ro_credentials.push(CredentialMount {
                    source: dir.to_string_lossy().into_owned(),
                    target: target.to_string(),
                    readonly: false,
                    engines: vec![provider.as_str().to_string()],
                });
                let env_var = provider.env_var_name();
                let api_vars = provider.api_key_env_vars();
                scoped
                    .env_whitelist
                    .retain(|name| name != env_var && !api_vars.contains(&name.as_str()));
            }
        }
        scoped
    }

    /// Refuse the host driver unless the operator explicitly acknowledged it.
    ///
    /// An acknowledged host driver logs one warning per process: commands then
    /// run on this machine with no namespace, container, or filesystem isolation.
    pub fn ensure_host_execution_allowed(&self) -> Result<()> {
        if self.driver != SandboxDriverKind::Host {
            return Ok(());
        }
        if !self.allow_host_execution {
            anyhow::bail!(
                "refusing to run commands with sandbox driver 'host': it has no isolation. \
                 Pass --dangerously-allow-host, send allow_host=true, or set \
                 [security] allow_host_sandbox = true."
            );
        }
        if !HOST_EXECUTION_WARNED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "Host sandbox acknowledged: agent commands run directly on this machine with no isolation"
            );
        }
        Ok(())
    }

    /// Mount these workspace-relative paths read-only inside the sandbox.
    pub fn with_readonly_paths(mut self, paths: Vec<String>) -> Self {
        self.readonly_paths = paths;
        self
    }

    pub fn with_ephemeral_overlay(mut self, enabled: bool) -> Self {
        self.ephemeral_overlay = enabled;
        self
    }

    /// Detect best available sandbox driver:
    /// 1. Docker (if daemon is responding)
    /// 2. Bubblewrap (bwrap on Linux)
    /// 3. Host process fallback
    pub fn detect_best_driver() -> SandboxDriverKind {
        SandboxDriverKind::detect_best_driver()
    }

    /// Sandbox selected by probing the machine.
    ///
    /// A detected host driver stays unacknowledged, so command execution is refused
    /// until the operator opts in. Test builds acknowledge that fallback so suites
    /// can run shell checks on machines with no container runtime; release builds do not.
    pub fn from_detected_driver() -> Self {
        #[cfg(test)]
        {
            let mut config = Self {
                driver: SandboxDriverKind::detect_best_driver(),
                ..Self::default()
            };
            if config.driver == SandboxDriverKind::Host {
                config.allow_host_execution = true;
            }
            config
        }
        #[cfg(not(test))]
        {
            Self {
                driver: SandboxDriverKind::detect_best_driver(),
                ..Self::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_driver_requires_acknowledgement_and_config_sets_it() {
        let host = SandboxConfig {
            driver: SandboxDriverKind::Host,
            ..Default::default()
        };
        assert!(host.ensure_host_execution_allowed().is_err());

        let mut acknowledged = host;
        acknowledged.allow_host_execution = true;
        assert!(acknowledged.ensure_host_execution_allowed().is_ok());

        let mut parsed = agent_engine::EnginesConfig::default();
        parsed.defaults.sandbox_driver = "host".into();
        parsed.security.allow_host_sandbox = true;
        parsed.security.redact_secrets = vec!["configured-workspace-secret".into()];
        let sandbox = SandboxConfig::from_engines_config(&parsed).expect("sandbox");
        assert_eq!(sandbox.driver, SandboxDriverKind::Host);
        assert!(sandbox.allow_host_execution);
        assert!(sandbox.ensure_host_execution_allowed().is_ok());
        assert!(sandbox
            .redact_literals
            .values()
            .iter()
            .any(|value| value == "configured-workspace-secret"));
    }
}

#[cfg(test)]
mod engine_scope_tests {
    use super::*;
    use agent_engine::EngineKind;

    #[test]
    fn antigravity_login_and_keys_stay_in_its_own_sandbox() {
        let config = SandboxConfig::default();
        let targets = |kind: Option<&EngineKind>| -> Vec<String> {
            config
                .for_engine(kind)
                .ro_credentials
                .into_iter()
                .map(|mount| mount.target)
                .collect()
        };
        let claude = config.for_engine(Some(&EngineKind::ClaudeCode));
        assert!(!targets(Some(&EngineKind::ClaudeCode)).contains(&"/root/.gemini".to_string()));
        assert!(targets(Some(&EngineKind::ClaudeCode)).contains(&"/root/.claude".to_string()));
        assert!(!claude
            .env_whitelist
            .iter()
            .any(|v| v == "ANTIGRAVITY_API_KEY"));
        assert!(!claude.env_whitelist.iter().any(|v| v == "GEMINI_API_KEY"));
        assert!(claude
            .env_whitelist
            .iter()
            .any(|v| v == "ANTHROPIC_API_KEY"));

        assert_eq!(
            targets(Some(&EngineKind::Antigravity)),
            vec!["/root/.gemini".to_string()]
        );
        let agy = config.for_engine(Some(&EngineKind::Antigravity));
        assert!(agy.env_whitelist.iter().any(|v| v == "ANTIGRAVITY_API_KEY"));

        assert!(targets(Some(&EngineKind::Generic("probe".into()))).is_empty());
        assert!(targets(None).is_empty());
    }

    #[test]
    fn account_dir_replaces_default_mount_and_strips_api_keys_in_sandbox() {
        let mut config = SandboxConfig::default();
        config.env_whitelist.push("CODEX_HOME".into());
        config.env_whitelist.push("CLAUDE_CONFIG_DIR".into());
        let codex_dir = std::path::PathBuf::from("/tmp/codex-work");
        let claude_dir = std::path::PathBuf::from("/tmp/claude-work");

        // Unchanged when account_dir is None
        let plain_codex = config.for_engine_with_account(Some(&EngineKind::Codex), None);
        assert_eq!(plain_codex.ro_credentials.len(), 1);
        assert_eq!(plain_codex.ro_credentials[0].target, "/root/.codex/auth.json");
        assert!(plain_codex.ro_credentials[0].readonly);

        // Replaced rw mount + stripped CODEX_HOME & API keys for Codex account
        let scoped_codex =
            config.for_engine_with_account(Some(&EngineKind::Codex), Some(&codex_dir));
        assert_eq!(scoped_codex.ro_credentials.len(), 1);
        assert_eq!(scoped_codex.ro_credentials[0].source, "/tmp/codex-work");
        assert_eq!(scoped_codex.ro_credentials[0].target, "/root/.codex");
        assert!(!scoped_codex.ro_credentials[0].readonly);
        assert!(!scoped_codex
            .env_whitelist
            .iter()
            .any(|v| v == "CODEX_HOME" || v == "CODEX_API_KEY" || v == "OPENAI_API_KEY"));

        // Replaced rw mount + stripped CLAUDE_CONFIG_DIR & ANTHROPIC_API_KEY for Claude account
        let scoped_claude =
            config.for_engine_with_account(Some(&EngineKind::ClaudeCode), Some(&claude_dir));
        assert_eq!(scoped_claude.ro_credentials.len(), 1);
        assert_eq!(scoped_claude.ro_credentials[0].source, "/tmp/claude-work");
        assert_eq!(scoped_claude.ro_credentials[0].target, "/root/.claude");
        assert!(!scoped_claude.ro_credentials[0].readonly);
        assert!(!scoped_claude
            .env_whitelist
            .iter()
            .any(|v| v == "CLAUDE_CONFIG_DIR" || v == "ANTHROPIC_API_KEY"));
    }
}
