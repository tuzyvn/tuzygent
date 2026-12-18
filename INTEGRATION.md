# Tích hợp Tuzygent vào dự án khác

Tài liệu này dành cho người muốn dùng Tuzygent trên một repo **khác** repo Tuzygent: thêm cấu hình vào dự án đích, rồi gọi agent qua CLI, REST, SDK Rust hoặc MCP.

Mọi lệnh bên dưới giả định `agent-ctl` và `agent-server` đã có trong `PATH`. Build một lần từ repo Tuzygent:

```bash
git clone https://github.com/tuzyvn/tuzygent
cd tuzygent
cargo build --release -p agent-cli -p agent-server
install -m 755 target/release/agent-ctl target/release/agent-server ~/.local/bin/
```

Cập nhật về sau bằng `agent-ctl update`.

---

## 1. Chọn cách tích hợp

| Cách | Hợp khi | Dự án đích cần |
| :--- | :--- | :--- |
| **CLI** `agent-ctl` | Script, Makefile, CI, hook git | Binary `agent-ctl` |
| **Daemon REST/WebSocket** `agent-server` | Ứng dụng viết bằng ngôn ngữ bất kỳ, dashboard, hàng đợi task | Một daemon chạy cho mỗi workspace |
| **SDK Rust** `agent-core` | Ứng dụng Rust muốn chạy agent trong cùng process | Dependency `agent-core` |
| **MCP stdio** `agent-ctl mcp` | Client MCP (IDE, trợ lý) cần đọc roster hoặc thử workflow | Binary `agent-ctl` |

Cả bốn cách đọc chung một cấu hình là `tuzygent.toml` trong thư mục gốc của dự án đích, gọi là **workspace**. Agent chỉ làm việc bên trong workspace đó.

---

## 2. Chuẩn bị dự án đích

### 2.1. `tuzygent.toml`

Tạo file ở thư mục gốc dự án. Bản tối thiểu:

```toml
[defaults]
engine = "claude"
timeout_seconds = 600
sandbox_driver = "bubblewrap"   # bubblewrap | docker | host

[security]
allowed_env_vars = ["ANTHROPIC_API_KEY"]
mount_credentials = [
    # engines: engine nào được nhận mount này. Đăng nhập Antigravity (~/.gemini) không bao giờ vào sandbox engine khác.
    { source = "~/.claude", target = "/root/.claude", readonly = true, engines = ["claude"] },
]

[engines.claude]
kind = "claude_code"
binary_path = "claude"
args = ["-p", "{prompt}", "--output-format", "json"]
```

Thứ tự gộp cấu hình: mặc định trong code, rồi `~/.tuzygent/engines.toml` (chung cho cả máy), rồi file đầu tiên tìm thấy trong workspace theo thứ tự `tuzygent.toml`, `.tuzygent.toml`, `.tuzygent/engines.toml`. Lớp sau ghi đè lớp trước. Vì vậy, khai báo engine dùng chung trong `~/.tuzygent/engines.toml` (chạy `./scripts/bootstrap.sh` trong repo Tuzygent để sinh file này), và chỉ giữ phần riêng của dự án trong `tuzygent.toml`.

Kiểm tra:

```bash
cd /path/to/project
agent-ctl engines --workspace .
agent-ctl engines --workspace . --test claude
```

### 2.2. Chọn engine

| `kind` | Dùng cho |
| :--- | :--- |
| `claude_code`, `codex`, `antigravity` | CLI của nhà cung cấp, đăng nhập bằng tài khoản của chính người chạy |
| `openai_compatible` | Endpoint Chat Completions dùng API key, hoặc máy chủ local (vLLM, llama.cpp, Ollama…) |
| `generic` | Bất kỳ binary nào nhận prompt qua `{prompt}` |
| `mock` | Test và CI không cần model thật |

Engine qua API key:

```toml
[engines.team_llm]
kind = "openai_compatible"
credential_profile = "TEAM"   # đọc TUZYGENT_TEAM_BASE_URL và TUZYGENT_TEAM_API_KEY
model = "model-id"
```

