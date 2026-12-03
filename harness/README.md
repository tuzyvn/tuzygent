# Tuzygent Continuous Evolution & Research Harness

A continuous benchmarking, evaluation, and autonomous self-updating harness designed to research, stress-test, and incrementally refine the Tuzygent Multi-Agent Enterprise Platform.

## 🏗️ Architecture

```
┌────────────────────────────────────────────────────────┐
│                   Harness Orchestrator                 │
└────────────────────────────────────────────────────────┘
          │
          ├── [1] Evaluator & Benchmark (harness/evaluators/benchmark.py)
          │       - Cargo tests (1,172+ unit & integration tests across 99 suites)
          │       - Cargo Clippy (-D warnings)
          │       - Operational Scenarios (harness/scenarios/*.json)
          │
          ├── [2] Collective Memory Bridge (harness/memory_bridge.py)
          │       - Reads/writes to `storage/harness_memory/harness_lessons.json`
          │       - Adheres to `HarnessLesson` schema from `agent-runtime::harness`
          │       - Remembers failure patterns and prevents regressions
          │
          └── [3] Release gatekeeper (opt-in)
                  - Verifies 100% passing criteria
                  - Does not bump the workspace version
                  - `--release` builds and installs `agent-ctl` locally
```

## 🚀 Quick Usage

### 1. Run the evaluation
A green run does not bump the version or create a `chore(release)` commit.
```bash
./scripts/run_harness.sh
```

### 2. Run Benchmark Only
```bash
./scripts/run_harness.sh --benchmark
```

### 3. List Accumulated Lessons from Memory
```bash
./scripts/run_harness.sh --lessons
```

### 4. Opt in to a local version bump
This bumps `Cargo.toml`, commits, installs `~/.local/bin/agent-ctl`, and pushes the current branch. It does not create a git tag. Tagged GitHub Releases are described in `RELEASING.md`.
```bash
./scripts/run_harness.sh --release
```

## 📋 Scenarios
- `01_security_boundary.json`: Validates sandbox boundaries and secret redaction.
- `02_account_rotation.json`: Tests model registry resolution and account exhaustion handling.
- `03_memory_persistence.json`: Verifies schema isolation and atomic memory writes.
- `04_cli_version_update.json`: Checks CLI version output and update command readiness.
