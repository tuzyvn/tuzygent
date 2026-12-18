use std::path::PathBuf;

use agent_core::prelude::*;
use axum::{extract::Query, http::StatusCode, response::IntoResponse, Json};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct AccountsQuery {
    pub provider: Option<String>,
    #[serde(default)]
    pub probe: bool,
}

#[derive(Debug, Deserialize)]
pub struct AddAccountRequest {
    pub provider: String,
    pub name: String,
    #[serde(default)]
    pub config_dir: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub activate: bool,
}

#[derive(Debug, Deserialize)]
pub struct SwitchAccountRequest {
    pub provider: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct RemoveAccountRequest {
    pub provider: String,
    pub name: String,
    #[serde(default)]
    pub purge: bool,
}

fn bad_request(message: String) -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "error": message })),
    )
}

async fn collect_snapshots(
    registry: &AccountsRegistry,
    provider_filter: Option<&str>,
    probe: bool,
) -> Result<Vec<ProviderAccountsSnapshot>, String> {
    let providers = match provider_filter.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => vec![AccountProvider::parse(raw)?],
        None => AccountProvider::ALL.to_vec(),
    };
    let mut snapshots = Vec::with_capacity(providers.len());
    for provider in providers {
        snapshots.push(
            registry
                .snapshot_provider_async(provider, probe, None)
                .await,
        );
    }
    Ok(snapshots)
}

pub async fn list_accounts_handler(Query(query): Query<AccountsQuery>) -> impl IntoResponse {
    let registry = AccountsRegistry::load_default();
    match collect_snapshots(&registry, query.provider.as_deref(), query.probe).await {
        Ok(providers) => (
            StatusCode::OK,
            Json(serde_json::json!({ "providers": providers })),
        ),
        Err(err) => bad_request(err),
    }
}

pub async fn add_account_handler(Json(payload): Json<AddAccountRequest>) -> impl IntoResponse {
    let provider = match AccountProvider::parse(&payload.provider) {
        Ok(p) => p,
        Err(err) => return bad_request(err),
    };
    let mut registry = AccountsRegistry::load_default();
    let config_dir = payload
        .config_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    if let Err(err) = registry.add_account(
        provider,
        &payload.name,
        config_dir,
        payload.label,
        payload.activate,
    ) {
        return bad_request(err);
    }
    if let Err(err) = registry.save_default() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err })),
        );
    }
    match collect_snapshots(&registry, None, false).await {
        Ok(providers) => (
            StatusCode::OK,
            Json(serde_json::json!({ "providers": providers })),
        ),
        Err(err) => bad_request(err),
    }
}

pub async fn switch_account_handler(
    Json(payload): Json<SwitchAccountRequest>,
) -> impl IntoResponse {
    let provider = match AccountProvider::parse(&payload.provider) {
        Ok(p) => p,
        Err(err) => return bad_request(err),
    };
    let mut registry = AccountsRegistry::load_default();
    if let Err(err) = registry.set_active(provider, payload.name.as_deref()) {
        return bad_request(err);
    }
    if let Err(err) = registry.save_default() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err })),
        );
    }
    match collect_snapshots(&registry, None, false).await {
        Ok(providers) => (
            StatusCode::OK,
            Json(serde_json::json!({ "providers": providers })),
        ),
        Err(err) => bad_request(err),
    }
}

pub async fn remove_account_handler(
    Json(payload): Json<RemoveAccountRequest>,
) -> impl IntoResponse {
    let provider = match AccountProvider::parse(&payload.provider) {
        Ok(p) => p,
        Err(err) => return bad_request(err),
    };
    let mut registry = AccountsRegistry::load_default();
    if let Err(err) = registry.remove_account(provider, &payload.name, payload.purge) {
        return bad_request(err);
    }
    if let Err(err) = registry.save_default() {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err })),
        );
    }
    match collect_snapshots(&registry, None, false).await {
        Ok(providers) => (
            StatusCode::OK,
            Json(serde_json::json!({ "providers": providers })),
        ),
        Err(err) => bad_request(err),
    }
}