**Điều khoản nhà cung cấp.** Engine CLI chỉ là driver cục bộ cho một người dùng. Đừng chia sẻ một đăng nhập thuê bao cho nhiều người, đừng xoay vòng nhiều tài khoản để vượt hạn mức, và đừng bọc đăng nhập thuê bao thành API cho phần mềm khác. Khi chính bạn sở hữu nhiều tài khoản subscription `codex` hoặc `claude` (ví dụ Work ↔ Personal), có thể chuyển đổi thủ công giữa các thư mục cô lập qua `agent-ctl accounts` hoặc trường `account = "<tên>"` trên `[engines.<tên>]` (xem [ACCOUNTS.md](ACCOUNTS.md)). Hệ thống dùng chung hoặc dịch vụ phục vụ người khác thì dùng `openai_compatible` với API key.

### 2.3. Sandbox

| Driver | Cô lập | Ghi chú |
| :--- | :--- | :--- |
| `bubblewrap` | Mount workspace, runtime hệ thống và credential đã khai báo | Cần `bwrap`. Binary ngoài `/usr` phải được mount hoặc cài vào `/usr` |
| `docker` | Container `tuzygent-<uuid>` từ `sandbox_image` | Image phải có sẵn local. Mặc định `tuzygent-engine:latest` |
| `host` | **Không có** | Chỉ chạy khi có `[security] allow_host_sandbox = true`, `--dangerously-allow-host` hoặc `"allow_host": true` trên REST |

Driver lỗi thì lệnh dừng; Tuzygent không tự chuyển sang `host`. Biến môi trường chỉ vào sandbox khi có tên trong `allowed_env_vars`. `TUZYGENT_API_TOKEN` và các biến nguy hiểm (`LD_PRELOAD`, `BASH_ENV`, …) không bao giờ được truyền vào.

### 2.4. Tốc độ và chi phí

Thời gian của một task chủ yếu là thời gian chờ model, nên ba khóa sau ảnh hưởng nhiều nhất:

```toml
[defaults]
timeout_seconds = 600        # áp cho cả bước lập kế hoạch và bước sửa lỗi
max_parallel_subtasks = 4    # 1 = chạy tuần tự

[model_routing]              # model rẻ cho lập kế hoạch/kiểm chứng, xem MODEL_ROUTING.md
enabled = true
```

Bộ lập kế hoạch ghi `depends_on` cho từng subtask. Các subtask không phụ thuộc nhau được gọi engine cùng lúc (tối đa `max_parallel_subtasks`), còn kiểm chứng, sửa lỗi và checkpoint vẫn chạy theo thứ tự kế hoạch. Subtask không có `depends_on` (kế hoạch cũ, subtask tự tạo qua SDK) chạy tuần tự như trước. Đặt `max_parallel_subtasks = 1` nếu các bước của dự án hay đụng cùng file.

### 2.5. Roster agent (tuỳ chọn)

Đặt agent riêng của dự án ở `agents/*.md`, `.tuzygent/agents/*.md` hoặc `.claude/agents/*.md`. Thiếu cả ba thì Tuzygent dùng roster sẵn có `architect`, `developer`, `reviewer`.

```markdown
---
id: migrator
name: DB Migrator
description: Viết và kiểm tra migration cho Postgres.
capabilities: [sql, migration]
engine: claude
harness: process
autonomy: full
---

Bạn là agent chuyên migration. Mỗi migration phải có bản rollback và chạy được trên DB rỗng.
```

Các trường hợp lệ: `id`, `name`, `description`, `role`, `capabilities`, `tools`, `engine`, `model`, `harness` (mặc định `process`), `autonomy`. Thân Markdown là system prompt.

```bash
agent-ctl rig status
agent-ctl rig coordinate --list-targets
```

### 2.6. `.gitignore`

Tuzygent ghi dữ liệu runtime vào workspace:

```gitignore
/memory/scratchpad*.md
/storage/
```

`memory/MEMORY.md` chứa bài học dài hạn của agent. Muốn chia sẻ cho cả nhóm thì commit file này, không thì thêm vào `.gitignore`.

