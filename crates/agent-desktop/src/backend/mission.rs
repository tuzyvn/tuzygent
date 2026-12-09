use crate::backend::local::{live_log, refresh_overview, refresh_tasks};
use crate::backend::local_workflow::{build_paper_orchestra, execute_rig_goal, workflow_run};
use crate::backend::mission_ooda::run_ooda_mission;
use crate::backend::mission_store::{append_workspace_mission, capture_workspace_changes};
use crate::messages::BackendEvent;
use crate::model::{MissionMessage, MissionMode};
use crate::prefs::check_binary_in_path;
use agent_engine::{configured_engine, ComputeEngine, EngineInput, EnginesConfig};
use agent_runtime::{
    ExecutionService, InFlightSupplement, InFlightSupplementController, InterAgentBus,
    SandboxConfig, SandboxDriverKind,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct ActiveMissionHandle {
    pub cancel: Arc<AtomicBool>,
    pub supplement: Option<InFlightSupplementController>,
}

pub type ActiveMissions = Arc<Mutex<HashMap<String, ActiveMissionHandle>>>;

pub fn is_spec_binary_ready(name: &str, spec: &agent_engine::config::SingleEngineConfig) -> (bool, String) {
    match spec.kind.as_str() {
        "mock" => (true, "built-in mock".to_string()),
        "local" | "omniroute" | "openai_compatible" => (
            true,
            spec.base_url.clone().unwrap_or_else(|| "http endpoint".to_string()),
        ),
        "codex" => {
            let bin = spec.binary_path.as_deref().unwrap_or("codex");
            (check_binary_in_path(bin), bin.to_string())
        }
        "claude" | "claude_code" | "claude-code" => {
            let bin = spec.binary_path.as_deref().unwrap_or("claude");
            (check_binary_in_path(bin), bin.to_string())
        }
        "antigravity" | "agy" => {
            let bin = spec.binary_path.as_deref().unwrap_or("agy");
            (check_binary_in_path(bin), bin.to_string())
        }
        "generic" => {
            let bin = spec.binary_path.as_deref().unwrap_or(name);
            (check_binary_in_path(bin), bin.to_string())
        }
        other => (false, other.to_string()),
    }
}

pub fn is_builtin_or_spec_ready(cfg: &EnginesConfig, name: &str) -> bool {
    if let Some(spec) = cfg.engines.get(name) {
        return is_spec_binary_ready(name, spec).0;
    }
    match name.to_ascii_lowercase().as_str() {
        "antigravity" | "agy" => check_binary_in_path("agy"),
        "claude" | "claude_code" | "claude-code" => check_binary_in_path("claude"),
        "codex" => check_binary_in_path("codex"),
        "mock" => true,
        _ => false,
    }
}

pub fn resolve_ready_engine(
    workspace: &Path,
    requested: Option<&str>,
) -> anyhow::Result<(Arc<dyn ComputeEngine>, String, Option<String>)> {
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    if let Some(name) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(spec) = cfg.engines.get(name) {
            let (ok, bin) = is_spec_binary_ready(name, spec);
            if !ok {
                anyhow::bail!("Engine '{name}' cần binary '{bin}' nhưng chưa thấy trên PATH");
            }
        }
        let eng = configured_engine(&cfg, name, None).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok((eng, name.to_string(), None));
    }

    let def_name = cfg.defaults.engine.clone();
    if is_builtin_or_spec_ready(&cfg, &def_name) {
        if let Ok(eng) = configured_engine(&cfg, &def_name, None) {
            return Ok((eng, def_name, None));
        }
    }

    let mut candidates: Vec<String> = vec!["antigravity".into(), "claude".into(), "codex".into()];
    let mut extra: Vec<String> = cfg.engines.keys().cloned().collect();
    extra.sort();
    for k in extra {
        if !candidates.contains(&k) {
            candidates.push(k);
        }
    }
    for candidate in candidates {
        if is_builtin_or_spec_ready(&cfg, &candidate) {
            if let Ok(eng) = configured_engine(&cfg, &candidate, None) {
                let note = format!(
                    "[Tự động chuyển sang '{candidate}' vì mặc định '{def_name}' chưa sẵn sàng]\n"
                );
                return Ok((eng, candidate, Some(note)));
            }
        }
    }

    let mock_eng = configured_engine(&cfg, "mock", None).map_err(|e| anyhow::anyhow!("{e}"))?;
    let note = format!("[Dùng fallback 'mock' vì mặc định '{def_name}' chưa cài binary]\n");
    Ok((mock_eng, "mock".to_string(), Some(note)))
}

