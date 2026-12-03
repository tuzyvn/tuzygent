use anyhow::Result;
use std::process::{Command, Stdio};
use tracing::{info, warn};

/// Image `SandboxConfig::default` runs when the detected driver is Docker.
/// Detection only selects Docker when this image is already local. A daemon
/// with no image (typical GitHub-hosted runner) must not be chosen: `docker run`
/// then fails while pulling, and command checks fall through to bubblewrap or host.
pub const DEFAULT_SANDBOX_IMAGE: &str = "tuzygent-engine:latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxDriverKind {
    Docker,
    Bubblewrap,
    Host,
}

impl SandboxDriverKind {
    pub fn parse(value: &str) -> Result<Self> {
        match value.to_lowercase().as_str() {
            "docker" => Ok(Self::Docker),
            "bubblewrap" | "bwrap" => Ok(Self::Bubblewrap),
            "host" => Ok(Self::Host),
            _ => anyhow::bail!("Unknown sandbox driver: {value}"),
        }
    }

    /// Detect best available sandbox driver:
    /// 1. Docker, only when the daemon responds and `DEFAULT_SANDBOX_IMAGE` is local
    /// 2. Bubblewrap (bwrap on Linux)
    /// 3. Host process fallback
    pub fn detect_best_driver() -> Self {
        let selected = select_available_driver(docker_default_image_is_local(), bwrap_can_run());
        match selected {
            Self::Docker => {
                info!("🐳 Docker daemon detected with local image {DEFAULT_SANDBOX_IMAGE}.")
            }
            Self::Bubblewrap => {
                info!("🛡️ Bubblewrap (bwrap) detected for rootless Linux sandboxing.")
            }
            Self::Host => {
                warn!("⚠️ No usable container or namespace sandbox; falling back to Host driver.")
            }
        }
        selected
    }
}

fn select_available_driver(docker_image_ready: bool, bwrap_ready: bool) -> SandboxDriverKind {
    if docker_image_ready {
        SandboxDriverKind::Docker
    } else if bwrap_ready {
        SandboxDriverKind::Bubblewrap
    } else {
        SandboxDriverKind::Host
    }
}

fn docker_default_image_is_local() -> bool {
    let daemon_ok = Command::new("docker")
        .arg("info")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    if !daemon_ok {
        return false;
    }
    Command::new("docker")
        .args(["image", "inspect", DEFAULT_SANDBOX_IMAGE])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn bwrap_can_run() -> bool {
    Command::new("bwrap")
        .args(["--ro-bind", "/", "/", "true"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

impl std::fmt::Display for SandboxDriverKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SandboxDriverKind::Docker => write!(f, "docker"),
            SandboxDriverKind::Bubblewrap => write!(f, "bubblewrap"),
            SandboxDriverKind::Host => write!(f, "host"),
        }
    }
}

#[cfg(test)]
mod selection_tests {
    use super::{select_available_driver, SandboxDriverKind};

    #[test]
    fn docker_without_a_local_image_is_not_selected() {
        assert_eq!(
            select_available_driver(false, false),
            SandboxDriverKind::Host
        );
        assert_eq!(
            select_available_driver(false, true),
            SandboxDriverKind::Bubblewrap
        );
        assert_eq!(
            select_available_driver(true, true),
            SandboxDriverKind::Docker
        );
    }
}
