# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Versions `0.1.1` through `0.1.159` were patch bumps the research harness
committed as `chore(release): v0.1.x`. None of those commits was tagged or
published as a GitHub Release. This log starts with the work merged on `main`
after that counter stopped being the release process. `0.2.0` is the first
tagged release.

## [Unreleased]

### Added

- Manual per-provider subscription account switching for **Codex (`codex`)** and **Claude Code (`claude`)** (explicit/manual switching only — no automatic account rotation or quota pooling; `antigravity` remains excluded because `agy` stores a single OS-keyring session; documented in `ACCOUNTS.md`):
  - `AccountsRegistry` in `agent-engine` (`~/.tuzygent/accounts.toml`, overridable via `TUZYGENT_ACCOUNTS_FILE`) with isolated account directories (`CODEX_HOME` / `CLAUDE_CONFIG_DIR`), `SingleEngineConfig.account`, `configured_engine_with_account`, and automatic ambient API-key stripping (`prepare_account_env`) so subscription runs do not accidentally bill API keys.
  - `SandboxConfig::for_engine_with_account` in `agent-runtime` mounting the selected account directory read-write into `/root/.codex` or `/root/.claude` and scoping sandbox env whitelists, plus `resolve_engine_for_run_with_account` and `ModelRouter::with_account_override`.
  - `agent-ctl accounts` subcommands (`list`, `add`, `use`/`switch`, `login`, `logout`, `status`, `remove`) and `--account` on `agent-ctl run` and `agent-ctl engines --test`.
  - Authenticated REST endpoints on `agent-server` (`GET /api/v1/accounts`, `POST /api/v1/accounts`, `POST /api/v1/accounts/switch`, `POST /api/v1/accounts/remove`) and Subscription Account Switcher UI in `agent-desktop` (`6. Engine & Sandbox`).
- Core-first parity across `agent-core`, `agent-runtime`, `agent-server`, and `agent-cli`:
  - Re-exported `configured_engine`, `discover_models`, `EngineModelsReport`, `ModelInfo`, `PersonaEngineDefaults`, `HindsightClient`, `HindsightConfig`, `HindsightBanks`, `HindsightRecallItem`, `MemoryScope`, `TieredRecallResult`, `provider_for_engine_name`, `ModelRouter`, `EngineSelection`, `resolve_engine_and_model`, and `resolve_engine_for_run` in `agent_core::prelude` (with `WorkflowDefinition`, `WorkflowOrchestrator`, and `OrchestratedSynthesisConfig`).
  - Added per-run `HindsightConfig::with_project_id` / `from_env_for_run` and `AutonomousOodaLoop::with_project_id` / `.with_hindsight_config` so embedded multi-project callers can isolate Hindsight banks concurrently in one process without mutating process env vars.
  - Added `GET /api/v1/models`, `POST /api/v1/workflows/run`, and `model` / `project_id` + `PersonaEngineDefaults` resolution on `agent-server` (`POST /api/v1/tasks/run` & `POST /api/v1/tasks`), plus `--project-id` on `agent-ctl run`.
- CLI model selection, persona engine/model defaults, and live model discovery:
  - `agent-ctl run --model MODEL` overrides the model for the run (propagated into `ModelRouter` and `configured_engine`, and reported in `TUZYGENT_RUN_SUMMARY`), with priority `--engine`/`--model` > persona defaults (`engine`/`model` or `default_engine`/`default_model` in `profile.yaml`, `profile.json`, or `- **Engine**:`/`- **Model**:` in `IDENTITY.md`) > workspace `engines.toml`.
  - `agent_engine::discover_models` and `agent-ctl models [--engine ...] [--json]` (plus `agent-ctl engines --models` and `agent-ctl engines --test <engine> --model <model>`) load configured and supported models from `agy models`, `~/.codex/config.toml` + `models_cache.json`, Claude CLI aliases/settings, `ollama list`, and OpenAI-compatible `GET /models`.
