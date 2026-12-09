use crate::backend::local::live_log;
use crate::messages::BackendEvent;
use crate::model::{
    CoordinateResultView, CoordinateStepView, GroundingLabResult, RefinementLabResult,
    SubagentTargetEntry,
};
use agent_domain::{
    discover_workspace_roster, evaluate_monotonic_gate, EvidenceItem, EvidenceRegistry,
    GroundingPolicy, GuardrailPolicy, PanelRubricScore, RefinementPolicy, RubricScore,
};
use agent_runtime::{
    CoordinateBotsRequest, CoordinationContext, CoordinationReplyMode, KernelOperator,
    OrchestratedSynthesisConfig, WorkflowDefinition, WorkflowOrchestrator,
};
use std::path::Path;
use uuid::Uuid;

pub fn refresh_rig(workspace: &Path) -> BackendEvent {
    let ws_str = workspace.to_string_lossy();
    let rig_yaml_found = workspace.join("rig.yaml").exists();
    match KernelOperator::from_workspace(&ws_str) {
        Ok(op) => {
            let seats = op.inspect_seats();
            let rig_name = op.spec.rig.name.clone();
            let targets = match discover_workspace_roster(workspace) {
                Ok((specs, _)) => specs
                    .into_iter()
                    .map(|s| SubagentTargetEntry {
                        snapshot_ref: format!("@live:{}", s.id),
                        id: s.id,
                        name: s.name,
                        description: s.description,
                        capabilities: s.capabilities,
                    })
                    .collect(),
                Err(_) => Vec::new(),
            };
            BackendEvent::RigLoaded {
                rig_yaml_found,
                rig_name,
                seats,
                targets,
            }
        }
        Err(e) => BackendEvent::StatusMessage {
            ok: false,
            text: format!("Không tải được Rig roster: {e}"),
        },
    }
}

