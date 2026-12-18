# Tài liệu Kiến trúc & Sử dụng Tuzygent Desktop (`tuzygent-desktop`)

**Ngày cập nhật:** `2026-11-22`  
**Crate triển khai:** [`crates/agent-desktop`](crates/agent-desktop/Cargo.toml) (`lib`: `agent_desktop`, `bin`: `tuzygent-desktop`)  
**Ngăn xếp công nghệ:** 100% Pure Rust (`egui / eframe 0.31`, OpenGL `glow`, native `wayland` + `x11`, `#![forbid(unsafe_code)]`)  
**Giao diện:** **AI Studio Light cố định** (nền băng `#F1F5F9`, thẻ trắng `#FFFFFF`, điểm nhấn Indigo `#4F46E5`, chuẩn tương phản WCAG AA+)  
**Mô hình vận hành:** **Hybrid** — chạy trực tiếp **Local SDK** trong tiến trình (`LOCAL READY` mặc định) và kết nối hoặc tự khởi động **Daemon `agent-server`** (REST + WebSocket `/api/v1/ws`).

---

## 1. Tổng quan Kiến trúc

`tuzygent-desktop` là trung tâm điều khiển & giao việc trực tiếp cho toàn bộ hệ sinh thái Tuzygent mà không cần WebView hay Node.js. Giao diện mở mặc định vào màn hình **Giao việc (Mission Control)** trong hệ thống thiết kế sáng **AI Studio Light** với thanh trên gọn, thanh điều hướng trái phân 4 nhóm kèm số liệu trực tiếp, cùng đầy đủ 10 màn hình vận hành và quản trị chuyên sâu.

```mermaid
flowchart TD
    UI["GUI Thread (TuzygentDesktopApp / AI Studio Light / Chrome / 10 Screens)"] -->|"BackendCommand (tokio unbounded_channel)"| WK["Worker Thread (DesktopBackend / Tokio 4 threads)"]
    WK -->|"BackendEvent (chunks + state) + request_repaint()"| UI

    WK -->|"Mission & Local SDK"| MS["mission + mission_ooda + local* + mcp_helper"]
    WK -->|"Managed Daemon / Remote"| DMN["managed_daemon + daemon + daemon_ws"]

    MS --> RT["EngineInput Stream + AutonomousOodaLoop + Rig + WorkflowOrchestrator + SQLite"]
    DMN -->|"Spawn/Poll or HTTP Bearer"| SRV["agent-server (/api/v1/*, /v1/*, /health, /metrics)"]
    DMN -->|"WebSocket Sec-WebSocket-Protocol: tuzygent"| WS["/api/v1/ws (Live InterAgentEvent Stream)"]
```

### Nguyên tắc thiết kế cốt lõi
1. **Không `unwrap` / `expect` / `panic!` trong `src/`**: Mọi lỗi I/O, parse TOML/JSON, SQLite, thiếu binary hay HTTP/WS đều trả thành `BackendEvent::StatusMessage { ok: false, text }` hoặc `MissionFinished { ok: false, ... }`.
2. **Giao diện Sáng cố định & Design System nhất quán**: Khóa cứng bảng màu `OmarchyPalette::ai_studio_light()` trên `Visuals::light()`, không bị theme tối ngoài hệ thống ghi đè; phân tầng rõ nền xám băng `#F1F5F9` -> sidebar `#F8FAFC` -> thẻ trắng `#FFFFFF` -> nút CTA Indigo `#4F46E5`.
3. **Trạng thái kết nối trung thực (`LOCAL READY` vs `DAEMON LIVE`/`DAEMON OFF`)**: Khi chạy Local SDK mặc định, app chủ động sẵn sàng nhận việc ngay lập tức; chỉ khi chuyển sang `Daemon REST+WS` trạng thái mới phản ánh kết nối tới `agent-server`.
4. **Engine Readiness & Auto-Fallback thông minh**: Tự dò `PATH`, `~/.local/share/mise/shims`, `~/.local/bin`, `~/.cargo/bin`, `~/.npm-global/bin` (`check_binary_in_path`). Mặc định thực thi thẳng trên host (`Host` driver) để CLI đã đăng nhập chạy được ngay, có tùy chọn bật cách ly `bwrap`/`docker`.
5. **Streaming & Can thiệp In-Flight**: Hỗ trợ stream output thời gian thực (`EngineInput::with_stream_callback`), gửi chỉ thị bổ sung giữa chừng qua `InFlightSupplementController` (OODA Tự hành), và hủy tác vụ đang chạy qua `AtomicBool`.

