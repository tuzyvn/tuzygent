use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8888";
const DEFAULT_PROFILE: &str = "tuzygent";
const DEFAULT_TIMEOUT_MS: u64 = 5000;
const MAX_RECALLED_CHARS: usize = 8000;

/// Configuration for connecting to a local or remote Hindsight memory instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HindsightConfig {
    pub base_url: String,
    pub api_token: Option<String>,
    pub bank_id: String,
    pub profile: String,
    pub llm_provider: Option<String>,
    pub embed_bin: String,
    pub allow_embed_cli: bool,
    pub timeout_ms: u64,
}

impl HindsightConfig {
    /// Creates an HTTP-only configuration (never spawns `hindsight-embed` CLI).
    pub fn http_only(base_url: impl Into<String>, bank_id: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_token: None,
            bank_id: bank_id.into(),
            profile: DEFAULT_PROFILE.to_string(),
            llm_provider: None,
            embed_bin: "hindsight-embed".to_string(),
            allow_embed_cli: false,
            timeout_ms: DEFAULT_TIMEOUT_MS,
        }
    }

    /// Resolves configuration from environment variables and workspace context.
    ///
    /// Returns `None` unless `TUZYGENT_HINDSIGHT` is truthy or `HINDSIGHT_API_URL` is set
    /// (and `TUZYGENT_HINDSIGHT` is not explicitly disabled).
    pub fn from_env_for_workspace(workspace: &Path, engine_provider: Option<&str>) -> Option<Self> {
        let toggle = std::env::var("TUZYGENT_HINDSIGHT")
            .ok()
            .map(|v| v.trim().to_ascii_lowercase());
        if matches!(toggle.as_deref(), Some("0" | "false" | "off" | "no")) {
            return None;
        }

        let explicit_url = non_empty_env("HINDSIGHT_API_URL");
        let enabled_by_toggle = matches!(toggle.as_deref(), Some("1" | "true" | "on" | "yes"));
        if !enabled_by_toggle && explicit_url.is_none() {
            return None;
        }

        let allow_embed_cli = match non_empty_env("HINDSIGHT_EMBED_ENABLED") {
            Some(v) => !matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            ),
            None => enabled_by_toggle && explicit_url.is_none(),
        };

        let base_url = explicit_url
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
            .trim_end_matches('/')
            .to_string();

        let bank_id =
            non_empty_env("HINDSIGHT_BANK_ID").unwrap_or_else(|| sanitize_bank_id(workspace));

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
            profile: non_empty_env("HINDSIGHT_EMBED_PROFILE")
                .unwrap_or_else(|| DEFAULT_PROFILE.to_string()),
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

    /// Stores raw text or an execution episode into the configured memory bank (`retain`).
    pub async fn retain(&self, content: &str) -> Result<()> {
        if content.trim().is_empty() {
            return Ok(());
        }
        let path = format!("/v1/default/banks/{}/memories", self.config.bank_id);
        let body = json!({ "content": content });
        match self.post_json(&path, &body).await {
            Ok(_) => Ok(()),
            Err(http_err) if self.config.allow_embed_cli => {
                self.run_embed_cli(&["memory", "retain", &self.config.bank_id, content])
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

    /// Retrieves relevant memories from the configured bank using multi-strategy `recall`.
    pub async fn recall(&self, query: &str) -> Result<Vec<HindsightRecallItem>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let path = format!("/v1/default/banks/{}/memories/recall", self.config.bank_id);
        let body = json!({ "query": query });
        let payload = match self.post_json(&path, &body).await {
            Ok(val) => val,
            Err(http_err) if self.config.allow_embed_cli => {
                let raw = self
                    .run_embed_cli(&["-o", "json", "memory", "recall", &self.config.bank_id, query])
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

    /// Synthesizes a higher-level answer over stored memories (`reflect`).
    pub async fn reflect(&self, query: &str) -> Result<String> {
        if query.trim().is_empty() {
            return Ok(String::new());
        }
        let path = format!("/v1/default/banks/{}/reflect", self.config.bank_id);
        let body = json!({ "query": query });
        let payload = match self.post_json(&path, &body).await {
            Ok(val) => val,
            Err(http_err) if self.config.allow_embed_cli => {
                let raw = self
                    .run_embed_cli(&[
                        "-o",
                        "json",
                        "memory",
                        "reflect",
                        &self.config.bank_id,
                        query,
                    ])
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

    /// Formats recalled items into a bounded reference block suitable for OODA prompt injection.
    pub fn format_recall_context(items: &[HindsightRecallItem]) -> String {
        let mut out = String::new();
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
            let remaining = MAX_RECALLED_CHARS.saturating_sub(out.chars().count());
            if remaining == 0 {
                break;
            }
            out.extend(entry.chars().take(remaining));
        }
        out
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

fn non_empty_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn sanitize_bank_id(workspace: &Path) -> String {
    let raw = workspace
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("tuzygent-default");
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
        "tuzygent-default".to_string()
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
}