### 2.7. Bộ nhớ dài hạn Hindsight 3 tầng (tuỳ chọn)

Khi chạy Tuzygent làm nhân tác tử cho hệ thống nhiều dự án và nhiều persona, sau khi chạy `./scripts/bootstrap.sh` hoặc `./examples/hindsight_setup.sh`, Hindsight sẽ **tự động kích hoạt** (hoặc bật/tắt tường minh qua `TUZYGENT_HINDSIGHT=1|0`) để cô lập bộ nhớ theo 3 tầng bank độc lập (`Shared`, `Project` từ `HINDSIGHT_PROJECT_ID` hoặc canonical workspace path + SHA-256, và `Persona`). Chi tiết biến môi trường, ánh xạ provider từ `EngineKind` và mẫu MCP xem tại [HINDSIGHT_INTEGRATION.md](HINDSIGHT_INTEGRATION.md) và [examples/hindsight-mcp.json](examples/hindsight-mcp.json).

---

## 3. CLI

Chạy một mục tiêu:

```bash
agent-ctl run \
  --agent-id ci-01 \
  --workspace /path/to/project \
  --goal "Chạy cargo test và sửa test đầu tiên bị lỗi"
```

| Cờ | Mặc định | Ý nghĩa |
| :--- | :--- | :--- |
| `--workspace` | `.` | Thư mục gốc dự án đích |
| `--engine` | `defaults.engine` (hoặc `engine` của persona) | Tên một `[engines.<tên>]` |
| `--model` | `model` của persona hoặc cấu hình engine | Ghi đè model chạy cho phiên này (vd `gpt-6.2-sol`) |
| `--account` | `account` của engine hoặc active trong `~/.tuzygent/accounts.toml` | Ghi đè tài khoản subscription `codex`/`claude` (hoặc `default`) |
| `--sandbox` | `defaults.sandbox_driver` | Ghi đè driver |
| `--persona-path` | — | Thư mục persona (có thể khai báo `engine`/`model` mặc định trong `profile.yaml`, `profile.json`, hoặc `- **Engine**:` / `- **Model**:` ở `IDENTITY.md`) |
| `--timeout` | `defaults.timeout_seconds` | Giây |
| `--dangerously-allow-host` | tắt | Cho phép driver `host` |

Xem danh sách model hỗ trợ/khả dụng của các engine:

```bash
agent-ctl models --workspace /path/to/project
agent-ctl models --workspace /path/to/project --engine codex --json
agent-ctl engines --workspace /path/to/project --models
```

Quản lý và chuyển đổi thủ công tài khoản subscription cho Codex và Claude Code (chi tiết tại [ACCOUNTS.md](ACCOUNTS.md)):

```bash
agent-ctl accounts add codex work --activate
agent-ctl accounts login codex work
agent-ctl accounts use codex work
agent-ctl accounts list --probe
```

Nhiều agent phối hợp:

```bash
agent-ctl rig coordinate \
  --caller lead \
  --bots architect,developer \
  --instructions "Rà soát module auth và đề xuất bản vá" \
  --done-when "must_contain:APPROVED" \
  --consult
```

Workflow DAG trong `workflows/catalog.json` của dự án:

```bash
agent-ctl run-workflow --workspace . --workflow-id release-check --max-parallelism 4
```

### Trong CI

```yaml
# .github/workflows/agent.yml (trích)
- name: Agent review
  env:
    TUZYGENT_TEAM_BASE_URL: ${{ secrets.LLM_BASE_URL }}
    TUZYGENT_TEAM_API_KEY: ${{ secrets.LLM_API_KEY }}
  run: |
    sudo apt-get install -y bubblewrap
    agent-ctl run --agent-id ci --engine team_llm --workspace . \
      --goal "Đọc diff của PR và liệt kê rủi ro"
```

CI chạy cho nhiều người nên dùng engine API key (`openai_compatible`), không dùng đăng nhập thuê bao cá nhân. Mã thoát khác 0 khi task thất bại.

---

## 4. Daemon REST/WebSocket

Mỗi workspace chạy một daemon (khóa `storage/daemon.lock`):

