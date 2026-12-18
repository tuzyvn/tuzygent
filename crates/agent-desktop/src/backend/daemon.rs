use crate::messages::BackendEvent;
use crate::model::{DaemonConfig, EngineEntry, OverviewSnapshot, ProviderAccountsView};
use agent_domain::Priority;
use agent_domain::Task;
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn base(cfg: &DaemonConfig) -> String {
    cfg.base_url.trim_end_matches('/').to_string()
}

fn authed_get(client: &reqwest::Client, cfg: &DaemonConfig, url: &str) -> reqwest::RequestBuilder {
    let mut rb = client.get(url);
    if !cfg.api_token.trim().is_empty() {
        rb = rb.bearer_auth(cfg.api_token.trim());
    }
    rb
}

fn authed_post(client: &reqwest::Client, cfg: &DaemonConfig, url: &str) -> reqwest::RequestBuilder {
    let mut rb = client.post(url);
    if !cfg.api_token.trim().is_empty() {
        rb = rb.bearer_auth(cfg.api_token.trim());
    }
    rb
}

async fn read_json(resp: reqwest::Response) -> Result<Value, String> {
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {status}: {text}"));
    }
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str::<Value>(&text).map_err(|e| format!("JSON parse error: {e} | {text}"))
}

pub async fn fetch_overview(client: &reqwest::Client, cfg: &DaemonConfig) -> BackendEvent {
    let b = base(cfg);
    let health = match client.get(format!("{b}/health")).send().await {
        Ok(r) => read_json(r).await.ok(),
        Err(_) => None,
    };
    let tasks = fetch_tasks_vec(client, cfg).await.unwrap_or_default();
    let mut counts = BTreeMap::new();
    for t in &tasks {
        let k = format!("{:?}", t.status).to_lowercase();
        *counts.entry(k).or_insert(0) += 1;
    }
    let engines = fetch_engines_names(client, cfg).await;
    BackendEvent::OverviewLoaded(OverviewSnapshot {
        workspace: b,
        engine_default: engines.first().cloned().unwrap_or_else(|| "daemon".into()),
        available_engines: engines,
        task_counts: counts,
        total_tasks: tasks.len(),
        rig_name: Some("Daemon Remote".into()),
        seats_count: 0,
        targets_count: 0,
        lessons_count: 0,
        skills_count: 0,
        health_ok: health.as_ref().map(|v| v.get("status").and_then(Value::as_str) == Some("ok")),
        health_version: health
            .as_ref()
            .and_then(|v| v.get("version").and_then(Value::as_str))
            .unwrap_or("offline")
            .to_string(),
    })
}

async fn fetch_engines_names(client: &reqwest::Client, cfg: &DaemonConfig) -> Vec<String> {
    let url = format!("{}/api/v1/engines", base(cfg));
    let Ok(r) = authed_get(client, cfg, &url).send().await else {
        return Vec::new();
    };
    let Ok(val) = read_json(r).await else {
        return Vec::new();
    };
    val.as_array()
        .or_else(|| val.get("engines").and_then(Value::as_array))
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().or_else(|| v.get("name").and_then(Value::as_str)).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

async fn fetch_tasks_vec(client: &reqwest::Client, cfg: &DaemonConfig) -> Result<Vec<Task>, String> {
    let url = format!("{}/api/v1/tasks", base(cfg));
    let resp = authed_get(client, cfg, &url).send().await.map_err(|e| e.to_string())?;
    let val = read_json(resp).await?;
    let arr_val = if val.is_array() {
        val
    } else if let Some(t) = val.get("tasks") {
        t.clone()
    } else {
        Value::Array(vec![])
    };
    serde_json::from_value::<Vec<Task>>(arr_val).map_err(|e| format!("Decode tasks lỗi: {e}"))
}

pub async fn refresh_tasks(client: &reqwest::Client, cfg: &DaemonConfig) -> BackendEvent {
    match fetch_tasks_vec(client, cfg).await {
        Ok(list) => BackendEvent::TasksLoaded(list),
        Err(e) => BackendEvent::StatusMessage { ok: false, text: format!("Daemon tasks lỗi: {e}") },
    }
}

pub async fn inspect_task(client: &reqwest::Client, cfg: &DaemonConfig, id: &str) -> Vec<BackendEvent> {
    let url = format!("{}/api/v1/tasks/{id}", base(cfg));
    let Ok(resp) = authed_get(client, cfg, &url).send().await else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không kết nối được daemon".into() }];
    };
    match read_json(resp).await {
        Ok(val) => {
            let task_val = val.get("task").cloned().unwrap_or_else(|| val.clone());
            match serde_json::from_value::<Task>(task_val) {
                Ok(task) => {
                    let result = val.get("result").and_then(|v| serde_json::from_value(v.clone()).ok());
                    let review_revision = val
                        .get("review_revision")
                        .and_then(Value::as_str)
                        .map(String::from);
                    vec![BackendEvent::TaskInspected {
                        task: Box::new(task),
                        result,
                        checkpoint: None,
                        review_revision,
                    }]
                }
                Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Decode task lỗi: {e}") }],
            }
        }
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Inspect daemon lỗi: {e}") }],
    }
}

pub struct RemoteTaskSubmit<'a> {
    pub title: &'a str,
    pub goal: &'a str,
    pub priority: Priority,
    pub engine: Option<&'a str>,
    pub idem_key: Option<&'a str>,
    pub run_immediately: bool,
}

