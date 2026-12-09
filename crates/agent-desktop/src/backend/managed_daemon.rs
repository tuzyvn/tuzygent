use crate::messages::BackendEvent;
use crate::model::{ConnectionMode, DaemonConfig};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::Sender;
use tokio::process::{Child, Command};
use uuid::Uuid;

pub fn find_agent_server_binary(workspace: &Path) -> Option<PathBuf> {
    let mut candidates = vec![
        workspace.join("target/release/agent-server"),
        workspace.join("target/debug/agent-server"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        candidates.push(h.join(".cargo/bin/agent-server"));
        candidates.push(h.join(".local/bin/agent-server"));
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("agent-server"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn parse_port_from_url(base_url: &str) -> u16 {
    let trimmed = base_url.trim().trim_end_matches('/');
    let host_port = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed)
        .split('/')
        .next()
        .unwrap_or_default();
    host_port
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(8080)
}

pub async fn spawn_managed_daemon(
    workspace: &Path,
    requested_url: &str,
    existing_token: &str,
) -> anyhow::Result<(Child, String, String)> {
    let bin = find_agent_server_binary(workspace)
        .ok_or_else(|| anyhow::anyhow!("Không tìm thấy binary `agent-server` trong target/ hoặc ~/.cargo/bin"))?;
    let port = parse_port_from_url(requested_url);
    let token = if existing_token.trim().is_empty() {
        format!("tuzygent-{}", Uuid::new_v4().simple())
    } else {
        existing_token.trim().to_string()
    };

    let mut child = Command::new(&bin)
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--workspace")
        .arg(workspace)
        .arg("--api-token")
        .arg(&token)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| anyhow::anyhow!("Không khởi động được {}: {e}", bin.display()))?;

    let base_url = format!("http://127.0.0.1:{port}");
    let health_url = format!("{base_url}/health");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(500))
        .build()?;

    for _ in 0..30 {
        if let Ok(Some(status)) = child.try_wait() {
            anyhow::bail!("agent-server thoát sớm với mã {status}");
        }
        if let Ok(resp) = client.get(&health_url).send().await {
            if resp.status().is_success() {
                return Ok((child, base_url, token));
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }

    let _ = child.kill().await;
    anyhow::bail!("Quá thời gian chờ agent-server phản hồi tại {health_url}");
}

pub async fn handle_start_daemon(
    ws: &Path,
    mode: &mut ConnectionMode,
    dcfg: &mut DaemonConfig,
    child_slot: &mut Option<Child>,
    tx: &Sender<BackendEvent>,
) -> bool {
    if child_slot.is_some() {
        let _ = tx.send(BackendEvent::StatusMessage { ok: true, text: "Daemon nội bộ đang chạy sẵn".into() });
        return false;
    }
    match spawn_managed_daemon(ws, &dcfg.base_url, &dcfg.api_token).await {
        Ok((child, base_url, token)) => {
            *child_slot = Some(child);
            *mode = ConnectionMode::Daemon;
            *dcfg = DaemonConfig { base_url: base_url.clone(), api_token: token.clone() };
            let _ = tx.send(BackendEvent::ManagedDaemonChanged {
                running: true, base_url: Some(base_url.clone()), api_token: Some(token), detail: format!("Daemon: {base_url}"),
            });
            let _ = tx.send(BackendEvent::StatusMessage { ok: true, text: format!("Đã khởi động agent-server tại {base_url}") });
            true
        }
        Err(e) => {
            let _ = tx.send(BackendEvent::StatusMessage { ok: false, text: format!("Khởi động Daemon lỗi: {e}") });
            false
        }
    }
}

pub async fn handle_stop_daemon(
    mode: &mut ConnectionMode,
    child_slot: &mut Option<Child>,
    tx: &Sender<BackendEvent>,
) {
    if let Some(mut c) = child_slot.take() {
        let _ = c.kill().await;
    }
    *mode = ConnectionMode::Local;
    let _ = tx.send(BackendEvent::ManagedDaemonChanged {
        running: false, base_url: None, api_token: None, detail: "Daemon đã dừng".into(),
    });
}
