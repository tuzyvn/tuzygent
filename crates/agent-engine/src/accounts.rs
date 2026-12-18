use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::dirs_home;
use crate::traits::EngineKind;

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
pub const ACCOUNTS_FILE_ENV: &str = "TUZYGENT_ACCOUNTS_FILE";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountProvider {
    Codex,
    Claude,
}

impl AccountProvider {
    pub const ALL: [Self; 2] = [Self::Codex, Self::Claude];

    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "codex" | "openai-codex" => Ok(Self::Codex),
            "claude" | "claude_code" | "claude-code" | "claudecode" => Ok(Self::Claude),
            "antigravity" | "agy" => Err(
                "Provider 'antigravity' does not support multi-account switching because agy stores a single active session in the OS keyring. Use `agy logout` and `agy login` to switch Google accounts."
                    .to_string(),
            ),
            other => Err(format!(
                "Unsupported account provider '{other}'. Supported providers: codex, claude"
            )),
        }
    }

    pub fn from_engine_kind(kind: &EngineKind) -> Option<Self> {
        match kind {
            EngineKind::Codex => Some(Self::Codex),
            EngineKind::ClaudeCode => Some(Self::Claude),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    pub fn env_var_name(&self) -> &'static str {
        match self {
            Self::Codex => "CODEX_HOME",
            Self::Claude => "CLAUDE_CONFIG_DIR",
        }
    }

    pub fn sandbox_target_dir(&self) -> &'static str {
        match self {
            Self::Codex => "/root/.codex",
            Self::Claude => "/root/.claude",
        }
    }

    pub fn api_key_env_vars(&self) -> &'static [&'static str] {
        match self {
            Self::Codex => &["OPENAI_API_KEY", "CODEX_API_KEY"],
            Self::Claude => &["ANTHROPIC_API_KEY"],
        }
    }

    pub fn default_host_dir(&self) -> Option<PathBuf> {
        match self {
            Self::Codex => std::env::var("CODEX_HOME")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| dirs_home().map(|h| h.join(".codex"))),
            Self::Claude => std::env::var("CLAUDE_CONFIG_DIR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| dirs_home().map(|h| h.join(".claude"))),
        }
    }
}

impl std::fmt::Display for AccountProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

pub fn validate_account_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Account name must not be empty".to_string());
    }
    if trimmed.len() > 64 {
        return Err("Account name must be 64 characters or fewer".to_string());
    }
    if trimmed.eq_ignore_ascii_case("default") {
        return Err("Account name 'default' is reserved".to_string());
    }
    if trimmed.starts_with('.') || trimmed.contains("..") {
        return Err("Account name must not start with '.' or contain '..'".to_string());
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(
            "Account name may contain only ASCII letters, digits, '.', '_' and '-'".to_string(),
        );
    }
    Ok(trimmed.to_string())
}