pub async fn submit_task(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    req_data: RemoteTaskSubmit<'_>,
) -> Vec<BackendEvent> {
    let endpoint = if req_data.run_immediately { "/api/v1/tasks/run" } else { "/api/v1/tasks" };
    let url = format!("{}{}", base(cfg), endpoint);
    let mut body = if req_data.run_immediately {
        json!({
            "agent_id": "desktop",
            "goal": req_data.goal,
            "sandbox": "host",
        })
    } else {
        json!({
            "title": req_data.title,
            "goal": req_data.goal,
            "priority": format!("{:?}", req_data.priority).to_ascii_lowercase(),
        })
    };
    if let Some(eng) = req_data.engine.filter(|s| !s.trim().is_empty()) {
        body["engine"] = json!(eng);
    }
    let mut req = authed_post(client, cfg, &url).json(&body);
    if let Some(k) = req_data.idem_key.filter(|s| !s.trim().is_empty()) {
        req = req.header("Idempotency-Key", k);
    }
    match req.send().await {
        Ok(resp) => match read_json(resp).await {
            Ok(val) => vec![
                BackendEvent::StatusMessage { ok: true, text: format!("Daemon task submitted: {val}") },
                refresh_tasks(client, cfg).await,
            ],
            Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: e }],
        },
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("HTTP submit lỗi: {e}") }],
    }
}

pub async fn task_action(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    id: &str,
    action: &str,
    payload: Option<Value>,
) -> Vec<BackendEvent> {
    let url = format!("{}/api/v1/tasks/{id}/{action}", base(cfg));
    let mut req = authed_post(client, cfg, &url);
    if let Some(p) = payload {
        req = req.json(&p);
    }
    match req.send().await {
        Ok(resp) => match read_json(resp).await {
            Ok(v) => vec![
                BackendEvent::StatusMessage { ok: true, text: format!("{action} => {v}") },
                refresh_tasks(client, cfg).await,
            ],
            Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: e }],
        },
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("HTTP {action} lỗi: {e}") }],
    }
}

pub async fn refresh_engines_and_models(client: &reqwest::Client, cfg: &DaemonConfig) -> BackendEvent {
    let names = fetch_engines_names(client, cfg).await;
    let entries: Vec<EngineEntry> = names
        .into_iter()
        .enumerate()
        .map(|(i, n)| EngineEntry {
            name: n,
            is_default: i == 0,
            available: true,
            binary_hint: "daemon".into(),
            detail: "daemon remote".into(),
        })
        .collect();
    BackendEvent::EnginesLoaded {
        entries,
        sandbox_driver: "daemon-managed".into(),
    }
}

fn parse_accounts_response(val: Value) -> Result<Vec<ProviderAccountsView>, String> {
    let arr = val
        .get("providers")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    serde_json::from_value::<Vec<ProviderAccountsView>>(arr)
        .map_err(|e| format!("Decode accounts lỗi: {e}"))
}

pub async fn refresh_accounts(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    probe: bool,
) -> Vec<BackendEvent> {
    let url = format!("{}/api/v1/accounts?probe={probe}", base(cfg));
    match authed_get(client, cfg, &url).send().await {
        Ok(resp) => match read_json(resp).await.and_then(parse_accounts_response) {
            Ok(views) => vec![BackendEvent::AccountsLoaded(views)],
            Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: e }],
        },
        Err(e) => vec![BackendEvent::StatusMessage {
            ok: false,
            text: format!("HTTP accounts lỗi: {e}"),
        }],
    }
}

async fn post_account_mutation(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    path: &str,
    body: Value,
    ok_msg: String,
) -> Vec<BackendEvent> {
    let url = format!("{}{path}", base(cfg));
    match authed_post(client, cfg, &url).json(&body).send().await {
        Ok(resp) => match read_json(resp).await.and_then(parse_accounts_response) {
            Ok(views) => vec![
                BackendEvent::StatusMessage { ok: true, text: ok_msg },
                BackendEvent::AccountsLoaded(views),
                refresh_engines_and_models(client, cfg).await,
            ],
            Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: e }],
        },
        Err(e) => vec![BackendEvent::StatusMessage {
            ok: false,
            text: format!("HTTP account mutation lỗi: {e}"),
        }],
    }
}

pub async fn switch_account(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    provider: &str,
    name: Option<&str>,
) -> Vec<BackendEvent> {
    let label = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("mặc định hệ thống");
    post_account_mutation(
        client,
        cfg,
        "/api/v1/accounts/switch",
        json!({ "provider": provider, "name": name }),
        format!("Đã chuyển tài khoản {provider} sang: {label}"),
    )
    .await
}

pub async fn add_account(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    provider: &str,
    name: &str,
    config_dir: Option<&str>,
    label: Option<&str>,
    activate: bool,
) -> Vec<BackendEvent> {
    post_account_mutation(
        client,
        cfg,
        "/api/v1/accounts",
        json!({
            "provider": provider,
            "name": name,
            "config_dir": config_dir,
            "label": label,
            "activate": activate,
        }),
        format!("Đã thêm tài khoản {provider}: {}", name.trim()),
    )
    .await
}

pub async fn remove_account(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    provider: &str,
    name: &str,
) -> Vec<BackendEvent> {
    post_account_mutation(
        client,
        cfg,
        "/api/v1/accounts/remove",
        json!({ "provider": provider, "name": name, "purge": false }),
        format!("Đã xóa tài khoản {provider}: {}", name.trim()),
    )
    .await
}
