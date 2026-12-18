use crate::model::{
    ConnectionMode, CoordinateResultView, DaemonConfig, EngineEntry, GroundingLabResult,
    GuardrailCheckResult, LiveEventEntry, MissionMessage, MissionMode, OverviewSnapshot,
    PersonaEntry, ProviderAccountsView, RefinementLabResult, SubagentTargetEntry,
};
use agent_domain::{Priority, Task, TaskCheckpoint, TaskResult};
use agent_memory::{MemoryRecord, StructuredLesson};
use agent_runtime::{
    DryRunReport, HarnessLesson, RigExecutionSummary, SandboxMutation, SandboxSelfCheckReport,
    SeatStatusReport, WorkflowDefinition,
};
use std::path::PathBuf;

/// Async commands sent from the immediate-mode UI thread to the Tokio worker.
#[derive(Debug, Clone)]
pub enum BackendCommand {
    SetConfig {
        workspace: PathBuf,
        mode: ConnectionMode,
        daemon: DaemonConfig,
    },
    RefreshOverview,
    RefreshTasks { filter_status: String },
    InspectTask { task_id: String },
    SubmitTask {
        title: String,
        goal: String,
        priority: Priority,
        engine: Option<String>,
        persona_id: Option<String>,
        idempotency_key: Option<String>,
        run_immediately: bool,
    },
    CancelTask { task_id: String },
    ApproveTask { task_id: String },
    ReviewTask {
        task_id: String,
        revision: String,
        reviewer: String,
        approved: bool,
    },
    ReplayTask {
        task_id: String,
        from_step: Option<usize>,
        dispatch: bool,
    },
    ForkTask {
        task_id: String,
        from_step: Option<usize>,
        new_title: Option<String>,
        new_goal: Option<String>,
        dispatch: bool,
    },
    RefreshRig,
    RigBootSeats,
    RigShutdownSeats,
    RigExecuteGoal {
        goal: String,
        engine: Option<String>,
    },
    RigCoordinate {
        target_id: String,
        goal: String,
        max_hops: usize,
        engine: Option<String>,
    },
    RigSnapshotCreate,
    RigSnapshotRestore { path: String },
    WorkflowBuildPaperOrchestra {
        name: String,
        goal: String,
        max_rounds: usize,
        min_delta: f64,
    },
    WorkflowDryRun { json: String },
    WorkflowRun { json: String, max_parallel: usize },
    RunGroundingCheck { content: String, evidence_raw: String },
    RunRefinementGate {
        round1_score: f64,
        round2_score: f64,
        min_delta: f64,
        max_rounds: usize,
    },
    RefreshEngines,
    RefreshAccounts { probe: bool },
    SwitchAccount {
        provider: String,
        name: Option<String>,
    },
    AddAccount {
        provider: String,
        name: String,
        config_dir: Option<String>,
        label: Option<String>,
        activate: bool,
    },
    RemoveAccount {
        provider: String,
        name: String,
    },
    ProbeEngine {
        engine: String,
        prompt: String,
        route_hint: String,
    },
    RunSandboxCheck { mutation: Option<SandboxMutation> },
    RefreshMemory {
        project: String,
        persona: String,
        query: String,
    },
    RecordEpisode {
        project: String,
        persona: String,
        task_id: String,
        content: String,
        verified: bool,
    },
    ProposeLesson {
        project: String,
        persona: String,
        episode_id: String,
        content: String,
        conditions: String,
    },
    MemoryLifecycleOp {
        project: String,
        persona: String,
        id: String,
        action: String,
    },
    SaveDurableLesson {
        lesson: String,
        scratchpad_append: Option<String>,
    },
    RefreshPersonas,
    RunGuardrailCheck {
        command: String,
        text_to_redact: String,
        provenance_who: String,
        provenance_what: String,
        authority: String,
    },
    McpSendRaw { json_rpc: String },
    FetchDaemonDiagnostics,
    ReconnectWs,
    SendMission {
        mission_id: String,
        mode: MissionMode,
        prompt: String,
        engine: Option<String>,
        persona_id: Option<String>,
        auto_approve: bool,
        use_sandbox: bool,
        history_context: String,
    },
    RefreshMissions,
    ClearMissions,
    SupplementMission {
        mission_id: String,
        content: String,
    },
    CancelMission {
        mission_id: String,
    },
    DispatchQueuedTask {
        task_id: String,
        engine: Option<String>,
    },
    StartManagedDaemon,
    StopManagedDaemon,
}

/// Responses pushed back from the Tokio worker to the UI thread.
#[derive(Debug, Clone)]
pub enum BackendEvent {
    StatusMessage { ok: bool, text: String },
    OverviewLoaded(OverviewSnapshot),
    TasksLoaded(Vec<Task>),
    TaskInspected {
        task: Box<Task>,
        result: Option<TaskResult>,
        checkpoint: Option<TaskCheckpoint>,
        review_revision: Option<String>,
    },
    LiveEvent(LiveEventEntry),
    WsStateChanged { connected: bool, detail: String },
    RigLoaded {
        rig_yaml_found: bool,
        rig_name: String,
        seats: Vec<SeatStatusReport>,
        targets: Vec<SubagentTargetEntry>,
    },
    RigRunResult(RigExecutionSummary),
    RigCoordResult(CoordinateResultView),
    RigSnapshotSaved { path: String, json: String },
    WorkflowBuilt(WorkflowDefinition),
    WorkflowDryRunResult(DryRunReport),
    WorkflowRunResult { report_json: String, artifacts_count: usize },
    GroundingResult(GroundingLabResult),
    RefinementResult(RefinementLabResult),
    EnginesLoaded {
        entries: Vec<EngineEntry>,
        sandbox_driver: String,
    },
    AccountsLoaded(Vec<ProviderAccountsView>),
    EngineProbeResult(String),
    SandboxCheckResult(SandboxSelfCheckReport),
    MemoryLoaded {
        records: Vec<MemoryRecord>,
        retrieved_text: String,
        durable_md: String,
        structured_lessons: Vec<StructuredLesson>,
        harness_lessons: Vec<HarnessLesson>,
        scratchpad: String,
    },
    PersonasLoaded(Vec<PersonaEntry>),
    GuardrailChecked(GuardrailCheckResult),
    McpResult {
        response_json: String,
        tools_list: Vec<String>,
    },
    DaemonDiagnosticsLoaded {
        health_json: String,
        metrics_text: String,
    },
    MissionStarted {
        mission_id: String,
        label: String,
        engine_name: String,
    },
    MissionChunk {
        mission_id: String,
        chunk: String,
    },
    MissionsLoaded(Vec<MissionMessage>),
    MissionFinished {
        mission_id: String,
        ok: bool,
        final_output: String,
        elapsed_ms: u128,
        task_id: Option<String>,
        changed_files: Vec<String>,
        diff_summary: String,
    },
    ManagedDaemonChanged {
        running: bool,
        base_url: Option<String>,
        api_token: Option<String>,
        detail: String,
    },
}
