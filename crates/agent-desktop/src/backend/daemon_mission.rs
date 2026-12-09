use crate::backend::daemon::refresh_tasks;
use crate::backend::local::live_log;
use crate::backend::mission::{self, ActiveMissions};
use crate::backend::mission_store::{append_workspace_mission, capture_workspace_changes};
use crate::messages::BackendEvent;
use crate::model::{ConnectionMode, DaemonConfig, MissionMessage, MissionMode};
use agent_runtime::InterAgentBus;
use serde_json::{json, Value};
use std::path::Path;

/// Return `true` when `mode` + `engine` have a supported endpoint on `agent-server`.
///
/// Quick chat always runs locally: the daemon no longer exposes a chat endpoint.
pub fn should_route_via_daemon(mode: MissionMode, _engine: Option<&str>) -> bool {
    match mode {
        MissionMode::AutonomousOoda => true,
        MissionMode::QuickChat | MissionMode::RigTeam | MissionMode::PaperOrchestra => false,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn dispatch_mission<F>(
    conn_mode: ConnectionMode,
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    workspace: &Path,
    bus: &InterAgentBus,
    active: &ActiveMissions,
    mission_id: String,
    mode: MissionMode,
    prompt: String,
    engine: Option<String>,
    persona_id: Option<String>,
    auto_approve: bool,
    use_sandbox: bool,
    history_context: String,
    emit: F,
) where
    F: Fn(BackendEvent) + Send + Sync + Clone + 'static,
{
    if conn_mode == ConnectionMode::Daemon && should_route_via_daemon(mode, engine.as_deref()) {
        run_mission_via_daemon(
            client,
            cfg,
            workspace,
            mission_id,
            mode,
            prompt,
            engine,
            persona_id,
            use_sandbox,
            emit,
        )
        .await;
    } else {
        if conn_mode == ConnectionMode::Daemon {
            emit(BackendEvent::MissionChunk {
                mission_id: mission_id.clone(),
                chunk: "[Daemon chưa có endpoint cho chế độ/engine này — tự chạy qua Local SDK]\n".to_string(),
            });
        }
        mission::run_mission(
            workspace,
            bus,
            active,
            mission_id,
            mode,
            prompt,
            engine,
            persona_id,
            auto_approve,
            use_sandbox,
            history_context,
            emit,
        )
        .await;
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_mission_via_daemon<F>(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    workspace: &Path,
    mission_id: String,
    mode: MissionMode,
    prompt: String,
    engine_opt: Option<String>,
    persona_id: Option<String>,
    use_sandbox: bool,
    emit: F,
) where
    F: Fn(BackendEvent) + Send + Sync + Clone + 'static,
{
    let started = std::time::Instant::now();
    let route_label = match mode {
        MissionMode::AutonomousOoda => "OODA · Daemon HTTP",
        _ => "Daemon HTTP",
    };
    let engine_display = engine_opt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("daemon-default")
        .to_string();

    emit(BackendEvent::MissionStarted {
        mission_id: mission_id.clone(),
        label: route_label.to_string(),
        engine_name: engine_display.clone(),
    });
    emit(live_log(
        "mission.daemon",
        "daemon",
        format!("[{route_label}] {}", prompt.chars().take(80).collect::<String>()),
    ));

    let (ok, output, task_id, used_engine) = match mode {
        MissionMode::AutonomousOoda => {
            call_daemon_ooda(client, cfg, workspace, &prompt, engine_opt.as_deref(), persona_id.as_deref(), use_sandbox).await
        }
        _ => (false, "Chế độ này không hỗ trợ Daemon HTTP.".to_string(), None, engine_display),
    };

    let elapsed_ms = started.elapsed().as_millis();
    let (changed_files, diff_summary) = capture_workspace_changes(workspace).await;
    let status = if ok {
        if let Some(ref tid) = task_id {
            format!("Hoàn tất · Daemon ({})", &tid[..tid.len().min(8)])
        } else {
            "Hoàn tất · Daemon".into()
        }
    } else {
        "Thất bại".into()
    };

    let saved = MissionMessage {
        id: mission_id.clone(),
        role: "daemon".into(),
        mode,
        engine: used_engine,
        prompt,
        output: output.clone(),
        status,
        running: false,
        elapsed_ms: Some(elapsed_ms),
        started_at: chrono::Utc::now().format("%Y-%m-%d %H:%M").to_string(),
        changed_files: changed_files.clone(),
        diff_summary: diff_summary.clone(),
    };
    append_workspace_mission(workspace, &saved);

    emit(BackendEvent::MissionFinished {
        mission_id,
        ok,
        final_output: output,
        elapsed_ms,
        task_id,
        changed_files,
        diff_summary,
    });
    emit(refresh_tasks(client, cfg).await);
}

async fn call_daemon_ooda(
    client: &reqwest::Client,
    cfg: &DaemonConfig,
    workspace: &Path,
    prompt: &str,
    engine_opt: Option<&str>,
    persona_id: Option<&str>,
    use_sandbox: bool,
) -> (bool, String, Option<String>, String) {
    let base = cfg.base_url.trim_end_matches('/');
    let url = format!("{base}/api/v1/tasks/run");
    let persona_path = persona_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|pid| workspace.join("personas").join(pid).to_string_lossy().into_owned());
    let mut body = json!({
        "agent_id": "desktop",
        "goal": prompt,
        "sandbox": if use_sandbox { "bubblewrap" } else { "host" },
    });
    if let Some(eng) = engine_opt.map(str::trim).filter(|s| !s.is_empty()) {
        body["engine"] = json!(eng);
    }
    if let Some(p) = persona_path {
        body["persona_path"] = json!(p);
    }

    let mut req = client.post(url).json(&body);
    if !cfg.api_token.trim().is_empty() {
        req = req.bearer_auth(cfg.api_token.trim());
    }
    match req.send().await {
        Ok(resp) => {
            let status_code = resp.status();
            let raw = resp.text().await.unwrap_or_default();
            if !status_code.is_success() {
                return (false, format!("Daemon HTTP {status_code}: {raw}"), None, engine_opt.unwrap_or("daemon").into());
            }
            let val: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
            let task_id = val.get("task_id").and_then(Value::as_str).map(String::from);
            let st = val.get("status").and_then(Value::as_str).unwrap_or("ok");
            let used = val.get("engine_used").and_then(Value::as_str).unwrap_or(engine_opt.unwrap_or("daemon")).to_string();
            let subtasks = val.get("subtasks_count").and_then(Value::as_u64).unwrap_or(0);
            let out = format!(
                "### Kết quả Daemon OODA\n\n- **Trạng thái**: `{st}`\n- **Engine**: `{used}`\n- **Task ID**: `{}`\n- **Số subtask**: `{subtasks}`",
                task_id.as_deref().unwrap_or("n/a")
            );
            (true, out, task_id, used)
        }
        Err(e) => (false, format!("Lỗi kết nối Daemon /api/v1/tasks/run: {e}"), None, engine_opt.unwrap_or("daemon").into()),
    }
}
