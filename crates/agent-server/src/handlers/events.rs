//! Live event stream with `Last-Event-ID` replay, plus the durable task-event log.
//!
//! The live cursor (`Last-Event-ID`, or `last_event_id`) addresses the in-memory
//! bus journal. It survives a client disconnect for as long as the event is still
//! inside the journal's fixed ring. The durable cursor (`after` on
//! `/api/v1/task-events`) addresses SQLite lifecycle rows and survives a process
//! restart. The two sequences are not interchangeable.

use std::convert::Infallible;

use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, Sse};
use axum::response::IntoResponse;
use axum::Json;
use futures::stream;
use serde::Deserialize;

use agent_runtime::{ReplayGap, SequencedEvent, SubscriberMessage};

use crate::state::AppState;

#[derive(Debug, Deserialize, Default)]
pub struct LiveQuery {
    last_event_id: Option<u64>,
    /// `false` returns the retained replay and closes. Default is a live tail.
    follow: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DurableQuery {
    after: Option<i64>,
    task_id: Option<String>,
    limit: Option<usize>,
}

pub async fn events_sse_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LiveQuery>,
) -> impl IntoResponse {
    let last_event_id = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .or(query.last_event_id)
        .unwrap_or(0);
    let follow = query.follow.unwrap_or(true);
    let journal = state.bus.event_journal();
    let subscription = journal.subscribe_bounded(32);
    let batch = journal.replay_after(last_event_id, 256);
    let mut cursor = batch
        .events
        .last()
        .map(|event| event.sequence)
        .unwrap_or(last_event_id);

    let mut prelude = Vec::new();
    if let Some(gap) = &batch.gap {
        prelude.push(lag_frame(gap));
    }
    for event in &batch.events {
        prelude.push(event_frame(event));
    }

    if !follow {
        return Sse::new(stream::iter(prelude)).into_response();
    }

    let buffer = prelude.len().saturating_add(32).max(1);
    let (mut tx, rx) = futures::channel::mpsc::channel(buffer);
    for frame in prelude {
        if tx.try_send(frame).is_err() {
            break;
        }
    }

    tokio::spawn(async move {
        let mut pending_lag: u64 = 0;
        let mut pending_oldest: Option<u64> = None;
        loop {
            if tx.is_closed() {
                break;
            }
            let Some(message) = subscription.recv().await else {
                break;
            };
            match message {
                SubscriberMessage::Event(event) if event.sequence <= cursor => {}
                SubscriberMessage::Event(event) => {
                    cursor = event.sequence;
                    if pending_lag > 0 {
                        match tx.try_send(lag_frame(&ReplayGap {
                            skipped: pending_lag,
                            oldest_available: pending_oldest,
                        })) {
                            Ok(()) => pending_lag = 0,
                            Err(err) if err.is_disconnected() => break,
                            Err(_) => {
                                pending_lag = pending_lag.saturating_add(1);
                                continue;
                            }
                        }
                    }
                    match tx.try_send(event_frame(&event)) {
                        Ok(()) => {}
                        Err(err) if err.is_disconnected() => break,
                        Err(_) => {
                            pending_lag = pending_lag.saturating_add(1);
                            pending_oldest = Some(event.sequence);
                        }
                    }
                }
                SubscriberMessage::Lagged {
                    skipped,
                    oldest_available,
                } => {
                    pending_lag = pending_lag.saturating_add(skipped);
                    if oldest_available.is_some() {
                        pending_oldest = oldest_available;
                    }
                }
            }
        }
    });

    Sse::new(rx).into_response()
}

pub async fn list_task_events_handler(
    State(state): State<AppState>,
    Query(query): Query<DurableQuery>,
) -> impl IntoResponse {
    let after = query.after.unwrap_or(0).max(0);
    let limit = query.limit.unwrap_or(100);
    let task_id = query.task_id.as_deref().filter(|id| !id.is_empty());
    match state
        .task_service
        .task_events_after(after, task_id, limit)
        .await
    {
        Ok(events) => (
            axum::http::StatusCode::OK,
            Json(serde_json::json!({ "events": events })),
        )
            .into_response(),
        Err(err) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": err.to_string() })),
        )
            .into_response(),
    }
}

fn event_frame(event: &SequencedEvent) -> Result<Event, Infallible> {
    let data = serde_json::to_string(event).unwrap_or_else(|_| "{}".to_string());
    Ok(Event::default()
        .id(event.sequence.to_string())
        .event(event.event.event_type.clone())
        .data(data))
}

fn lag_frame(gap: &ReplayGap) -> Result<Event, Infallible> {
    let data = serde_json::json!({
        "skipped": gap.skipped,
        "oldest_available": gap.oldest_available,
    });
    Ok(Event::default()
        .event("stream.lagged")
        .data(data.to_string()))
}