```bash
export TUZYGENT_API_TOKEN="$(openssl rand -hex 32)"
agent-server --host 127.0.0.1 --port 8080 --workspace /path/to/project
```

- Bind ngoài loopback mà không có token thì daemon thoát.
- Trình duyệt gọi API cần `TUZYGENT_ALLOWED_ORIGINS=https://app.example` (nhiều origin cách nhau bằng dấu phẩy).
- Ra mạng thì đặt sau reverse proxy HTTPS/WSS.

### 4.1. Chạy đồng bộ

`POST /api/v1/tasks/run` chạy OODA ngay trong request và chỉ trả về khi xong.

```bash
curl -fsS http://127.0.0.1:8080/api/v1/tasks/run \
  -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"agent_id":"app-01","goal":"Thêm test cho hàm parse_date","engine":"claude"}'
```

| Trường | Bắt buộc | Ghi chú |
| :--- | :--- | :--- |
| `agent_id` | có | Nhãn gắn trên task |
| `goal` | có | Mục tiêu |
| `engine` | không | Mặc định `persona` rồi `defaults.engine` |
| `model` | không | Ghi đè model chạy cho phiên này (vd `gpt-6.2-sol`) |
| `project_id` | không | ID dự án tách bank Hindsight `Project` / `Persona` độc lập theo từng request |
| `sandbox` | không | `bubblewrap`, `docker`, `host` |
| `persona_path` | không | Thư mục persona trên máy daemon (hỗ trợ `engine`/`model` mặc định) |
| `allow_host` | không | `true` để chấp nhận `host` khi workspace chưa bật |

Phản hồi `200`:

```json
{"status":"Completed","task_id":"TASK-…","goal":"…","agent_id":"app-01","engine_used":"claude","subtasks_count":3}
```

Lỗi cấu hình (engine lạ, driver lỗi, `host` chưa được phép) trả `400`. Lỗi khi chạy trả `500` với `{"status":"failed","error":"…"}`.

### 4.2. Hàng đợi bất đồng bộ

Hợp với việc chạy lâu: gửi task, nhận `202`, rồi theo dõi.

```bash
curl -fsS http://127.0.0.1:8080/api/v1/tasks \
  -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  -H 'Content-Type: application/json' \
  -H 'Idempotency-Key: build-4821' \
  -d '{"title":"Nâng cấp deps","goal":"Nâng cấp dependency minor và chạy test","priority":"high"}'
# {"task_id":"TASK-…","status":"queued","replayed":false,"tracking_url":"/api/v1/tasks/TASK-…"}
```

- `priority`: `low`, `normal` (mặc định), `high`, `critical`.
- `Idempotency-Key` (1–128 ký tự ASCII in được): gửi lại cùng khóa với cùng nội dung thì nhận lại task cũ (`replayed: true`); cùng khóa nhưng nội dung khác thì nhận `409`. Nên dùng ID của job phía bạn để retry an toàn.

| Route | Việc |
| :--- | :--- |
| `GET /api/v1/tasks` | 50 task gần nhất |
| `GET /api/v1/tasks/{id}` | `task`, `result`, `review_revision` |
| `POST /api/v1/tasks/{id}/cancel` | Huỷ. Task đã xong trả lỗi `Cannot cancel a finished task` |
| `POST /api/v1/tasks/{id}/approve` | Cho chạy tiếp task đang chờ duyệt |
| `POST /api/v1/tasks/{id}/review` | `{"revision","reviewer","approved"}`; `revision` cũ trả `409` |

Khi daemon khởi động lại, task `Queued` được xếp lại hàng đợi. Task đang chạy dở chuyển sang chờ duyệt thay vì chạy lại, vì side effect có thể đã xảy ra.

### 4.3. Theo dõi sự kiện

| Nguồn | Sống qua restart | Cách đọc tiếp từ chỗ cũ |
| :--- | :--- | :--- |
| `GET /api/v1/events` (SSE) | Không (ring buffer trong RAM) | Header `Last-Event-ID` hoặc query `last_event_id` |
| `GET /api/v1/ws` (WebSocket) | Không | Query `last_event_id` |
| `GET /api/v1/task-events` | Có (SQLite) | Query `after`, lọc `task_id`, `limit` |