pub fn boot_seats(workspace: &Path) -> Vec<BackendEvent> {
    let ws_str = workspace.to_string_lossy();
    match KernelOperator::from_workspace(&ws_str).and_then(|op| op.boot_seats()) {
        Ok(booted) => vec![
            BackendEvent::StatusMessage { ok: true, text: format!("Đã khởi động {} seats", booted.len()) },
            live_log("rig.boot", "kernel-operator", format!("Booted {} seats", booted.len())),
            refresh_rig(workspace),
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Boot seats lỗi: {e}") }],
    }
}

pub fn shutdown_seats(workspace: &Path) -> Vec<BackendEvent> {
    let ws_str = workspace.to_string_lossy();
    match KernelOperator::from_workspace(&ws_str).and_then(|op| op.shutdown_seats()) {
        Ok(()) => vec![
            BackendEvent::StatusMessage { ok: true, text: "Đã tắt toàn bộ seats của Rig".into() },
            live_log("rig.shutdown", "kernel-operator", "Shutdown all seats"),
            refresh_rig(workspace),
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Shutdown seats lỗi: {e}") }],
    }
}

pub async fn execute_rig_goal(workspace: &Path, goal: &str, engine_opt: Option<&str>) -> Vec<BackendEvent> {
    let ws_str = workspace.to_string_lossy();
    let op = match KernelOperator::from_workspace(&ws_str) {
        Ok(o) => o,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Rig lỗi: {e}") }],
    };
    match op.execute_goal(goal, engine_opt).await {
        Ok(summary) => vec![
            BackendEvent::StatusMessage {
                ok: true,
                text: format!("Rig '{}' hoàn tất ({} assignments)", summary.rig_name, summary.assignments.len()),
            },
            live_log("rig.goal.completed", "kernel-operator", summary.goal.clone()),
            BackendEvent::RigRunResult(summary),
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Thực thi Rig lỗi: {e}") }],
    }
}

pub async fn coordinate_rig(
    workspace: &Path,
    target_id: &str,
    goal: &str,
    max_hops: usize,
    engine_opt: Option<&str>,
) -> Vec<BackendEvent> {
    let ws_str = workspace.to_string_lossy();
    let op = match KernelOperator::from_workspace(&ws_str) {
        Ok(o) => o,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Rig lỗi: {e}") }],
    };
    let thread_id = format!("desktop-{}", Uuid::new_v4().simple());
    let ctx = CoordinationContext::new(&thread_id).with_max_depth(max_hops.clamp(1, 8) as u32);
    let req = CoordinateBotsRequest {
        caller_id: "desktop-operator".to_string(),
        bot_ids: vec![target_id.to_string()],
        instructions: goal.to_string(),
        done_when: None,
        consult: false,
        rework: false,
        reply_mode: CoordinationReplyMode::WaitAndResume,
    };
    match op.coordinate_and_resume(&req, &ctx, engine_opt).await {
        Ok(batch) => {
            let steps: Vec<CoordinateStepView> = batch
                .results
                .iter()
                .enumerate()
                .map(|(i, r)| CoordinateStepView {
                    hop_index: i + 1,
                    target_id: r.seat_id.clone(),
                    status: r.status.clone(),
                    output_preview: r.output.chars().take(240).collect(),
                })
                .collect();
            let final_summary = batch
                .caller_resume_output
                .clone()
                .or(batch.resume_prompt_for_caller.clone())
                .unwrap_or_else(|| format!("Đã phối hợp {} bot ở depth {}", batch.results.len(), batch.depth));
            let view = CoordinateResultView {
                thread_id: batch.thread_id,
                hops: steps.len(),
                cycle_detected: false,
                steps,
                final_summary,
            };
            vec![
                BackendEvent::StatusMessage { ok: true, text: format!("Coordinate tới '{}' hoàn tất", target_id) },
                live_log("rig.coordinate", "desktop-operator", format!("-> {}", target_id)),
                BackendEvent::RigCoordResult(view),
            ]
        }
        Err(e) => {
            let cycle_detected = e.to_lowercase().contains("cycle") || e.to_lowercase().contains("ancestor");
            vec![BackendEvent::StatusMessage {
                ok: false,
                text: if cycle_detected {
                    format!("Phát hiện vòng lặp/anti-cycle: {e}")
                } else {
                    format!("Coordinate lỗi: {e}")
                },
            }]
        }
    }
}

pub fn create_snapshot(workspace: &Path) -> Vec<BackendEvent> {
    let ws_str = workspace.to_string_lossy();
    let op = match KernelOperator::from_workspace(&ws_str) {
        Ok(o) => o,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Rig lỗi: {e}") }],
    };
    match op.create_snapshot() {
        Ok(snap) => {
            let path = workspace
                .join("storage/rigs/snapshots")
                .join(format!("{}.json", snap.snapshot_id));
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let path_str = path.to_string_lossy().into_owned();
            match op.save_snapshot(&snap, Some(&path_str)) {
                Ok(saved) => {
                    let json = snap.to_json().unwrap_or_default();
                    vec![
                        BackendEvent::StatusMessage { ok: true, text: format!("Đã lưu snapshot tại {saved}") },
                        BackendEvent::RigSnapshotSaved { path: saved, json },
                    ]
                }
                Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi lưu snapshot: {e}") }],
            }
        }
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Không tạo được snapshot: {e}") }],
    }
}

pub fn restore_snapshot(workspace: &Path, path: &str) -> Vec<BackendEvent> {
    let ws_str = workspace.to_string_lossy();
    let op = match KernelOperator::from_workspace(&ws_str) {
        Ok(o) => o,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("Rig lỗi: {e}") }],
    };
    match KernelOperator::load_snapshot(path).and_then(|s| op.restore_snapshot(&s)) {
        Ok(()) => vec![
            BackendEvent::StatusMessage { ok: true, text: format!("Đã khôi phục Rig từ {path}") },
            refresh_rig(workspace),
        ],
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Lỗi restore snapshot: {e}") }],
    }
}

pub fn build_paper_orchestra(name: &str, goal: &str, max_rounds: usize, min_delta: f64) -> BackendEvent {
    let mut cfg = OrchestratedSynthesisConfig {
        name: name.to_string(),
        goal_prompt: goal.to_string(),
        refinement_policy: RefinementPolicy::default().with_max_rounds(max_rounds.max(1)),
        ..Default::default()
    };
    cfg.refinement_policy.min_overall_improvement = min_delta.max(0.0);
    let def = WorkflowDefinition::orchestrated_synthesis(cfg);
    BackendEvent::WorkflowBuilt(def)
}

pub fn workflow_dry_run(workspace: &Path, json: &str) -> BackendEvent {
    let wf: WorkflowDefinition = match serde_json::from_str(json) {
        Ok(w) => w,
        Err(e) => return BackendEvent::StatusMessage { ok: false, text: format!("JSON workflow không hợp lệ: {e}") },
    };
    let ws_str = workspace.to_string_lossy();
    let orch = WorkflowOrchestrator::new(&ws_str, &ws_str);
    let policy = GuardrailPolicy::default_enterprise();
    BackendEvent::WorkflowDryRunResult(orch.dry_run(&wf, Some(&policy)))
}

pub async fn workflow_run(workspace: &Path, json: &str, max_parallel: usize) -> Vec<BackendEvent> {
    let wf: WorkflowDefinition = match serde_json::from_str(json) {
        Ok(w) => w,
        Err(e) => return vec![BackendEvent::StatusMessage { ok: false, text: format!("JSON workflow không hợp lệ: {e}") }],
    };
    let ws_str = workspace.to_string_lossy();
    let personas_dir = workspace.join("personas").to_string_lossy().into_owned();
    let orch = WorkflowOrchestrator::new(&ws_str, &personas_dir).with_max_parallelism(max_parallel.clamp(1, 16));
    match orch.execute_workflow(&wf, Some(serde_json::json!({"trigger": "desktop-ui"})), "desktop-ui").await {
        Ok(report) => {
            let report_json = serde_json::to_string_pretty(&report).unwrap_or_else(|e| e.to_string());
            let artifacts_count = serde_json::to_value(&report)
                .ok()
                .and_then(|v| v.get("node_outputs").and_then(|m| m.as_object()).map(|o| o.len()))
                .unwrap_or(0);
            vec![
                BackendEvent::StatusMessage { ok: true, text: format!("Workflow '{}' chạy thành công", wf.name) },
                live_log("workflow.completed", "workflow-dag", wf.name),
                BackendEvent::WorkflowRunResult { report_json, artifacts_count },
            ]
        }
        Err(e) => vec![BackendEvent::StatusMessage { ok: false, text: format!("Chạy workflow lỗi: {e}") }],
    }
}

pub fn run_grounding_check(content: &str, evidence_raw: &str) -> BackendEvent {
    let mut items = Vec::new();
    for line in evidence_raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        let id = parts.first().copied().unwrap_or(trimmed);
        let title = parts.get(1).copied().unwrap_or(id);
        let mut item = EvidenceItem::new(id, title);
        if let Some(yr) = parts.get(2).and_then(|s| s.parse::<i32>().ok()) {
            item = item.with_published_year(yr);
        }
        items.push(item);
    }
    let reg = EvidenceRegistry::from_verified_items(items);
    let report = reg.audit_artifact(content, &GroundingPolicy::default());
    let report_json = serde_json::to_string_pretty(&report).unwrap_or_default();
    BackendEvent::GroundingResult(GroundingLabResult {
        passed: report.passed,
        total_candidates: report.total_verified_items,
        verified_count: report.cited_verified_keys.len(),
        unverified_refs: report.unverified_cited_keys,
        report_json,
    })
}

