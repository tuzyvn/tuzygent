use crate::backend::local::{live_log, resolve_engine};
use crate::backend::mission::is_spec_binary_ready;
use crate::messages::BackendEvent;
use crate::model::EngineEntry;
use agent_engine::{EngineInput, EnginesConfig};
use agent_memory::{DurableMemoryStore, MemoryService, ScratchpadManager};
use agent_runtime::{
    verify_sandbox_plan, ExecutionService, HarnessMemoryStore, SandboxConfig, SandboxMutation,
};
use std::path::Path;

pub fn refresh_engines(workspace: &Path) -> BackendEvent {
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let mut entries: Vec<EngineEntry> = cfg
        .engines
        .iter()
        .map(|(name, spec)| {
            let (available, binary_hint) = is_spec_binary_ready(name, spec);
            EngineEntry {
                name: name.clone(),
                is_default: name == &cfg.defaults.engine,
                available,
                binary_hint: binary_hint.clone(),
                detail: format!(
                    "kind={}, model={}, bin={}",
                    spec.kind,
                    spec.model.as_deref().unwrap_or("(default)"),
                    binary_hint
                ),
            }
        })
        .collect();
    if !cfg.engines.contains_key("mock") {
        entries.push(EngineEntry {
            name: "mock".to_string(),
            is_default: cfg.defaults.engine == "mock",
            available: true,
            binary_hint: "built-in mock".to_string(),
            detail: "kind=mock, sẵn sàng thử nghiệm offline".to_string(),
        });
    }
    for (builtin_name, default_bin) in [("antigravity", "agy"), ("claude", "claude"), ("codex", "codex")] {
        if !cfg.engines.contains_key(builtin_name) {
            let ready = crate::prefs::check_binary_in_path(default_bin);
            entries.push(EngineEntry {
                name: builtin_name.to_string(),
                is_default: cfg.defaults.engine == builtin_name,
                available: ready,
                binary_hint: default_bin.to_string(),
                detail: format!("built-in cli, bin={default_bin}"),
            });
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let sandbox_driver = SandboxConfig::from_engines_config(&cfg)
        .map(|s| format!("{:?}", s.driver))
        .unwrap_or_else(|_| "unknown".to_string());
    BackendEvent::EnginesLoaded { entries, sandbox_driver }
}

pub async fn probe_engine(workspace: &Path, engine_name: &str, prompt: &str, route_hint: &str) -> Vec<BackendEvent> {
    let engine = match resolve_engine(
        workspace,
        (!engine_name.trim().is_empty()).then_some(engine_name),
        (!route_hint.trim().is_empty()).then_some(route_hint),
    ) {
        Ok(e) => e,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Không giải quyết được engine: {e}") }],
    };
    let exec = match ExecutionService::from_workspace(workspace) {
        Ok(s) => s,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("ExecutionService lỗi: {e}") }],
    };
    let input = EngineInput::new(prompt, workspace.to_string_lossy().as_ref());
    match exec.execute(engine, &input).await {
        Ok(out) => vec![
            BackendEvent::StatusMessage { ok: out.exit_code == 0, text: format!("Probe exit={}", out.exit_code) },
            live_log("engine.probe", engine_name, format!("exit={}", out.exit_code)),
            BackendEvent::EngineProbeResult(out.stdout_content),
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Probe engine lỗi: {e}") }],
    }
}

pub fn run_sandbox_check(workspace: &Path, mutation: Option<SandboxMutation>) -> BackendEvent {
    let cfg = EnginesConfig::load_hierarchical(Some(workspace));
    let sandbox_cfg = SandboxConfig::from_engines_config(&cfg).unwrap_or_default();
    let report = verify_sandbox_plan(&sandbox_cfg, workspace, mutation);
    BackendEvent::SandboxCheckResult(report)
}

pub async fn refresh_memory(workspace: &Path, project: &str, persona: &str, query: &str) -> BackendEvent {
    let p_proj = if project.trim().is_empty() { "tuzygent" } else { project.trim() };
    let p_pers = if persona.trim().is_empty() { "default" } else { persona.trim() };
    let (records, retrieved_text) = match MemoryService::open(workspace, p_proj, p_pers) {
        Ok(svc) => {
            let recs = svc.list().unwrap_or_default();
            let ret = if query.trim().is_empty() {
                String::new()
            } else {
                svc.retrieve("desktop-inspect", query).map(|r| r.text).unwrap_or_default()
            };
            (recs, ret)
        }
        Err(_) => (Vec::new(), String::new()),
    };
    let durable = DurableMemoryStore::new(workspace);
    let durable_md = tokio::fs::read_to_string(durable.memory_file()).await.unwrap_or_default();
    let structured_lessons = durable.load_structured_lessons().await.unwrap_or_default();
    let harness_lessons = HarnessMemoryStore::new(&workspace.to_string_lossy()).load_lessons().await;
    let scratchpad = ScratchpadManager::new(workspace).read().await.unwrap_or_default();
    BackendEvent::MemoryLoaded {
        records,
        retrieved_text,
        durable_md,
        structured_lessons,
        harness_lessons,
        scratchpad,
    }
}

pub async fn record_episode(
    workspace: &Path,
    project: &str,
    persona: &str,
    task_id: &str,
    content: &str,
    verified: bool,
) -> Vec<BackendEvent> {
    let Ok(svc) = MemoryService::open(workspace, project, persona) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được MemoryService".into() }];
    };
    match svc.record_episode(task_id, content, verified) {
        Ok(id) => vec![
            BackendEvent::StatusMessage { ok: true, text: format!("Đã ghi episode {id}") },
            refresh_memory(workspace, project, persona, "").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi ghi episode: {e}") }],
    }
}

pub async fn propose_lesson(
    workspace: &Path,
    project: &str,
    persona: &str,
    episode_id: &str,
    content: &str,
    conditions: &str,
) -> Vec<BackendEvent> {
    let Ok(svc) = MemoryService::open(workspace, project, persona) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được MemoryService".into() }];
    };
    match svc.propose_lesson(content, conditions, episode_id) {
        Ok(id) => vec![
            BackendEvent::StatusMessage { ok: true, text: format!("Đã đề xuất lesson {id}") },
            refresh_memory(workspace, project, persona, "").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Đề xuất lesson lỗi: {e}") }],
    }
}

pub async fn memory_lifecycle_op(
    workspace: &Path,
    project: &str,
    persona: &str,
    id: &str,
    action: &str,
) -> Vec<BackendEvent> {
    let Ok(svc) = MemoryService::open(workspace, project, persona) else {
        return vec![BackendEvent::StatusMessage { ok: false, text: "Không mở được MemoryService".into() }];
    };
    let res = match action {
        "activate" => svc.activate(id).map(|_| "Activated".to_string()),
        "reject" => svc.reject(id).map(|_| "Rejected".to_string()),
        "supersede" => svc.supersede(id).map(|_| "Superseded".to_string()),
        "publish" => svc.publish(id).map(|nid| format!("Published project knowledge {nid}")),
        "delete" => svc.delete(id).map(|_| "Deleted".to_string()),
        other => Err(anyhow::anyhow!("Hành động không hợp lệ: {other}")),
    };
    match res {
        Ok(msg) => vec![
            BackendEvent::StatusMessage { ok: true, text: msg },
            refresh_memory(workspace, project, persona, "").await,
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi thao tác memory: {e}") }],
    }
}

pub async fn save_durable_lesson(workspace: &Path, lesson: &str, scratchpad_append: Option<String>) -> Vec<BackendEvent> {
    let mut events = Vec::new();
    if !lesson.trim().is_empty() {
        if let Err(e) = DurableMemoryStore::new(workspace).save_lesson(lesson).await {
            events.push(BackendEvent::StatusMessage { ok: false, text: format!("Lưu MEMORY.md lỗi: {e}") });
        } else {
            events.push(BackendEvent::StatusMessage { ok: true, text: "Đã lưu bài học vào MEMORY.md".into() });
        }
    }
    if let Some(note) = scratchpad_append.filter(|s| !s.trim().is_empty()) {
        if let Err(e) = ScratchpadManager::new(workspace).append_log(&note).await {
            events.push(BackendEvent::StatusMessage { ok: false, text: format!("Ghi scratchpad lỗi: {e}") });
        } else if events.is_empty() {
            events.push(BackendEvent::StatusMessage { ok: true, text: "Đã ghi chú vào scratchpad.md".into() });
        }
    }
    events.push(refresh_memory(workspace, "tuzygent", "default", "").await);
    events
}
