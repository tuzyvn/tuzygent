# BÁO CÁO TOÀN DIỆN: PHÂN TÍCH KIẾN TRÚC, RÀ SOÁT BẢO MẬT & ĐÁNH GIÁ CODE SMELLS

- **Dự án:** Tuzygent (trước đây tên là AgentCore), https://github.com/tuzyvn/tuzygent
- **Engine thực thi lúc đánh giá:** Antigravity CLI Engine (`agy`)
- **Tác nhân:** `fox-agent`
- **Thời gian đánh giá:** 02/11/2026
- **Đối chiếu lại mã trên `main`:** 03/12/2026

Báo cáo gốc mô tả cây nguồn ngày 02/11. Mục **Trạng thái 03/12/2026** dưới mỗi phát hiện chỉ ghi những gì kiểm được trên `main` hôm nay. Đường dẫn máy cũ (`/home/vohoangtu/orca/AgentCore`) không còn là vị trí của repo.

| # | Phát hiện gốc | Trạng thái 03/12/2026 |
| :--- | :--- | :--- |
| 1 | `--sandbox host` chạy thẳng trên máy | **Chưa xong.** [PR #6](https://github.com/tuzyvn/tuzygent/pull/6) thêm `--dangerously-allow-host` / `[security] allow_host_sandbox = true`. |
| 2 | Guardrail khớp substring | **Chưa xong.** `check_command_safety` vẫn dùng `contains` sau chuẩn hoá. PR #6 siết khớp theo từ và cờ. |
| 3 | `POST /api/v1/tasks/run` chờ đến khi OODA xong | **Đã có đường bất đồng bộ.** `POST /api/v1/tasks` trả HTTP 202, `GET /api/v1/tasks/{id}` và `POST /api/v1/tasks/{id}/cancel` đã có. Route `/tasks/run` vẫn chờ trong request. |
| 4 | Secret trong log / bộ nhớ | **Một phần.** `redact_secrets_in_text` che trước khi ghi durable memory. Che trên stream và log là việc của PR #6. |
| 5 | `agent-ctl run` nuốt kết quả engine | **Đã bổ sung báo cáo.** CLI in status, thời gian, engine và từng dòng verification. CLI không ghi file `REPORT_<task_id>.md`. |
| 6 | `unwrap` khi duyệt bậc của DAG | **Đã xong.** `workflow_dag/validation.rs` trả lỗi khi neighbor không có trong bảng bậc, và từ chối chu trình trước khi chạy. |
| 7 | `std::sync::Mutex` trong adapter Codex | **Còn dùng** cho trạng thái ngắn trong callback dòng JSONL. Khoá đó không được giữ qua `.await`. Chưa đổi sang `tokio::sync::Mutex`. |

---

## I. TỔNG QUAN KIẾN TRÚC HỆ THỐNG (ARCHITECTURE ANALYSIS)

Tuzygent là một nền tảng Agentic AI hướng doanh nghiệp được xây dựng bằng Rust (edition 2021) với mô hình đa crate (Cargo Workspace), thiết kế theo mô hình vòng lặp tự chủ OODA (Observe - Orient - Decide - Act) và khả năng thích ứng tự sửa lỗi (Self-Healing).

### 1. Cấu trúc Module & Workspace
Workspace được chia thành 7 crates rõ ràng, tuân thủ nguyên lý tách biệt trách nhiệm (SoC):
1. **`crates/agent-domain`**: Chứa các cấu trúc dữ liệu cốt lõi độc lập với framework ngoài:
   - `Task`, `SubTask`, `TaskStatus`, `Priority`: Quản lý tiến trình công việc.
   - `AgentIdentity`, `AutonomyLevel`: Định danh và mức độ tự chủ của Agent.
   - `GuardrailPolicy`, `RedLineRule`: Hệ thống rào chắn chính sách hành vi an toàn.
   - `InterAgentEvent`: Cấu trúc sự kiện giao tiếp chuẩn.
2. **`crates/agent-engine`**: Lớp trừu tượng tính toán (Compute Abstraction):
   - Định nghĩa trait async `ComputeEngine`.
   - Hỗ trợ đa dạng Engine: `AntigravityEngine`, `ClaudeCodeEngine`, `CodexEngine`, `GenericCliEngine`, `OpenAiCompatibleEngine`.
   - Chuẩn hóa process runner và streaming NDJSON output.
3. **`crates/agent-memory`**: Tầng lưu trữ bền vững và bộ nhớ ngắn hạn:
   - `ScratchpadManager`: Ghi log tiến trình thực thi thời gian thực (`scratchpad.md`).
   - `DurableMemoryStore`: Bộ nhớ lâu dài đúc kết từ các bài học (`MEMORY.md`, `lessons.json`).
   - `SkillLoader`: Khả năng nạp kỹ năng động từ cấu hình YAML/Markdown.
4. **`crates/agent-runtime`**: Bộ não điều phối và thực thi:
   - `AutonomousOodaLoop`: Vòng lặp tự động phân rã mục tiêu (Decompose), kiểm tra rào chắn (Guardrail), thực thi lệnh và tự sửa sai (Backtracking Remediation).
   - `SandboxEnvironment`: Quản lý cô lập môi trường thực thi (Docker, Bubblewrap, Host).
   - `InterAgentBus`: Bus truyền thông broadcast sự kiện nội bộ đa tác nhân.
   - `WorkflowDag`: Điều phối luồng xử lý theo đồ thị có hướng không chu trình.
5. **`crates/agent-core`**: Thư viện SDK tổng hợp (Facade) cho phép tích hợp Tuzygent vào các ứng dụng bên ngoài.
6. **`crates/agent-cli` (`agent-ctl`)**: Giao diện dòng lệnh chính phục vụ vận hành, kiểm thử, giám sát và phân phối nhiệm vụ.
7. **`crates/agent-server`**: Daemon server cung cấp API REST (Axum) và WebSocket thời gian thực hỗ trợ tích hợp Web Dashboard / GUI.

---

## II. RÀ SOÁT BẢO MẬT (SECURITY AUDIT)

### 🔴 Mức độ Cao (High Severity)

#### 1. Rủi ro thực thi trực tiếp trên Host khi dùng `--sandbox host`
- **Mô tả:** Khi chạy `agent-ctl run` với tham số `--sandbox host`, `SandboxEnvironment::command_sandbox` trả về `None`. Các câu lệnh OS sinh ra bởi LLM sẽ thực thi trực tiếp bằng user shell trên máy host mà không qua bất kỳ lớp cô lập cgroup, namespace hay chroot nào.
- **Rủi ro:** Nếu LLM sinh ra lệnh sai lệch hoặc bị prompt injection, mã độc có thể ghi đè file hệ thống, truy cập mã nguồn hoặc xóa dữ liệu cá nhân của user.
- **Khuyến nghị:**
  - Luôn đặt mặc định `--sandbox bubblewrap` (trên Linux) hoặc `--sandbox docker`.
  - Khi người dùng chỉ định `--sandbox host`, cần có cờ xác nhận tường minh `--dangerously-allow-host` hoặc prompt xác nhận qua terminal.

**Trạng thái 03/12/2026:** chưa có cờ xác nhận trên `main`. `SandboxDriverKind::Host` vẫn trả về lệnh gốc. PR #6 thêm `--dangerously-allow-host` và `[security] allow_host_sandbox = true`.

#### 2. Rào chắn Guardrail còn sơ hở trước kỹ thuật vượt rào (Bypassable Pattern Matching)
- **Mô tả:** Trong [`crates/agent-domain/src/guardrail/policy.rs`](crates/agent-domain/src/guardrail/policy.rs), hàm `check_command_safety` chỉ kiểm tra chuỗi substring đơn giản:
  ```rust
  normalized.contains(&pattern.trim().to_lowercase())
  ```
  Các pattern hiện tại gồm `rm -rf`, `DROP TABLE|TRUNCATE`, `chmod 777|chown root`.
- **Rủi ro:** Các lệnh nguy hiểm có thể dễ dàng qua mặt:
  - Tách cờ: `rm -r -f /path` hoặc `rm --recursive --force /`
  - Đảo thứ tự: `rm -fr /path`
  - Gọi gián tiếp: `python3 -c "import shutil; shutil.rmtree('/')"` hoặc `find . -delete`
  - Phân quyền: `chmod 0777`, `chmod a+rwx`
  - Mã hóa / Shell ngầm: `echo cm0gLXJmIC8= | base64 -d | sh`
- **Khuyến nghị:**
  - Chuyển sang phân tích cú pháp AST của shell (ví dụ dùng thư viện parsing bash).
  - Sử dụng danh sách trắng (Whitelist) lệnh cho phép thay vì chỉ dựa vào Blacklist.

**Trạng thái 03/12/2026:** vẫn khớp bằng `normalized.contains` sau `normalize_command_str`. PR #6 thay cách khớp này.

### 🟡 Mức độ Trung bình (Medium Severity)

#### 3. Endpoint `/api/v1/tasks/run` trong `agent-server` chạy đồng bộ (Long-polling Blocking)
- **Mô tả:** Handler `POST /api/v1/tasks/run` giữ kết nối mở và `await ooda.run_goal(...)` cho đến khi toàn bộ nhiệm vụ hoàn tất (có thể kéo dài nhiều phút).
- **Rủi ro:** Khi có nhiều request đồng thời, server nhanh chóng cạn kiệt tài nguyên kết nối, đồng thời dễ bị timeout ở tầng Reverse Proxy (Nginx, Traefik thường timeout sau 60s).
- **Khuyến nghị:** Chuyển sang mô hình bất đồng bộ: Nhận request -> Trả về ngay `task_id` (HTTP 202 Accepted) -> Client theo dõi tiến độ qua WebSocket `/api/v1/ws` hoặc endpoint polling `/api/v1/tasks/{id}`.

**Trạng thái 03/12/2026:** `POST /api/v1/tasks` trả HTTP 202 cùng `task_id`. Client đọc `GET /api/v1/tasks/{id}`, SSE `/api/v1/events` hoặc WebSocket. `POST /api/v1/tasks/run` vẫn chờ đến khi `run_goal` kết thúc.

#### 4. Quản lý Secret & Credentials trong Sandbox
- **Mô tả:** Cơ chế `mount_credentials` cho phép mount file nhạy cảm từ host vào sandbox dưới dạng read-only. Nếu lệnh của agent gặp lỗi và in ra stderr, hoặc agent tóm tắt file cấu hình trong output, token có thể bị ghi lại vào log hoặc durable memory.
- **Khuyến nghị:** Bổ sung cơ chế tự động che giấu (Masking / Redaction) các chuỗi định dạng API key, bearer token trước khi ghi vào log hoặc bus sự kiện.

**Trạng thái 03/12/2026:** `agent-domain` có `redact_secrets_in_text` và durable memory dùng bộ che này. Áp bộ che lên stdout/stderr, delta trên bus và log CLI là phần của PR #6.

---

## III. ĐÁNH GIÁ CODE SMELLS & NỢ KỸ THUẬT (CODE SMELLS EVALUATION)

### 1. `agent-ctl run` nuốt kết quả chi tiết của Engine (Output Silencing)
- **Vấn đề:** Trong `crates/agent-cli/src/main.rs`, khi chạy `run`, CLI chỉ đăng ký in các sự kiện streaming (`task.subtask_executing`, `task.stream_delta`). Khi Engine Antigravity trả về kết quả ở pha hoàn thành hoặc ghi vào bộ nhớ, CLI chỉ in dòng:
  ```
  🏁 Mission Finished with Status: Completed
  🏁 Nhiệm vụ đã hoàn thành thành công!
  ```
  mà không in toàn văn output phân tích hoặc xuất ra file báo cáo `.md` cho người dùng.
- **Khắc phục:** Sau khi `ooda.run_goal` hoàn thành, CLI nên in tóm tắt kết quả hoặc tự động tạo file `REPORT_<task_id>.md` trong workspace.

**Trạng thái 03/12/2026:** `agent-ctl run` gọi `run_goal_detailed` và in status, duration, engine và báo cáo verification. File `REPORT_<task_id>.md` không được tạo.

### 2. Sử dụng `.unwrap()` trong logic định tuyến đồ thị (Workflow DAG)
- **Vấn đề:** Duyệt bậc của đồ thị từng dùng `unwrap()` khi neighbor không có trong bảng. Panic xảy ra nếu đồ thị lệch khỏi giả định của thuật toán.
- **Khắc phục:** Sử dụng `if let Some(...)` hoặc trả về `Result`.

**Trạng thái 03/12/2026:** [`crates/agent-runtime/src/workflow_dag/validation.rs`](crates/agent-runtime/src/workflow_dag/validation.rs) dùng `ok_or_else` và trả lỗi khi có chu trình hoặc cạnh trỏ tới node không tồn tại. File `workflow_dag.rs` nguyên khối không còn.

### 3. Đồng bộ hóa Mutex trong môi trường Async
- **Vấn đề:** Ở một số Engine Adapter (như `codex.rs`), `std::sync::Mutex` được sử dụng thay vì `tokio::sync::Mutex` hoặc atomic type.
- **Khắc phục:** Đảm bảo lock không bị giữ qua các điểm `.await` để tránh deadlock threadpool của Tokio.

**Trạng thái 03/12/2026:** `CodexEngine` vẫn giữ `std::sync::Mutex<RunState>` trong callback xử lý từng dòng. Callback không `.await` khi đang giữ khoá. Chưa chuyển sang mutex bất đồng bộ.

---

## IV. BẢN ĐỒ LƯU TRỮ DỮ LIỆU TRÊN WORKSPACE

Đường dẫn tính từ workspace truyền cho `agent-ctl` hoặc `agent-server` (mặc định thư mục hiện tại). Các file này được tạo khi chạy và nằm trong `.gitignore`.

| Loại dữ liệu | Vị trí trên `main` (03/12/2026) | Nội dung |
| :--- | :--- | :--- |
| **Scratchpad CLI** | `memory/scratchpad.md` | `agent-ctl run` dùng `ScratchpadManager::new` |
| **Scratchpad daemon** | `memory/scratchpad_<task_id>.md` | `POST /api/v1/tasks/run` dùng `ScratchpadManager::for_task` |
| **Bài học Markdown** | `memory/MEMORY.md` | Bài học dạng văn bản của `DurableMemoryStore` |
| **Bài học có cấu trúc** | `storage/harness_memory/structured_lessons.json` | Schema lesson của durable memory. `lessons.json` cùng thư mục là file cũ |
| **Bài học harness** | `storage/harness_memory/harness_lessons.json` | `HarnessMemoryStore`, schema khác với structured lessons |
| **Task store** | `storage/tasks.db` | SQLite của daemon, kèm `daemon.lock` |
| **Báo cáo này** | `AUDIT_REPORT.md` | Bản đánh giá kiến trúc, bảo mật và code smell |
