use std::path::{Path, PathBuf};
use tracing::{info, warn};

use super::engines::EnginesConfig;

pub fn dirs_home() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
}

impl EnginesConfig {
    /// Load hierarchical configuration:
    /// 1. Sane built-in defaults
    /// 2. Global OS config: ~/.tuzygent/engines.toml
    /// 3. Workspace local config: <workspace>/tuzygent.toml or .tuzygent.toml
    pub fn load_hierarchical(workspace_path: Option<&Path>) -> Self {
        let mut config = Self::default();

        // 1. Check Global OS config
        if let Some(home) = dirs_home() {
            let global_path = home.join(".tuzygent").join("engines.toml");
            if global_path.exists() {
                info!("Loading global OS engine config from {:?}", global_path);
                if let Ok(content) = std::fs::read_to_string(&global_path) {
                    if config.merge_toml(&content).is_ok() {
                    } else {
                        warn!("Failed to parse global engines.toml at {:?}", global_path);
                    }
                }
            }
        }

        // 2. Check Workspace local config
        if let Some(ws) = workspace_path {
            let local_candidates = [
                ws.join("tuzygent.toml"),
                ws.join(".tuzygent.toml"),
                ws.join(".tuzygent").join("engines.toml"),
            ];

            for path in &local_candidates {
                if path.exists() {
                    info!("Loading local workspace engine config from {:?}", path);
                    if let Ok(content) = std::fs::read_to_string(path) {
                        if config.merge_toml(&content).is_ok() {
                            break;
                        } else {
                            warn!("Failed to parse local config at {:?}", path);
                        }
                    }
                }
            }
        }

        config
    }

    /// Built-in defaults, then the global OS config, then `config_path`.
    ///
    /// Workspace-local config files are **not** read, so an agent that writes a
    /// `tuzygent.toml` into its workspace cannot change the engine of later runs.
    /// Unlike workspace files, a missing or invalid `config_path` is an error.
    pub fn load_with_file(config_path: &Path) -> Result<Self, String> {
        let mut config = Self::load_hierarchical(None);
        let content = std::fs::read_to_string(config_path)
            .map_err(|error| format!("Cannot read engines config {:?}: {error}", config_path))?;
        config
            .merge_toml(&content)
            .map_err(|error| format!("Invalid engines config {:?}: {error}", config_path))?;
        info!(
            "Loaded engine config from {:?} (workspace config ignored)",
            config_path
        );
        Ok(config)
    }

    /// Overlay only explicitly present keys. Empty arrays intentionally clear policy.
    pub fn merge_toml(&mut self, content: &str) -> Result<(), String> {
        fn overlay(base: &mut toml::Value, patch: toml::Value) {
            match (base, patch) {
                (toml::Value::Table(base), toml::Value::Table(patch)) => {
                    for (key, value) in patch {
                        if let Some(current) = base.get_mut(&key) {
                            overlay(current, value);
                        } else {
                            base.insert(key, value);
                        }
                    }
                }
                (base, value) => *base = value,
            }
        }
        let patch: toml::Value = toml::from_str(content).map_err(|error| error.to_string())?;
        let mut merged = toml::Value::try_from(&*self).map_err(|error| error.to_string())?;
        overlay(&mut merged, patch);
        let parsed = merged
            .try_into()
            .map_err(|error: toml::de::Error| error.to_string())?;
        *self = parsed;
        Ok(())
    }
}

pub fn load_hierarchical(workspace_path: Option<&Path>) -> EnginesConfig {
    EnginesConfig::load_hierarchical(workspace_path)
}

pub fn merge_toml(config: &mut EnginesConfig, content: &str) -> Result<(), String> {
    config.merge_toml(content)
}

#[cfg(test)]
mod tests {
    use super::{dirs_home, load_hierarchical};
    use std::path::PathBuf;

    #[test]
    fn dirs_home_prefers_home_then_userprofile() {
        let expected = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok()
            .map(PathBuf::from);

        assert_eq!(dirs_home(), expected);
    }

    #[test]
    fn free_load_hierarchical_applies_workspace_config() {
        let workspace = std::env::temp_dir().join(format!(
            "agent-engine-load-hierarchical-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after the Unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&workspace).expect("create temporary workspace");
        std::fs::write(
            workspace.join("tuzygent.toml"),
            "[defaults]\nengine = \"workspace-engine\"\n",
        )
        .expect("write workspace config");

        let config = load_hierarchical(Some(&workspace));

        let _ = std::fs::remove_dir_all(&workspace);
        assert_eq!(config.defaults.engine, "workspace-engine");
    }

    #[test]
    fn load_with_file_reads_given_file_and_rejects_missing_or_invalid() {
        let dir = std::env::temp_dir().join(format!(
            "tz-engines-file-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("engines.toml");
        std::fs::write(
            &file,
            "[engines.claude-write]\nkind = \"claude_code\"\npermission_mode = \"acceptEdits\"\n",
        )
        .unwrap();
        let config = super::EnginesConfig::load_with_file(&file).unwrap();
        assert_eq!(
            config.engines["claude-write"].permission_mode.as_deref(),
            Some("acceptEdits")
        );
        assert!(super::EnginesConfig::load_with_file(&dir.join("missing.toml")).is_err());
        std::fs::write(&file, "not = [valid").unwrap();
        assert!(super::EnginesConfig::load_with_file(&file).is_err());
        std::fs::remove_dir_all(dir).ok();
    }
}
