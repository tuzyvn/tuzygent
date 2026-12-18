use crate::backend::DesktopBackend;
use crate::messages::{BackendCommand, BackendEvent};
use crate::model::{ConnectionMode, DaemonConfig};
use crate::state::UiState;
use crate::theme::{apply_palette, install_unicode_fonts, OmarchyPalette};
use crate::ui::{handle_shortcuts, render_central_tab, render_side_nav, render_top_bar};
use eframe::egui;
use std::path::PathBuf;

/// Root `eframe::App` managing state updates, fixed AI Studio Light styling, and backend events.
pub struct TuzygentDesktopApp {
    state: UiState,
    backend: DesktopBackend,
}

impl TuzygentDesktopApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        workspace: PathBuf,
        mode: ConnectionMode,
        daemon: DaemonConfig,
    ) -> Self {
        install_unicode_fonts(&cc.egui_ctx);
        let palette = OmarchyPalette::ai_studio_light();
        apply_palette(&cc.egui_ctx, &palette);

        let backend = DesktopBackend::spawn(
            workspace.clone(),
            mode,
            daemon.clone(),
            Some(cc.egui_ctx.clone()),
        );
        backend.send(BackendCommand::RefreshOverview);
        backend.send(BackendCommand::RefreshMissions);
        backend.send(BackendCommand::RefreshTasks { filter_status: "all".into() });
        backend.send(BackendCommand::RefreshEngines);
        backend.send(BackendCommand::RefreshAccounts { probe: false });
        backend.send(BackendCommand::RefreshPersonas);
        backend.send(BackendCommand::RefreshRig);
        backend.send(BackendCommand::WorkflowBuildPaperOrchestra {
            name: "Nghiên cứu PaperOrchestra".into(),
            goal: "Tổng hợp báo cáo kỹ thuật có kiểm chứng nguồn dẫn".into(),
            max_rounds: 3,
            min_delta: 0.02,
        });

        Self {
            state: UiState::new(workspace, mode, daemon, palette),
            backend,
        }
    }

    fn drain_backend_events(&mut self) {
        while let Ok(ev) = self.backend.event_rx.try_recv() {
            match ev {
                BackendEvent::StatusMessage { ok, text } => self.state.status_banner = Some((ok, text)),
                BackendEvent::OverviewLoaded(ov) => self.state.overview = ov,
                BackendEvent::TasksLoaded(list) => self.state.tasks = list,
                BackendEvent::TaskInspected { task, result, checkpoint, review_revision } => {
                    self.state.selected_task = Some(*task);
                    self.state.selected_task_result = result;
                    self.state.selected_task_checkpoint = checkpoint;
                    self.state.selected_review_revision = review_revision;
                }
                BackendEvent::LiveEvent(entry) => {
                    if !self.state.event_paused {
                        if self.state.event_bus.len() >= 500 {
                            self.state.event_bus.remove(0);
                            if let Some(idx) = self.state.selected_event_idx {
                                self.state.selected_event_idx = idx.checked_sub(1);
                            }
                        }
                        self.state.event_bus.push(entry);
                    }
                }
                BackendEvent::WsStateChanged { connected, detail } => {
                    self.state.ws_connected = connected;
                    self.state.ws_detail = detail;
                }
                BackendEvent::RigLoaded { rig_yaml_found, rig_name, seats, targets } => {
                    self.state.rig_yaml_found = rig_yaml_found;
                    self.state.rig_name = rig_name;
                    self.state.rig_seats = seats;
                    self.state.rig_targets = targets;
                }
                BackendEvent::RigRunResult(sum) => self.state.rig_last_summary = Some(sum),
                BackendEvent::RigCoordResult(res) => self.state.rig_last_coord = Some(res),
                BackendEvent::RigSnapshotSaved { path, json } => {
                    self.state.rig_snapshot_path = path;
                    self.state.rig_snapshot_json = json;
                }
                BackendEvent::WorkflowBuilt(def) => {
                    self.state.workflow_json = serde_json::to_string_pretty(&def).unwrap_or_default();
                    self.state.workflow_parsed = Some(def);
                }
                BackendEvent::WorkflowDryRunResult(rep) => self.state.workflow_dry_run = Some(rep),
                BackendEvent::WorkflowRunResult { report_json, artifacts_count } => {
                    self.state.workflow_run_json = format!("/* artifacts: {artifacts_count} */\n{report_json}");
                }
                BackendEvent::GroundingResult(res) => self.state.grounding_result = Some(res),
                BackendEvent::RefinementResult(res) => self.state.refine_result = Some(res),
                BackendEvent::EnginesLoaded { entries, sandbox_driver } => {
                    self.state.engines = entries;
                    self.state.sandbox_driver = sandbox_driver;
                }
                BackendEvent::AccountsLoaded(accounts) => {
                    self.state.accounts = accounts;
                }
                BackendEvent::EngineProbeResult(out) => self.state.probe_output = out,
                BackendEvent::SandboxCheckResult(rep) => self.state.sandbox_report = Some(rep),
                BackendEvent::MemoryLoaded { records, retrieved_text, durable_md, structured_lessons, harness_lessons, scratchpad } => {
                    self.state.mem_records = records;
                    self.state.mem_retrieved_text = retrieved_text;
                    self.state.mem_durable_md = durable_md;
                    self.state.mem_structured = structured_lessons;
                    self.state.mem_harness = harness_lessons;
                    self.state.mem_scratchpad = scratchpad;
                }
                BackendEvent::PersonasLoaded(list) => self.state.personas = list,
                BackendEvent::GuardrailChecked(res) => self.state.guard_result = Some(res),
                BackendEvent::McpResult { response_json, tools_list } => {
                    self.state.mcp_response_json = response_json;
                    self.state.mcp_tools = tools_list;
                }
                BackendEvent::DaemonDiagnosticsLoaded { health_json, metrics_text } => {
                    self.state.daemon_health_json = health_json;
                    self.state.daemon_metrics_text = metrics_text;
                }
                BackendEvent::MissionStarted { mission_id, label, engine_name } => {
                    if let Some(m) = self.state.missions.iter_mut().find(|m| m.id == mission_id) {
                        m.status = format!("Đang chạy ({label})...");
                        if !engine_name.trim().is_empty() {
                            m.engine = engine_name;
                        }
                    }
                }
                BackendEvent::MissionChunk { mission_id, chunk } => {
                    if let Some(m) = self.state.missions.iter_mut().find(|m| m.id == mission_id) {
                        m.output.push_str(&chunk);
                    }
                }
                BackendEvent::MissionsLoaded(list) => self.state.missions = list,
                BackendEvent::MissionFinished {
                    mission_id,
                    ok,
                    final_output,
                    elapsed_ms,
                    task_id,
                    changed_files,
                    diff_summary,
                } => {
                    if let Some(m) = self.state.missions.iter_mut().find(|m| m.id == mission_id) {
                        m.running = false;
                        m.elapsed_ms = Some(elapsed_ms);
                        m.changed_files = changed_files;
                        m.diff_summary = diff_summary;
                        m.status = if ok {
                            if let Some(tid) = task_id { format!("Hoàn tất ({})", &tid[..tid.len().min(8)]) } else { "Hoàn tất".into() }
                        } else {
                            "Thất bại".into()
                        };
                        if m.output.trim().is_empty() || !ok {
                            m.output = final_output;
                        }
                    }
                    if self.state.active_mission_id.as_deref() == Some(mission_id.as_str()) {
                        self.state.active_mission_id = None;
                    }
                }
                BackendEvent::ManagedDaemonChanged { running, base_url, api_token, detail } => {
                    self.state.managed_daemon_running = running;
                    self.state.ws_detail = detail;
                    if running {
                        self.state.mode = ConnectionMode::Daemon;
                        if let Some(u) = base_url { self.state.daemon.base_url = u; }
                        if let Some(t) = api_token { self.state.daemon.api_token = t; }
                        self.backend.send(BackendCommand::RefreshOverview);
                        self.backend.send(BackendCommand::RefreshTasks { filter_status: "all".into() });
                        self.backend.send(BackendCommand::RefreshEngines);
                        self.backend.send(BackendCommand::RefreshAccounts { probe: false });
                    } else {
                        self.state.mode = ConnectionMode::Local;
                    }
                }
            }
        }
    }
}

impl eframe::App for TuzygentDesktopApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_backend_events();
        handle_shortcuts(ctx, &mut self.state, &self.backend);
        render_top_bar(ctx, &mut self.state, &self.backend);
        render_side_nav(ctx, &mut self.state, &self.backend);
        render_central_tab(ctx, &mut self.state, &self.backend);
    }
}