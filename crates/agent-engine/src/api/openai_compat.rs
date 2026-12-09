use crate::traits::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use async_trait::async_trait;
use serde_json::json;
use std::time::Instant;

pub struct OpenAiCompatibleEngine {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    client: reqwest::Client,
    default_temperature: Option<f32>,
    default_max_tokens: Option<u32>,
}

impl OpenAiCompatibleEngine {
    pub(crate) fn from_config(
        base_url: Option<&str>,
        credential_profile: Option<&str>,
        model: Option<&str>,
    ) -> Result<Self, EngineError> {
        let invalid = |message: &str| EngineError::ApiRequestFailed(message.to_owned());
        let model = model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("openai_compatible requires a model"))?;
        // Bind the key to its operator-supplied endpoint across workspace config overrides.
        let (base_url, key) = match (base_url, credential_profile) {
            (Some(url), None) => (url.to_owned(), String::new()),
            (None, Some(profile)) => {
                let valid = !profile.is_empty()
                    && profile.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
                if !valid {
                    return Err(invalid("Invalid credential_profile (expected A-Z, 0-9 or _)"));
                }
                let setting = |suffix: &str| {
                    let var = format!("TUZYGENT_{profile}_{suffix}");
                    std::env::var(&var)
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| invalid(&format!("Missing environment variable {var}")))
                };
                (setting("BASE_URL")?, setting("API_KEY")?)
            }
            _ => {
                return Err(invalid(
                    "Set exactly one of base_url or credential_profile for openai_compatible",
                ));
            }
        };
        let url = reqwest::Url::parse(&base_url)
            .map_err(|_| invalid("Invalid openai_compatible base URL"))?;
        if !matches!(url.scheme(), "https" | "http")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(invalid(
                "Expected an HTTP(S) base URL without credentials, query or fragment",
            ));
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| invalid(&e.to_string()))?;
        Ok(Self {
            base_url: url.as_str().trim_end_matches('/').to_owned(),
            api_key: key,
            model: model.to_owned(),
            client,
            default_temperature: None,
            default_max_tokens: None,
        })
    }

    pub fn new(base_url: &str, api_key: &str, model: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            api_key: api_key.to_string(),
            model: model.to_string(),
            client: reqwest::Client::new(),
            default_temperature: Some(0.8),
            default_max_tokens: Some(500),
        }
    }
}

#[async_trait]
impl ComputeEngine for OpenAiCompatibleEngine {
    async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let start = Instant::now();
        let url = format!("{}/chat/completions", self.base_url);

        let messages = vec![
            json!({
                "role": "system",
                "content": input.system_context
            }),
            json!({
                "role": "user",
                "content": input.prompt_or_command
            }),
        ];

        let mut req_body = json!({
            "model": self.model,
            "messages": messages,
        });
        if let Some(temperature) = input.temperature.or(self.default_temperature) {
            req_body["temperature"] = json!(temperature);
        }
        if let Some(max_tokens) = input.max_tokens.or(self.default_max_tokens) {
            req_body["max_tokens"] = json!(max_tokens);
        }

        let mut req = self
            .client
            .post(&url)
            .timeout(crate::process::timeout(input))
            .json(&req_body);
        if !self.api_key.is_empty() {
            req = req.bearer_auth(&self.api_key);
        }
        let res = req
            .send()
            .await
            .map_err(|e| EngineError::ApiRequestFailed(format!("HTTP POST error to LLM: {}", e)))?;

        let status = res.status().as_u16() as i32;
        if status != 200 {
            let mut detail = res.text().await.unwrap_or_default();
            if !self.api_key.is_empty() {
                detail = detail.replace(&self.api_key, "[redacted]");
            }
            return Err(EngineError::ApiRequestFailed(format!(
                "LLM API returned status {status}: {detail}"
            )));
        }

        let resp_json: serde_json::Value = res.json().await.map_err(|e| {
            EngineError::ApiRequestFailed(format!("Failed parsing LLM JSON: {}", e))
        })?;

        let content = resp_json["choices"][0]["message"]["content"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                EngineError::ApiRequestFailed("Expected text in choices[0].message.content".into())
            })?
            .trim()
            .to_string();

        let duration = start.elapsed().as_millis();

        Ok(EngineOutput {
            stdout_content: content,
            exit_code: 0,
            execution_duration_ms: duration,
            engine_used: EngineKind::CustomAgentApi,
            session_id: None,
        })
    }

    fn engine_kind(&self) -> EngineKind {
        EngineKind::CustomAgentApi
    }
}
