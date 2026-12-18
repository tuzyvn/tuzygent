use agent_core::prelude::*;
use agent_desktop::backend::{
    daemon, daemon_mission, daemon_ws, local, local_ops, local_security, local_workflow,
    managed_daemon, mission, mission_ooda, mission_store,
};
use agent_desktop::messages::BackendEvent;
use agent_desktop::model::{DaemonConfig, MissionMessage, MissionMode};
use agent_desktop::prefs::{check_binary_in_path, load_prefs_from, save_prefs_to, DesktopPrefs};
use agent_desktop::theme::{contrast_ratio, parse_colors_toml, OmarchyPalette};
use agent_desktop::ui::components::compute_dag_layout;
use agent_desktop::ui::markdown::{parse_markdown_blocks, MdBlock};
use agent_domain::{discover_workspace_roster, Priority};
use agent_runtime::{InterAgentBus, SandboxMutation, SqliteTaskStore, TaskService, TaskStore};
use agent_server::{build_app, AppState, AuthState};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

fn make_temp_workspace(prefix: &str) -> Result<PathBuf, std::io::Error> {
    let dir = std::env::temp_dir().join(format!("{prefix}_{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("tuzygent.toml"),
        "[defaults]\nengine = \"mock\"\nsandbox_driver = \"host\"\n\n[security]\nallow_host_sandbox = true\n\n[engines.mock]\nkind = \"mock\"\n",
    )?;
    Ok(dir)
}

#[test]
fn theme_parse_colors_toml_handles_omarchy_keys_and_defaults() {
    let toml = r##"
accent = "#12AB34"
background = "#101418"
foreground = "#F1F2F3"
color1 = "#E05050"
color2 = "#40C060"
"##;
    let p = parse_colors_toml(toml);
    assert_eq!(p.accent, eframe::egui::Color32::from_rgb(0x12, 0xAB, 0x34));
    assert_eq!(p.background, eframe::egui::Color32::from_rgb(0x10, 0x14, 0x18));
    assert_eq!(p.foreground, eframe::egui::Color32::from_rgb(0xF1, 0xF2, 0xF3));
    assert_eq!(p.danger, eframe::egui::Color32::from_rgb(0xE0, 0x50, 0x50));
    assert_eq!(p.success, eframe::egui::Color32::from_rgb(0x40, 0xC0, 0x60));

    let empty = parse_colors_toml("not toml ====");
    assert_eq!(empty.accent, eframe::egui::Color32::from_rgb(0xFF, 0xD6, 0x0A));
}

#[test]
fn ai_studio_light_palette_meets_wcag_aa_contrast() {
    let p = OmarchyPalette::ai_studio_light();
    assert_eq!(p.background, eframe::egui::Color32::from_rgb(0xF1, 0xF5, 0xF9));
    assert_eq!(p.surface, eframe::egui::Color32::WHITE);
    assert_eq!(p.accent, eframe::egui::Color32::from_rgb(0x4F, 0x46, 0xE5));
    assert!(contrast_ratio(p.foreground, p.surface) >= 7.0);
    assert!(contrast_ratio(p.muted, p.surface) >= 4.5);
    assert!(contrast_ratio(p.on_accent, p.accent) >= 4.5);
    assert!(contrast_ratio(p.success, p.success_soft) >= 4.5);
    assert!(contrast_ratio(p.warning, p.warning_soft) >= 4.5);
    assert!(contrast_ratio(p.danger, p.danger_soft) >= 4.5);
    assert!(contrast_ratio(p.info, p.info_soft) >= 4.5);
}

#[test]
fn markdown_parser_extracts_headings_lists_quotes_and_fenced_code_blocks() {
    let src = "# Tiêu đề\n\nĐoạn **chữ đậm** và `code`.\n\n- Mục một\n1. Mục hai\n\n> Ghi chú\n\n```rust\nfn main() {}\n```\n\n```bash\necho streaming";
    let blocks = parse_markdown_blocks(src);
    assert!(matches!(&blocks[0], MdBlock::Heading { level: 1, text } if text == "Tiêu đề"));
    assert!(matches!(&blocks[1], MdBlock::Paragraph(t) if t.contains("**chữ đậm**")));
    assert!(matches!(&blocks[2], MdBlock::ListItem { bullet, .. } if bullet == "•"));
    assert!(matches!(&blocks[3], MdBlock::ListItem { bullet, .. } if bullet == "1."));
    assert!(matches!(&blocks[4], MdBlock::Quote(q) if q == "Ghi chú"));
    assert!(matches!(&blocks[5], MdBlock::Code { lang, code } if lang == "rust" && code == "fn main() {}"));
    assert!(matches!(&blocks[6], MdBlock::Code { lang, code } if lang == "bash" && code == "echo streaming"));
}

#[test]
fn dag_layout_places_paper_orchestra_nodes_monotonically_across_layers() {
    let ev = local_workflow::build_paper_orchestra("Paper", "Synthesize", 3, 0.02);
    let BackendEvent::WorkflowBuilt(def) = ev else {
        panic!("expected WorkflowBuilt event");
    };
    let positions = compute_dag_layout(&def);
    assert_eq!(positions.len(), def.nodes.len());
    let trigger = positions.iter().find(|n| n.id == "trigger").expect("trigger node");
    let outline = positions.iter().find(|n| n.id == "outline").expect("outline node");
    let refine = positions.iter().find(|n| n.node_type == "refinementNode").expect("refinement node");
    assert!(trigger.layer < outline.layer);
    assert!(outline.layer < refine.layer);
    assert!(trigger.x < refine.x);
}

#[tokio::test]
async fn local_sdk_backend_workflow_tasks_rig_memory_guardrail_mcp() -> Result<(), Box<dyn std::error::Error>> {
    let ws = make_temp_workspace("desktop_local_sdk")?;
    std::fs::create_dir_all(ws.join("agents"))?;
    std::fs::write(
        ws.join("agents/researcher.md"),
        "---\nname: Researcher Bot\ndescription: Finds citations\ncapabilities:\n  - research\n  - search\n---\nResearch systematically.\n",
    )?;
    std::fs::create_dir_all(ws.join("personas/analyst"))?;
    std::fs::write(
        ws.join("personas/analyst/IDENTITY.md"),
        "# Analyst\n- **Agent ID**: analyst\n- **Title**: Principal Analyst\n- **Primary Domain**: Engineering\n",
    )?;

    // 1. Engines & Sandbox Self-Check (clean vs regression mutation)
    assert!(matches!(local_ops::refresh_engines(&ws), BackendEvent::EnginesLoaded { .. }));
    let clean_sb = local_ops::run_sandbox_check(&ws, None);
    let mut_sb = local_ops::run_sandbox_check(&ws, Some(SandboxMutation::BindRoot));
    assert!(matches!(clean_sb, BackendEvent::SandboxCheckResult(_)));
    if let BackendEvent::SandboxCheckResult(rep) = mut_sb {
        assert!(!rep.passed);
    }

    // 2. PaperOrchestra Dry-Run + Grounding Lab + Refinement Gate
    let BackendEvent::WorkflowBuilt(wf_def) = local_workflow::build_paper_orchestra("P1", "Goal", 3, 0.02) else {
        panic!("expected WorkflowBuilt");
    };
    let wf_json = serde_json::to_string(&wf_def)?;
    if let BackendEvent::WorkflowDryRunResult(dry) = local_workflow::workflow_dry_run(&ws, &wf_json) {
        assert!(dry.valid, "dry run warnings/errors: {:?}", dry.errors);
    } else {
        panic!("expected dry run result");
    }

    if let BackendEvent::GroundingResult(g) = local_workflow::run_grounding_check(
        "Cites [@paper_2025] and fake [@hallucinated_ref].",
        "paper_2025 | Grounded Paper | 2025",
    ) {
        assert!(!g.passed);
        assert_eq!(g.unverified_refs, vec!["hallucinated_ref".to_string()]);
    }
    if let BackendEvent::RefinementResult(r) = local_workflow::run_refinement_gate(0.80, 0.75, 0.01, 3) {
        assert!(!r.accepted);
    }

    // 3. Engine Probe + Tasks Queued + Checkpoint + Inspect + Replay + Fork
    let bus = InterAgentBus::new(32);
    let probe_ev = local_ops::probe_engine(&ws, "mock", "Ping", "planner").await;
    assert!(probe_ev.iter().any(|e| matches!(e, BackendEvent::EngineProbeResult(s) if !s.is_empty())));

    let sub_events = local::submit_task(
        &ws, &bus, "Build MVP".into(), "Create sample summary".into(),
        Priority::High, Some("mock".into()), None, Some("idem-local-01".into()), false,
    ).await;
    let listed = sub_events.iter().find_map(|e| match e {
        BackendEvent::TasksLoaded(list) => list.first().cloned(),
        _ => None,
    }).unwrap_or_else(|| panic!("expected queued task in TasksLoaded, got: {sub_events:?}"));
    let task_id = listed.id.0.clone();

    let store = SqliteTaskStore::new(&ws)?;
    let mut seeded = listed;
    let mut st1 = agent_domain::SubTask::new("step-1", "Step 1", "echo ok", "none");
    st1.status = agent_domain::TaskStatus::Completed;
    st1.output_excerpt = Some("step-1 ok".into());
    seeded.subtasks.push(st1);
    store.save_task(&seeded).await?;
    store.save_checkpoint(&seeded.id, &seeded.subtasks).await?;

    let insp_events = local::inspect_task(&ws, &task_id).await;
    assert!(insp_events.iter().any(|e| matches!(e, BackendEvent::TaskInspected { .. })));

    let fork_events = local::fork_task(&ws, &task_id, Some(1), Some("Forked Branch".into()), None, false).await;
    assert!(fork_events.iter().any(|e| matches!(e, BackendEvent::TasksLoaded(v) if v.len() == 2)));

    // 4. Rig targets + Coordinate anti-cycle
    let (roster, _) = discover_workspace_roster(&ws).map_err(std::io::Error::other)?;
    assert!(!roster.is_empty());
    assert!(matches!(local_workflow::refresh_rig(&ws), BackendEvent::RigLoaded { .. }));

    // 5. MemoryService lifecycle & Durable
    let rec_ev = local_ops::record_episode(&ws, "proj", "default", "t1", "cargo test passed with offline cache", true).await;
    assert!(rec_ev.iter().any(|e| matches!(e, BackendEvent::StatusMessage { ok: true, .. })));
    let dur_ev = local_ops::save_durable_lesson(&ws, "Always test offline builds", Some("Check clippy".into())).await;
    assert!(dur_ev.iter().any(|e| matches!(e, BackendEvent::MemoryLoaded { .. })));

    // 6. Personas + Guardrail / Redact / Provenance + Overview + MCP
    assert!(matches!(local::refresh_overview(&ws).await, BackendEvent::OverviewLoaded(_)));
    if let BackendEvent::PersonasLoaded(list) = local_security::refresh_personas(&ws).await {
        assert_eq!(list.len(), 1);
    }
    if let BackendEvent::GuardrailChecked(g) = local_security::run_guardrail_check("rm -rf /tmp/x", "token=sk-1234567890abcdef", "bot", "log", "information_only") {
        assert!(!g.command_allowed);
        assert!(g.redacted_text.contains("redacted"));
    }
    if let BackendEvent::McpResult { response_json, tools_list } = local_security::handle_mcp_raw(&ws, r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#) {
        assert!(response_json.contains("tuzygent_rig_list_targets"));
        assert_eq!(tools_list.len(), 2);
    }

    let _ = std::fs::remove_dir_all(&ws);
    Ok(())
}

#[tokio::test]
async fn hybrid_daemon_rest_and_websocket_stream_work_against_live_server() -> Result<(), Box<dyn std::error::Error>> {
    let ws = make_temp_workspace("desktop_daemon")?;
    std::fs::write(
        ws.join("tuzygent.toml"),
        r#"[defaults]
engine = "mock"
sandbox_driver = "host"

[security]
allow_host_sandbox = true

[engines.mock]
kind = "mock"

[engines.ooda_echo]
kind = "generic"
binary_path = "bash"
args = ["-c", "if echo \"$1\" | grep -qiE 'Architect|JSON'; then printf '[{\"id\":\"ST-1\",\"title\":\"Step 1\",\"command_or_prompt\":\"echo done\",\"expected_verification\":\"cmd: true\"}]'; else printf 'OODA step executed OK'; fi", "ooda_echo", "{prompt}"]
output_parser = "raw"
"#,
    )?;
    let bus = InterAgentBus::new(32);
    let task_store = Arc::new(SqliteTaskStore::memory()?);
    let task_service = Arc::new(TaskService::new(task_store, &ws, 2, None, None));

    let app = build_app(
        AppState {
            supervisor: Arc::new(AgentSupervisor::new(bus.clone())),
            bus: bus.clone(),
            workspace: ws.to_string_lossy().into_owned(),
            task_service,
            metrics: Arc::new(agent_server::metrics::ResilientMetricsService::default()),
        },
        AuthState::new(Arc::new("desktop-test-token".into()), vec![]),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let cfg = DaemonConfig {
        base_url: format!("http://{addr}"),
        api_token: "desktop-test-token".to_string(),
    };
    let client = reqwest::Client::new();

    if let BackendEvent::OverviewLoaded(ov) = daemon::fetch_overview(&client, &cfg).await {
        assert_eq!(ov.health_ok, Some(true));
    } else {
        panic!("expected OverviewLoaded");
    }

    // Task Submit -> Refresh -> Inspect -> Cancel via Daemon REST
    let sub_ev = daemon::submit_task(
        &client,
        &cfg,
        daemon::RemoteTaskSubmit {
            title: "Daemon Queued Task",
            goal: "Verify remote REST submit",
            priority: Priority::High,
            engine: Some("mock"),
            idem_key: Some("idem-desktop-01"),
            run_immediately: false,
        },
    )
    .await;
    assert!(sub_ev.iter().any(|e| matches!(e, BackendEvent::StatusMessage { ok: true, .. })));
    let BackendEvent::TasksLoaded(remote_tasks) = daemon::refresh_tasks(&client, &cfg).await else {
        panic!("expected TasksLoaded from daemon");
    };
    assert_eq!(remote_tasks.len(), 1);
    let remote_id = remote_tasks[0].id.0.clone();
    let insp_ev = daemon::inspect_task(&client, &cfg, &remote_id).await;
    assert!(insp_ev.iter().any(|e| matches!(e, BackendEvent::TaskInspected { .. })));
    let cancel_ev = daemon::task_action(&client, &cfg, &remote_id, "cancel", None).await;
    // The daemon worker may finish the mock task before the cancel arrives; both outcomes
    // prove the cancel route round-trips.
    assert!(
        cancel_ev.iter().any(|e| matches!(
            e,
            BackendEvent::StatusMessage { ok, text }
                if *ok || text.contains("Cannot cancel a finished task")
        )),
        "unexpected cancel response: {cancel_ev:?}"
    );

    let (ws_tx, mut ws_rx) = mpsc::unbounded_channel::<BackendEvent>();
    let cfg_ws = cfg.clone();
    let ws_task = tokio::spawn(async move {
        daemon_ws::run_ws_listener(cfg_ws, |ev| {
            let _ = ws_tx.send(ev);
        }).await;
    });

    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut connected = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(ev)) = tokio::time::timeout(std::time::Duration::from_millis(200), ws_rx.recv()).await {
            if matches!(ev, BackendEvent::WsStateChanged { connected: true, .. }) {
                connected = true;
                break;
            }
        }
    }
    assert!(connected, "expected live WS handshake to succeed");

    let _ = bus.publish(InterAgentEvent::new(
        AgentId("coordinator".into()),
        Some(AgentId("worker".into())),
        "desktop.ws.ping",
        serde_json::json!({"ok": true}),
    ));

    let mut got_event = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(BackendEvent::LiveEvent(entry))) =
            tokio::time::timeout(std::time::Duration::from_millis(250), ws_rx.recv()).await
        {
            if entry.event_type == "desktop.ws.ping" {
                got_event = true;
                break;
            }
        }
    }
    assert!(got_event, "expected InterAgentEvent over WebSocket stream");

    // Daemon Mission routing: OODA & Claude/Codex QuickChat go over HTTP; Antigravity/Rig fallback locally
    assert!(daemon_mission::should_route_via_daemon(MissionMode::AutonomousOoda, None));
    assert!(!daemon_mission::should_route_via_daemon(MissionMode::QuickChat, Some("claude")));
    assert!(!daemon_mission::should_route_via_daemon(MissionMode::QuickChat, Some("antigravity")));
    assert!(!daemon_mission::should_route_via_daemon(MissionMode::RigTeam, None));

    let daemon_evs = std::sync::Arc::new(std::sync::Mutex::new(Vec::<BackendEvent>::new()));
    let devs_clone = daemon_evs.clone();
    daemon_mission::run_mission_via_daemon(
        &client,
        &cfg,
        &ws,
        "m-daemon-1".into(),
        MissionMode::AutonomousOoda,
        "Verify daemon OODA endpoint".into(),
        Some("ooda_echo".into()),
        None,
        false,
        move |ev| {
            if let Ok(mut g) = devs_clone.lock() {
                g.push(ev);
            }
        },
    )
    .await;
    let captured_daemon = daemon_evs.lock().expect("lock daemon mission events").clone();
    assert!(
        captured_daemon.iter().any(|e| matches!(e, BackendEvent::MissionStarted { label, .. } if label.contains("Daemon"))),
        "expected Daemon MissionStarted, got: {captured_daemon:?}"
    );
    assert!(
        captured_daemon.iter().any(|e| matches!(e, BackendEvent::MissionFinished { ok: true, task_id: Some(_), .. })),
        "expected Daemon MissionFinished ok with task_id, got: {captured_daemon:?}"
    );

    ws_task.abort();
    srv.abort();
    let _ = std::fs::remove_dir_all(&ws);
    Ok(())
}