#[allow(clippy::too_many_arguments)]
pub async fn run_mission<F>(
    workspace: &Path,
    bus: &InterAgentBus,
    active: &ActiveMissions,
    mission_id: String,
    mode: MissionMode,
    prompt: String,
    engine_opt: Option<String>,
    persona_opt: Option<String>,
    auto_approve: bool,
    use_sandbox: bool,
    history_context: String,
    emit: F,
) where
    F: Fn(BackendEvent) + Send + Sync + Clone + 'static,
{
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut guard) = active.lock() {
        guard.insert(
            mission_id.clone(),
            ActiveMissionHandle {
                cancel: cancel.clone(),
                supplement: None,
            },
        );
    }

    let resolved_name = resolve_ready_engine(workspace, engine_opt.as_deref())
        .map(|(_, n, _)| n)
        .unwrap_or_else(|_| engine_opt.clone().unwrap_or_else(|| "auto".into()));

    let started = std::time::Instant::now();
    emit(BackendEvent::MissionStarted {
        mission_id: mission_id.clone(),
        label: mode.label().to_string(),
        engine_name: resolved_name.clone(),
    });
    emit(live_log(
        "mission.started",
        "desktop",
        format!("[{}] {}", mode.label(), prompt.chars().take(80).collect::<String>()),
    ));

    let (ok, final_output, task_id) = match mode {
        MissionMode::QuickChat => {
            run_quick_chat(workspace, &mission_id, &prompt, engine_opt.as_deref(), use_sandbox, &history_context, &cancel, emit.clone()).await
        }
        MissionMode::AutonomousOoda => {
            run_ooda_mission(workspace, bus, active, &mission_id, &prompt, engine_opt, persona_opt, auto_approve, use_sandbox, &cancel, emit.clone()).await
        }
        MissionMode::RigTeam => {
            let events = execute_rig_goal(workspace, &prompt, engine_opt.as_deref()).await;
            let mut text = String::new();
            let mut ok = false;
            for ev in events {
                if let BackendEvent::RigRunResult(ref s) = ev {
                    ok = true;
                    text = format!("Rig '{}' ({})\n{}", s.rig_name, s.status, s.operator_synthesis);
                } else if let BackendEvent::StatusMessage { ok: false, text: ref t } = ev {
                    text = t.clone();
                }
                emit(ev);
            }
            (ok, text, None)
        }
        MissionMode::PaperOrchestra => {
            let built = build_paper_orchestra("Nhiệm vụ PaperOrchestra", &prompt, 3, 0.02);
            let wf_json = match &built {
                BackendEvent::WorkflowBuilt(def) => serde_json::to_string(def).unwrap_or_default(),
                _ => String::new(),
            };
            emit(built);
            let events = workflow_run(workspace, &wf_json, 4).await;
            let mut out = String::new();
            let mut ok = false;
            for ev in events {
                if let BackendEvent::WorkflowRunResult { ref report_json, .. } = ev {
                    ok = true;
                    out = report_json.clone();
                } else if let BackendEvent::StatusMessage { ok: false, text: ref t } = ev {
                    out = t.clone();
                }
                emit(ev);
            }
            (ok, out, None)
        }
    };

    if let Ok(mut guard) = active.lock() {
        guard.remove(&mission_id);
    }

    let elapsed_ms = started.elapsed().as_millis();
    let (changed_files, diff_summary) = capture_workspace_changes(workspace).await;
    let saved_status = if ok {
        if let Some(ref tid) = task_id {
            format!("Hoàn tất ({})", &tid[..tid.len().min(8)])
        } else {
            "Hoàn tất".into()
        }
    } else {
        "Thất bại".into()
    };
    let saved = MissionMessage {
        id: mission_id.clone(),
        role: "mission".into(),
        mode,
        engine: resolved_name,
        prompt,
        output: final_output.clone(),
        status: saved_status,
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
        final_output,
        elapsed_ms,
        task_id,
        changed_files,
        diff_summary,
    });
    emit(refresh_tasks(workspace, "all").await);
    emit(refresh_overview(workspace).await);
}