---

## 2. Cấu trúc Tệp nguồn (`crates/agent-desktop`)

### 2.1. Tầng Lõi, Tùy chọn Workspace & AI Studio Light Theme

| Tệp | Dòng | Vai trò chính |
|---|---|---|
| [`crates/agent-desktop/Cargo.toml`](crates/agent-desktop/Cargo.toml) | — | Dependencies (`eframe 0.31`, `tokio`, `reqwest`, `tokio-tungstenite 0.29`, `clap`, `toml`, `agent-*`) |
| [`crates/agent-desktop/src/lib.rs`](crates/agent-desktop/src/lib.rs) | 12 | Crate root `#![forbid(unsafe_code)]`, xuất các module công khai gồm `prefs`, `theme`, `ui` |
| [`crates/agent-desktop/src/main.rs`](crates/agent-desktop/src/main.rs) | 63 | CLI `clap` dùng `resolve_startup_workspace`, khởi tạo cửa sổ `1440x920`, `app_id = "tuzygent-desktop"` |
| [`crates/agent-desktop/src/prefs.rs`](crates/agent-desktop/src/prefs.rs) | 116 | Lưu/nạp `~/.config/tuzygent/desktop.toml` (`last_workspace`, `server_url`), dò binary `resolve_binary_in_path` |
| [`crates/agent-desktop/src/app.rs`](crates/agent-desktop/src/app.rs) | 195 | `TuzygentDesktopApp` (`eframe::App`), áp dụng `OmarchyPalette::ai_studio_light()`, nạp lịch sử mission, dữ liệu tab & stream events |
| [`crates/agent-desktop/src/model.rs`](crates/agent-desktop/src/model.rs) | 304 | `ConnectionMode`, `NavGroup` (`PRIMARY` 4 nhóm + `DevTools`), `NavTab` (10 tab), `MissionMode`, `MissionMessage` |
| [`crates/agent-desktop/src/messages.rs`](crates/agent-desktop/src/messages.rs) | 260 | `BackendCommand` (`RefreshMissions`, `ClearMissions`...) và `BackendEvent` cho Mission Streaming, Diff, Daemon và quản trị |
| [`crates/agent-desktop/src/state.rs`](crates/agent-desktop/src/state.rs) | 305 | `UiState` (mặc định mở `NavTab::Mission`, `show_dev_tools = false`, giữ trạng thái 10 tab, Dir Picker, Event Inspector, copy badge) |
| [`crates/agent-desktop/src/theme.rs`](crates/agent-desktop/src/theme.rs) | 313 | `OmarchyPalette::ai_studio_light()`, `contrast_ratio` WCAG 2.1, `apply_palette` (`Visuals::light()`), `parse_colors_toml`, `install_unicode_fonts` |

### 2.2. Tầng Backend (`src/backend/`)