#[test]
fn prefs_save_and_load_roundtrip_and_binary_probe() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("desktop_prefs_{}", uuid::Uuid::new_v4().simple()));
    let path = dir.join("desktop.toml");
    let prefs = DesktopPrefs {
        last_workspace: Some(PathBuf::from("/tmp/example-ws")),
        server_url: Some("http://127.0.0.1:9090".into()),
    };
    save_prefs_to(&path, &prefs)?;
    let loaded = load_prefs_from(&path);
    assert_eq!(loaded, prefs);
    assert_eq!(managed_daemon::parse_port_from_url("http://127.0.0.1:9090"), 9090);
    assert!(check_binary_in_path("bash"));
    assert!(!check_binary_in_path("definitely_nonexistent_binary_9988"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn engine_readiness_and_mission_streaming_and_dispatch_work() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("desktop_mission_{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("tuzygent.toml"),
        r#"[defaults]
engine = "missing_default"
sandbox_driver = "host"

[security]
allow_host_sandbox = true

[engines.missing_default]
kind = "generic"
binary_path = "nonexistent-cli-bin-xyz"

[engines.fast_echo]
kind = "generic"
binary_path = "bash"
args = ["-c", "printf '[FastEcho] %s\\n' \"$1\"", "fast_echo", "{prompt}"]
output_parser = "raw"

[engines.ooda_echo]
kind = "generic"
binary_path = "bash"
args = ["-c", "if echo \"$1\" | grep -qiE 'Architect|JSON'; then printf '[{\"id\":\"ST-1\",\"title\":\"Step 1\",\"command_or_prompt\":\"echo done\",\"expected_verification\":\"cmd: true\"}]'; else printf 'OODA step executed OK'; fi", "ooda_echo", "{prompt}"]
output_parser = "raw"
"#,
    )?;

    let BackendEvent::EnginesLoaded { entries, .. } = local_ops::refresh_engines(&dir) else {
        panic!("expected EnginesLoaded");
    };
    let fast = entries.iter().find(|e| e.name == "fast_echo").expect("fast_echo entry");
    let missing = entries.iter().find(|e| e.name == "missing_default").expect("missing entry");
    let mock_entry = entries.iter().find(|e| e.name == "mock").expect("fallback mock entry");
    assert!(fast.available);
    assert!(!missing.available);
    assert!(mock_entry.available);

    // QuickChat with auto-fallback or explicit fast_echo should stream and succeed
    let bus = InterAgentBus::new(32);
    let active: mission::ActiveMissions = std::sync::Arc::new(std::sync::Mutex::new(Default::default()));
    let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<BackendEvent>::new()));
    let cap_clone = captured.clone();
    mission::run_mission(
        &dir,
        &bus,
        &active,
        "m-1".into(),
        MissionMode::QuickChat,
        "Hello Mission".into(),
        Some("fast_echo".into()),
        None,
        true,
        false,
        String::new(),
        move |ev| {
            if let Ok(mut g) = cap_clone.lock() {
                g.push(ev);
            }
        },
    )
    .await;

    let evs = captured.lock().expect("lock captured events").clone();
    assert!(evs.iter().any(|e| matches!(e, BackendEvent::MissionStarted { .. })));
    let finished_ok = evs.iter().any(|e| matches!(
        e,
        BackendEvent::MissionFinished { ok: true, final_output, .. } if final_output.contains("FastEcho")
    ));
    assert!(finished_ok, "expected MissionFinished ok with FastEcho output, got: {evs:?}");

    // Dispatch queued task end-to-end with ooda_echo planner/worker
    let sub_ev = local::submit_task(
        &dir,
        &bus,
        "Queued Dispatch Test".into(),
        "Run step 1 cleanly".into(),
        Priority::High,
        Some("ooda_echo".into()),
        None,
        None,
        false,
    )
    .await;
    let queued_id = sub_ev
        .iter()
        .find_map(|e| match e {
            BackendEvent::TasksLoaded(list) => list.first().map(|t| t.id.0.clone()),
            _ => None,
        })
        .expect("expected queued task");

    let run_ev = mission_ooda::dispatch_queued_task(&dir, &bus, &queued_id, Some("ooda_echo".into())).await;
    assert!(
        run_ev.iter().any(|e| matches!(e, BackendEvent::StatusMessage { ok: true, .. })),
        "expected dispatch success, got: {run_ev:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn mission_history_persistence_and_git_diff_capture_work() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("desktop_hist_{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir)?;
    let store_path = mission_store::mission_history_path_for(&dir, &dir);

    let interrupted = MissionMessage {
        id: "m-1".into(),
        role: "mission".into(),
        mode: MissionMode::QuickChat,
        engine: "antigravity".into(),
        prompt: "First prompt".into(),
        output: "Partial".into(),
        status: "Đang thực thi...".into(),
        running: true,
        elapsed_ms: None,
        started_at: "2026-11-22 18:00".into(),
        changed_files: vec![],
        diff_summary: String::new(),
    };
    let done = MissionMessage {
        id: "m-2".into(),
        role: "mission".into(),
        mode: MissionMode::AutonomousOoda,
        engine: "mock".into(),
        prompt: "Second prompt".into(),
        output: "Done".into(),
        status: "Hoàn tất".into(),
        running: false,
        elapsed_ms: Some(120),
        started_at: "2026-11-22 18:05".into(),
        changed_files: vec!["M src/main.rs".into()],
        diff_summary: "1 file changed".into(),
    };

    mission_store::append_mission_to(&store_path, &interrupted)?;
    mission_store::append_mission_to(&store_path, &done)?;
    let loaded = mission_store::load_missions_from(&store_path);
    assert_eq!(loaded.len(), 2);
    assert!(!loaded[0].running);
    assert_eq!(loaded[0].status, "Đã gián đoạn");
    assert_eq!(loaded[1].changed_files, vec!["M src/main.rs".to_string()]);

    mission_store::clear_missions_at(&store_path)?;
    assert!(mission_store::load_missions_from(&store_path).is_empty());

    // Verify git status + diff capture inside a temporary git repository
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo)?;
    let run_git = |args: &[&str]| -> Result<std::process::ExitStatus, std::io::Error> {
        std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(args)
            .status()
    };
    assert!(run_git(&["init"])?.success());
    assert!(run_git(&["config", "user.email", "test@tuzygent.local"])?.success());
    assert!(run_git(&["config", "user.name", "Tuzygent Test"])?.success());
    std::fs::write(repo.join("hello.txt"), "line 1\n")?;
    assert!(run_git(&["add", "hello.txt"])?.success());
    assert!(run_git(&["commit", "-m", "init"])?.success());

    std::fs::write(repo.join("hello.txt"), "line 1\nline 2\n")?;
    std::fs::write(repo.join("new_note.md"), "untracked\n")?;

    let (files, diff) = mission_store::capture_workspace_changes(&repo).await;
    assert!(files.iter().any(|f| f.contains("hello.txt")), "files={files:?}");
    assert!(files.iter().any(|f| f.contains("new_note.md")), "files={files:?}");
    assert!(diff.contains("+line 2"), "diff={diff}");

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test]
async fn desktop_local_and_daemon_account_switching_round_trip(
) -> Result<(), Box<dyn std::error::Error>> {
    let ws = make_temp_workspace("desktop_accounts")?;
    let reg_file = ws.join("accounts.toml");
    let prev = std::env::var(agent_engine::ACCOUNTS_FILE_ENV).ok();
    std::env::set_var(agent_engine::ACCOUNTS_FILE_ENV, &reg_file);

    // Local SDK operations
    let claude_dir = ws.join("claude-work").to_string_lossy().into_owned();
    let add_evs = local_ops::add_account(
        &ws,
        "claude",
        "work",
        Some(&claude_dir),
        Some("Work Sub"),
        true,
    )
    .await;
    assert!(add_evs
        .iter()
        .any(|e| matches!(e, BackendEvent::StatusMessage { ok: true, .. })));
    let BackendEvent::AccountsLoaded(views) = local_ops::refresh_accounts(false).await else {
        panic!("expected AccountsLoaded");
    };
    let claude_view = views.iter().find(|v| v.provider == "claude").unwrap();
    assert_eq!(claude_view.active.as_deref(), Some("work"));
    assert_eq!(claude_view.accounts.len(), 1);

    let sw_evs = local_ops::switch_account(&ws, "claude", None).await;
    assert!(sw_evs.iter().any(|e| matches!(
        e,
        BackendEvent::AccountsLoaded(v)
            if v.iter().find(|p| p.provider == "claude").and_then(|p| p.active.as_deref()).is_none()
    )));

    // Daemon REST operations via ephemeral local server
    let bus = InterAgentBus::new(16);
    let task_store = Arc::new(SqliteTaskStore::memory()?);
    let task_service = Arc::new(TaskService::new(task_store, &ws, 2, None, None));
    let app = build_app(
        AppState {
            supervisor: Arc::new(AgentSupervisor::new(bus.clone())),
            bus,
            workspace: ws.to_string_lossy().into_owned(),
            task_service,
            metrics: Arc::new(agent_server::ResilientMetricsService::default()),
        },
        AuthState::new(Arc::new("desktop-secret".into()), Vec::new()),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let client = reqwest::Client::new();
    let dcfg = DaemonConfig {
        base_url: format!("http://{addr}"),
        api_token: "desktop-secret".into(),
    };
    let codex_dir = ws.join("codex-personal").to_string_lossy().into_owned();
    let d_add = daemon::add_account(
        &client,
        &dcfg,
        "codex",
        "personal",
        Some(&codex_dir),
        Some("Personal"),
        true,
    )
    .await;
    assert!(d_add
        .iter()
        .any(|e| matches!(e, BackendEvent::StatusMessage { ok: true, .. })));
    let d_list = daemon::refresh_accounts(&client, &dcfg, false).await;
    assert!(d_list.iter().any(|e| matches!(
        e,
        BackendEvent::AccountsLoaded(v)
            if v.iter().find(|p| p.provider == "codex").and_then(|p| p.active.as_deref()) == Some("personal")
    )));
    let d_rm = daemon::remove_account(&client, &dcfg, "codex", "personal").await;
    assert!(d_rm
        .iter()
        .any(|e| matches!(e, BackendEvent::StatusMessage { ok: true, .. })));

    server.abort();
    match prev {
        Some(v) => std::env::set_var(agent_engine::ACCOUNTS_FILE_ENV, v),
        None => std::env::remove_var(agent_engine::ACCOUNTS_FILE_ENV),
    }
    let _ = std::fs::remove_dir_all(&ws);
    Ok(())
}
