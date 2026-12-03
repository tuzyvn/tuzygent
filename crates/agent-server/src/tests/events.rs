use std::sync::Arc;
use std::time::Duration;

use agent_core::prelude::*;
use axum::{
    body::Body,
    extract::{ws::WebSocketUpgrade, State},
    http::{Request, StatusCode},
    routing::get,
    Router,
};
use futures::StreamExt;
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};
use tower::ServiceExt;

use crate::{build_app, handlers::ws::handle_socket_from, AppState, AuthState};

fn app_with_bus() -> (Router, InterAgentBus) {
    let bus = InterAgentBus::new(16);
    let temp_vault = std::env::temp_dir().join(format!(
        "event_test_vault_{}",
        uuid::Uuid::new_v4().simple()
    ));
    let task_service = Arc::new(
        agent_runtime::TaskService::new(
            Arc::new(agent_runtime::SqliteTaskStore::memory().unwrap()),
            "/tmp",
            2,
            None,
            None,
        )
        .with_bus(bus.clone()),
    );
    let app = build_app(
        AppState {
            supervisor: Arc::new(AgentSupervisor::new(bus.clone())),
            bus: bus.clone(),
            workspace: "/tmp".into(),
            vault: Arc::new(agent_engine::AccountVault::new_with_dir(temp_vault)),
            task_service,
            metrics: Arc::new(crate::metrics::ResilientMetricsService::default()),
        },
        AuthState::new(
            Arc::new("test-secret".into()),
            vec!["https://dashboard.example".parse().unwrap()],
        ),
    );
    (app, bus)
}

fn state_for(bus: InterAgentBus) -> AppState {
    let temp_vault =
        std::env::temp_dir().join(format!("ws_replay_vault_{}", uuid::Uuid::new_v4().simple()));
    AppState {
        supervisor: Arc::new(AgentSupervisor::new(bus.clone())),
        bus,
        workspace: "/tmp".into(),
        vault: Arc::new(agent_engine::AccountVault::new_with_dir(temp_vault)),
        task_service: Arc::new(agent_runtime::TaskService::new(
            Arc::new(agent_runtime::SqliteTaskStore::memory().unwrap()),
            "/tmp",
            2,
            None,
            None,
        )),
        metrics: Arc::new(crate::metrics::ResilientMetricsService::default()),
    }
}

#[tokio::test]
async fn sse_last_event_id_replays_events_published_while_disconnected() {
    let (app, bus) = app_with_bus();
    for (name, n) in [("task.one", 1), ("task.two", 2), ("task.three", 3)] {
        bus.publish(InterAgentEvent::new(
            AgentId::from_str("sse-test"),
            None,
            name,
            serde_json::json!({ "n": n }),
        ))
        .expect("publish");
    }

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/events?follow=false")
                .header("authorization", "Bearer test-secret")
                .header("last-event-id", "1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("sse response");
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("read sse body");
    let text = String::from_utf8(body.to_vec()).expect("utf8");
    assert!(
        text.contains("id: 2"),
        "missed event 2 must be replayed: {text}"
    );
    assert!(
        text.contains("id: 3"),
        "missed event 3 must be replayed: {text}"
    );
    assert!(
        text.contains("task.two") && text.contains("task.three"),
        "replay payload missing: {text}"
    );
    assert!(
        !text.contains("id: 1\n"),
        "the cursor itself is not replayed: {text}"
    );
}

#[tokio::test]
async fn duplicate_submit_records_one_durable_event() {
    let app = crate::tests::common::app().expect("build app");
    let request = |goal: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/v1/tasks")
            .header("authorization", "Bearer test-secret")
            .header("content-type", "application/json")
            .header("idempotency-key", "durable-key")
            .body(Body::from(
                serde_json::json!({"title":"task","goal":goal}).to_string(),
            ))
            .unwrap()
    };
    let first = app.clone().oneshot(request("same")).await.unwrap();
    assert_eq!(first.status(), StatusCode::ACCEPTED);
    let second = app.clone().oneshot(request("same")).await.unwrap();
    assert_eq!(second.status(), StatusCode::ACCEPTED);
    let conflict = app.clone().oneshot(request("changed")).await.unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);

    let listed = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/task-events?after=0")
                .header("authorization", "Bearer test-secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(listed.status(), StatusCode::OK);
    let body = axum::body::to_bytes(listed.into_body(), 64 * 1024)
        .await
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let submitted = value["events"]
        .as_array()
        .expect("events array")
        .iter()
        .filter(|event| event["event_type"] == "task.submitted")
        .count();
    assert_eq!(submitted, 1);
}

#[tokio::test]
async fn websocket_last_event_id_receives_missed_events() {
    let bus = InterAgentBus::new(16);
    bus.publish(InterAgentEvent::new(
        AgentId::from_str("ws-replay"),
        None,
        "task.replayed",
        serde_json::json!({ "n": 7 }),
    ))
    .unwrap();

    let app = Router::new()
        .route(
            "/ws",
            get(
                |ws: WebSocketUpgrade, State(state): State<AppState>| async move {
                    ws.on_upgrade(move |socket| handle_socket_from(socket, state, Some(0)))
                },
            ),
        )
        .with_state(state_for(bus));

    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let service = TowerToHyperService::new(app);
    let server = tokio::spawn(async move {
        hyper::server::conn::http1::Builder::new()
            .serve_connection(TokioIo::new(server_io), service)
            .with_upgrades()
            .await
            .unwrap();
    });
    let request = "ws://localhost/ws".into_client_request().expect("request");
    let (mut socket, _) = tokio_tungstenite::client_async(request, client_io)
        .await
        .expect("upgrade");
    let frame = tokio::time::timeout(Duration::from_secs(2), socket.next())
        .await
        .expect("replay frame arrives")
        .expect("socket open")
        .expect("frame");
    let Message::Text(text) = frame else {
        panic!("expected text frame, got {frame:?}");
    };
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(value["sequence"], 1);
    assert_eq!(value["event"]["type"], "task.replayed");
    assert_eq!(value["event"]["payload"]["n"], 7);

    let _ = socket.close(None).await;
    server.abort();
}