| Tệp | Dòng | Vai trò chính |
|---|---|---|
| [`crates/agent-desktop/src/backend/mod.rs`](crates/agent-desktop/src/backend/mod.rs) | 344 | `DesktopBackend::spawn`, giữ `ActiveMissions` & tiến trình `managed_child`, định tuyến Mission Hybrid (`Local` / `Daemon`), `InterAgentBus` và `dispatch_cmd` |
| [`crates/agent-desktop/src/backend/mission.rs`](crates/agent-desktop/src/backend/mission.rs) | 336 | Thực thi `QuickChat` (streaming), `RigTeam`, `PaperOrchestra`, thu thập diff và lưu lịch sử qua `mission_store` |
| [`crates/agent-desktop/src/backend/mission_store.rs`](crates/agent-desktop/src/backend/mission_store.rs) | 171 | Lưu/nạp JSONL lịch sử Mission theo workspace ở `$XDG_DATA_HOME/tuzygent/missions/` và chạy `git status`/`git diff` sau mỗi mission |
| [`crates/agent-desktop/src/backend/mission_ooda.rs`](crates/agent-desktop/src/backend/mission_ooda.rs) | 176 | `run_ooda_mission` (OODA + `InFlightSupplementController` + checkpoint) và `dispatch_queued_task` |
| [`crates/agent-desktop/src/backend/managed_daemon.rs`](crates/agent-desktop/src/backend/managed_daemon.rs) | 136 | Dò binary `agent-server`, khởi chạy process con có `--api-token` & `kill_on_drop`, poll `/health` và tự chuyển chế độ sang `Daemon` |
| [`crates/agent-desktop/src/backend/local.rs`](crates/agent-desktop/src/backend/local.rs) | 349 | Overview, `SqliteTaskStore`/`TaskService`, chạy `AutonomousOodaLoop` với `ModelRouter` & `SandboxConfig`, review, replay, fork |
| [`crates/agent-desktop/src/backend/local_workflow.rs`](crates/agent-desktop/src/backend/local_workflow.rs) | 313 | `KernelOperator`, `coordinate_and_resume`, snapshot Rig, `WorkflowDefinition::orchestrated_synthesis`, Grounding Gate & Monotonic Gate Labs |
| [`crates/agent-desktop/src/backend/local_ops.rs`](crates/agent-desktop/src/backend/local_ops.rs) | 260 | `refresh_engines` (dò sẵn sàng binary + built-in CLIs + fallback `mock`), probe engine, `verify_sandbox_plan`, `MemoryService` |
| [`crates/agent-desktop/src/backend/local_security.rs`](crates/agent-desktop/src/backend/local_security.rs) | 82 | Quét `PersonaLoader`, `GuardrailPolicy`, `redact_secrets_in_text`, `wrap_with_provenance` và `McpToolGateway` JSON-RPC |
| [`crates/agent-desktop/src/backend/mcp_helper.rs`](crates/agent-desktop/src/backend/mcp_helper.rs) | 78 | `build_desktop_mcp_gateway` đăng ký `tuzygent_rig_list_targets` và `tuzygent_workflow_dry_run` |
| [`crates/agent-desktop/src/backend/daemon.rs`](crates/agent-desktop/src/backend/daemon.rs) | 348 | REST client (`RemoteTaskSubmit`, `RunTaskReq`/`SubmitTaskReq`, Bearer token) |
| [`crates/agent-desktop/src/backend/daemon_mission.rs`](crates/agent-desktop/src/backend/daemon_mission.rs) | 274 | Định tuyến Mission khi bật chế độ `Daemon`: `AutonomousOoda` -> `/api/v1/tasks/run`, các chế độ còn lại (kể cả `QuickChat`) chạy Local SDK có chú thích minh bạch |
| [`crates/agent-desktop/src/backend/daemon_ws.rs`](crates/agent-desktop/src/backend/daemon_ws.rs) | 92 | `fetch_diagnostics` (`/health`, `/metrics`) và `run_ws_listener` kết nối `/api/v1/ws` qua subprotocol `tuzygent` |

### 2.3. Tầng Giao diện (`src/ui/`), Launcher & Kiểm thử