Hai loại sequence này độc lập với nhau. Client chậm nhận `stream.lagged` thay vì làm phình bộ nhớ; khi đó đọc lại từ `/api/v1/task-events`.

```javascript
// Trình duyệt: token đi qua subprotocol, không đặt trên URL
const ws = new WebSocket("wss://agent.example/api/v1/ws", ["tuzygent", apiToken]);
ws.onmessage = (e) => console.log(JSON.parse(e.data));
```

### 4.4. Ví dụ client (Python)

```python
import os, time, requests

BASE = "http://127.0.0.1:8080"
H = {"Authorization": f"Bearer {os.environ['TUZYGENT_API_TOKEN']}"}

r = requests.post(f"{BASE}/api/v1/tasks", headers={**H, "Idempotency-Key": "job-42"},
                  json={"title": "Lint", "goal": "Sửa mọi cảnh báo lint"})
r.raise_for_status()
task_id = r.json()["task_id"]

while True:
    t = requests.get(f"{BASE}/api/v1/tasks/{task_id}", headers=H).json()["task"]
    status = t["status"] if isinstance(t["status"], str) else next(iter(t["status"]))
    if status in ("Completed", "Failed", "Canceled", "Quarantined", "WaitingApproval"):
        print(status)
        break
    time.sleep(5)
```

`GET /health`, `GET /metrics` và `GET /dashboard` (trang chỉ đọc) không cần token.

### 4.5. Danh sách Model & Chạy Workflow DAG

- `GET /api/v1/models` (tùy chọn `?engine=codex`): trả danh sách model cấu hình và model dò được (`discover_models`).
- `POST /api/v1/workflows/run`: nhận `workflow` (`WorkflowDefinition`) hoặc `synthesis` (`OrchestratedSynthesisConfig`), cùng `trigger_payload`, `max_parallelism`, và `dry_run: true|false`. Trả `400` nếu đồ thị DAG hoặc schema kiểm tra thất bại.

---

## 5. SDK Rust

```toml
[dependencies]
agent-core = { git = "https://github.com/tuzyvn/tuzygent", tag = "v0.2.0" }
tokio = { version = "1", features = ["full"] }
anyhow = "1"
```

Ghim `tag` hoặc `rev` thay vì `branch = "main"` để build lặp lại được.

Đoạn sau chạy một mục tiêu theo đúng cách daemon làm: đọc `tuzygent.toml` của workspace, chọn engine, áp sandbox, rồi chạy vòng OODA.

```rust
use agent_core::prelude::*;
use std::path::Path;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let workspace = "/path/to/project";
    let goal = "Chạy test và sửa lỗi đầu tiên";

    let config = EnginesConfig::load_hierarchical(Some(Path::new(workspace)));
    let engine_name = config.defaults.engine.clone();
    let engine = agent_core::engine::configured_engine(&config, &engine_name, None)?;

    let sandbox = SandboxConfig::from_engines_config(&config)?;
    sandbox.ensure_host_execution_allowed()?; // từ chối `host` khi chưa opt-in

    let mut task = Task::new(goal, goal, Priority::Normal);
    task.assigned_agent = Some(AgentId::from_str("embedded-agent"));

    let ooda = AutonomousOodaLoop::new(
        engine,
        GuardrailPolicy::default_enterprise(),
        ScratchpadManager::for_task(workspace, &task.id.0),
        DurableMemoryStore::new(workspace),
        workspace,
    )
    .with_timeout_seconds(config.defaults.timeout_seconds)
    .with_max_parallel_subtasks(config.defaults.max_parallel_subtasks)
    .with_sandbox_config(sandbox);

    let status = ooda.run_goal(&mut task).await.map_err(anyhow::Error::msg)?;
    println!("{} → {status:?}", task.id);
    Ok(())
}
```

Bản chạy được nằm ở `crates/agent-core/examples/run_goal.rs`:

