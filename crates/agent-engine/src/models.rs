use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{EnginesConfig, SingleEngineConfig};

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);

/// Metadata for a model exposed by an engine or discovered from a live provider.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub source: String,
    pub is_default: bool,
}

/// Supported and configured models for one registered or built-in engine.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EngineModelsReport {
    pub engine: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_model: Option<String>,
    pub models: Vec<ModelInfo>,
    pub notes: Vec<String>,
}

/// Discovers configured and locally/remotely supported models for engines in `config`.
pub async fn discover_models(
    config: &EnginesConfig,
    engine_filter: Option<&str>,
) -> Vec<EngineModelsReport> {
    let mut targets: Vec<(String, SingleEngineConfig)> = Vec::new();
    let filter_lc = engine_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let mut seen_names = BTreeSet::new();
    let mut sorted_names: Vec<&String> = config.engines.keys().collect();
    sorted_names.sort();

    for name in sorted_names {
        let matches = filter_lc
            .as_ref()
            .is_none_or(|f| name.to_ascii_lowercase() == *f);
        if matches {
            if let Some(cfg) = config.engines.get(name) {
                seen_names.insert(name.to_ascii_lowercase());
                targets.push((name.clone(), cfg.clone()));
            }
        }
    }

    if let Some(filter) = filter_lc {
        if targets.is_empty() && !seen_names.contains(&filter) {
            let synthetic = SingleEngineConfig {
                kind: canonical_kind(&filter).to_string(),
                binary_path: None,
                args: Vec::new(),
                env: Default::default(),
                output_parser: None,
                interactive_fallback: None,
                base_url: None,
                credential_profile: None,
                account: None,
                model: None,
                permission_mode: None,
            };
            targets.push((filter, synthetic));
        }
    }

    let mut reports = Vec::with_capacity(targets.len());
    for (name, cfg) in targets {
        reports.push(discover_single_engine(&name, &cfg).await);
    }
    reports
}

async fn discover_single_engine(name: &str, cfg: &SingleEngineConfig) -> EngineModelsReport {
    let kind = canonical_kind(&cfg.kind).to_string();
    let mut models = Vec::new();
    let mut notes = Vec::new();

    if let Some(configured) = cfg
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        push_unique_model(
            &mut models,
            ModelInfo {
                id: configured.to_string(),
                display_name: None,
                source: "configured".to_string(),
                is_default: true,
            },
        );
    }

    match kind.as_str() {
        "antigravity" => {
            let bin = cfg
                .binary_path
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| std::env::var("AGY_BIN").ok())
                .unwrap_or_else(|| "agy".to_string());
            match run_probe_command(&bin, &["models"]).await {
                Ok(out) => {
                    for item in parse_agy_models_output(&out) {
                        push_unique_model(&mut models, item);
                    }
                }
                Err(err) => notes.push(format!("`{bin} models` unavailable: {err}")),
            }
        }
        "codex" => {
            let codex_home = codex_home_dir_for(cfg.account.as_deref());
            if let Some(home) = &codex_home {
                let default_model = read_codex_default_model(&home.join("config.toml"));
                if let Some(def) = &default_model {
                    push_unique_model(
                        &mut models,
                        ModelInfo {
                            id: def.clone(),
                            display_name: None,
                            source: "codex config.toml".to_string(),
                            is_default: cfg.model.is_none(),
                        },
                    );
                }
                let cache_path = home.join("models_cache.json");
                if cache_path.is_file() {
                    match std::fs::read_to_string(&cache_path) {
                        Ok(raw) => {
                            for mut item in parse_codex_models_cache(&raw) {
                                if cfg.model.is_none()
                                    && default_model.as_deref() == Some(item.id.as_str())
                                {
                                    item.is_default = true;
                                }
                                push_unique_model(&mut models, item);
                            }
                        }
                        Err(err) => {
                            notes.push(format!("Cannot read {}: {err}", cache_path.display()))
                        }
                    }
                } else {
                    notes.push("No local ~/.codex/models_cache.json found; pass any Codex model via --model.".to_string());
                }
            }
        }
        "claude" => {
            if let Some(home) = claude_home_dir_for(cfg.account.as_deref()) {
                let settings_path = home.join("settings.json");
                if let Some(def) = read_claude_default_model(&settings_path) {
                    push_unique_model(
                        &mut models,
                        ModelInfo {
                            id: def,
                            display_name: None,
                            source: "claude settings.json".to_string(),
                            is_default: cfg.model.is_none(),
                        },
                    );
                }
            }
            for alias in ["sonnet", "opus", "fable"] {
                push_unique_model(
                    &mut models,
                    ModelInfo {
                        id: alias.to_string(),
                        display_name: Some(format!("Claude CLI alias ({alias})")),
                        source: "claude cli alias".to_string(),
                        is_default: false,
                    },
                );
            }
        }
        "openai_compatible" | "local" | "omniroute" => match resolve_openai_endpoint(cfg, &kind) {
            Ok((base_url, api_key)) => {
                match fetch_openai_models(&base_url, api_key.as_deref()).await {
                    Ok(fetched) => {
                        for item in fetched {
                            push_unique_model(&mut models, item);
                        }
                    }
                    Err(err) => notes.push(format!("GET {base_url}/models failed: {err}")),
                }
            }
            Err(err) => notes.push(err),
        },
        "generic" => {
            let bin = cfg.binary_path.as_deref().unwrap_or("");
            if name.to_ascii_lowercase().contains("ollama")
                || bin.to_ascii_lowercase().contains("ollama")
            {
                let bin_cmd = if bin.trim().is_empty() { "ollama" } else { bin };
                match run_probe_command(bin_cmd, &["list"]).await {
                    Ok(out) => {
                        for item in parse_ollama_list_output(&out) {
                            push_unique_model(&mut models, item);
                        }
                    }
                    Err(err) => notes.push(format!("`{bin_cmd} list` unavailable: {err}")),
                }
            } else {
                notes.push("Generic CLI engine does not expose a model catalog.".to_string());
            }
        }
        other => {
            notes.push(format!(
                "Engine kind `{other}` has no model discovery hook."
            ));
        }
    }

    EngineModelsReport {
        engine: name.to_string(),
        kind,
        configured_model: cfg.model.clone(),
        models,
        notes,
    }
}

