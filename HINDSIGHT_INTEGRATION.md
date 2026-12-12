# Tích hợp Hindsight (`hindsightai/hindsight`) vào Tuzygent

Tài liệu này mô tả cách Tuzygent kết hợp **Hindsight** (thông qua `hindsight-embed` cục bộ hoặc HTTP REST API) làm tầng bộ nhớ dài hạn song song với `MemoryService` (SQLite FTS5) và `DurableMemoryStore` sẵn có.

---

## 1. Tổng quan kiến trúc

- **Chế độ mặc định (Cách 1 — không cần Docker):** Dùng `hindsight-embed` chạy qua `uv`. CLI tự khởi động daemon nền tại `127.0.0.1:8888` kèm PostgreSQL + pgvector nhúng (`pg0`) và tự tắt sau 5 phút không dùng.
- **Tự động chọn LLM provider theo Engine:** Khi chạy OODA loop (`AutonomousOodaLoop`), `agent_memory::provider_for_engine_name` tự ánh xạ `EngineKind` của engine đang thực thi sang `HINDSIGHT_API_LLM_PROVIDER`:

| `EngineKind` trong Tuzygent | `HINDSIGHT_API_LLM_PROVIDER` |
| :--- | :--- |
| `Antigravity` (`antigravity` / `agy`) | `antigravity` |
| `ClaudeCode` (`claude` / `claude_code`) | `claude-code` |
| `Codex` (`codex`) | `openai-codex` |
| `Generic` có chứa `ollama` | `ollama` |
| `Mock` / khác | Không ép provider (có thể đặt qua env) |

- **Thực thi ở Host Runtime & Bảo vệ Prompt Injection:** `HindsightClient` (`crates/agent-memory/src/hindsight.rs`) chạy ở process host trong `agent-runtime`, nên CLI con trong sandbox `bubblewrap` không cần mở mạng ra ngoài. Mọi ký ức `recall` được bọc qua `agent_domain::wrap_with_provenance(..., ProvenanceAuthority::InformationOnly, ...)`. Nếu Hindsight tắt hoặc lỗi mạng, OODA ghi cảnh báo và tiếp tục bằng SQLite `MemoryService`.

---

## 2. Cô lập bộ nhớ 3 tầng (`Shared` / `Project` / `Persona`)

Khi dùng Tuzygent làm nhân tác tử cho hệ thống nhiều dự án và nhiều persona, Hindsight tách dữ liệu thành 3 `MemoryScope` tương ứng với 3 `bank_id` riêng biệt (`HindsightBanks`):

| Tầng (`MemoryScope`) | Quy ước `bank_id` | Phạm vi đọc (`recall_tiered`) | Quy tắc ghi trong OODA (`retain_scoped`) |
| :--- | :--- | :--- | :--- |
| **`Shared`** (Bộ nhớ chung) | `tuzygent-shared` *(hoặc `HINDSIGHT_SHARED_BANK_ID`)* | Đọc chung cho mọi project & persona | **Không tự động ghi** sau task; chỉ ghi tường minh qua `retain_scoped(MemoryScope::Shared, ...)` |
| **`Project`** (Riêng project) | `proj-<project_key>` *(hoặc `HINDSIGHT_BANK_ID`)* | Chỉ các persona trong **cùng project** | Chỉ promote khi `all_passed && machine_verified` |
| **`Persona`** (Riêng persona) | `<project_bank>--persona-<persona_id>` | **Chỉ đúng `persona_id` trong đúng project** | Ghi mọi episode (thành công hoặc thất bại) của persona đó |

### Cách sinh `project_key`
1. Nếu App nhúng truyền trực tiếp qua `AutonomousOodaLoop::with_project_id(id)` / `HindsightConfig::with_project_id(id, persona)` hoặc HTTP `POST /api/v1/tasks/run` (`"project_id": "..."`) hoặc CLI `--project-id <id>`, Tuzygent cô lập từng dự án ngay trong cùng process mà không đụng biến môi trường toàn cục.
2. Nếu không, kiểm tra biến môi trường `HINDSIGHT_PROJECT_ID`; nếu vẫn trống thì `canonicalize(workspace)` rồi tạo `<tên-thư-mục>-<8-ký-tự-SHA256-path>`, nên chạy `--workspace .` hay hai dự án trùng tên thư mục ở hai vị trí khác nhau vẫn tách bank hoàn toàn.

