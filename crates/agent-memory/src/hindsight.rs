use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8888";
const DEFAULT_PROFILE: &str = "tuzygent";
const DEFAULT_SHARED_BANK_ID: &str = "tuzygent-shared";
const DEFAULT_TIMEOUT_MS: u64 = 5000;
const MAX_RECALLED_CHARS: usize = 8000;

/// Isolation tier for Hindsight memory banks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MemoryScope {
    /// Organization/global guidelines shared across projects and personas (read-only during OODA).
    Shared,
    /// Project-specific knowledge shared among personas working on the same project.
    Project,
    /// Persona-private experiences scoped strictly to one `(project, persona)` pair.
    Persona,
}

/// Resolved Hindsight bank identifiers for each isolation tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HindsightBanks {
    pub shared: Option<String>,
    pub project: String,
    pub persona: String,
}

impl HindsightBanks {
    /// Derives isolated `Shared`, `Project`, and `Persona` bank IDs from workspace & persona.
    pub fn for_workspace_and_persona(workspace: &Path, persona_id: &str) -> Self {
        let project = match non_empty_env("HINDSIGHT_BANK_ID") {
            Some(explicit) => sanitize_identifier(&explicit, "tuzygent-default"),
            None => format!("proj-{}", resolve_project_key(workspace)),
        };
        Self::from_project_bank(project, persona_id)
    }

    /// Derives isolated `Shared`, `Project`, and `Persona` bank IDs from an explicit `project_id`
    /// without reading process-wide `HINDSIGHT_PROJECT_ID` (safe for multi-project concurrent servers).
    pub fn for_project_and_persona(project_id: &str, persona_id: &str) -> Self {
        let project = format!(
            "proj-{}",
            sanitize_identifier(project_id, "tuzygent-default")
        );
        Self::from_project_bank(project, persona_id)
    }

    fn from_project_bank(project: String, persona_id: &str) -> Self {
        let persona_slug = sanitize_identifier(persona_id, "anonymous");
        let persona = format!("{project}--persona-{persona_slug}");
        let shared = match non_empty_env("HINDSIGHT_SHARED_BANK_ID") {
            Some(val) if matches!(val.to_ascii_lowercase().as_str(), "0" | "none" | "off") => None,
            Some(val) => Some(sanitize_identifier(&val, DEFAULT_SHARED_BANK_ID)),
            None => Some(DEFAULT_SHARED_BANK_ID.to_string()),
        };
        Self {
            shared,
            project,
            persona,
        }
    }

    /// Returns the bank identifier for `scope`, or `None` if that tier is disabled.
    pub fn bank_for(&self, scope: MemoryScope) -> Option<&str> {
        match scope {
            MemoryScope::Shared => self.shared.as_deref(),
            MemoryScope::Project => Some(&self.project),
            MemoryScope::Persona => Some(&self.persona),
        }
    }
}

/// Configuration for connecting to a local or remote Hindsight memory instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HindsightConfig {
    pub base_url: String,
    pub api_token: Option<String>,
    pub bank_id: String,
    pub banks: HindsightBanks,
    pub profile: String,
    pub llm_provider: Option<String>,
    pub embed_bin: String,
    pub allow_embed_cli: bool,
    pub timeout_ms: u64,
}

