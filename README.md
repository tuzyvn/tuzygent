# Tuzygent

[![CI](https://github.com/tuzyvn/tuzygent/actions/workflows/ci.yml/badge.svg)](https://github.com/tuzyvn/tuzygent/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

Nền tảng đa tác tử tự chủ viết bằng Rust (trước đây tên là AgentCore). Workspace Cargo gồm bảy crate: SDK nhúng (`agent-core`), CLI `agent-ctl`, và daemon REST/WebSocket `agent-server`.

Ba cách chạy:

1. **SDK** — nhúng `agent-core` vào process Rust khác.
2. **CLI** — `agent-ctl` cho vận hành và CI.
3. **Daemon** — `agent-server` cho dashboard, ứng dụng và hệ thống bên ngoài.

---

## Bắt đầu nhanh

Cần Git, Rust stable (file `rust-toolchain.toml` chọn channel `stable`) và toolchain biên dịch C kèm OpenSSL. Trên Debian/Ubuntu:

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libssl-dev git curl openssl bubblewrap
```

`bubblewrap` (`bwrap`) là sandbox trong `tuzygent.toml` của repo. Có thể dùng Docker thay cho bubblewrap; xem mục cấu hình bên dưới.

```bash
git clone https://github.com/tuzyvn/tuzygent
cd tuzygent

cargo build --release -p agent-cli -p agent-server

./target/release/agent-ctl -v
./target/release/agent-ctl engines --workspace .
./target/release/agent-ctl rig status
```

`-v`, `-V` và `--version` in version workspace, commit nguồn và ngày commit. Bản build local gắn hậu tố `-dirty` khi cây làm việc còn thay đổi. Khi đóng gói có thể đặt `AGENTCTL_RELEASE_DATE=YYYY-MM-DD` trước lệnh build.

`engines` in engine đã nạp, driver trong cấu hình (`Configured Sandbox`) và driver máy dò được (`Detected OS Sandbox`). Lệnh `run` dùng driver đã cấu hình hoặc cờ `--sandbox`. `--test fast_echo` gọi binary `bash` trong process `agent-ctl`:

```bash
./target/release/agent-ctl engines --workspace . --test fast_echo
```

Chạy một mục tiêu qua sandbox đã cấu hình (trong repo này là bubblewrap):

```bash
./target/release/agent-ctl run \
  --agent-id demo-01 \
  --engine fast_echo \
  --sandbox bubblewrap \
  --workspace . \
  --goal "In một dòng xin chào"
```

Thiếu `bwrap` thì lệnh `run` với driver `bubblewrap` thất bại. Có image `tuzygent-engine:latest` thì dùng `--sandbox docker`.

Đặt token trước khi khởi động, và chỉ bind loopback khi chạy trên máy dev:

```bash
export TUZYGENT_API_TOKEN="$(openssl rand -hex 32)"
./target/release/agent-server --host 127.0.0.1 --port 8080 --workspace .

curl -fsS http://127.0.0.1:8080/health
curl -fsS -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  http://127.0.0.1:8080/api/v1/engines
```

`--api-token` nhận cùng giá trị với biến `TUZYGENT_API_TOKEN`. Một workspace chỉ có một daemon (khóa `storage/daemon.lock`).

Loopback không có token thì API mở và không yêu cầu bearer. Bind khác loopback mà không có `TUZYGENT_API_TOKEN` thì process thoát, trừ `--allow-unauthenticated-bind` hoặc `TUZYGENT_ALLOW_UNAUTHENTICATED_BIND=true`. Image trong `Dockerfile` lắng nghe `0.0.0.0`, nên container vẫn cần token.

`--sandbox host` và `sandbox_driver = "host"` cần `--dangerously-allow-host` hoặc `[security] allow_host_sandbox = true`. Cả hai đều ghi cảnh báo vì lệnh của agent chạy thẳng trên máy.

Quickstart luôn đặt token, bind `127.0.0.1`, và dùng bubblewrap hoặc docker.

`agent-ctl create` và `agent-ctl list` chỉ giữ agent trong RAM của đúng process vừa gọi. `list` mở supervisor mới nên in danh sách rỗng. Tác tử dùng khi `run` là id gắn trên task; roster bền nằm ở `agents/*.md`.

---

## Tài liệu

| Tài liệu | Nội dung |
| :--- | :--- |
| [INTEGRATION.md](INTEGRATION.md) | Tích hợp vào dự án khác: CLI, REST, SDK, MCP |
| [ACCOUNTS.md](ACCOUNTS.md) | Quản lý & chuyển đổi tài khoản subscription cho Codex và Claude Code |
| [docs/index.html](docs/index.html) | Trang tài liệu HTML giao diện light theme tổng hợp kiến trúc &amp; API Core |
| [HINDSIGHT_INTEGRATION.md](HINDSIGHT_INTEGRATION.md) | Bộ nhớ dài hạn Hindsight 3 tầng (`Shared` / `Project` / `Persona`) qua `hindsight-embed` |
| [HARNESS.md](HARNESS.md) | Vòng nghiên cứu và benchmark |
| [STACKPILOT_INTEGRATION.md](STACKPILOT_INTEGRATION.md) | Ghép StackPilot |
| [AUDIT_REPORT.md](AUDIT_REPORT.md) | Rà soát 02/11/2026, có đối chiếu lại trên `main` |
| [IMPROVEMENT_PLAN.md](IMPROVEMENT_PLAN.md) | Kế hoạch độ tin cậy thực thi |
| [MODEL_ROUTING.md](MODEL_ROUTING.md) | Định tuyến model theo bước OODA |
| [PAPER_ORCHESTRA_EVALUATION.md](PAPER_ORCHESTRA_EVALUATION.md) | Đánh giá và áp dụng Paper-Orchestra |
| [DESKTOP_APP.md](DESKTOP_APP.md) | Ứng dụng desktop |
| [RESEARCH_BACKLOG.md](RESEARCH_BACKLOG.md) | Đề tài đang mở |
| [docs/backlog/ARCHIVE.md](docs/backlog/ARCHIVE.md) | Đề tài đã xong |
| [docs/backlog/DEFERRED.md](docs/backlog/DEFERRED.md) | P2 còn chặn |
| [CHANGELOG.md](CHANGELOG.md) | Các thay đổi đã merge trên `main` |
| [RELEASING.md](RELEASING.md) | Semver và cách cắt bản |
| [SECURITY.md](SECURITY.md) | Mô hình đe doạ và cách báo cáo lỗ hổng |

CI trên `main` chạy bốn job với toolchain stable: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, và harness (`python3 harness/test_backlog_format.py`, `python3 harness/test_version_policy.py`).

---

## Cấu trúc workspace

```text
tuzygent/
├── Cargo.toml
├── rust-toolchain.toml         # channel stable
├── tuzygent.toml               # engine và sandbox của workspace
├── Dockerfile
├── docker-compose.yml
├── LICENSE-MIT
├── LICENSE-APACHE
├── CHANGELOG.md
├── RELEASING.md
├── agents/                     # architect, developer, reviewer, sre
├── crates/
│   ├── agent-domain/
│   ├── agent-engine/
│   ├── agent-memory/
│   ├── agent-runtime/
│   ├── agent-core/             # SDK
│   ├── agent-cli/              # binary agent-ctl
│   └── agent-server/           # binary agent-server
├── docs/backlog/               # ARCHIVE.md, DEFERRED.md
├── examples/
└── harness/
```

Dữ liệu runtime nằm trong workspace đang chạy: `memory/scratchpad.md` (CLI `run`), `memory/scratchpad_<task_id>.md` (daemon `POST /api/v1/tasks/run`), `memory/MEMORY.md`, `storage/harness_memory/structured_lessons.json`, `storage/harness_memory/harness_lessons.json`, và `storage/tasks.db`.

---

## SDK

Trong `Cargo.toml` của ứng dụng Rust:

```toml
[dependencies]
agent-core = { git = "https://github.com/tuzyvn/tuzygent", branch = "main" }
tokio = { version = "1", features = ["full"] }
```

Cùng máy, có thể trỏ path `../tuzygent/crates/agent-core`.

```rust
use agent_core::prelude::*;
use std::sync::Arc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let bus = InterAgentBus::new(100);
    let supervisor = Arc::new(AgentSupervisor::new(bus.clone()));

    let identity = AgentIdentity {
        id: AgentId::from_str("secops-agent"),
        name: "SecOps Auditor".to_string(),
        description: "Automated security compliance verification".to_string(),
        autonomy_level: AutonomyLevel::Full,
        created_at: chrono::Utc::now(),
    };
    supervisor.register_agent(identity).await;
    println!("Active agents: {}", supervisor.list_agents().await.len());
    Ok(())
}
```

Ví dụ đóng gói sẵn:

```bash
cargo run -p agent-core --example embed_agent
cargo run -p agent-core --example run_goal -- /path/to/project "Mục tiêu"
```

Hướng dẫn tích hợp đầy đủ: [INTEGRATION.md](INTEGRATION.md).

`EngineInput::new(prompt, working_dir)` đặt `command_sandbox`, `on_event` và `on_stream_chunk` là `None`. Ba trường này do runtime gắn và không đọc từ JSON bên ngoài. `AutonomousOodaLoop::new` nhận engine, guardrail, scratchpad, durable memory và đường dẫn workspace.

---

## `agent-server`

```bash
export TUZYGENT_API_TOKEN="$(openssl rand -hex 32)"
cargo run -p agent-server -- --host 127.0.0.1 --port 8080 --workspace .
```

Cờ: `--host` / `-H` (mặc định `127.0.0.1`), `--port` / `-p` (mặc định `8080`), `--workspace` / `-w` (mặc định `.`), `--api-token`, `--allowed-origins` (biến `TUZYGENT_ALLOWED_ORIGINS`, nhiều origin cách nhau bằng dấu phẩy, không có wildcard).

Công khai, không cần token: `GET /health`, `GET /`, `GET /dashboard`, `GET /metrics`. Mọi route `/api/v1/*` và WebSocket cần `Authorization: Bearer <token>`. Request có header `Origin` mà origin không nằm trong danh sách cho phép thì nhận HTTP 403. Curl không gửi `Origin` nên không cần biến CORS.

| Phương thức và đường dẫn | Vai trò |
| :--- | :--- |
| `GET /health` | Liveness |
| `GET /api/v1/engines` | Engine đã nạp và sandbox |
| `GET /api/v1/accounts`, `POST /api/v1/accounts`, `POST /api/v1/accounts/switch`, `POST /api/v1/accounts/remove` | Quản lý và chuyển đổi tài khoản subscription (`codex`, `claude`) trong `~/.tuzygent/accounts.toml` |
| `GET /api/v1/agents`, `POST /api/v1/agents` | Danh sách và đăng ký agent trong RAM của daemon |
| `POST /api/v1/tasks/run` | Chạy OODA trong request rồi trả kết quả. JSON: `agent_id`, `goal`, và tuỳ chọn `engine`, `sandbox`, `persona_path` |
| `GET /api/v1/tasks`, `POST /api/v1/tasks` | Liệt kê, hoặc nhận task và trả HTTP 202 với `task_id`. JSON submit: `title`, `goal`, tuỳ chọn `priority` (`low`, `normal`, `high`, `critical`) và `engine` |
| `GET /api/v1/tasks/{id}` | Task, kết quả và `review_revision` |
| `POST /api/v1/tasks/{id}/cancel` | Huỷ task |
| `POST /api/v1/tasks/{id}/approve` | Phê duyệt task đang chờ, dùng engine mặc định của workspace |
| `POST /api/v1/tasks/{id}/review` | Duyệt kết quả thủ công. JSON: `revision`, `reviewer`, `approved`. `revision` lấy từ GET. Bản revision cũ trả HTTP 409 |
| `GET /api/v1/events` | SSE journal trong RAM. Replay bằng header `Last-Event-ID` hoặc query `last_event_id`. `follow=false` trả các sự kiện còn trong ring rồi đóng. Hai sequence này không dùng chung với bảng SQLite |
| `GET /api/v1/task-events` | Nhật ký bền trong SQLite, sống qua restart. Query `after`, `task_id`, `limit` |
| `GET /api/v1/ws` | WebSocket. Query `last_event_id` phát lại journal rồi nối đuôi. Không có query thì gửi JSON sự kiện như trước |

Header `Idempotency-Key` trên `POST /api/v1/tasks` dài 1–128 ký tự ASCII in được. Cùng khóa và cùng `title`, `goal`, `priority`, `engine` trả lại task cũ (`replayed: true`). Cùng khóa với nội dung khác trả HTTP 409. Khóa nằm trong SQLite và không có hạn dùng.

Khi daemon khởi động lại, task `Queued` còn engine hợp lệ được đưa lại hàng đợi. Task đã bắt đầu chạy chuyển sang chờ đối soát; side effect có thể đã xảy ra nên hệ thống không tự chạy lại. Task cũ thiếu engine cần xử lý tay.

WebSocket trên trình duyệt truyền token qua subprotocol, không đặt token trên URL:

```javascript
const socket = new WebSocket("ws://127.0.0.1:8080/api/v1/ws", ["tuzygent", apiToken]);
```

Replay SSE và nhật ký bền:

```bash
curl -N -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  -H "Last-Event-ID: 0" \
  "http://127.0.0.1:8080/api/v1/events?follow=false"

curl -fsS -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  "http://127.0.0.1:8080/api/v1/task-events?after=0"
```

Journal bus có sức chứa cố định. Subscriber chậm nhận sự kiện `stream.lagged` thay vì một bộ đệm không giới hạn. `after` của `/api/v1/task-events` đếm dòng bảng `task_events`, không phải sequence của journal SSE.

---

## `agent-ctl`

```bash
cargo build --release -p agent-cli
# binary: target/release/agent-ctl
```

Cập nhật binary đã cài từ `https://github.com/tuzyvn/tuzygent.git`, nhánh `main`. Lệnh clone vào thư mục tạm, build release, kiểm tra `--version`, rồi mới thay file. Thư mục chứa binary cần quyền ghi. Symlink được thay ở đích của symlink.

```bash
agent-ctl update --check
agent-ctl update
```

`agent-ctl update` chỉ build lại binary local từ `main`, sau đó chạy best-effort bước đồng bộ/nâng cấp `hindsight-embed` nếu có `uv` (bỏ qua bằng `TUZYGENT_SKIP_HINDSIGHT=1`). Số phiên bản, [CHANGELOG.md](CHANGELOG.md) và GitHub Release được cắt theo [RELEASING.md](RELEASING.md). Harness không tự tăng version khi benchmark đạt. Muốn bump, commit và cài binary local thì gọi tường minh `./scripts/run_harness.sh --release`. Lệnh đó không tạo git tag.

```bash
./target/release/agent-ctl engines --workspace .
./target/release/agent-ctl engines --workspace . --models
./target/release/agent-ctl models --workspace . --engine codex
./target/release/agent-ctl engines --test fast_echo
./target/release/agent-ctl accounts add codex work --activate
./target/release/agent-ctl accounts login codex work
./target/release/agent-ctl accounts use codex work

./target/release/agent-ctl run \
  --agent-id sre-01 \
  --goal "Tối ưu hóa Docker và kiểm tra bảo mật" \
  --engine antigravity \
  --model gemini-4-neon-high \
  --sandbox bubblewrap \
  --workspace .

./target/release/agent-ctl demo-multi-agent
./target/release/agent-ctl rig status
./target/release/agent-ctl rig coordinate --list-targets

./target/release/agent-ctl rig coordinate \
  --caller lead-operator \
  --bots architect,developer \
  --instructions "Kiểm tra kiến trúc và đề xuất bản vá" \
  --done-when "must_contain:APPROVED" \
  --consult
```

`run` còn nhận `--workspace` (mặc định `.`), `--engine` (rỗng thì lấy `defaults.engine`), `--account` (ghi đè tài khoản subscription `codex`/`claude` hoặc `default`), `--sandbox`, `--persona-path`, `--timeout`. `--auto-approve` mặc định bật. `demo-multi-agent` có alias `multi-agent` và `collab`.

`rig` còn có `up`, `down`, `run`, `snapshot`, `restore`. `--spec` mặc định là thư mục `agents`. `coordinate` giới hạn 1–4 bot, `--depth` mặc định 0, `--max-depth` mặc định 3, `--rework`, `--no-reply`, `--ancestors`, `--engine`.

Lệnh `accounts` (xem [ACCOUNTS.md](ACCOUNTS.md)), `inspect`, `replay`, `fork`, `memory`, `persona`, `workflow` và MCP stdio có trong `--help`.

---

## Subagent Markdown

Mỗi `agents/<id>.md` có YAML frontmatter và thân Markdown làm system prompt. `rig` không truyền `--spec` thì `discover_workspace_roster` đọc theo thứ tự:

1. `agents/*.md`
2. `.tuzygent/agents/*.md`
3. `.claude/agents/*.md`
4. Roster gắn sẵn `architect`, `developer`, `reviewer` khi chưa có thư mục nào chứa file Markdown

`--spec <file>.yaml` vẫn nạp Rig YAML cũ. Ví dụ Codex: `examples/codex-rig.yaml`.

`coordinate_bots` từ chối mục tiêu trùng, từ chối gọi vào caller hoặc ancestor, và phát sự kiện `rig.coordinate.*`. `consult` là tham vấn chỉ đọc. `rework` gửi yêu cầu sửa. `reply_mode` mặc định chờ và ghép kết quả; `--no-reply` gửi một chiều. `done_when` hiểu `must_contain:<token>`. Process con nhận `TUZYGENT_BOT_ID`, `TUZYGENT_THREAD_ID`, `TUZYGENT_TURN_DEPTH`, `TUZYGENT_ASSIGNED_BY`, `TUZYGENT_CONSULT_ONLY`.

`agent-domain` che secret trước khi ghi bộ nhớ bền và bọc dữ liệu ngoài trong envelope nguồn gốc. Sandbox áp `SANDBOX_ENV_NEVER_LIST` (`LD_PRELOAD`, `DYLD_*`, `BASH_ENV`, …) và `verify_sandbox_plan` trước khi chạy. Engine CLI (`claude`, `codex`, `antigravity`/`agy`) chạy như driver cục bộ cho một người dùng, bằng đăng nhập của chính người đó. Tuzygent không xoay vòng nhiều tài khoản để vượt hạn mức và không đóng gói tài khoản thuê bao thành API: daemon không có `/v1/chat/completions` hay `/v1/models`. Cần truy cập qua API thì dùng engine API key (`openai_compatible`).

**Điều khoản Antigravity** ([terms](https://antigravity.google/terms), [FAQ](https://antigravity.google/docs/faq/)). Được phép chạy `agy -p` nguyên bản như công cụ hoặc agent con của harness khác. Cấm dùng đăng nhập (OAuth token) của Antigravity trong phần mềm khác, sửa hoặc lách runtime, dùng nó làm proxy mô hình thô cho vòng lặp agent bên ngoài, và dùng chung, gộp hay bán lại một tài khoản cho nhiều người. Tuzygent tuân theo như sau:

- Engine `antigravity` chỉ gọi binary `agy` chính thức qua `agy -p`; Tuzygent không đọc token của nó.
- Antigravity chỉ nhận nguyên nhiệm vụ để tự làm. Tuzygent không gửi cho nó các lời gọi chỉ để sinh chữ điều khiển vòng lặp của Tuzygent: planner giao cả mục tiêu thành một bước, remediation giao lại đúng bước hỏng kèm lỗi, critic và refiner từ chối engine này (`agent_engine::policy`).
- Mỗi `mount_credentials` chỉ vào sandbox của engine sở hữu nó (`engines = [...]`; bỏ trống thì suy theo đường dẫn: `~/.gemini`, `antigravity` → antigravity, `~/.claude` → claude, `~/.codex` → codex). Biến `ANTIGRAVITY_*`, `AGY_*`, `GEMINI_*` chỉ vào sandbox antigravity (và engine generic tên `gemini`). Lệnh kiểm tra (verification) không nhận đăng nhập của engine nào. Driver `host` không có sandbox nên không tách được; đừng dùng nó cùng nhiều engine.
- Daemon chỉ dành cho một người, bằng đăng nhập của chính người đó; không mở daemon cho nhiều người dùng chung một tài khoản Antigravity.

---

## Cấu hình engine

Thứ tự gộp, lớp sau ghi đè lớp trước khi trường không rỗng: mặc định trong code, `~/.tuzygent/engines.toml`, rồi file workspace đầu tiên tìm thấy trong `tuzygent.toml`, `.tuzygent.toml`, `.tuzygent/engines.toml`.

Mặc định trong code khi bỏ key: `engine = "antigravity"`, `timeout_seconds = 300`, `sandbox_driver = "docker"`, `sandbox_image = "tuzygent-engine:latest"`. File `tuzygent.toml` của repo đặt timeout 600 giây và `sandbox_driver = "bubblewrap"`.

```toml
[defaults]
engine = "antigravity"
timeout_seconds = 600
sandbox_driver = "bubblewrap" # bubblewrap | docker | host
sandbox_image = "tuzygent-engine:latest"
max_parallel_subtasks = 4     # subtask độc lập chạy song song; 1 = tuần tự

[security]
# Host không có cô lập. Bật một trong hai khi cố ý dùng sandbox_driver = "host":
# allow_host_sandbox = true
# và trên CLI: --dangerously-allow-host
# redact_secrets = ["literal-that-must-not-appear-in-logs"]
allowed_env_vars = [
    "CODEX_API_KEY",
    "CODEX_BIN",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "OPENAI_API_KEY",
    "ANTIGRAVITY_API_KEY",
    "AGY_BIN"
]
mount_credentials = [
    { source = "~/.codex/auth.json", target = "/root/.codex/auth.json", readonly = true, engines = ["codex"] },
    { source = "~/.gemini", target = "/root/.gemini", readonly = true, engines = ["antigravity"] },
    { source = "~/.claude", target = "/root/.claude", readonly = true, engines = ["claude"] }
]

[engines.antigravity]
kind = "antigravity" # antigravity | claude_code | codex | generic | openai | mock
binary_path = "agy"
args = ["--interactive=false", "--output-format", "stream-json", "--message", "{prompt}"]
interactive_fallback = "tmux"

[engines.claude]
kind = "claude_code"
binary_path = "claude"
args = ["-p", "{prompt}", "--output-format", "json"]
interactive_fallback = "tmux"

[engines.codex]
kind = "codex"
output_parser = "codex_jsonl"

[engines.fast_echo]
kind = "generic"
binary_path = "bash"
args = ["-c", 'printf "%s\n" "[FastEcho Engine]:" "$1"', "fast_echo", "{prompt}"]
output_parser = "raw"
```

`[engines.<tên>]` còn nhận `model`, `account` (ghim tên tài khoản subscription cho `codex`/`claude`, xem [ACCOUNTS.md](ACCOUNTS.md)) và `env`. `run` và `POST /api/v1/tasks/run` dùng driver đã cấu hình cho planner và remediation. Tên engine không có trong cấu hình thì lệnh trả lỗi.

`./scripts/bootstrap.sh` dò binary trong `PATH` và mise, ghi `~/.tuzygent/engines.toml`, đồng thời tự cài/cấu hình `hindsight-embed` theo engine mặc định nếu có `uv` (xem [HINDSIGHT_INTEGRATION.md](HINDSIGHT_INTEGRATION.md), bỏ qua bằng `TUZYGENT_SKIP_HINDSIGHT=1`). Script chọn `sandbox_driver = "host"` khi máy không có `bwrap`. File đó không tự bật `allow_host_sandbox`, nên `run` với driver host cần `--dangerously-allow-host` hoặc thêm `[security] allow_host_sandbox = true`.

### Engine OpenAI-compatible

Khai báo một endpoint Chat Completions trong `tuzygent.toml`. Ví dụ dùng máy chủ local không cần khóa; thay `model-id` bằng ID do endpoint cung cấp:

```toml
[engines.custom_llm]
kind = "openai_compatible"
base_url = "http://127.0.0.1:8000/v1"
model = "model-id"
```

Tuzygent gửi tin nhắn hệ thống và người dùng tới `<base_url>/chat/completions` rồi đọc `choices[0].message.content`. Adapter chỉ trao đổi văn bản.

Dịch vụ cần Bearer token thì thay `base_url` bằng `credential_profile = "TEAM"` và đặt `TUZYGENT_TEAM_BASE_URL`, `TUZYGENT_TEAM_API_KEY` trong môi trường của CLI hoặc daemon. URL và khóa đọc cùng một profile; nhiều engine có thể dùng chung profile với model ID khác nhau.

```bash
cargo run -p agent-cli -- engines --workspace . --test custom_llm
```

Chọn engine qua `--engine`, trường `engine` của REST hoặc của seat trong Rig. Định tuyến model theo từng bước OODA: [MODEL_ROUTING.md](MODEL_ROUTING.md).

---

## Docker

`docker-compose.yml` build `Dockerfile`, publish `127.0.0.1:8080`, và bắt buộc `TUZYGENT_API_TOKEN` đã có giá trị. Service trong file compose tên `agent-core-daemon`. Process trong image lắng nghe `0.0.0.0:8080`, nên container không có token sẽ thoát. Lối tắt có chủ đích là `TUZYGENT_ALLOW_UNAUTHENTICATED_BIND=true`.

Mặc định binary lắng nghe `127.0.0.1`. Không có token thì API trên loopback mở và không yêu cầu bearer. Bind địa chỉ không phải loopback mà thiếu `TUZYGENT_API_TOKEN` hoặc `--api-token` thì process thoát, trừ `--allow-unauthenticated-bind`. `/health` công khai. Khi có token, mọi REST API và WebSocket còn lại đều cần token.

```bash
export TUZYGENT_API_TOKEN="$(openssl rand -hex 32)"
docker compose up --build -d
curl -fsS http://127.0.0.1:8080/health
```

Đặt `TUZYGENT_ALLOWED_ORIGINS=https://dashboard.example` nếu trình duyệt cần truy cập API. Nhiều origin phân cách bằng dấu phẩy; không dùng wildcard. WebSocket trong trình duyệt truyền token qua subprotocol (không đặt token trong URL):

```javascript
const socket = new WebSocket("wss://api.example/api/v1/ws", ["tuzygent", apiToken]);
```

Khi truy cập qua mạng, đặt server sau reverse proxy có HTTPS/WSS.

Image daemon có `agent-ctl` và `agent-server`. Image này không chứa CLI của từng model. Sandbox Docker dùng image riêng, mặc định `tuzygent-engine:latest`, và cần image đó có sẵn locally thì bước dò driver mới chọn Docker. Container sandbox được đặt tên `tuzygent-<uuid>` và gỡ khi lần chạy kết thúc.

`defaults.sandbox_driver` và `--sandbox` bọc planner lẫn remediation. Driver lỗi thì lệnh trả lỗi, không chuyển sang host. `host` chỉ chạy khi có `--dangerously-allow-host` hoặc `[security] allow_host_sandbox = true`; cả hai đều ghi cảnh báo vì lệnh của agent chạy thẳng trên máy.

```toml
[defaults]
sandbox_driver = "docker"
sandbox_image = "your-registry/agent-engines:your-tag"
timeout_seconds = 180
```

Bubblewrap chỉ mount workspace, runtime hệ thống và credential đã khai báo. Executable nằm ngoài các đường dẫn đó cần được cài trong `/usr` hoặc nằm trong image Docker.

---

## Codex CLI

`CodexEngine` gọi `codex exec --json --sandbox workspace-write` với `approval_policy="never"`, và vẫn nằm trong sandbox OS của OODA. Model lấy từ cấu hình Codex khi engine hoặc seat không khai báo `model`. Binary lấy từ `binary_path`, rồi `CODEX_BIN`, rồi `codex` trên `PATH`.

```bash
cargo run -p agent-cli -- run \
  --agent-id dev-01 \
  --engine codex \
  --workspace . \
  --goal "Kiểm tra và sửa lỗi trong dự án"
```

```bash
curl -fsS http://127.0.0.1:8080/api/v1/tasks/run \
  -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"agent_id":"dev-01","engine":"codex","goal":"Kiểm tra và sửa lỗi trong dự án"}'
```

```bash
cargo run -p agent-cli -- rig run \
  --spec examples/codex-rig.yaml \
  --workspace . \
  --goal "Sửa lỗi và kiểm tra thay đổi"
```

`CODEX_API_KEY` nằm trong whitelist môi trường mặc định. Đăng nhập ChatGPT đã lưu được mount chỉ đọc từ `~/.codex/auth.json` tới `/root/.codex/auth.json`. SDK xuất `CodexEngine`. `EngineOutput.session_id` là UUID session; `engine.resume(&input, session_id)` tiếp tục đúng session đó. Mỗi `execute()` mở session mới. Resume hiện có trên SDK, chưa có endpoint REST.

`on_event` nhận từng dòng JSONL. OODA chuyển tiếp qua `task.engine_event` trên bus và WebSocket. `on_stream_chunk` nhận message agent đã hoàn tất. Adapter trả thành công khi có `turn.completed` và message cuối hợp lệ.

```bash
cargo run -p agent-engine --example codex_delegate -- "${CODEX_BIN:-codex}" /path/to/scratch-repo
```

Thêm UUID session ở cuối để thử resume. Đối chiếu cờ với [Non-interactive mode](https://learn.chatgpt.com/docs/non-interactive-mode) và [Developer commands](https://learn.chatgpt.com/docs/developer-commands).

---

## Paper-Orchestra: refinement đơn điệu, grounding gate và DAG song song

Phân tích chi tiết: [PAPER_ORCHESTRA_EVALUATION.md](PAPER_ORCHESTRA_EVALUATION.md). Các cơ chế chuyển thể từ `google-research/paper-orchestra`:

- **Refinement nhiều phản biện** (`agent_domain::refinement`, `agent_runtime::refinement`): `EngineCriticPanel` chạy song song, mặc định 3 vòng × 3 reviewer. `evaluate_monotonic_gate` chỉ nhận bản tốt hơn, phân xử hòa bằng tổng điểm các trục, và rollback khi điểm giảm.
- **Grounding bằng chứng** (`agent_domain::grounding`): đối chiếu ứng viên bằng Levenshtein có kiểm tra mốc thời gian (`VerificationMatchPolicy`), trích khóa tham chiếu (`[@key]`, `[ref:key]`, `\cite{...}`) và kiểm tỷ lệ phủ (`GroundingPolicy`).
- **DAG song song theo wave** (`workflow_dag`): chạy song song các nhánh độc lập (`--max-parallelism`, mặc định `4`), kiểm `WorkflowPortType::JsonObject { required_keys }` lúc chạy, hỗ trợ node `refinementNode` / `groundingGateNode` và mẫu 5 giai đoạn `WorkflowDefinition::orchestrated_synthesis`.

---

## Ứng dụng desktop (`tuzygent-desktop`)

Kiến trúc và hướng dẫn: [DESKTOP_APP.md](DESKTOP_APP.md). Ứng dụng thuần Rust (`egui`/`eframe`, `crates/agent-desktop`) chạy Wayland/X11, hiển thị đủ tiếng Việt và đồng bộ bảng màu Omarchy (`~/.local/state/omarchy/current/theme/colors.toml`).

```bash
cargo run -p agent-desktop -- --workspace /path/to/repo
# Kết nối daemon agent-server (hoặc bấm "Khởi động Daemon" trên thanh trên):
TUZYGENT_API_TOKEN="secret" cargo run -p agent-desktop -- --mode daemon --server-url http://127.0.0.1:8080
# Cài vào app launcher: ~/.local/bin/tuzygent-desktop, icon SVG và file .desktop
./scripts/install_desktop.sh
```

Có 9 màn hình (`Ctrl+1..6`, `Ctrl+8..0`). Màn mặc định là **Giao việc** với 4 chế độ: `Hỏi đáp nhanh` (streaming, luôn chạy local), `OODA Tự hành` (bổ sung chỉ thị giữa chừng, dừng ngay), `Nhóm Rig` và `PaperOrchestra DAG`. 8 màn còn lại: Tổng quan & Live Bus, Tác vụ & OODA, Rig & `coordinate_bots`, Workflow DAG Studio, Engine & Sandbox, Trí nhớ, Personas & Guardrail, MCP & Daemon Health.

---

## Giấy phép

Mã nguồn phát hành theo MIT hoặc Apache-2.0, do người dùng chọn. Văn bản đầy đủ nằm ở [LICENSE-MIT](LICENSE-MIT) và [LICENSE-APACHE](LICENSE-APACHE). Metadata workspace ghi `license = "MIT OR Apache-2.0"`. Bản quyền © 2026 Võ Hoàng Tú.
