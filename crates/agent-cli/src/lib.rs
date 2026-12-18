#![deny(ambiguous_glob_reexports)]
#![deny(clippy::clone_on_copy)]
#![deny(clippy::cloned_instead_of_copied)]
#![deny(suspicious_double_ref_op)]

pub mod benchmark;
pub mod cli;
pub mod commands;
pub mod fault;
pub mod resilience;
pub mod update;

pub use benchmark::{CliBenchmarkHarness, CliBenchmarkStats};
pub use cli::{
    exit_codes, AccountAction, Cli, CliExecutionBuffer, Commands, InspectArgs, InspectTarget,
    OutputFormat, RigAction, RunOptions, SafeExitCode,
};
pub use commands::{
    execute_command_resilient, execute_replay_or_fork, inspect_checkpoints, run_command,
    run_command_resilient, CheckpointListPayload, CommandsBenchmarkHarness, CommandsBenchmarkStats,
    ForkArgs, ReplayArgs, ReplayOutcomePayload, ResilientCommandDispatcher,
    ShardedResilientCommandDispatcher,
};
pub use fault::{
    is_retryable_cli_error, simulate_cli_fault, CliExecutionError, CliFault, CliFaultPolicy,
};
pub use resilience::{ResilientCliRunner, ShardedResilientCliRunner};
pub use update::{
    run as update_run, run_resilient_command, ResilientUpdater, ShardedResilientUpdater,
    TemporaryDirectory, UpdateBenchmarkHarness, UpdateBenchmarkStats, UpdateStatus,
};