| Tệp | Dòng | Vai trò chính |
|---|---|---|
| [`crates/agent-desktop/src/ui/mod.rs`](crates/agent-desktop/src/ui/mod.rs) | 135 | Đăng ký 17 UI module, điều phối tab trung tâm, phím tắt `Ctrl+1..0`, modal Hướng dẫn & Dir Picker |
| [`crates/agent-desktop/src/ui/chrome.rs`](crates/agent-desktop/src/ui/chrome.rs) | 317 | Top Bar (`Workspace` breadcrumb pill + sửa inline, Mode switch, Daemon, Banner đóng được) & Sidebar 4 nhóm chính + mục gập `Công cụ phát triển` ẩn mặc định |
| [`crates/agent-desktop/src/ui/components.rs`](crates/agent-desktop/src/ui/components.rs) | 213 | Design System sáng (`page_header`, `section_frame`, `inset_frame`, `code_frame`, `soft_badge`, `primary_button`, `danger_button`, `kpi_card`, `status_dot`, `empty_state`) |
| [`crates/agent-desktop/src/ui/dag_canvas.rs`](crates/agent-desktop/src/ui/dag_canvas.rs) | 197 | `compute_dag_layout` & `draw_dag_canvas` nền `#F8FAFC` dot-grid, node thẻ trắng viền nhấn trái 4px và mũi tên Indigo |
| [`crates/agent-desktop/src/ui/dir_picker.rs`](crates/agent-desktop/src/ui/dir_picker.rs) | 99 | Cửa sổ duyệt thư mục nội tại đánh dấu folder có `tuzygent.toml` bằng badge `PROJECT` |
| [`crates/agent-desktop/src/ui/mission.rs`](crates/agent-desktop/src/ui/mission.rs) | 250 | **Màn hình 1 (Giao việc)**: Luồng hội thoại bền vững, Composer hiển thị rõ badge `Route: Local SDK` / `Route: Daemon HTTP` |
| [`crates/agent-desktop/src/ui/mission_cards.rs`](crates/agent-desktop/src/ui/mission_cards.rs) | 173 | Thẻ gợi ý mẫu, thẻ hội thoại prompt `#EEF2FF` / output Markdown, badge `DAEMON`, nút `Dùng lại`, `Sao chép` và Git Diff |
| [`crates/agent-desktop/src/ui/markdown.rs`](crates/agent-desktop/src/ui/markdown.rs) | 259 | Parser & renderer Markdown thuần Rust (heading, **đậm**, `` `code` ``, list, blockquote, fenced code blocks kèm nút **Sao chép** từng khối) |
| [`crates/agent-desktop/src/ui/mission_rail.rs`](crates/agent-desktop/src/ui/mission_rail.rs) | 130 | Context rail phải cho Mission Control: Engines khả dụng (`READY`/`MISSING`), Lịch sử đã lưu (`Nạp`), Tác vụ gần đây + chạy nhanh, Bus gần nhất |
| [`crates/agent-desktop/src/ui/dashboard.rs`](crates/agent-desktop/src/ui/dashboard.rs) | 206 | **Màn hình 2 (Tổng quan)**: 5 thẻ KPI, thanh phân bố trạng thái tác vụ, Live Event Bus bấm xem **Payload JSON Inspector** |
| [`crates/agent-desktop/src/ui/tasks.rs`](crates/agent-desktop/src/ui/tasks.rs) | 303 | **Màn hình 3 (Tác vụ & OODA)**: Form tạo thu gọn chọn Engine/Persona qua `ComboBox`, Master-Detail timeline từng bước & Checkpoint Replay/Fork |
| [`crates/agent-desktop/src/ui/rig.rs`](crates/agent-desktop/src/ui/rig.rs) | 186 | **Màn hình 4 (Rig & Bot)**: Persistent Seats (`status_dot`), Subagent Targets kèm capability badges, Engine `ComboBox`, Hop-by-hop Trace Cards |
| [`crates/agent-desktop/src/ui/workflows.rs`](crates/agent-desktop/src/ui/workflows.rs) | 258 | **Màn hình 5 (Workflow & Paper)**: DAG Studio; khi bật `Công cụ phát triển` mở thêm Grounding & Monotonic Refinement Labs |
| [`crates/agent-desktop/src/ui/engines.rs`](crates/agent-desktop/src/ui/engines.rs) | 187 | **Màn hình 6 (Engine & Sandbox)**: Thẻ Engine + `Probe` / `Dùng ở Mission`, Probe Console; Sandbox Self-Check ẩn mặc định theo `Công cụ phát triển` |
| [`crates/agent-desktop/src/ui/memory.rs`](crates/agent-desktop/src/ui/memory.rs) | 155 | **Màn hình 8 (Trí nhớ)**: Lọc FTS, vòng đời Episode/Lesson, cột phải tách 3 subtab (`MEMORY.md`, `scratchpad.md`, `Truy xuất FTS`) |
| [`crates/agent-desktop/src/ui/personas.rs`](crates/agent-desktop/src/ui/personas.rs) | 146 | **Màn hình 9 (Persona & An toàn)**: Thẻ Persona + nút `Áp dụng cho Mission`; Guardrail Tester ẩn mặc định theo `Công cụ phát triển` |
| [`crates/agent-desktop/src/ui/tools_mcp.rs`](crates/agent-desktop/src/ui/tools_mcp.rs) | 82 | **Màn hình 0 (MCP & Daemon)**: Console JSON-RPC 2.0 preset + sao chép phản hồi, tool badges và `/health` + `/metrics` (trong nhóm `Công cụ phát triển`) |
| [`crates/agent-desktop/tests/desktop_backend_tests.rs`](crates/agent-desktop/tests/desktop_backend_tests.rs) | 570 | **9 bài test** (AI Studio Light WCAG AA, Markdown blocks, Theme TOML, DAG layout, Prefs/Binary probe, Mission history + Git Diff, Engine + Mission + Dispatch, Local SDK, Live Server WS/REST + Daemon OODA Mission) |
| [`crates/agent-desktop/assets/tuzygent-desktop.svg`](crates/agent-desktop/assets/tuzygent-desktop.svg) | 7 | Biểu tượng SVG nền trắng `#FFFFFF` viền Indigo `#4F46E5` đồng bộ AI Studio Light |
| [`crates/agent-desktop/assets/tuzygent-desktop.desktop`](crates/agent-desktop/assets/tuzygent-desktop.desktop) | 11 | Desktop Entry cho app launcher (`StartupWMClass=tuzygent-desktop`, `Path=/home/fox/Projects/tuzygent`) |
| [`scripts/install_desktop.sh`](scripts/install_desktop.sh) | 27 | Script cài binary, SVG icon và `.desktop` vào `~/.local/` |