pub fn run_refinement_gate(r1: f64, r2: f64, min_delta: f64, max_rounds: usize) -> BackendEvent {
    let best = PanelRubricScore::aggregate(vec![RubricScore::new(r1).with_reviewer_id("critic-1")])
        .unwrap_or(PanelRubricScore {
            overall: r1,
            sub_axes: Default::default(),
            merged_feedback: vec![],
            hard_violations: vec![],
            reviewer_scores: vec![],
        });
    let cand = PanelRubricScore::aggregate(vec![RubricScore::new(r2).with_reviewer_id("critic-1")])
        .unwrap_or(PanelRubricScore {
            overall: r2,
            sub_axes: Default::default(),
            merged_feedback: vec![],
            hard_violations: vec![],
            reviewer_scores: vec![],
        });
    let mut policy = RefinementPolicy::default().with_max_rounds(max_rounds.max(1));
    policy.min_overall_improvement = min_delta.max(0.0);
    let decision = evaluate_monotonic_gate(&best, &cand, &policy);
    let accepted = decision.is_accepted();
    let report_json = serde_json::to_string_pretty(&decision).unwrap_or_default();
    let reason = format!("{decision:?}");
    BackendEvent::RefinementResult(RefinementLabResult {
        accepted,
        score_delta: r2 - r1,
        reason,
        report_json,
    })
}