---

## 3. Cài đặt & Chạy nhanh

### Tự động cùng Tuzygent
- **Lần đầu thiết lập máy:** `./scripts/bootstrap.sh` tự dò `uv`/`hindsight-embed`, cài đặt và cấu hình profile `tuzygent` khớp với `DEFAULT_ENGINE` vừa dò được, đồng thời sao chép mẫu MCP sang `~/.tuzygent/hindsight-mcp.json`.
- **Khi cập nhật:** `agent-ctl update` sau khi cài binary mới sẽ gọi best-effort `examples/hindsight_setup.sh --upgrade` (hoặc `uv tool upgrade hindsight-embed`).
- Để bỏ qua bước cài/cập nhật Hindsight trong `bootstrap.sh` hoặc `agent-ctl update`, đặt `TUZYGENT_SKIP_HINDSIGHT=1`.

### Chạy thủ công & Smoke test
```bash
# 1. Cài và cấu hình hindsight-embed theo tuzygent.toml
./examples/hindsight_setup.sh

# 2. Kiểm tra 3 thao tác retain -> recall -> reflect
./examples/hindsight_smoke.sh

# 3. Chạy Tuzygent (tự động nhận Hindsight sau khi đã setup)
cargo run -p agent-cli -- run \
  --engine fast_echo \
  --workspace /path/to/project \
  --goal "Kiểm tra và sửa test đầu tiên bị lỗi"
```

Cấu hình MCP HTTP mẫu cho client/IDE nằm tại [examples/hindsight-mcp.json](examples/hindsight-mcp.json) (đổi tên bank ở cuối URL `/mcp/<bank_id>/` theo dự án nếu dùng trực tiếp qua MCP).

---

## 4. Biến môi trường cấu hình

| Biến | Mặc định | Ý nghĩa |
| :--- | :--- | :--- |
| `TUZYGENT_HINDSIGHT` | Tự bật khi có `~/.hindsight/profiles/<profile>.env` | Đặt `1`/`true` để ép bật, hoặc `0`/`false` để tắt hẳn |
| `HINDSIGHT_API_URL` | `http://127.0.0.1:<HINDSIGHT_API_PORT>` (hoặc `:8888`) | Trỏ tới HTTP server Hindsight; mặc định tự đọc `HINDSIGHT_API_PORT` trong profile `.env` |
| `HINDSIGHT_API_TOKEN` | — | Bearer token khi gọi Hindsight HTTP có xác thực |
| `HINDSIGHT_PROJECT_ID` | Canonical path + SHA-256 | Khóa định danh dự án dùng để tạo bank `proj-<project_key>` |
| `HINDSIGHT_PERSONA_ID` | `persona.id` / `assigned_agent` / `anonymous` | Khóa định danh persona khi gọi bên ngoài OODA |
| `HINDSIGHT_SHARED_BANK_ID` | `tuzygent-shared` | Tên bank chung; đặt `0`/`none`/`off` để tắt tầng `Shared` |
| `HINDSIGHT_BANK_ID` | — | Ghi đè trực tiếp tên bank tầng `Project` (tầng `Persona` vẫn nối `--persona-<id>`) |
| `HINDSIGHT_API_LLM_PROVIDER` | Tự suy ra từ `EngineKind` | Ghi đè provider LLM cho Hindsight (`antigravity`, `claude-code`, `openai-codex`, `ollama`, `none`) |
| `HINDSIGHT_EMBED_PROFILE` | `tuzygent` | Tên profile của `hindsight-embed` |
| `HINDSIGHT_EMBED_ENABLED` | Tự động khi `TUZYGENT_HINDSIGHT=1` | Đặt `0`/`false` nếu chỉ dùng HTTP và không spawn `hindsight-embed` |
| `HINDSIGHT_EMBED_BIN` | `hindsight-embed` | Đường dẫn binary `hindsight-embed` |
| `HINDSIGHT_TIMEOUT_MS` | `5000` | Timeout mỗi request HTTP (ms) |
| `TUZYGENT_SKIP_HINDSIGHT` | `0` | Đặt `1` để `bootstrap.sh` và `agent-ctl update` bỏ qua bước sync `hindsight-embed` |