---

## 3. Chi tiết 10 Màn hình & Điều khiển Nhanh

### Thanh Top Bar, Sidebar phân nhóm & Phím tắt
- **Chọn Workspace gọn trên Top Bar**: Breadcrumb pill hiển thị tên thư mục dự án (hover xem đường dẫn đầy đủ, bấm mở `Dir Picker` có đánh dấu `PROJECT`), kèm nút **Sửa đường dẫn** để chuyển sang ô nhập tay khi cần.
- **Sidebar 4 nhóm kèm Live Badges**:
  - **VẬN HÀNH**: `Giao việc` *(chấm Indigo khi đang chạy)*, `Tổng quan & Bus` *(số sự kiện)*, `Tác vụ & OODA` *(số tác vụ)*.
  - **ĐIỀU PHỐI**: `Nhóm Rig & Bot` *(số seats)*, `Workflow & Paper`.
  - **HẠ TẦNG AI**: `Engine & Sandbox` *(`ready/tổng`)*.
  - **TRI THỨC**: `Memory` (Trí nhớ & Bài học), `Persona & An toàn`.
  - **Công cụ phát triển** *(gập ẩn mặc định — bấm `▸ Công cụ phát triển` để mở)*: `MCP & Daemon` cùng các lab kiểm thử (`Grounding Gate Lab`, `Monotonic Refinement Lab`, `Sandbox Self-Check`, `Guardrail Tester`).
- **Quản lý Daemon 1-Click**: Bấm **Khởi động Daemon** để app tự spawn `agent-server` nền bằng API token tự sinh, kiểm tra `/health` rồi tự chuyển sang `Daemon REST+WS` + WebSocket Live (`DAEMON LIVE`), hoặc **Dừng Daemon** để tắt tiến trình con an toàn.
- **Phím tắt**: `Ctrl + 1..9` mở các màn hình 1..9; `Ctrl + 0` mở màn hình 10 (`MCP & Daemon`); `Ctrl + Enter` trong khung nhập Mission gửi việc ngay; `Ctrl + R` làm mới tab hiện tại; `?` / `F1` mở bảng hướng dẫn.

### Bảng chức năng 10 màn hình