fn canonical_kind(raw: &str) -> &str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "antigravity" | "agy" => "antigravity",
        "claude" | "claude_code" | "claude-code" | "claudecode" => "claude",
        "codex" | "openai-codex" => "codex",
        "openai_compatible" => "openai_compatible",
        "local" => "local",
        "omniroute" => "omniroute",
        "generic" => "generic",
        _ => raw.trim(),
    }
}

fn codex_home_dir_for(account_override: Option<&str>) -> Option<PathBuf> {
    if let Ok(Some(acc)) =
        crate::AccountsRegistry::load_default().resolve(crate::AccountProvider::Codex, account_override)
    {
        return Some(acc.config_dir);
    }
    crate::AccountProvider::Codex.default_host_dir()
}

fn claude_home_dir_for(account_override: Option<&str>) -> Option<PathBuf> {
    if let Ok(Some(acc)) =
        crate::AccountsRegistry::load_default().resolve(crate::AccountProvider::Claude, account_override)
    {
        return Some(acc.config_dir);
    }
    crate::AccountProvider::Claude.default_host_dir()
}

fn read_codex_default_model(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let val: toml::Value = toml::from_str(&content).ok()?;
    val.get("model")
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn read_claude_default_model(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&content).ok()?;
    val.get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn resolve_openai_endpoint(
    cfg: &SingleEngineConfig,
    kind: &str,
) -> Result<(String, Option<String>), String> {
    if kind == "local" || kind == "omniroute" {
        return Ok(("http://127.0.0.1:20128/v1".to_string(), None));
    }
    if let Some(url) = cfg
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok((url.trim_end_matches('/').to_string(), None));
    }
    if let Some(profile) = cfg
        .credential_profile
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let base_var = format!("TUZYGENT_{profile}_BASE_URL");
        let key_var = format!("TUZYGENT_{profile}_API_KEY");
        let base_url = std::env::var(&base_var)
            .ok()
            .map(|v| v.trim().trim_end_matches('/').to_string())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| format!("Missing environment variable {base_var}"))?;
        let api_key = std::env::var(&key_var)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        return Ok((base_url, api_key));
    }
    Err("No base_url or credential_profile configured.".to_string())
}

