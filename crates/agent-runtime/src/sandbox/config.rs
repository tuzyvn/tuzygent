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
        })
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
            eprintln!(
                "WARNING: host sandbox acknowledged. Agent commands run directly on this machine with no isolation."
            );
        }
        Ok(())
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