| # | Tên màn hình | Tính năng chính | Hành vi Hybrid |
|---|---|---|---|
| **1** | **Giao việc (`Mission`)** | 3 Starter Cards, Composer 4 chế độ + badge route thực thi rõ ràng (`Daemon HTTP` / `Local SDK`), output Markdown + nút **Sao chép** từng code block, lưu lịch sử JSONL, Git Diff | **Local**: Chạy qua `mission` & `mission_ooda`.<br>**Daemon**: `OODA Tự hành` -> `/api/v1/tasks/run`; các chế độ khác (kể cả `QuickChat`) chạy Local SDK có chú thích. |
| **2** | **Tổng quan (`Overview`)** | 5 KPI cards có vạch màu, thanh phân bố trạng thái trực quan, Live Event Bus xen kẽ nền sáng hỗ trợ bấm xem **Payload JSON Inspector** + sao chép | **Local**: Đọc SQLite & `InterAgentBus` nội bộ.<br>**Daemon**: `GET /health`, `/api/v1/tasks`, `/api/v1/engines` & stream WS `/api/v1/ws`. |
| **3** | **Tác vụ & OODA (`Tasks`)** | Form tạo task thu gọn với **Engine/Persona `ComboBox`**, Master-Detail 42/58, **Subtask Execution Timeline** từng bước, nút **Chạy ▶** / Approve / Review / Hủy, **Checkpoint Replay & Fork** | **Local**: Đọc/ghi trực tiếp `SqliteTaskStore` & `TaskService`.<br>**Daemon**: Thao tác qua `/api/v1/tasks*`; Replay/Fork/Dispatch qua SDK workspace. |
| **4** | **Rig & Bot (`Rig`)** | Quét `rig.yaml` / `agents/*.md`; `Boot`/`Shutdown` seats; Snapshot Create/Restore; Engine override `ComboBox`; **Hop-by-hop Trace Cards** chống chu trình & synthesis | Luôn chạy trực tiếp qua `KernelOperator`. |
| **5** | **Workflow & Paper (`Workflows`)** | **DAG Studio**: Pipeline 5 giai đoạn [PaperOrchestra](PAPER_ORCHESTRA_EVALUATION.md), **Light Dot-Grid DAG Canvas** + Legend, Dry-Run order chips, chạy wave-parallel.<br>**Grounding & Monotonic Labs**: Banner PASS/BLOCKED & thanh so sánh điểm `R1 -> R2`. | Luôn chạy trực tiếp qua `WorkflowOrchestrator`, `EvidenceRegistry` và `evaluate_monotonic_gate`. |
| **6** | **Engine & Sandbox (`Engines`)** | **Chuyển đổi tài khoản Subscription (Codex & Claude Code)** (`ComboBox` chuyển nhanh, badge `READY`/`CHƯA ĐĂNG NHẬP`, nút **Kiểm tra đăng nhập**, thêm/xóa profile — xem [ACCOUNTS.md](ACCOUNTS.md)), thẻ engine (`READY`/`MISSING`, `DEFAULT`), nút **Probe** & **Dùng ở Mission**, thử nghiệm Probe theo `route_hint`, kiểm định `verify_sandbox_plan` trên thẻ pastel xanh/đỏ | **Local**: Đọc `EnginesConfig` & `~/.tuzygent/accounts.toml`, chạy `ExecutionService` & `verify_sandbox_plan`.<br>**Daemon**: Đồng bộ danh sách engine và thao tác tài khoản qua `/api/v1/accounts*`. |
| **8** | **Trí nhớ (`Memory`)** | Tìm kiếm FTS `MemoryService`, ghi `episode`, đề xuất `lesson`, vòng đời (`activate`, `publish`, `delete`), cột phải chia 3 subtab (`MEMORY.md`, `scratchpad.md`, `Truy xuất FTS`) | Luôn đọc/ghi qua `MemoryService`, `DurableMemoryStore`, `HarnessMemoryStore`, `ScratchpadManager`. |
| **9** | **Persona & An toàn (`Personas`)** | Thẻ Persona + nút **Áp dụng cho Mission**, capability badges, kiểm thử `GuardrailPolicy`, `redact_secrets_in_text`, `holds_credential` và `wrap_with_provenance` | Luôn chạy qua `agent-domain` và `PersonaLoader`. |
| **0** | **MCP & Daemon (`Mcp`)** | Gửi JSON-RPC 2.0 tới `McpToolGateway` nhúng (`tools/list`, `tuzygent_rig_list_targets`, `tuzygent_workflow_dry_run`), sao chép phản hồi, xem `/health` + `/metrics` | MCP chạy nhúng trên workspace; Diagnostics đọc HTTP từ `daemon.base_url`. |

---

## 4. Hệ thống Giao diện Sáng AI Studio Light & Font tiếng Việt

