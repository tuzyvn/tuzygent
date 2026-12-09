use crate::messages::BackendEvent;
use crate::model::{DaemonConfig, LiveEventEntry};
use agent_domain::InterAgentEvent;
use futures::StreamExt;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;

pub async fn fetch_diagnostics(client: &reqwest::Client, cfg: &DaemonConfig) -> BackendEvent {
    let b = cfg.base_url.trim_end_matches('/');
    let health_json = match client.get(format!("{b}/health")).send().await {
        Ok(r) => r.text().await.unwrap_or_else(|e| format!("Read error: {e}")),
        Err(e) => format!("Error: {e}"),
    };
    let metrics_text = match client.get(format!("{b}/metrics")).send().await {
        Ok(r) => r.text().await.unwrap_or_else(|e| format!("Read error: {e}")),
        Err(e) => format!("Error: {e}"),
    };
    BackendEvent::DaemonDiagnosticsLoaded { health_json, metrics_text }
}

pub async fn run_ws_listener<F>(cfg: DaemonConfig, mut emit: F)
where
    F: FnMut(BackendEvent) + Send,
{
    let b = cfg.base_url.trim_end_matches('/');
    let ws_url = if let Some(rest) = b.strip_prefix("https://") {
        format!("wss://{rest}/api/v1/ws")
    } else if let Some(rest) = b.strip_prefix("http://") {
        format!("ws://{rest}/api/v1/ws")
    } else {
        format!("ws://{b}/api/v1/ws")
    };

    let Ok(mut req) = ws_url.clone().into_client_request() else {
        emit(BackendEvent::WsStateChanged { connected: false, detail: "URL WS không hợp lệ".into() });
        return;
    };
    let proto = if cfg.api_token.trim().is_empty() {
        "tuzygent".to_string()
    } else {
        format!("tuzygent, {}", cfg.api_token.trim())
    };
    if let Ok(hv) = HeaderValue::from_str(&proto) {
        req.headers_mut().insert("Sec-WebSocket-Protocol", hv);
    }

    match tokio_tungstenite::connect_async(req).await {
        Ok((mut stream, _)) => {
            emit(BackendEvent::WsStateChanged { connected: true, detail: ws_url });
            while let Some(msg) = stream.next().await {
                match msg {
                    Ok(Message::Text(txt)) => emit(parse_ws_text(&txt)),
                    Ok(Message::Close(_)) => break,
                    Err(e) => {
                        emit(BackendEvent::WsStateChanged { connected: false, detail: format!("WS lỗi: {e}") });
                        return;
                    }
                    _ => {}
                }
            }
            emit(BackendEvent::WsStateChanged { connected: false, detail: "WS đã ngắt kết nối".into() });
        }
        Err(e) => {
            emit(BackendEvent::WsStateChanged { connected: false, detail: format!("WS connect failed: {e}") });
        }
    }
}

fn parse_ws_text(txt: &str) -> BackendEvent {
    if let Ok(evt) = serde_json::from_str::<InterAgentEvent>(txt) {
        let payload_json = serde_json::to_string_pretty(&evt.payload).unwrap_or_default();
        return BackendEvent::LiveEvent(LiveEventEntry {
            time: evt.time.format("%H:%M:%S").to_string(),
            event_type: evt.event_type.clone(),
            source: evt.source,
            from_agent: evt.from_agent.0,
            to_agent: evt.to_agent.map(|a| a.0).unwrap_or_default(),
            summary: evt.event_type,
            payload_json,
        });
    }
    BackendEvent::LiveEvent(LiveEventEntry {
        time: chrono::Utc::now().format("%H:%M:%S").to_string(),
        event_type: "daemon.ws.frame".to_string(),
        source: "daemon".to_string(),
        from_agent: "daemon".to_string(),
        to_agent: String::new(),
        summary: txt.chars().take(120).collect(),
        payload_json: txt.to_string(),
    })
}