- Opt-in Hindsight (`hindsightai/hindsight`) memory integration (`HINDSIGHT_INTEGRATION.md`):
  - `HindsightClient`, `HindsightConfig`, `MemoryScope`, `HindsightBanks`, and `TieredRecallResult` in `agent-memory` supporting HTTP REST and `hindsight-embed` CLI fallback, automatic `EngineKind` provider mapping (`antigravity`, `claude-code`, `openai-codex`, `ollama`), and 3-tier isolation (`Shared`, `Project`, `Persona`) using `HINDSIGHT_PROJECT_ID` or canonical workspace path SHA-256 keys.
  - OODA loop hooks in `agent-runtime` (`orient_context` tiered recall wrapped with `InformationOnly` provenance; `record_episode_memory` writing to `Persona` and promoting only machine-verified passing outcomes to `Project`, never auto-writing `Shared`).
  - Setup/smoke/MCP examples (`examples/hindsight_setup.sh`, `examples/hindsight_smoke.sh`, `examples/hindsight-mcp.json`) plus automatic best-effort `hindsight-embed` setup/upgrade in `scripts/bootstrap.sh` and `agent-ctl update` (opt-out with `TUZYGENT_SKIP_HINDSIGHT=1`).
- Independent subtasks call their engine in parallel. The planner now returns `depends_on` for each subtask, and the runner starts every queued subtask whose dependencies are complete together, up to `[defaults] max_parallel_subtasks` (default `4`, `1` keeps the old order). Verification, remediation, checkpoints and events still run in plan order. A subtask without `depends_on` waits for every earlier subtask as before. `AutonomousOodaLoop::with_max_parallel_subtasks` sets the limit from the SDK.
- `INTEGRATION.md` explains how to use Tuzygent from another project through the CLI, the REST/WebSocket daemon, the Rust SDK and MCP. The new `agent-core` example `run_goal` runs one OODA goal against another workspace with that workspace's engine and sandbox config.
- `agent-ctl run` options for callers that drive it from another program:
  - `--single-step` skips the planner and runs the goal as one step; `--verify SPEC` (repeatable) gives that step machine checks.
  - `--readonly-path PATH` (repeatable) remounts a workspace subdirectory read-only in the bubblewrap or docker sandbox. Absolute paths, `..` and symlinks leaving the workspace are refused; the host driver refuses the option.
  - `--engines-config FILE` reads engine config from that file on top of `~/.tuzygent/engines.toml` and ignores the workspace `tuzygent.toml`, so the agent cannot change the engine of later runs.
  - `--max-retries N` (default `3`) limits reruns of the whole mission. Quota, auth and usage errors are never rerun.
  - `--summary-json` prints a final stdout line `TUZYGENT_RUN_SUMMARY {json}` with status, exit code, attempts, duration, check counts and error.
- `agent-ctl run` exit codes: `2` bad arguments, persona or engine config; `3` waiting for approval; `69` quota or auth error; `124` timeout; `130` canceled; `1` other failures.
- `agent-ctl engines --engines-config FILE` lists the same configuration as `agent-ctl run --engines-config FILE`.
- `[engines.<name>] permission_mode` for `claude_code` engines passes `--permission-mode` (for example `acceptEdits`). When Claude Code still refuses tool calls, the output ends with a `[claude_code] permission denied …` note.
- `generic` engines honour `output_parser = "json"` and return the JSON `result` or `content` field.
- `[security] mount_credentials` entries take `engines = [...]` (engine names, or `"*"` for all). Without it the owner is inferred from the source path. `agent-ctl engines` prints which engines get each mount.
- `agent_engine::policy` holds the Antigravity usage rules below and links the terms.

### Changed