Module [`crates/agent-desktop/src/theme.rs`](crates/agent-desktop/src/theme.rs) áp dụng **AI Studio Light cố định** (nền trên `egui::Visuals::light()`):
- **Bảng màu cố định chuẩn WCAG AA+**:
  - Nền khung làm việc `#F1F5F9` (`background`), sidebar `#F8FAFC` (`sidebar_bg`), thẻ trắng `#FFFFFF` (`surface`), ô nhập liệu trắng `#FFFFFF` (`input_bg`), viền `#E2E8F0` / `#CBD5E1`.
  - Chữ chính `#0F172A` (`17.8:1` trên trắng), chữ phụ `#334155`, chú thích `#64748B` (`4.76:1`).
  - Điểm nhấn **Indigo `#4F46E5`** (`accent`) + nền dịu `#EEF2FF` (`accent_soft`), trạng thái ngữ nghĩa `success` `#15803D`/`#DCFCE7`, `warning` `#B45309`/`#FEF3C7`, `danger` `#B91C1C`/`#FEE2E2`, `info` `#0369A1`/`#E0F2FE`.
- **Giữ tương thích parser**: `parse_colors_toml()` vẫn được giữ lại cho kiểm thử/tiện ích nội bộ, trong khi `TuzygentDesktopApp` luôn khởi tạo bằng `OmarchyPalette::ai_studio_light()` và không theo dõi đổi màu tối tự động.
- **Font Unicode tiếng Việt**: Nạp ưu tiên `NotoSans-Regular.ttf` / `AdwaitaSans-Regular.ttf` và `AdwaitaMono-Regular.ttf`.
- **Wayland `app_id`**: `tuzygent-desktop`, khớp `StartupWMClass=tuzygent-desktop`.

---

## 5. Cài đặt & Tham số CLI

| Cờ CLI | Biến môi trường | Mặc định | Mô tả |
|---|---|---|---|
| `-w, --workspace <WORKSPACE>` | — | Tự động | Nếu bỏ trống: ưu tiên CWD (nếu có `tuzygent.toml`), sau đó `last_workspace` đã lưu, cuối cùng CWD |
| `-m, --mode <MODE>` | — | `local` | Chế độ khởi động: `local` hoặc `daemon` |
| `--server-url <SERVER_URL>` | — | `http://127.0.0.1:8080` | URL gốc của `agent-server` |
| `--api-token <API_TOKEN>` | `TUZYGENT_API_TOKEN` | `""` | Token Bearer / WebSocket xác thực với `agent-server` |
| `-h, --help` | — | — | In hướng dẫn dòng lệnh |

```bash
# Mở trực tiếp ở chế độ Local SDK (tự nhớ workspace gần nhất)
tuzygent-desktop

# Hoặc chỉ định workspace & kết nối Daemon từ dòng lệnh
TUZYGENT_API_TOKEN="secret" tuzygent-desktop --workspace /home/fox/Projects/tuzygent --mode daemon

# Biên dịch release và cài vào launcher (~/.local/)
./scripts/install_desktop.sh
```

---

## 6. Kiểm chứng & Bảo đảm Chất lượng

- **Cấu trúc tệp nguồn**: `39` tệp `.rs` trong `crates/agent-desktop/src/` (`7964` dòng), mọi tệp `<= 349` dòng, `0` lần gọi `unwrap`/`expect`/`panic!` trong `src/`.
- **Clippy**: `cargo clippy -p agent-desktop --all-targets --no-deps --offline -- -D warnings` — `0` lỗi, `0` cảnh báo.
- **Bộ test tự động** (`cargo test -p agent-desktop --offline`): **9/9 bài test đạt** (`0` thất bại), gồm:
  1. `ai_studio_light_palette_meets_wcag_aa_contrast`
  2. `markdown_parser_extracts_headings_lists_quotes_and_fenced_code_blocks`
  3. `dag_layout_places_paper_orchestra_nodes_monotonically_across_layers`
  4. `theme_parse_colors_toml_handles_omarchy_keys_and_defaults`
  5. `prefs_save_and_load_roundtrip_and_binary_probe`
  6. `mission_history_persistence_and_git_diff_capture_work`
  7. `local_sdk_backend_workflow_tasks_rig_memory_guardrail_mcp`
  8. `engine_readiness_and_mission_streaming_and_dispatch_work`
  9. `hybrid_daemon_rest_and_websocket_stream_work_against_live_server`
