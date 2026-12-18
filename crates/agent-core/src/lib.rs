//! # AgentCore SDK (`agent-core`)
//!
//! Enterprise Autonomous Multi-Agent Platform SDK in Rust.
//! Designed for embedding autonomous reasoning agents, OODA loops, and inter-agent
//! event collaboration directly into any Rust application.
//!
//! ## Quick Start
//! ```no_run
//! use agent_core::prelude::*;
//! use std::sync::Arc;
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     let bus = InterAgentBus::new(100);
//!     let supervisor = Arc::new(AgentSupervisor::new(bus.clone()));
//!
//!     let identity = AgentIdentity {
//!         id: AgentId::from_str("secops-agent"),
//!         name: "SecOps Auditor".to_string(),
//!         description: "Automated security compliance verification".to_string(),
//!         autonomy_level: AutonomyLevel::Full,
//!         created_at: chrono::Utc::now(),
//!     };
//!
//!     supervisor.register_agent(identity).await;
//!     let agents = supervisor.list_agents().await;
//!     println!("Active agents: {:?}", agents.len());
//!
//!     Ok(())
//! }
//! ```

#![deny(ambiguous_glob_reexports)]
#![deny(clippy::clone_on_copy)]
#![deny(clippy::cloned_instead_of_copied)]
#![deny(suspicious_double_ref_op)]

pub use agent_domain as domain;
pub use agent_engine as engine;
pub use agent_memory as memory;
pub use agent_runtime as runtime;

pub mod benchmark;
pub mod fault;
pub mod resilience;
pub mod safe;
pub mod sharded;

pub use benchmark::{CoreBenchmarkHarness, CoreBenchmarkStats};
pub use fault::{CircuitState, CoreExecutionError, CoreFaultKind, CoreFaultPolicy};
pub use resilience::{CoreExecutionResult, ResilientCoreAgent, ResilientCoreAgentBuilder};
pub use safe::{SafeGuard, SafeUnwrapExt};
pub use sharded::{ShardedCoreAgentRunner, SHARD_COUNT};

pub mod prelude {
    pub use agent_domain::{
        default_subagent_roster, discover_workspace_roster, escape_provenance_notes,
        evaluate_monotonic_gate, extract_reference_keys, format_provenance_note,
        format_provenance_note_with, holds_credential, is_secret_key_name, load_subagents_from_dir,
        mask_secret, normalized_levenshtein_similarity, redact_json_value, redact_secrets_in_text,
        roster_to_rig_spec, sanitize_note_field, wrap_with_provenance, AgentId, AgentIdentity,
        AgentMission, AgentPersonaProfile, AgentRole, AgentSoul, AutonomyLevel, CandidateReference,
        EvidenceItem, EvidenceRegistry, GroundingAuditReport, GroundingPolicy, GuardrailPolicy,
        InterAgentEvent, MonotonicDecision, PanelRubricScore, PersonaId, Priority,
        ProvenanceAuthority, ProvenanceEnvelope, RedLineRule, RefinementPolicy, RejectedCandidate,
        RigSnapshot, RigSpec, RubricScore, SeatSnapshot, SubTask, SubagentFrontmatter,
        SubagentSpec, Task, TaskError, TaskId, TaskStatus, VerificationMatchPolicy,
        VerifiedEvidenceEntry, VoiceEngineType, VoiceProfile, CONSENT_RULE, PROVENANCE_SYSTEM_RULE,
    };
    pub use agent_engine::{
        api::OpenAiCompatibleEngine, cli::AntigravityEngine, cli::ClaudeCodeEngine,
        cli::CodexEngine, cli::GenericCliEngine, config::EnginesConfig, config::SingleEngineConfig,
        configured_engine, configured_engine_with_account, configured_engine_with_registry,
        discover_models, router::EngineRouter, AccountProfile, AccountProvider, AccountStatusInfo,
        AccountsRegistry, ComputeEngine, EngineInput, EngineKind, EngineModelsReport, EngineOutput,
        ModelInfo, ProviderAccountsSnapshot, ResolvedAccount, ACCOUNTS_FILE_ENV,
    };
    pub use agent_memory::{
        provider_for_engine_name, DurableMemoryStore, HindsightBanks, HindsightClient,
        HindsightConfig, HindsightRecallItem, MemoryRecord, MemoryScope, MemoryService,
        PersonaEngineDefaults, PersonaLoader, RetrievedContext, ScopeAccess, ScopedScratchpad,
        ScratchpadManager, SkillRegistry, TieredRecallResult,
    };
    pub use agent_runtime::{
        classify_shell_error, enforce_runtime_output_contract, execute_grounding_gate_node,
        execute_refinement_node, failure_signature, filter_sandbox_env_whitelist,
        is_sandbox_env_allowed, normalize_signature_text, resolve_engine_and_model,
        resolve_engine_for_run, resolve_engine_for_run_with_account, verify_sandbox_plan,
        AgentSupervisor, ArtifactEvaluator,
        ArtifactRefiner, AutoJudge, AutoJudgeConfig, AutonomousOodaLoop, CandidateScorecard,
        CoordinateBotsRequest, CoordinationBatchResult, CoordinationContext, CoordinationReplyMode,
        EngineArtifactRefiner, EngineCriticPanel, EngineSelection, ExecutionLoopConfig,
        ExecutionLoopGuard, FailureSignature, InterAgentBus, IsolationMode, KernelOperator,
        LoopVerdict, ModelRouter, MonotonicRefinementEngine, OrchestratedSynthesisConfig,
        ParallelBranchSpec, RefinementOutcome, RefinementRoundRecord, RefinementStopReason,
        RepeatDetector, RepeatObservation, ResilientWorkspaceManager, RoomTargetInfo,
        SandboxConfig, SandboxDriverKind, SandboxEnvironment, SandboxMutation,
        SandboxSelfCheckReport, SandboxSpec, TeammateTurnResult, TournamentCandidate,
        TournamentExecutor, TournamentOutcome, WorkflowDefinition, WorkflowEdge, WorkflowNode,
        WorkflowOrchestrator, WorkflowPortType, WorkflowRunReport, WorkspaceBenchmarkHarness,
        WorkspaceManager, WsRpcClient, DEFAULT_MAX_COORDINATION_DEPTH, MAX_COORDINATE_BOTS,
        SANDBOX_CPU_TOPOLOGY_PATHS, SANDBOX_ENV_NEVER_LIST,
    };

    pub use crate::benchmark::{CoreBenchmarkHarness, CoreBenchmarkStats};
    pub use crate::fault::{CircuitState, CoreExecutionError, CoreFaultKind, CoreFaultPolicy};
    pub use crate::resilience::{
        CoreExecutionResult, ResilientCoreAgent, ResilientCoreAgentBuilder,
    };
    pub use crate::safe::{SafeGuard, SafeUnwrapExt};
    pub use crate::sharded::{ShardedCoreAgentRunner, SHARD_COUNT};
}
