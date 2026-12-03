# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Versions `0.1.1` through `0.1.159` were patch bumps the research harness
committed as `chore(release): v0.1.x`. None of those commits was tagged or
published as a GitHub Release. This log starts with the work merged on `main`
after that counter stopped being the release process. `Cargo.toml` still says
`0.1.159` until the next tagged release.

## [Unreleased]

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

### Removed

- Tracked build outputs: the `rust_out` scratch binary, the empty `harness/memory.db`, and the generated `harness/reports/latest_benchmark.json`. `.gitignore` ignores those outputs, SQLite databases and their sidecars, and harness reports.

### Security

- Hardening of the host-sandbox default, shell-aware guardrails, stream and log redaction, and non-loopback server bind is in progress in pull request #6. It is not part of this tree yet.

[Unreleased]: https://github.com/tuzyvn/tuzygent/commits/main