pub fn expand_tilde_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" || trimmed.starts_with("~/") {
        if let Some(home) = dirs_home() {
            if trimmed == "~" {
                return home;
            }
            return home.join(&trimmed[2..]);
        }
    }
    PathBuf::from(trimmed)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountProfile {
    pub config_dir: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAccount {
    pub provider: AccountProvider,
    pub name: String,
    pub config_dir: PathBuf,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountStatusInfo {
    pub provider: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub config_dir: String,
    pub is_active: bool,
    pub has_local_credentials: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logged_in: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProviderAccountsSnapshot {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_dir: Option<String>,
    pub accounts: Vec<AccountStatusInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AccountsRegistry {
    #[serde(default)]
    pub active: BTreeMap<String, String>,
    #[serde(default)]
    pub providers: BTreeMap<String, BTreeMap<String, AccountProfile>>,
}

impl AccountsRegistry {
    pub fn default_registry_path() -> Option<PathBuf> {
        if let Ok(path) = std::env::var(ACCOUNTS_FILE_ENV) {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                return Some(expand_tilde_path(trimmed));
            }
        }
        dirs_home().map(|h| h.join(".tuzygent").join("accounts.toml"))
    }

    pub fn managed_accounts_root() -> Option<PathBuf> {
        dirs_home().map(|h| h.join(".tuzygent").join("accounts"))
    }

    pub fn default_account_dir(provider: AccountProvider, name: &str) -> Option<PathBuf> {
        Self::managed_accounts_root().map(|root| root.join(provider.as_str()).join(name))
    }

    pub fn load_default() -> Self {
        let Some(path) = Self::default_registry_path() else {
            return Self::default();
        };
        if !path.exists() {
            return Self::default();
        }
        match Self::load_from_path(&path) {
            Ok(reg) => reg,
            Err(err) => {
                tracing::warn!("Failed to load accounts registry {:?}: {}", path, err);
                Self::default()
            }
        }
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Cannot read accounts registry {:?}: {e}", path))?;
        toml::from_str(&raw)
            .map_err(|e| format!("Invalid accounts registry {:?}: {e}", path))
    }

    pub fn save_default(&self) -> Result<PathBuf, String> {
        let path = Self::default_registry_path()
            .ok_or_else(|| "Cannot determine HOME directory for accounts.toml".to_string())?;
        self.save_to_path(&path)?;
        Ok(path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            create_private_dir(parent)?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize accounts registry: {e}"))?;
        std::fs::write(path, body)
            .map_err(|e| format!("Failed to write accounts registry {:?}: {e}", path))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn active_account_name(&self, provider: AccountProvider) -> Option<&str> {
        self.active
            .get(provider.as_str())
            .map(String::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn add_account(
        &mut self,
        provider: AccountProvider,
        name: &str,
        config_dir: Option<PathBuf>,
        label: Option<String>,
        activate: bool,
    ) -> Result<AccountProfile, String> {
        let clean_name = validate_account_name(name)?;
        let provider_key = provider.as_str().to_string();
        if self
            .providers
            .get(&provider_key)
            .is_some_and(|map| map.contains_key(&clean_name))
        {
            return Err(format!(
                "Account '{clean_name}' already exists for {provider}"
            ));
        }

        let dir = match config_dir {
            Some(path) => expand_tilde_path(&path.to_string_lossy()),
            None => Self::default_account_dir(provider, &clean_name).ok_or_else(|| {
                "Cannot determine HOME directory for isolated account folder".to_string()
            })?,
        };
        create_private_dir(&dir)?;

        let clean_label = label
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());
        let profile = AccountProfile {
            config_dir: dir.to_string_lossy().into_owned(),
            label: clean_label,
        };
        self.providers
            .entry(provider_key.clone())
            .or_default()
            .insert(clean_name.clone(), profile.clone());

        if activate {
            self.active.insert(provider_key, clean_name);
        }
        Ok(profile)
    }

    pub fn remove_account(
        &mut self,
        provider: AccountProvider,
        name: &str,
        purge: bool,
    ) -> Result<AccountProfile, String> {
        let clean_name = validate_account_name(name)?;
        let provider_key = provider.as_str();
        let existing = self
            .providers
            .get(provider_key)
            .and_then(|map| map.get(&clean_name))
            .cloned()
            .ok_or_else(|| format!("Account '{clean_name}' not found for {provider}"))?;

        if purge {
            let dir_path = expand_tilde_path(&existing.config_dir);
            if dir_path.exists() {
                let root = Self::managed_accounts_root().ok_or_else(|| {
                    format!(
                        "Refusing to purge external directory {:?}: managed accounts root unavailable",
                        dir_path
                    )
                })?;
                let canon_root = std::fs::canonicalize(&root).map_err(|_| {
                    format!(
                        "Refusing to purge external directory {:?} outside {:?}",
                        dir_path, root
                    )
                })?;
                let canon_dir = std::fs::canonicalize(&dir_path).map_err(|e| {
                    format!("Failed to inspect account directory {:?}: {e}", dir_path)
                })?;
                if !(canon_dir.starts_with(&canon_root) && canon_dir != canon_root) {
                    return Err(format!(
                        "Refusing to purge external directory {:?} outside {:?}",
                        canon_dir, canon_root
                    ));
                }
                std::fs::remove_dir_all(&canon_dir).map_err(|e| {
                    format!("Failed to purge account directory {:?}: {e}", canon_dir)
                })?;
            }
        }

        let profile = self
            .providers
            .get_mut(provider_key)
            .and_then(|map| map.remove(&clean_name))
            .ok_or_else(|| format!("Account '{clean_name}' not found for {provider}"))?;

        if self
            .active
            .get(provider_key)
            .is_some_and(|active_name| active_name == &clean_name)
        {
            self.active.remove(provider_key);
        }

        Ok(profile)
    }

    pub fn set_active(
        &mut self,
        provider: AccountProvider,
        name: Option<&str>,
    ) -> Result<(), String> {
        let provider_key = provider.as_str().to_string();
        let Some(raw) = name.map(str::trim).filter(|s| !s.is_empty()) else {
            self.active.remove(&provider_key);
            return Ok(());
        };
        if raw.eq_ignore_ascii_case("default") {
            self.active.remove(&provider_key);
            return Ok(());
        }
        let clean = validate_account_name(raw)?;
        let exists = self
            .providers
            .get(&provider_key)
            .is_some_and(|map| map.contains_key(&clean));
        if !exists {
            return Err(format!(
                "Account '{clean}' is not registered for {provider}"
            ));
        }
        self.active.insert(provider_key, clean);
        Ok(())
    }

    pub fn resolve(
        &self,
        provider: AccountProvider,
        explicit: Option<&str>,
    ) -> Result<Option<ResolvedAccount>, String> {
        let selected = match explicit.map(str::trim).filter(|s| !s.is_empty()) {
            Some(name) if name.eq_ignore_ascii_case("default") => return Ok(None),
            Some(name) => Some(validate_account_name(name)?),
            None => self.active_account_name(provider).map(ToString::to_string),
        };
        let Some(name) = selected else {
            return Ok(None);
        };
        let profile = self
            .providers
            .get(provider.as_str())
            .and_then(|map| map.get(&name))
            .ok_or_else(|| {
                format!(
                    "Account '{name}' is not registered for {provider}. Run `agent-ctl accounts add {provider} {name}` first."
                )
            })?;
        Ok(Some(ResolvedAccount {
            provider,
            name,
            config_dir: expand_tilde_path(&profile.config_dir),
            label: profile.label.clone(),
        }))
    }

    pub fn snapshot_provider(&self, provider: AccountProvider) -> ProviderAccountsSnapshot {
        let active_name = self.active_account_name(provider).map(ToString::to_string);
        let default_dir = provider
            .default_host_dir()
            .map(|p| p.to_string_lossy().into_owned());
        let accounts = self
            .providers
            .get(provider.as_str())
            .map(|map| {
                map.iter()
                    .map(|(name, profile)| {
                        let expanded = expand_tilde_path(&profile.config_dir);
                        AccountStatusInfo {
                            provider: provider.as_str().to_string(),
                            name: name.clone(),
                            label: profile.label.clone(),
                            config_dir: profile.config_dir.clone(),
                            is_active: active_name.as_deref() == Some(name.as_str()),
                            has_local_credentials: has_local_credentials(provider, &expanded),
                            logged_in: None,
                            email: None,
                            cli_status: None,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        ProviderAccountsSnapshot {
            provider: provider.as_str().to_string(),
            active: active_name,
            default_dir,
            accounts,
        }
    }

    pub async fn snapshot_provider_async(
        &self,
        provider: AccountProvider,
        probe: bool,
        binary_override: Option<&str>,
    ) -> ProviderAccountsSnapshot {
        let mut snapshot = self.snapshot_provider(provider);
        if !probe {
            return snapshot;
        }
        for acc in &mut snapshot.accounts {
            let expanded = expand_tilde_path(&acc.config_dir);
            let (logged_in, email, cli_status) =
                probe_account_cli_status(provider, &expanded, binary_override).await;
            acc.logged_in = logged_in;
            acc.email = email;
            acc.cli_status = Some(cli_status);
        }
        snapshot
    }
}

fn create_private_dir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create directory {:?}: {e}", dir))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub fn has_local_credentials(provider: AccountProvider, dir: &Path) -> bool {
    match provider {
        AccountProvider::Codex => {
            let auth = dir.join("auth.json");
            auth.is_file()
                && std::fs::metadata(&auth)
                    .map(|m| m.len() > 0)
                    .unwrap_or(false)
        }
        AccountProvider::Claude => {
            [".credentials.json", "credentials.json", ".claude.json"]
                .iter()
                .any(|name| {
                    let path = dir.join(name);
                    path.is_file()
                        && std::fs::metadata(&path)
                            .map(|m| m.len() > 0)
                            .unwrap_or(false)
                })
        }
    }
}

pub fn prepare_account_env(
    provider: AccountProvider,
    account_dir: Option<&Path>,
    base_env: &HashMap<String, String>,
    sandboxed: bool,
) -> (HashMap<String, String>, Vec<&'static str>) {
    let mut effective_env = base_env.clone();
    let mut env_removes = Vec::new();
    if let Some(dir) = account_dir {
        let env_var = provider.env_var_name();
        if sandboxed {
            effective_env.remove(env_var);
            env_removes.push(env_var);
        } else {
            effective_env
                .entry(env_var.to_string())
                .or_insert_with(|| dir.to_string_lossy().into_owned());
        }
        for key in provider.api_key_env_vars() {
            if !base_env.contains_key(*key) {
                env_removes.push(*key);
            }
        }
    }
    (effective_env, env_removes)
}

fn resolve_provider_binary(provider: AccountProvider, binary_override: Option<&str>) -> String {
    if let Some(bin) = binary_override.map(str::trim).filter(|s| !s.is_empty()) {
        return bin.to_string();
    }
    match provider {
        AccountProvider::Codex => std::env::var("CODEX_BIN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "codex".to_string()),
        AccountProvider::Claude => std::env::var("CLAUDE_BIN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "claude".to_string()),
    }
}

pub async fn probe_account_cli_status(
    provider: AccountProvider,
    dir: &Path,
    binary_override: Option<&str>,
) -> (Option<bool>, Option<String>, String) {
    let bin = resolve_provider_binary(provider, binary_override);
    let mut cmd = tokio::process::Command::new(&bin);
    cmd.env(provider.env_var_name(), dir);
    for key in provider.api_key_env_vars() {
        cmd.env_remove(key);
    }
    match provider {
        AccountProvider::Claude => {
            cmd.args(["auth", "status", "--json"]);
        }
        AccountProvider::Codex => {
            cmd.args(["login", "status"]);
        }
    }

    let output = match tokio::time::timeout(PROBE_TIMEOUT, cmd.output()).await {
        Ok(Ok(out)) => out,
        Ok(Err(err)) => return (None, None, format!("CLI unavailable: {err}")),
        Err(_) => return (None, None, "CLI status check timed out".to_string()),
    };

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

    match provider {
        AccountProvider::Claude => {
            if let Ok(json) = serde_json::from_str::<Value>(&stdout) {
                let logged_in = json.get("loggedIn").and_then(Value::as_bool);
                let email = json
                    .get("email")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let auth_method = json
                    .get("authMethod")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let sub_type = json
                    .get("subscriptionType")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let mut summary = match logged_in {
                    Some(true) => "logged in".to_string(),
                    Some(false) => "not logged in".to_string(),
                    None => format!("exit {}", output.status),
                };
                if let Some(method) = auth_method {
                    summary.push_str(&format!(" ({method})"));
                }
                if let Some(sub) = sub_type {
                    summary.push_str(&format!(" [{sub}]"));
                }
                return (logged_in, email, summary);
            }
            let combined = if !stdout.is_empty() { stdout } else { stderr };
            (
                Some(output.status.success()),
                None,
                agent_domain::redact_secrets_in_text(&combined),
            )
        }
        AccountProvider::Codex => {
            let combined = if !stdout.is_empty() { stdout } else { stderr };
            let redacted = agent_domain::redact_secrets_in_text(&combined);
            let logged_in = Some(
                output.status.success()
                    && !redacted.to_ascii_lowercase().contains("not logged in"),
            );
            (logged_in, None, redacted)
        }
    }
}

pub fn build_login_command(
    provider: AccountProvider,
    dir: &Path,
    binary_override: Option<&str>,
    device_auth: bool,
    email: Option<&str>,
    sso: bool,
) -> std::process::Command {
    let bin = resolve_provider_binary(provider, binary_override);
    let mut cmd = std::process::Command::new(bin);
    cmd.env(provider.env_var_name(), dir);
    for key in provider.api_key_env_vars() {
        cmd.env_remove(key);
    }
    match provider {
        AccountProvider::Codex => {
            cmd.arg("login");
            if device_auth {
                cmd.arg("--device-auth");
            }
        }
        AccountProvider::Claude => {
            cmd.args(["auth", "login"]);
            if sso {
                cmd.arg("--sso");
            } else {
                cmd.arg("--claudeai");
            }
            if let Some(addr) = email.map(str::trim).filter(|s| !s.is_empty()) {
                cmd.args(["--email", addr]);
            }
        }
    }
    cmd
}

pub fn build_logout_command(
    provider: AccountProvider,
    dir: &Path,
    binary_override: Option<&str>,
) -> std::process::Command {
    let bin = resolve_provider_binary(provider, binary_override);
    let mut cmd = std::process::Command::new(bin);
    cmd.env(provider.env_var_name(), dir);
    for key in provider.api_key_env_vars() {
        cmd.env_remove(key);
    }
    match provider {
        AccountProvider::Codex => {
            cmd.arg("logout");
        }
        AccountProvider::Claude => {
            cmd.args(["auth", "logout"]);
        }
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn provider_parsing_and_antigravity_rejection() {
        assert_eq!(AccountProvider::parse("codex").unwrap(), AccountProvider::Codex);
        assert_eq!(
            AccountProvider::parse("openai-codex").unwrap(),
            AccountProvider::Codex
        );
        assert_eq!(
            AccountProvider::parse("claude").unwrap(),
            AccountProvider::Claude
        );
        assert_eq!(
            AccountProvider::parse("claude_code").unwrap(),
            AccountProvider::Claude
        );
        let agy_err = AccountProvider::parse("antigravity").unwrap_err();
        assert!(agy_err.contains("OS keyring"));
        assert!(AccountProvider::parse("agy").is_err());
        assert!(AccountProvider::parse("unknown").is_err());
    }

    #[test]
    fn account_name_validation_rejects_reserved_and_unsafe_names() {
        assert_eq!(validate_account_name(" work-1 ").unwrap(), "work-1");
        assert_eq!(validate_account_name("sub.a_b").unwrap(), "sub.a_b");
        assert!(validate_account_name("").is_err());
        assert!(validate_account_name("default").is_err());
        assert!(validate_account_name("DEFAULT").is_err());
        assert!(validate_account_name(".hidden").is_err());
        assert!(validate_account_name("a..b").is_err());
        assert!(validate_account_name("a/b").is_err());
        assert!(validate_account_name(&"x".repeat(65)).is_err());
    }

    #[test]
    fn registry_crud_persistence_and_resolution_round_trip() {
        let base = temp_dir("tz_accounts_test");
        let reg_path = base.join("accounts.toml");
        let dir_work = base.join("codex-work");
        let dir_personal = base.join("codex-personal");

        let mut reg = AccountsRegistry::default();
        reg.add_account(
            AccountProvider::Codex,
            "work",
            Some(dir_work.clone()),
            Some("Work Team".into()),
            true,
        )
        .unwrap();
        assert!(reg
            .add_account(AccountProvider::Codex, "work", Some(dir_work.clone()), None, false)
            .is_err());

        reg.add_account(
            AccountProvider::Codex,
            "personal",
            Some(dir_personal.clone()),
            None,
            false,
        )
        .unwrap();
        reg.save_to_path(&reg_path).unwrap();

        let loaded = AccountsRegistry::load_from_path(&reg_path).unwrap();
        assert_eq!(loaded.active_account_name(AccountProvider::Codex), Some("work"));
        assert_eq!(
            loaded.resolve(AccountProvider::Codex, None).unwrap().unwrap().name,
            "work"
        );
        assert_eq!(
            loaded
                .resolve(AccountProvider::Codex, Some("personal"))
                .unwrap()
                .unwrap()
                .config_dir,
            dir_personal
        );
        assert!(loaded
            .resolve(AccountProvider::Codex, Some("default"))
            .unwrap()
            .is_none());

        let mut updated = loaded;
        updated.set_active(AccountProvider::Codex, Some("default")).unwrap();
        assert_eq!(updated.active_account_name(AccountProvider::Codex), None);
        assert!(updated.resolve(AccountProvider::Codex, None).unwrap().is_none());

        updated.set_active(AccountProvider::Codex, Some("personal")).unwrap();
        assert_eq!(
            updated.active_account_name(AccountProvider::Codex),
            Some("personal")
        );

        updated
            .remove_account(AccountProvider::Codex, "personal", false)
            .unwrap();
        assert_eq!(updated.active_account_name(AccountProvider::Codex), None);
        assert!(dir_personal.exists());

        // Refuses to purge directories outside ~/.tuzygent/accounts
        let purge_err = updated
            .remove_account(AccountProvider::Codex, "work", true)
            .unwrap_err();
        assert!(purge_err.contains("Refusing to purge"));
        assert!(dir_work.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn local_credentials_detection_works_for_codex_and_claude() {
        let base = temp_dir("tz_creds_detect");
        let codex_dir = base.join("codex");
        let claude_dir = base.join("claude");
        std::fs::create_dir_all(&codex_dir).unwrap();
        std::fs::create_dir_all(&claude_dir).unwrap();

        assert!(!has_local_credentials(AccountProvider::Codex, &codex_dir));
        std::fs::write(codex_dir.join("auth.json"), "{}").unwrap();
        assert!(has_local_credentials(AccountProvider::Codex, &codex_dir));

        assert!(!has_local_credentials(AccountProvider::Claude, &claude_dir));
        std::fs::write(claude_dir.join(".credentials.json"), "{}").unwrap();
        assert!(has_local_credentials(AccountProvider::Claude, &claude_dir));

        let _ = std::fs::remove_dir_all(&base);
    }
}
