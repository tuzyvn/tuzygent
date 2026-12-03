use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    response::IntoResponse,
};
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use tracing::info;

use crate::state::AppState;

#[derive(Debug, Deserialize, Default)]
pub struct WsReplayQuery {
    /// Opt into sequenced frames and replay. Omit it to keep the legacy raw-event stream.
    last_event_id: Option<u64>,
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
    Query(query): Query<WsReplayQuery>,
) -> impl IntoResponse {
    let last_event_id = query.last_event_id;
    ws.protocols(["tuzygent"])
        .on_upgrade(move |socket| handle_socket_from(socket, state, last_event_id))
}

pub async fn handle_socket(socket: WebSocket, state: AppState) {
    handle_socket_from(socket, state, None).await
}

pub async fn handle_socket_from(socket: WebSocket, state: AppState, last_event_id: Option<u64>) {
    if let Some(last_event_id) = last_event_id {
        replay_socket(socket, state, last_event_id).await;
    } else {
        broadcast_socket(socket, state).await;
    }
}

async fn broadcast_socket(socket: WebSocket, state: AppState) {
    let (mut sender, mut receiver) = socket.split();
    let mut bus_rx = state.bus.subscribe();
    let journal = state.bus.event_journal();

    info!("🔌 WebSocket client connected to InterAgentBus stream");

    let mut send_task = tokio::spawn(async move {
        loop {
            let event = match bus_rx.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    let notice = serde_json::json!({
                        "type": "stream.lagged",
                        "skipped": skipped,
                        "oldest_available": journal.oldest_sequence(),
                    });
                    if sender
                        .send(Message::Text(notice.to_string().into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    continue;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            if let Ok(json_str) = serde_json::to_string(&event) {
                let json_str = agent_engine::process::redact_stream_text(&json_str);
                if sender.send(Message::Text(json_str.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Close(_) = msg {
                break;
            }
        }
    });

    tokio::select! {
        _ = (&mut send_task) => recv_task.abort(),
        _ = (&mut recv_task) => send_task.abort(),
    };

    info!("🔌 WebSocket client disconnected");
}

/// Sequenced stream: replay retained events after `last_event_id`, then tail.
///
/// Frames are `{"sequence":N,"event":{...}}`. A slow socket only blocks this
/// connection. The journal queue for the connection is capped, and overflow
/// is reported as `stream.lagged` instead of growing memory or stalling publishers.
async fn replay_socket(socket: WebSocket, state: AppState, last_event_id: u64) {
    let (mut sender, mut receiver) = socket.split();
    let journal = state.bus.event_journal();
    let subscription = journal.subscribe_bounded(32);
    let batch = journal.replay_after(last_event_id, 256);

    info!("🔌 WebSocket client replaying from sequence {last_event_id}");

    let mut send_task = tokio::spawn(async move {
        let mut cursor = last_event_id;
        if let Some(gap) = batch.gap {
            let notice = serde_json::json!({
                "type": "stream.lagged",
                "skipped": gap.skipped,
                "oldest_available": gap.oldest_available,
            });
            if sender
                .send(Message::Text(notice.to_string().into()))
                .await
                .is_err()
            {
                return;
            }
        }
        for event in batch.events {
            cursor = event.sequence;
            let Ok(json) = serde_json::to_string(&event) else {
                continue;
            };
            if sender.send(Message::Text(json.into())).await.is_err() {
                return;
            }
        }
        loop {
            match subscription.recv().await {
                None => break,
                Some(agent_runtime::SubscriberMessage::Event(event))
                    if event.sequence <= cursor => {}
                Some(agent_runtime::SubscriberMessage::Event(event)) => {
                    cursor = event.sequence;
                    let Ok(json) = serde_json::to_string(&event) else {
                        continue;
                    };
                    if sender.send(Message::Text(json.into())).await.is_err() {
                        break;
                    }
                }
                Some(agent_runtime::SubscriberMessage::Lagged {
                    skipped,
                    oldest_available,
                }) => {
                    let notice = serde_json::json!({
                        "type": "stream.lagged",
                        "skipped": skipped,
                        "oldest_available": oldest_available,
                    });
                    if sender
                        .send(Message::Text(notice.to_string().into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });

    let mut recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if let Message::Close(_) = msg {
                break;
            }
        }
    });

    tokio::select! {
        _ = (&mut send_task) => recv_task.abort(),
        _ = (&mut recv_task) => send_task.abort(),
    };

    info!("🔌 WebSocket replay client disconnected");
}