impl HindsightConfig {
    /// Creates an HTTP-only configuration targeting a single bank (never spawns `hindsight-embed`).
    pub fn http_only(base_url: impl Into<String>, bank_id: impl Into<String>) -> Self {
        let bank = bank_id.into();
        let banks = HindsightBanks {
            shared: None,
            project: bank.clone(),
            persona: format!("{bank}--persona-default"),
        };
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_token: None,
            bank_id: bank,
            banks,
            profile: DEFAULT_PROFILE.to_string(),
            llm_provider: None,
            embed_bin: "hindsight-embed".to_string(),
            allow_embed_cli: false,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    /// Replaces the resolved 3-tier banks and synchronizes `bank_id` with `banks.project`.
    pub fn with_banks(mut self, banks: HindsightBanks) -> Self {
        self.bank_id = banks.project.clone();
        self.banks = banks;
        self
    }

    /// Scopes banks directly to `project_id` and `persona_id` without mutating process env vars.
    pub fn with_project_id(self, project_id: &str, persona_id: &str) -> Self {
        let banks = HindsightBanks::for_project_and_persona(project_id, persona_id);
        self.with_banks(banks)
    }

    /// Resolves configuration from environment variables, workspace path, and optional persona.
    ///
    /// Returns `None` unless `TUZYGENT_HINDSIGHT` is truthy or `HINDSIGHT_API_URL` is set
    /// (and `TUZYGENT_HINDSIGHT` is not explicitly disabled).
    pub fn from_env_for_workspace(workspace: &Path, engine_provider: Option<&str>) -> Option<Self> {
        let persona = non_empty_env("HINDSIGHT_PERSONA_ID");
        Self::from_env_for_context(workspace, persona.as_deref(), engine_provider)
    }

    /// Resolves configuration with explicit `persona_id` isolation in addition to project scope.
    pub fn from_env_for_context(
        workspace: &Path,
        persona_id: Option<&str>,
        engine_provider: Option<&str>,
    ) -> Option<Self> {
        Self::from_env_for_context_with_auto(workspace, persona_id, engine_provider, true)
    }

    /// Resolves configuration, optionally disabling auto-detection of `~/.hindsight/profiles/<profile>.env`
    /// (used by OODA when running under `EngineKind::Mock` so tests stay isolated).
    pub fn from_env_for_context_with_auto(
        workspace: &Path,
        persona_id: Option<&str>,
        engine_provider: Option<&str>,
        allow_auto_profile: bool,
    ) -> Option<Self> {
        Self::from_env_for_run(
            workspace,
            None,
            persona_id,
            engine_provider,
            allow_auto_profile,
        )
    }

    /// Resolves configuration with explicit per-run `project_id` and `persona_id` overrides
    /// without reading or mutating global `HINDSIGHT_PROJECT_ID` when `project_id` is supplied.
    pub fn from_env_for_run(
        workspace: &Path,
        project_id: Option<&str>,
        persona_id: Option<&str>,
        engine_provider: Option<&str>,
        allow_auto_profile: bool,
    ) -> Option<Self> {
        let toggle = std::env::var("TUZYGENT_HINDSIGHT")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase());
        if matches!(toggle.as_deref(), Some("0" | "false" | "off" | "no")) {
            return None;
        }

        let profile =
            non_empty_env("HINDSIGHT_EMBED_PROFILE").unwrap_or_else(|| DEFAULT_PROFILE.to_string());
        let profile_path = profile_env_path(&profile);
        let profile_configured =
            allow_auto_profile && profile_path.as_deref().is_some_and(Path::is_file);

        let explicit_url = non_empty_env("HINDSIGHT_API_URL");
        let enabled_by_toggle = matches!(toggle.as_deref(), Some("1" | "true" | "on" | "yes"));
        if !enabled_by_toggle && explicit_url.is_none() && !profile_configured {
            return None;
        }

        let allow_embed_cli = match non_empty_env("HINDSIGHT_EMBED_ENABLED") {
            Some(v) => !matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            ),
            None => (enabled_by_toggle || profile_configured) && explicit_url.is_none(),
        };

        let base_url = explicit_url
            .or_else(|| {
                profile_path
                    .as_deref()
                    .and_then(read_profile_port)
                    .map(|port| format!("http://127.0.0.1:{port}"))
            })
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
            .trim_end_matches('/')
            .to_string();

        let resolved_persona = persona_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .or_else(|| non_empty_env("HINDSIGHT_PERSONA_ID"))
            .unwrap_or_else(|| "anonymous".to_string());

        let banks = match project_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(pid) => HindsightBanks::for_project_and_persona(pid, &resolved_persona),
            None => HindsightBanks::for_workspace_and_persona(workspace, &resolved_persona),
        };
        let bank_id = banks.project.clone();

        let llm_provider = non_empty_env("HINDSIGHT_API_LLM_PROVIDER")
            .or_else(|| engine_provider.map(ToString::to_string));

        let timeout_ms = non_empty_env("HINDSIGHT_TIMEOUT_MS")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .unwrap_or(DEFAULT_TIMEOUT_MS);

        Some(Self {
            base_url,
            api_token: non_empty_env("HINDSIGHT_API_TOKEN"),
            bank_id,
            banks,
            profile,
            llm_provider,
            embed_bin: non_empty_env("HINDSIGHT_EMBED_BIN")
                .unwrap_or_else(|| "hindsight-embed".to_string()),
            allow_embed_cli,
            timeout_ms,
        })
    }
}