#[allow(clippy::too_many_arguments)]
async fn run_quick_chat<F>(
    workspace: &Path,
    mission_id: &str,
    prompt: &str,
    engine_opt: Option<&str>,
    use_sandbox: bool,
    history_context: &str,
    cancel: &Arc<AtomicBool>,
    emit: F,
) -> (bool, String, Option<String>)
where
    F: Fn(BackendEvent) + Send + Sync + Clone + 'static,
{
    let (engine, chosen_name, fallback_note) = match resolve_ready_engine(workspace, engine_opt) {
        Ok(res) => res,
        Err(e) => return (false, format!("Không tìm thấy engine khả dụng: {e}"), None),
    };
    if let Some(note) = fallback_note {
        emit(BackendEvent::MissionChunk {
            mission_id: mission_id.to_string(),
            chunk: note,
        });
    }
    let exec = if use_sandbox {
        match ExecutionService::from_workspace(workspace) {
            Ok(s) => s,
            Err(e) => return (false, format!("ExecutionService lỗi: {e}"), None),
        }
    } else {
        ExecutionService::new(
            workspace,
            Some(SandboxConfig {
                driver: SandboxDriverKind::Host,
                // Host execution still needs the workspace's explicit opt-in.
                allow_host_execution: EnginesConfig::load_hierarchical(Some(workspace))
                    .security
                    .allow_host_sandbox,
                ..SandboxConfig::default()
            }),
            None,
        )
    };
    let mut input = EngineInput::new(prompt, workspace.to_string_lossy().as_ref());
    if !history_context.trim().is_empty() {
        input.system_context = history_context.to_string();
    }
    let mid = mission_id.to_string();
    let emit_cb = emit.clone();
    input = input.with_stream_callback(Arc::new(move |chunk: &str| {
        emit_cb(BackendEvent::MissionChunk {
            mission_id: mid.clone(),
            chunk: chunk.to_string(),
        });
    }));

    match exec.execute_cancellable(engine, &input, Some(cancel)).await {
        Ok(out) => {
            let ok = out.exit_code == 0;
            let text = if out.stdout_content.trim().is_empty() {
                format!("[Engine '{chosen_name}' exit={}]", out.exit_code)
            } else {
                out.stdout_content
            };
            (ok, text, None)
        }
        Err(e) => (false, format!("Lỗi thực thi engine '{chosen_name}': {e}"), None),
    }
}

pub async fn inject_supplement(active: &ActiveMissions, mission_id: &str, content: String) -> BackendEvent {
    let ctrl = active
        .lock()
        .ok()
        .and_then(|g| g.get(mission_id).and_then(|h| h.supplement.clone()));
    match ctrl {
        Some(c) => match c.inject(InFlightSupplement::new("operator", &content)).await {
            Ok(()) => BackendEvent::StatusMessage { ok: true, text: "Đã gửi chỉ thị bổ sung vào OODA đang chạy".into() },
            Err(e) => BackendEvent::StatusMessage { ok: false, text: format!("Không gửi được chỉ thị: {e}") },
        },
        None => BackendEvent::StatusMessage {
            ok: false,
            text: "Chỉ hỗ trợ supplement khi đang chạy chế độ OODA Tự hành".into(),
        },
    }
}

pub fn cancel_active_mission(active: &ActiveMissions, mission_id: &str) -> BackendEvent {
    if let Ok(guard) = active.lock() {
        if let Some(handle) = guard.get(mission_id) {
            handle.cancel.store(true, Ordering::SeqCst);
            return BackendEvent::StatusMessage { ok: true, text: "Đã gửi tín hiệu dừng nhiệm vụ đang chạy".into() };
        }
    }
    BackendEvent::StatusMessage { ok: false, text: "Không có nhiệm vụ nào đang chạy để dừng".into() }
}