```bash
cargo run -p agent-core --example run_goal -- /path/to/project "Tóm tắt cấu trúc dự án"
```

Mở rộng thêm:

- `.with_bus(InterAgentBus::new(256))` rồi subscribe để nhận sự kiện `task.*` và `task.engine_event` theo thời gian thực.
- `.with_persona(PersonaLoader::load_from_dir(path).await?)` để gắn persona.
- `discover_workspace_roster(workspace)` đọc roster `agents/*.md` của dự án.
- `.with_max_parallel_subtasks(n)` đặt số subtask độc lập chạy cùng lúc (mặc định 4). Gán `subtask.depends_on = Some(vec![...])` khi tự dựng subtask để chúng được chạy song song.
- Không đổi `GuardrailPolicy::default_enterprise()` sang chính sách lỏng hơn nếu agent chạm vào dữ liệu thật.

---

## 6. MCP stdio

```bash
agent-ctl mcp --workspace /path/to/project
```

Server JSON-RPC 2.0 trên stdio, cung cấp:

- `tuzygent_rig_list_targets`: liệt kê roster agent của workspace.
- `tuzygent_workflow_dry_run`: kiểm tra một workflow DAG mà không chạy.

Cấu hình cho client MCP:

```json
{
  "mcpServers": {
    "tuzygent": {
      "command": "agent-ctl",
      "args": ["mcp", "--workspace", "/path/to/project"]
    }
  }
}
```

---

## 7. Docker

`Dockerfile` và `docker-compose.yml` trong repo Tuzygent build image daemon có `agent-ctl` và `agent-server`. Image này không chứa CLI của các model. Gắn dự án đích vào container rồi trỏ `--workspace` tới đó:

```yaml
services:
  tuzygent:
    image: tuzygent:latest
    command: ["agent-server", "--host", "0.0.0.0", "--port", "8080", "--workspace", "/work"]
    environment:
      TUZYGENT_API_TOKEN: ${TUZYGENT_API_TOKEN:?set a token}
    volumes:
      - ./:/work
    ports:
      - "127.0.0.1:8080:8080"
```

Trong container, engine nên là `openai_compatible`, vì CLI của nhà cung cấp và đăng nhập của chúng không có trong image.

---

## 8. Xử lý sự cố

| Thông báo | Nguyên nhân | Cách sửa |
| :--- | :--- | :--- |
| `refusing to run commands with sandbox driver 'host'` | Chưa opt-in host | Dùng `bubblewrap`/`docker`, hoặc đặt `[security] allow_host_sandbox = true` có chủ đích |
| `Unknown engine or unsupported engine kind` / HTTP 400 | Tên engine không có trong cấu hình đã gộp | `agent-ctl engines --workspace .` để xem danh sách |
| `bwrap: … No such file` | Binary của engine nằm ngoài các mount | Cài vào `/usr`, thêm vào `mount_credentials`, hoặc dùng Docker |
| Daemon không khởi động, báo khóa | Workspace đã có daemon khác | Dừng daemon cũ hoặc dùng workspace khác |
| HTTP 401 | Thiếu hoặc sai bearer token | Gửi `Authorization: Bearer $TUZYGENT_API_TOKEN` |
| HTTP 403 từ trình duyệt | Origin không nằm trong danh sách cho phép | Thêm vào `TUZYGENT_ALLOWED_ORIGINS` |
| `Planning failed after two attempts` | Engine không trả kế hoạch JSON hợp lệ | Thử `agent-ctl engines --test <engine>`, đổi model hoặc tăng `timeout_seconds` |

Tham khảo thêm: [README.md](README.md) (toàn bộ cờ và cấu hình), [HINDSIGHT_INTEGRATION.md](HINDSIGHT_INTEGRATION.md) (bộ nhớ Hindsight 3 tầng), [MODEL_ROUTING.md](MODEL_ROUTING.md) (chọn model theo bước OODA), [SECURITY.md](SECURITY.md) (mô hình đe doạ), [STACKPILOT_INTEGRATION.md](STACKPILOT_INTEGRATION.md) (ví dụ tích hợp với một hệ thống cụ thể).