/// Maps a Tuzygent engine identifier (e.g. `EngineKind::to_string()`) to the
/// matching `HINDSIGHT_API_LLM_PROVIDER` value.
pub fn provider_for_engine_name(engine_name: &str) -> Option<&'static str> {
    let normalized = engine_name.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "antigravity" | "agy" => Some("antigravity"),
        "claude" | "claude_code" | "claudecode" | "claude-code" => Some("claude-code"),
        "codex" | "openai-codex" => Some("openai-codex"),
        s if s.contains("ollama") => Some("ollama"),
        _ => None,
    }
}

/// A single memory entry returned by Hindsight `recall`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HindsightRecallItem {
    pub text: String,
    pub fact_type: Option<String>,
    pub score: Option<f64>,
}

/// Recalled items partitioned by isolation tier.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TieredRecallResult {
    pub persona: Vec<HindsightRecallItem>,
    pub project: Vec<HindsightRecallItem>,
    pub shared: Vec<HindsightRecallItem>,
    pub warnings: Vec<String>,
}

impl TieredRecallResult {
    pub fn is_empty(&self) -> bool {
        self.persona.is_empty() && self.project.is_empty() && self.shared.is_empty()
    }
}

/// Async client supporting Hindsight HTTP REST API with optional `hindsight-embed` CLI fallback.
#[derive(Debug, Clone)]
pub struct HindsightClient {
    config: HindsightConfig,
    http: Client,
}