- Antigravity terms (<https://antigravity.google/terms>) allow running the unmodified `agy -p` as a subagent of another harness, and forbid using its credentials in other software, using it as a raw model proxy for an external agent loop, and sharing one account across users. Tuzygent now follows them:
  - Credential mounts and environment variables are scoped per engine. `~/.gemini` and `ANTIGRAVITY_*`, `AGY_*`, `GEMINI_*` only reach the antigravity sandbox; `~/.claude` only claude; `~/.codex` only codex. Verification commands get no engine login. Before, every engine sandbox received every mount, so Claude and Codex could read the Antigravity login.
  - The antigravity engine only receives whole tasks. The OODA planner gives it the goal as one step instead of asking for a JSON plan, remediation sends back the failed step with its error instead of asking for a JSON fix, and the critic panel and artifact refiner refuse it.
  - Default config, `tuzygent.toml` and `scripts/bootstrap.sh` write explicit `engines` on each mount.

- `claude -p` without a permission mode refused file writes and still exited `0`, so missions reported success with no files written. See `permission_mode` above.
- A planner that failed because of quota or auth lost the engine message (`Planner exited with code 1`) and was asked to plan again. The message is kept and planning stops at once. `usage limit` and `hit your limit` now count as quota messages.
- Credential mounts with `readonly = false` are writable in Bubblewrap and Docker, so an engine can persist its own state. A sign-in error is never retried as a timeout, even if the engine message mentions both.
- `--persona-path` pointing at a missing directory, or one with no `profile.yaml`, `profile.json` or `IDENTITY.md`, silently used a fallback persona. It is now a usage error.
- `COMPETENCE.md` recorded "Passed N automated verifications" for steps that only got "manual review required". It now records a competence only when every check is a machine check and passed.
- `agent-ctl run` reran a failed mission up to three times for any error and replaced timeout and lock messages with generic text. `run` now handles its own reruns and keeps the original message.
- The OODA planner and remediation calls used `timeout_seconds` capped at 60 seconds, so CLI engines that took longer to plan timed out, retried and failed. Both now use the configured `timeout_seconds`.
- `TaskService::resume_task_from_checkpoint` left an interrupted step waiting for reconciliation, and `approve_task` refuses those steps, so an interrupted task could never finish. An explicit resume is now the operator's reconciliation and runs that step again. Automatic recovery still holds it for review.
- `SqliteTaskStore` ran SQLite calls directly on the async worker thread, so a call waiting for the connection lock (up to the 5 s busy timeout) stalled every other task on that worker. On the multi-thread runtime the calls now run in `block_in_place`.
- `MockEngine` answers the planner prompt with a one-step JSON plan, so the `mock` engine works with the strict planner.
- `agent-ctl run` and `agent-ctl multi-agent` report `Mission did not complete` / `Delegated mission did not complete` when planning fails, as they already did when execution failed.

### Removed

- Account Vault and multi-account rotation (`agent_engine::accounts`, `AccountRotatedEngine`, `agent-ctl auth`). Rotating several subscription logins to get past usage limits conflicts with the providers' terms of use.
- The OpenAI-compatible gateway on `agent-server`: `POST /v1/chat/completions`, `GET /v1/models` and `/api/v1/auth/accounts*`, together with the `gateway` module, its `BoundedSseGate` and the `vault` field of `AppState`. Wrapping a personal subscription login as an API for other software also conflicts with those terms. Use an API-key engine (`openai_compatible`) for API access.
- The desktop "Vault & Gateway" screen and its gateway model list.

### Changed

- `GET /` and `GET /dashboard` serve a read-only page of configured engines and recent tasks instead of the account manager.
- Desktop quick chat always runs through the local SDK; daemon mode only routes autonomous OODA missions to `/api/v1/tasks/run`.

## [0.2.0] - 2026-12-03

### Added

- GitHub Actions CI runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, and `cargo test --workspace --locked`.
- `rust-toolchain.toml` tracks the stable channel, and the Docker builder uses `rust:slim-bookworm` so the Rust minor is not pinned. The stable move uses `AtomicU64::try_update`, retries process spawn on `ETXTBSY`, and drops the unused `portable-pty` dependency.
- A live daemon can restart and accept the same submit twice. An `Executing` task recovered after a crash becomes `WaitingApproval` instead of running the side effect again. Resume keeps steps already marked `Completed`. The same `Idempotency-Key` and body return the original task. Concurrent dispatch claims the engine once.
- Reconnecting clients can replay events. `InterAgentBus` keeps a bounded `EventJournal`. `GET /api/v1/events` reads `Last-Event-ID` (or `last_event_id`). A WebSocket opened with `?last_event_id=` then sends `{"sequence","event"}` frames. Lifecycle changes are written to the `task_events` table in the same SQLite transaction as the task row, and `GET /api/v1/task-events?after=` reads that log after a restart. Those table sequences are not the bus journal sequences.
- Slow consumers hit backpressure instead of growing memory. A lagging subscriber receives `SubscriberMessage::Lagged` / SSE `event: stream.lagged`. Chat-completion SSE uses a 128-frame `BoundedSseGate`; when it is full the stream reports `Stream buffer exhausted` and generation stops.
- A release workflow (`.github/workflows/release.yml`) builds `agent-ctl` and `agent-server` for Linux x86_64 when a `vMAJOR.MINOR.PATCH` tag is pushed, then opens a GitHub Release whose notes are the matching section of this file. The steps are in `RELEASING.md`.

### Changed

- Sandbox detection no longer treats any live Docker daemon as usable. It selects Docker only when `tuzygent-engine:latest` is already local, and otherwise falls through to bubblewrap or the host.
- The research harness no longer bumps the workspace version or creates a `chore(release)` commit when a benchmark passes or a research topic is closed. That pipeline remains available only as an explicit opt-in: `./scripts/run_harness.sh --release`, `python3 harness/orchestrator.py --update`, or `python3 harness/version_manager.py`.
- Package metadata names the copyright holder, points every crate at `https://github.com/tuzyvn/tuzygent`, and fills in the missing descriptions, keywords, and categories. The license is MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
- The research backlog is split into an open list and two reference files. Pending work stays in `RESEARCH_BACKLOG.md`. Finished topics moved to `docs/backlog/ARCHIVE.md`. Blocked P2 topics that are not on the active plan moved to `docs/backlog/DEFERRED.md`. Harness parsers still recognize `PENDING_RESEARCH`, `COMPLETED`, and `BLOCKED`, and discovery does not re-add a title that was archived.
- Root documentation was refreshed against the commands, flags, endpoints, and config keys on `main`. `README.md`, `HARNESS.md`, `STACKPILOT_INTEGRATION.md`, `AUDIT_REPORT.md`, and `IMPROVEMENT_PLAN.md` use the name Tuzygent and `https://github.com/tuzyvn/tuzygent`. The README quickstart sets an API token and runs through the bubblewrap or Docker sandbox.

### Removed

- Tracked build outputs: the `rust_out` scratch binary, the empty `harness/memory.db`, and the generated `harness/reports/latest_benchmark.json`. `.gitignore` ignores those outputs, SQLite databases and their sidecars, and harness reports.

### Security

- **Breaking:** `sandbox_driver = "host"` and `--sandbox host` refuse to run until `[security] allow_host_sandbox = true` or `--dangerously-allow-host`. `POST /api/v1/tasks/run` needs `"allow_host": true` for the same case. A release build no longer falls through to an unacknowledged host for verification commands. The acknowledgement logs a warning.
- **Breaking:** `GuardrailPolicy::default_enterprise()` also blocks `find -delete` / `find -exec`, `shutil.rmtree`, `os.remove`, `os.removedirs`, `os.unlink`, `chmod a=rwx`, and a `base64 -d` pipeline into a shell. Existing `pattern` strings still work, but matching is shell-aware: flags may be reordered or split, quotes and `${IFS}` are normalized, and a one-level base64 token is decoded. A configured phrase such as `curl http://169.254.169.254` still matches a longer URL. A raw substring inside another word, such as `xrm -rf`, does not match `rm -rf`.
- **Breaking:** `agent-server` on a loopback address starts without `TUZYGENT_API_TOKEN` and disables authentication. A non-loopback bind, including the Docker image on `0.0.0.0`, exits unless that token is set or `--allow-unauthenticated-bind` / `TUZYGENT_ALLOW_UNAUTHENTICATED_BIND=true` is set. The override logs a warning.
- **Breaking:** `TUZYGENT_API_TOKEN` is on the sandbox never-list, so it is not injected into bubblewrap or Docker even if it is added to `allowed_env_vars`.
- **Breaking:** Known token shapes and configured secrets (`[security] redact_secrets` and environment values whose names look like credentials) are replaced with `«redacted N chars»` in process output, CLI streams, engine logs, and the WebSocket.
- Threat model and private reporting are in `SECURITY.md`. Report issues through GitHub Security Advisories on `tuzyvn/tuzygent`. These defaults landed in pull request #6.

[Unreleased]: https://github.com/tuzyvn/tuzygent/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/tuzyvn/tuzygent/releases/tag/v0.2.0