async fn fetch_openai_models(
    base_url: &str,
    api_key: Option<&str>,
) -> Result<Vec<ModelInfo>, String> {
    let client = reqwest::Client::builder()
        .timeout(PROBE_TIMEOUT)
        .redirect(Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let mut req = client.get(&url);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }
    let json: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let Some(items) = json.get("data").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .filter_map(|entry| {
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let display_name = entry
                .get("name")
                .or_else(|| entry.get("display_name"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            Some(ModelInfo {
                id,
                display_name,
                source: "endpoint /models".to_string(),
                is_default: false,
            })
        })
        .collect())
}

async fn run_probe_command(binary: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new(binary);
    cmd.args(args);
    let output = tokio::time::timeout(PROBE_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "timed out".to_string())?
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("exited {}: {}", output.status, stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Parses `agy models` stdout (handling `\r` spinner frames before the first model row).
pub fn parse_agy_models_output(raw: &str) -> Vec<ModelInfo> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let clean = line.rsplit('\r').next().unwrap_or(line).trim();
        if clean.is_empty() || clean.contains("Fetching available models") {
            continue;
        }
        let mut parts = clean.splitn(2, char::is_whitespace);
        let Some(id) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let display_name = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        out.push(ModelInfo {
            id: id.to_string(),
            display_name,
            source: "agy models".to_string(),
            is_default: false,
        });
    }
    out
}

/// Parses `~/.codex/models_cache.json` contents into `ModelInfo` items.
pub fn parse_codex_models_cache(raw: &str) -> Vec<ModelInfo> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let array = val
        .get("models")
        .and_then(Value::as_array)
        .or_else(|| val.as_array());
    let Some(items) = array else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|entry| {
            if entry.get("visibility").and_then(Value::as_str) == Some("hidden") {
                return None;
            }
            let id = entry
                .get("slug")
                .or_else(|| entry.get("id"))
                .or_else(|| entry.get("model"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let display_name = entry
                .get("display_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            Some(ModelInfo {
                id,
                display_name,
                source: "codex models_cache.json".to_string(),
                is_default: false,
            })
        })
        .collect()
}

/// Parses `ollama list` stdout (`NAME  ID  SIZE  MODIFIED`).
pub fn parse_ollama_list_output(raw: &str) -> Vec<ModelInfo> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("NAME") {
            continue;
        }
        if let Some(id) = trimmed.split_whitespace().next() {
            out.push(ModelInfo {
                id: id.to_string(),
                display_name: None,
                source: "ollama list".to_string(),
                is_default: false,
            });
        }
    }
    out
}

fn push_unique_model(list: &mut Vec<ModelInfo>, item: ModelInfo) {
    if let Some(existing) = list.iter_mut().find(|m| m.id == item.id) {
        existing.is_default |= item.is_default;
        if existing.display_name.is_none() {
            existing.display_name = item.display_name;
        }
        return;
    }
    list.push(item);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn parses_agy_models_stripping_spinner_carriage_returns() {
        let raw = "\r⠋ Fetching available models...\r⠙ Fetching available models...\rgemini-4-neon-high             Gemini 4 Neon (High)\nclaude-opus-5-5-high           Claude Opus 5.5 (High)\n";
        let parsed = parse_agy_models_output(raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "gemini-4-neon-high");
        assert_eq!(
            parsed[0].display_name.as_deref(),
            Some("Gemini 4 Neon (High)")
        );
        assert_eq!(parsed[1].id, "claude-opus-5-5-high");
    }

    #[test]
    fn parses_codex_models_cache_and_skips_hidden() {
        let raw = r#"{
            "models": [
                {"slug": "gpt-6.2-sol", "display_name": "GPT-6.2-Sol", "visibility": "list"},
                {"slug": "internal-hidden", "display_name": "Hidden", "visibility": "hidden"}
            ]
        }"#;
        let parsed = parse_codex_models_cache(raw);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "gpt-6.2-sol");
        assert_eq!(parsed[0].display_name.as_deref(), Some("GPT-6.2-Sol"));
    }

    #[test]
    fn parses_ollama_list_output_cleanly() {
        let raw = "NAME                    ID              SIZE      MODIFIED\nqwen2.5-coder:7b        abc123          4.7 GB    2 days ago\nllama3.2:3b             def456          2.0 GB    5 days ago\n";
        let parsed = parse_ollama_list_output(raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].id, "qwen2.5-coder:7b");
        assert_eq!(parsed[1].id, "llama3.2:3b");
    }

    #[tokio::test]
    async fn discovers_models_from_openai_compatible_endpoint() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut buf = vec![0u8; 4096];
            let _ = sock.read(&mut buf).await;
            let body = r#"{"data":[{"id":"gpt-6.2-sol"},{"id":"qwen2.5-coder:7b"}]}"#;
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(reply.as_bytes()).await.expect("write");
        });

        let mut cfg = EnginesConfig::default();
        cfg.merge_toml(&format!(
            r#"
            [engines.custom]
            kind = "openai_compatible"
            base_url = "http://{addr}/v1"
            model = "gpt-6.2-sol"
            "#
        ))
        .expect("merge");

        let reports = discover_models(&cfg, Some("custom")).await;
        server.await.expect("join");
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].models.len(), 2);
        assert!(reports[0].models[0].is_default);
        assert_eq!(reports[0].models[0].id, "gpt-6.2-sol");
        assert_eq!(reports[0].models[1].id, "qwen2.5-coder:7b");
    }
}