impl HindsightClient {
    /// Builds a new `HindsightClient` from `config`.
    pub fn new(config: HindsightConfig) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_millis(config.timeout_ms))
            .build()
            .context("failed to build reqwest client for Hindsight")?;
        Ok(Self { config, http })
    }

    pub fn config(&self) -> &HindsightConfig {
        &self.config
    }

    /// Stores raw text or an execution episode into the default bank (`retain`).
    pub async fn retain(&self, content: &str) -> Result<()> {
        self.retain_in_bank(&self.config.bank_id, content).await
    }

    /// Stores raw text into the bank associated with `scope`.
    pub async fn retain_scoped(&self, scope: MemoryScope, content: &str) -> Result<()> {
        let bank_id = self
            .config
            .banks
            .bank_for(scope)
            .ok_or_else(|| anyhow!("Hindsight bank for scope {scope:?} is disabled"))?;
        self.retain_in_bank(bank_id, content).await
    }

    /// Retrieves relevant memories from the default bank (`recall`).
    pub async fn recall(&self, query: &str) -> Result<Vec<HindsightRecallItem>> {
        self.recall_in_bank(&self.config.bank_id, query).await
    }

    /// Retrieves relevant memories from the bank associated with `scope`.
    pub async fn recall_scoped(
        &self,
        scope: MemoryScope,
        query: &str,
    ) -> Result<Vec<HindsightRecallItem>> {
        let Some(bank_id) = self.config.banks.bank_for(scope) else {
            return Ok(Vec::new());
        };
        self.recall_in_bank(bank_id, query).await
    }

    /// Queries Persona, Project, and Shared banks concurrently with per-tier error isolation.
    pub async fn recall_tiered(&self, query: &str) -> TieredRecallResult {
        if query.trim().is_empty() {
            return TieredRecallResult::default();
        }
        let (persona_res, project_res, shared_res) = tokio::join!(
            self.recall_scoped(MemoryScope::Persona, query),
            self.recall_scoped(MemoryScope::Project, query),
            self.recall_scoped(MemoryScope::Shared, query),
        );

        let mut out = TieredRecallResult::default();
        collect_tier_result("persona", persona_res, &mut out.persona, &mut out.warnings);
        collect_tier_result("project", project_res, &mut out.project, &mut out.warnings);
        collect_tier_result("shared", shared_res, &mut out.shared, &mut out.warnings);
        out
    }

    /// Synthesizes a higher-level answer over stored memories in the default bank (`reflect`).
    pub async fn reflect(&self, query: &str) -> Result<String> {
        self.reflect_in_bank(&self.config.bank_id, query).await
    }

    /// Synthesizes a higher-level answer over stored memories for `scope`.
    pub async fn reflect_scoped(&self, scope: MemoryScope, query: &str) -> Result<String> {
        let bank_id = self
            .config
            .banks
            .bank_for(scope)
            .ok_or_else(|| anyhow!("Hindsight bank for scope {scope:?} is disabled"))?;
        self.reflect_in_bank(bank_id, query).await
    }

    /// Formats recalled items into a bounded reference block suitable for OODA prompt injection.
    pub fn format_recall_context(items: &[HindsightRecallItem]) -> String {
        let mut out = String::new();
        append_formatted_items(&mut out, None, items, MAX_RECALLED_CHARS);
        out
    }

    /// Formats a 3-tier recall result into bounded, clearly labeled sections.
    pub fn format_tiered_recall_context(result: &TieredRecallResult) -> String {
        let mut out = String::new();
        append_formatted_items(
            &mut out,
            Some("Persona Memory (private)"),
            &result.persona,
            MAX_RECALLED_CHARS,
        );
        append_formatted_items(
            &mut out,
            Some("Project Memory (project-shared)"),
            &result.project,
            MAX_RECALLED_CHARS,
        );
        append_formatted_items(
            &mut out,
            Some("Shared Memory (global)"),
            &result.shared,
            MAX_RECALLED_CHARS,
        );
        out
    }

    async fn retain_in_bank(&self, bank_id: &str, content: &str) -> Result<()> {
        if content.trim().is_empty() {
            return Ok(());
        }
        let path = format!("/v1/default/banks/{bank_id}/memories");
        let body = json!({ "content": content });
        match self.post_json(&path, &body).await {
            Ok(_) => Ok(()),
            Err(http_err) if self.config.allow_embed_cli => {
                self.run_embed_cli(&["memory", "retain", bank_id, content])
                    .await
                    .map(|_| ())
                    .with_context(|| {
                        format!(
                            "Hindsight retain failed over HTTP ({http_err}) and hindsight-embed fallback"
                        )
                    })
            }
            Err(err) => Err(err),
        }
    }

    async fn recall_in_bank(&self, bank_id: &str, query: &str) -> Result<Vec<HindsightRecallItem>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let path = format!("/v1/default/banks/{bank_id}/memories/recall");
        let body = json!({ "query": query });
        let payload = match self.post_json(&path, &body).await {
            Ok(val) => val,
            Err(http_err) if self.config.allow_embed_cli => {
                let raw = self
                    .run_embed_cli(&["-o", "json", "memory", "recall", bank_id, query])
                    .await
                    .with_context(|| {
                        format!(
                            "Hindsight recall failed over HTTP ({http_err}) and hindsight-embed fallback"
                        )
                    })?;
                serde_json::from_str::<Value>(&raw)
                    .context("invalid JSON output from hindsight-embed recall")?
            }
            Err(err) => return Err(err),
        };
        Ok(parse_recall_items(&payload))
    }

    async fn reflect_in_bank(&self, bank_id: &str, query: &str) -> Result<String> {
        if query.trim().is_empty() {
            return Ok(String::new());
        }
        let path = format!("/v1/default/banks/{bank_id}/reflect");
        let body = json!({ "query": query });
        let payload = match self.post_json(&path, &body).await {
            Ok(val) => val,
            Err(http_err) if self.config.allow_embed_cli => {
                let raw = self
                    .run_embed_cli(&["-o", "json", "memory", "reflect", bank_id, query])
                    .await
                    .with_context(|| {
                        format!(
                            "Hindsight reflect failed over HTTP ({http_err}) and hindsight-embed fallback"
                        )
                    })?;
                match serde_json::from_str::<Value>(&raw) {
                    Ok(val) => val,
                    Err(_) => return Ok(raw.trim().to_string()),
                }
            }
            Err(err) => return Err(err),
        };
        Ok(extract_reflect_text(&payload))
    }

    async fn post_json(&self, path: &str, body: &Value) -> Result<Value> {
        let url = format!("{}{}", self.config.base_url, path);
        let mut req = self.http.post(&url).json(body);
        if let Some(token) = &self.config.api_token {
            req = req.bearer_auth(token);
        }

        let resp = req
            .send()
            .await
            .with_context(|| format!("HTTP request to {url} failed"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!("Hindsight HTTP {status} from {url}: {text}"));
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text)
            .with_context(|| format!("invalid JSON from Hindsight {url}: {text}"))
    }

    async fn run_embed_cli(&self, args: &[&str]) -> Result<String> {
        let mut cmd = tokio::process::Command::new(&self.config.embed_bin);
        cmd.arg("--profile").arg(&self.config.profile).args(args);
        if let Some(provider) = &self.config.llm_provider {
            cmd.env("HINDSIGHT_API_LLM_PROVIDER", provider);
        }
        let timeout = Duration::from_millis(self.config.timeout_ms.max(15_000));
        let output = tokio::time::timeout(timeout, cmd.output())
            .await
            .map_err(|_| anyhow!("hindsight-embed command timed out"))?
            .with_context(|| format!("failed to spawn {}", self.config.embed_bin))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!(
                "{} exited with {}: {}",
                self.config.embed_bin,
                output.status,
                stderr.trim()
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }
}

