use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
};
use tower::ServiceExt;

use super::common;

#[tokio::test]
async fn accounts_endpoints_require_auth_and_manage_profiles() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = std::env::temp_dir().join(format!(
        "tz_server_accounts_{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&temp)?;
    let reg_file = temp.join("accounts.toml");
    let prev = std::env::var(agent_core::prelude::ACCOUNTS_FILE_ENV).ok();
    std::env::set_var(agent_core::prelude::ACCOUNTS_FILE_ENV, &reg_file);

    let app = common::app()?;

    // 1. Unauthenticated request is rejected
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/accounts")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    // 2. Add codex account + activate
    let add_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/accounts")
                .header(header::AUTHORIZATION, "Bearer test-secret")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "provider": "codex",
                        "name": "work",
                        "config_dir": temp.join("codex-work"),
                        "label": "Work",
                        "activate": true
                    })
                    .to_string(),
                ))?,
        )
        .await?;
    assert_eq!(add_res.status(), StatusCode::OK);
    let add_body = to_bytes(add_res.into_body(), usize::MAX).await?;
    let add_json: serde_json::Value = serde_json::from_slice(&add_body)?;
    assert_eq!(add_json["providers"][0]["active"], "work");

    // 3. Reject antigravity
    let agy_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/accounts/switch")
                .header(header::AUTHORIZATION, "Bearer test-secret")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "provider": "antigravity", "name": "work" }).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(agy_res.status(), StatusCode::BAD_REQUEST);

    // 4. Switch to default (clears active)
    let switch_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/accounts/switch")
                .header(header::AUTHORIZATION, "Bearer test-secret")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "provider": "codex", "name": "default" }).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(switch_res.status(), StatusCode::OK);
    let switch_body = to_bytes(switch_res.into_body(), usize::MAX).await?;
    let switch_json: serde_json::Value = serde_json::from_slice(&switch_body)?;
    assert!(switch_json["providers"][0]["active"].is_null());

    // 5. List accounts
    let list_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/accounts?provider=codex")
                .header(header::AUTHORIZATION, "Bearer test-secret")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(list_res.status(), StatusCode::OK);
    let list_body = to_bytes(list_res.into_body(), usize::MAX).await?;
    let list_json: serde_json::Value = serde_json::from_slice(&list_body)?;
    assert_eq!(list_json["providers"][0]["accounts"][0]["name"], "work");

    // 6. Remove account
    let rm_res = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/accounts/remove")
                .header(header::AUTHORIZATION, "Bearer test-secret")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::json!({ "provider": "codex", "name": "work" }).to_string(),
                ))?,
        )
        .await?;
    assert_eq!(rm_res.status(), StatusCode::OK);
    let rm_body = to_bytes(rm_res.into_body(), usize::MAX).await?;
    let rm_json: serde_json::Value = serde_json::from_slice(&rm_body)?;
    assert!(rm_json["providers"][0]["accounts"].as_array().unwrap().is_empty());

    match prev {
        Some(v) => std::env::set_var(agent_core::prelude::ACCOUNTS_FILE_ENV, v),
        None => std::env::remove_var(agent_core::prelude::ACCOUNTS_FILE_ENV),
    }
    let _ = std::fs::remove_dir_all(&temp);
    Ok(())
}
