use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionMode {
    Local,
    Daemon,
}

impl ConnectionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "Local SDK",
            Self::Daemon => "Daemon REST+WS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavGroup {
    Operations,
    Orchestration,
    AiRuntime,
    Knowledge,
    DevTools,
}

impl NavGroup {
    pub const PRIMARY: [Self; 4] = [
        Self::Operations,
        Self::Orchestration,
        Self::AiRuntime,
        Self::Knowledge,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Operations => "VẬN HÀNH",
            Self::Orchestration => "ĐIỀU PHỐI",
            Self::AiRuntime => "HẠ TẦNG AI",
            Self::Knowledge => "TRI THỨC",
            Self::DevTools => "CÔNG CỤ PHÁT TRIỂN",
        }
    }

    pub fn tabs(self) -> &'static [NavTab] {
        match self {
            Self::Operations => &[NavTab::Mission, NavTab::Overview, NavTab::Tasks],
            Self::Orchestration => &[NavTab::Rig, NavTab::Workflows],
            Self::AiRuntime => &[NavTab::Engines],
            Self::Knowledge => &[NavTab::Memory, NavTab::Personas],
            Self::DevTools => &[NavTab::Mcp],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Mission,
    Overview,
    Tasks,
    Rig,
    Workflows,
    Engines,
    Memory,
    Personas,
    Mcp,
}

impl NavTab {
    pub const ALL: [Self; 9] = [
        Self::Mission,
        Self::Overview,
        Self::Tasks,
        Self::Rig,
        Self::Workflows,
        Self::Engines,
        Self::Memory,
        Self::Personas,
        Self::Mcp,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mission => "1. Giao việc",
            Self::Overview => "2. Tổng quan",
            Self::Tasks => "3. Tác vụ & OODA",
            Self::Rig => "4. Rig & Bot",
            Self::Workflows => "5. Workflow & Paper",
            Self::Engines => "6. Engine & Sandbox",
            Self::Memory => "8. Trí nhớ",
            Self::Personas => "9. Persona & An toàn",
            Self::Mcp => "0. MCP & Daemon",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Mission => "Giao việc",
            Self::Overview => "Tổng quan & Bus",
            Self::Tasks => "Tác vụ & OODA",
            Self::Rig => "Nhóm Rig & Bot",
            Self::Workflows => "Workflow & Paper",
            Self::Engines => "Engine & Sandbox",
            Self::Memory => "Trí nhớ & Bài học",
            Self::Personas => "Persona & Guardrail",
            Self::Mcp => "MCP & Daemon",
        }
    }

    pub fn shortcut_key(self) -> &'static str {
        match self {
            Self::Mission => "1",
            Self::Overview => "2",
            Self::Tasks => "3",
            Self::Rig => "4",
            Self::Workflows => "5",
            Self::Engines => "6",
            Self::Memory => "8",
            Self::Personas => "9",
            Self::Mcp => "0",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissionMode {
    QuickChat,
    AutonomousOoda,
    RigTeam,
    PaperOrchestra,
}

impl MissionMode {
    pub const ALL: [Self; 4] = [
        Self::QuickChat,
        Self::AutonomousOoda,
        Self::RigTeam,
        Self::PaperOrchestra,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::QuickChat => "Hỏi đáp nhanh",
            Self::AutonomousOoda => "OODA Tự hành",
            Self::RigTeam => "Nhóm Rig",
            Self::PaperOrchestra => "PaperOrchestra DAG",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::QuickChat => "Gọi thẳng Engine, stream kết quả nhanh và tự fallback khi thiếu CLI.",
            Self::AutonomousOoda => "Lập kế hoạch subtask, lưu checkpoint SQLite và nhận chỉ thị giữa chừng.",
            Self::RigTeam => "Điều phối đội ngũ Persistent Seats & Subagent Targets theo capability.",
            Self::PaperOrchestra => "Chạy pipeline 5 giai đoạn kèm Grounding Gate & Monotonic Refinement.",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionMessage {
    pub id: String,
    pub role: String,
    pub mode: MissionMode,
    pub engine: String,
    pub prompt: String,
    pub output: String,
    pub status: String,
    pub running: bool,
    pub elapsed_ms: Option<u128>,
    pub started_at: String,
    #[serde(default)]
    pub changed_files: Vec<String>,
    #[serde(default)]
    pub diff_summary: String,
}

#[derive(Debug, Clone)]
pub struct DaemonConfig {
    pub base_url: String,
    pub api_token: String,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            base_url: "http://127.0.0.1:8080".to_string(),
            api_token: std::env::var("TUZYGENT_API_TOKEN").unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiveEventEntry {
    pub time: String,
    pub event_type: String,
    pub source: String,
    pub from_agent: String,
    pub to_agent: String,
    pub summary: String,
    pub payload_json: String,
}

#[derive(Debug, Clone, Default)]
pub struct OverviewSnapshot {
    pub workspace: String,
    pub engine_default: String,
    pub available_engines: Vec<String>,
    pub task_counts: BTreeMap<String, usize>,
    pub total_tasks: usize,
    pub rig_name: Option<String>,
    pub seats_count: usize,
    pub targets_count: usize,
    pub lessons_count: usize,
    pub skills_count: usize,
    pub health_ok: Option<bool>,
    pub health_version: String,
}

#[derive(Debug, Clone)]
pub struct EngineEntry {
    pub name: String,
    pub is_default: bool,
    pub available: bool,
    pub binary_hint: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountEntry {
    pub name: String,
    #[serde(default)]
    pub label: Option<String>,
    pub config_dir: String,
    pub is_active: bool,
    pub has_local_credentials: bool,
    #[serde(default)]
    pub logged_in: Option<bool>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub cli_status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderAccountsView {
    pub provider: String,
    #[serde(default)]
    pub active: Option<String>,
    #[serde(default)]
    pub default_dir: Option<String>,
    #[serde(default)]
    pub accounts: Vec<AccountEntry>,
}

#[derive(Debug, Clone)]
pub struct PersonaEntry {
    pub folder: String,
    pub id: String,
    pub name: String,
    pub title: String,
    pub domain: String,
    pub autonomy: String,
    pub voice_summary: String,
    pub capabilities: Vec<String>,
    pub system_prompt: String,
}

#[derive(Debug, Clone)]
pub struct SubagentTargetEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub capabilities: Vec<String>,
    pub snapshot_ref: String,
}

#[derive(Debug, Clone)]
pub struct CoordinateStepView {
    pub hop_index: usize,
    pub target_id: String,
    pub status: String,
    pub output_preview: String,
}

#[derive(Debug, Clone)]
pub struct CoordinateResultView {
    pub thread_id: String,
    pub hops: usize,
    pub cycle_detected: bool,
    pub steps: Vec<CoordinateStepView>,
    pub final_summary: String,
}

#[derive(Debug, Clone)]
pub struct GroundingLabResult {
    pub passed: bool,
    pub total_candidates: usize,
    pub verified_count: usize,
    pub unverified_refs: Vec<String>,
    pub report_json: String,
}

#[derive(Debug, Clone)]
pub struct RefinementLabResult {
    pub accepted: bool,
    pub score_delta: f64,
    pub reason: String,
    pub report_json: String,
}

#[derive(Debug, Clone)]
pub struct GuardrailCheckResult {
    pub command_allowed: bool,
    pub command_message: String,
    pub redacted_text: String,
    pub holds_credential: bool,
    pub provenance_wrapped: String,
}