fn collect_tier_result(
    tier_name: &str,
    res: Result<Vec<HindsightRecallItem>>,
    target: &mut Vec<HindsightRecallItem>,
    warnings: &mut Vec<String>,
) {
    match res {
        Ok(items) => target.extend(items),
        Err(err) => warnings.push(format!("{tier_name} recall failed: {err}")),
    }
}

fn append_formatted_items(
    out: &mut String,
    heading: Option<&str>,
    items: &[HindsightRecallItem],
    budget_chars: usize,
) {
    if items.is_empty() {
        return;
    }
    if let Some(title) = heading {
        let header = format!("\n### {title}\n");
        let remaining = budget_chars.saturating_sub(out.chars().count());
        if remaining == 0 {
            return;
        }
        out.extend(header.chars().take(remaining));
    }
    for (idx, item) in items.iter().enumerate() {
        let kind = item.fact_type.as_deref().unwrap_or("memory");
        let score_suffix = item
            .score
            .map(|s| format!(" | score {s:.3}"))
            .unwrap_or_default();
        let entry = format!(
            "\n[Hindsight #{} | {}{}]\n{}\n",
            idx + 1,
            kind,
            score_suffix,
            item.text.trim()
        );
        let remaining = budget_chars.saturating_sub(out.chars().count());
        if remaining == 0 {
            break;
        }
        out.extend(entry.chars().take(remaining));
    }
}

fn non_empty_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn profile_env_path(profile: &str) -> Option<PathBuf> {
    let base = non_empty_env("HINDSIGHT_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            non_empty_env("HOME")
                .or_else(|| non_empty_env("USERPROFILE"))
                .map(|h| PathBuf::from(h).join(".hindsight"))
        })?;
    Some(base.join("profiles").join(format!("{profile}.env")))
}

fn read_profile_port(path: &Path) -> Option<u16> {
    let content = std::fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(val) = trimmed.strip_prefix("HINDSIGHT_API_PORT=") {
            if let Ok(port) = val.trim().trim_matches('"').parse::<u16>() {
                if port > 0 {
                    return Some(port);
                }
            }
        }
    }
    None
}

fn resolve_project_key(workspace: &Path) -> String {
    if let Some(explicit) = non_empty_env("HINDSIGHT_PROJECT_ID") {
        return sanitize_identifier(&explicit, "tuzygent-default");
    }
    let canonical = std::fs::canonicalize(workspace).unwrap_or_else(|_| workspace.to_path_buf());
    let slug = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| sanitize_identifier(s, "project"))
        .unwrap_or_else(|| "project".to_string());
    let digest = Sha256::digest(canonical.to_string_lossy().as_bytes());
    let hash8: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
    format!("{slug}-{hash8}")
}

fn sanitize_identifier(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_recall_items(value: &Value) -> Vec<HindsightRecallItem> {
    let array = value
        .as_array()
        .or_else(|| value.get("results").and_then(Value::as_array))
        .or_else(|| value.get("memories").and_then(Value::as_array))
        .or_else(|| value.get("items").and_then(Value::as_array));

    let Some(items) = array else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|entry| {
            let text = entry
                .get("text")
                .or_else(|| entry.get("content"))
                .or_else(|| entry.get("memory"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let fact_type = entry
                .get("type")
                .or_else(|| entry.get("fact_type"))
                .or_else(|| entry.get("kind"))
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let score = entry.get("score").and_then(Value::as_f64);
            Some(HindsightRecallItem {
                text,
                fact_type,
                score,
            })
        })
        .collect()
}

fn extract_reflect_text(value: &Value) -> String {
    for key in ["text", "answer", "response", "content"] {
        if let Some(s) = value.get(key).and_then(Value::as_str) {
            return s.trim().to_string();
        }
    }
    if let Some(s) = value.as_str() {
        return s.trim().to_string();
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_server(
        responses: Vec<(String, String)>,
    ) -> (String, tokio::task::JoinHandle<Vec<(String, String)>>) {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock listener");
        let addr = listener.local_addr().expect("listener addr");
        let url = format!("http://{addr}");

        let handle = tokio::spawn(async move {
            let mut captured = Vec::new();
            for (status_line, body_json) in responses {
                let (mut socket, _) = listener.accept().await.expect("accept client");
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.expect("read request");
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = raw.lines().next().unwrap_or_default().to_string();
                let req_body = raw.split("\r\n\r\n").nth(1).unwrap_or_default().to_string();
                captured.push((first_line, req_body));

                let reply = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body_json.len(),
                    body_json
                );
                socket
                    .write_all(reply.as_bytes())
                    .await
                    .expect("write response");
            }
            captured
        });
        (url, handle)
    }

    #[test]
    fn maps_tuzygent_engines_to_hindsight_providers() {
        assert_eq!(provider_for_engine_name("antigravity"), Some("antigravity"));
        assert_eq!(provider_for_engine_name("agy"), Some("antigravity"));
        assert_eq!(provider_for_engine_name("claude"), Some("claude-code"));
        assert_eq!(provider_for_engine_name("claude_code"), Some("claude-code"));
        assert_eq!(provider_for_engine_name("codex"), Some("openai-codex"));
        assert_eq!(
            provider_for_engine_name("generic:stackpilot_ollama"),
            Some("ollama")
        );
        assert_eq!(provider_for_engine_name("mock"), None);
    }

    #[test]
    fn banks_isolate_same_folder_names_and_personas() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("hs-scope-{nonce}"));
        let proj_a = root.join("client-a/app");
        let proj_b = root.join("client-b/app");
        std::fs::create_dir_all(&proj_a).expect("mkdir a");
        std::fs::create_dir_all(&proj_b).expect("mkdir b");

        let dev_a = HindsightBanks::for_workspace_and_persona(&proj_a, "developer");
        let rev_a = HindsightBanks::for_workspace_and_persona(&proj_a, "reviewer");
        let dev_b = HindsightBanks::for_workspace_and_persona(&proj_b, "developer");

        assert_eq!(dev_a.project, rev_a.project);
        assert_ne!(dev_a.project, dev_b.project);
        assert_ne!(dev_a.persona, rev_a.persona);
        assert_ne!(dev_a.persona, dev_b.persona);
        assert_eq!(dev_a.shared, dev_b.shared);
        assert!(dev_a.project.starts_with("proj-app-"));
        assert!(dev_a.persona.ends_with("--persona-developer"));

        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    #[tokio::test]
    async fn retain_recall_reflect_over_http_work_end_to_end() {
        let (url, handle) = spawn_mock_server(vec![
            ("200 OK".into(), r#"{"success":true}"#.into()),
            (
                "200 OK".into(),
                r#"{"results":[{"text":"Tuzygent uses bubblewrap","type":"world","score":0.94}]}"#
                    .into(),
            ),
            (
                "200 OK".into(),
                r#"{"text":"Bubblewrap is configured by default."}"#.into(),
            ),
        ])
        .await;

        let mut cfg = HindsightConfig::http_only(&url, "tuzygent-test");
        cfg.api_token = Some("secret-token".into());
        let client = HindsightClient::new(cfg).expect("build client");

        client
            .retain("Tuzygent uses bubblewrap")
            .await
            .expect("retain ok");
        let recalled = client.recall("sandbox").await.expect("recall ok");
        assert_eq!(recalled.len(), 1);
        assert_eq!(recalled[0].text, "Tuzygent uses bubblewrap");
        assert_eq!(recalled[0].fact_type.as_deref(), Some("world"));
        assert_eq!(recalled[0].score, Some(0.94));

        let formatted = HindsightClient::format_recall_context(&recalled);
        assert!(formatted.contains("Tuzygent uses bubblewrap"));

        let reflected = client.reflect("summarize").await.expect("reflect ok");
        assert_eq!(reflected, "Bubblewrap is configured by default.");

        let captured = handle.await.expect("server join");
        assert_eq!(
            captured[0].0,
            "POST /v1/default/banks/tuzygent-test/memories HTTP/1.1"
        );
        assert!(captured[0].1.contains("Tuzygent uses bubblewrap"));
        assert_eq!(
            captured[1].0,
            "POST /v1/default/banks/tuzygent-test/memories/recall HTTP/1.1"
        );
        assert_eq!(
            captured[2].0,
            "POST /v1/default/banks/tuzygent-test/reflect HTTP/1.1"
        );
    }

    #[tokio::test]
    async fn tiered_recall_queries_each_scope_and_isolates_failures() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.expect("read");
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or_default();
                let (status, body) = if first_line.contains("/tuzygent-shared/") {
                    ("200 OK", r#"{"results":[{"text":"Global rule"}]}"#)
                } else if first_line.contains("--persona-dev/") {
                    ("200 OK", r#"{"results":[{"text":"Persona lesson"}]}"#)
                } else {
                    ("500 Internal Server Error", r#"{"error":"boom"}"#)
                };
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(reply.as_bytes()).await.expect("write");
            }
        });

        let banks = HindsightBanks {
            shared: Some("tuzygent-shared".into()),
            project: "proj-demo-12345678".into(),
            persona: "proj-demo-12345678--persona-dev".into(),
        };
        let cfg = HindsightConfig::http_only(format!("http://{addr}"), "proj-demo-12345678")
            .with_banks(banks);
        let client = HindsightClient::new(cfg).expect("client");

        let tiered = client.recall_tiered("rules").await;
        server.await.expect("join");

        assert_eq!(tiered.persona.len(), 1);
        assert_eq!(tiered.persona[0].text, "Persona lesson");
        assert_eq!(tiered.shared.len(), 1);
        assert_eq!(tiered.shared[0].text, "Global rule");
        assert!(tiered.project.is_empty());
        assert_eq!(tiered.warnings.len(), 1);

        let rendered = HindsightClient::format_tiered_recall_context(&tiered);
        assert!(rendered.contains("Persona Memory (private)"));
        assert!(rendered.contains("Shared Memory (global)"));
        assert!(!rendered.contains("Project Memory"));
    }

    #[tokio::test]
    async fn http_errors_surface_cleanly_without_panicking() {
        let (url, _handle) = spawn_mock_server(vec![(
            "400 Bad Request".into(),
            r#"{"detail":"LLM provider none"}"#.into(),
        )])
        .await;

        let cfg = HindsightConfig::http_only(&url, "tuzygent-test");
        let client = HindsightClient::new(cfg).expect("build client");
        let err = client.reflect("summarize").await.expect_err("should fail");
        assert!(err.to_string().contains("400"));
    }

    #[test]
    fn reads_profile_port_from_hindsight_env_file() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("hs-profile-{nonce}.env"));
        std::fs::write(
            &path,
            "# comment\nHINDSIGHT_API_LLM_PROVIDER=antigravity\nHINDSIGHT_API_PORT=9332\n",
        )
        .expect("write profile");
        assert_eq!(read_profile_port(&path), Some(9332));
        std::fs::remove_file(&path).expect("cleanup");
    }
}
