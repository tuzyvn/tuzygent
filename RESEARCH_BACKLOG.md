# Tuzygent Autonomous Research Backlog

Danh mục **đang mở**. Harness chỉ lấy đề tài `PENDING_RESEARCH` từ file này.

- Đã hoàn thành: [`docs/backlog/ARCHIVE.md`](docs/backlog/ARCHIVE.md) (445 đề tài).
- P2 còn chặn, chưa đưa lại vào vòng lặp: [`docs/backlog/DEFERRED.md`](docs/backlog/DEFERRED.md) (188 đề tài).
- Đối chiếu mã trên `main` ngày 2026-12-03. Trạng thái cũ tính tới khoảng 08/11/2026.

`harness/researcher.py` bỏ qua mọi khối có `COMPLETED` hoặc `BLOCKED`. Muốn chạy lại một mục đang chặn, sửa dòng trạng thái thành `PENDING_RESEARCH` (kèm dấu chờ) và giữ nguyên khối đề tài trong file này.

`harness/topic_generator.py` đọc cả ba file khi kiểm tra đề tài đã tồn tại, nên mục đã lưu trữ không bị sinh lại.

## Tóm tắt

| | Trước | Sau |
| --- | ---: | ---: |
| Tổng đề tài | 644 | 644 (không thêm đề tài mới) |
| COMPLETED | 358 | 445 (trong archive; 87 mục được sửa trạng thái) |
| BLOCKED | 283 | 198 |
| PENDING_RESEARCH | 3 | 1 |
| P0 BLOCKED | 29 | 0 |
| P1 BLOCKED | 13 | 5 |
| P2 BLOCKED | 241 | 193 |
| Đang nằm trong file này | 644 | 11 |

Không còn P0 bị chặn. 29 mục P0 `BLOCKED` cũ gồm 27 cascade `research_mission` (harness đã bỏ `node_type == research_mission`) và 2 `panic!()` trong `task.rs` / `checkpoint.rs` — cả hai tệp không còn `panic!()`. Mục P0 đang chờ về `panic!()` trong `execution/tests.rs` cũng đã hết.

Ví dụ lệch trạng thái đã sửa: hai đề tài `agent-ctl inspect` trước đây ghi `BLOCKED` trong khi subcommand, `--format json` và test parser đã có. Replay cursor WebSocket/SSE và MCP tool gateway cũng đã có trên main.

## Thứ tự ưu tiên — P0/P1 còn chặn

Thứ tự dưới đây là thứ tự làm việc cho người, không phải thứ tự harness. Harness không tự lấy mục `BLOCKED`.

1. **[P1] TOPIC-20261105-84f251** — Tự động che mờ dữ liệu nhạy cảm (Secret Redaction) trong Tool Output Stream  
   Tiêu chuẩn yêu cầu bộ che secret trên crates/agent-engine/src/process/stream.rs. Trên main, redact_secrets_in_text nằm ở crates/agent-domain và chưa được gọi từ stream engine. Circuit breaker cũ dừng sau hai lần thất bại. PR #6 đang sửa stream/redaction; không làm trùng các file đó.

2. **[P1] TOPIC-20261105-74e5c5** — Circuit Breaker Failover tự động chuyển đổi LLM Provider khi Engine chính gặp sự cố  
   Chưa có EngineFailoverCoordinator. interactive_fallback trong config engine chỉ là fallback tmux, không chuyển provider khi QuotaExhausted. Circuit breaker cũ dừng sau hai lần thất bại.

3. **[P1] TOPIC-20261105-72d828** — Mở rộng InterAgentBus hỗ trợ Topic-Based Publish/Subscribe Channels  
   InterAgentBus vẫn publish broadcast (crates/agent-runtime/src/bus/channel.rs). Chưa có subscribe_topic/publish_topic hay khớp wildcard. Circuit breaker cũ dừng sau hai lần thất bại.

4. **[P1] TOPIC-20261106-cfc0d6** — Định tuyến thông minh theo độ phức tạp nhiệm vụ (Complexity-Aware Model Router)  
   crates/agent-engine/src/router.rs chưa có TaskComplexity::Low|Medium|High để chọn tier model. Circuit breaker cũ dừng sau hai lần thất bại.

5. **[P1] TOPIC-20261106-b4d906** — Refactor 5 lệnh unwrap() tại crates/agent-runtime/src/execution/tests.rs sang cơ chế xử lý lỗi an toàn  
   Vẫn còn 5 lệnh .unwrap() trong crates/agent-runtime/src/execution/tests.rs. Circuit breaker dừng sau hai lần thất bại; các lệnh này nằm trong test, và topic_generator không còn quét tệp test như mã sản xuất.

## P2 đáng xếp lịch tiếp

Năm mục này là khoảng trống tính năng, tách khỏi đợt sinh hàng loạt (chaos, benchmark, contract, backpressure, tách file) ở file deferred.

1. **[P2] TOPIC-20261106-14baf2** — Kiểm soát Outbound Network Egress Policy & Domain Whitelist cho Sandbox  
   SandboxSpec chưa có NetworkEgressPolicy (Isolated/AllowList/Unrestricted) và chưa áp --unshare-net / --network none theo chính sách đó. Circuit breaker cũ dừng sau hai lần thất bại.

2. **[P2] TOPIC-20261106-ac92ef** — Webhook Trigger Hub có xác thực chữ ký HMAC-SHA256 trong Agent Server  
   Chưa có handler /api/v1/webhooks/trigger xác thực HMAC-SHA256. Circuit breaker cũ dừng sau hai lần thất bại.

3. **[P2] TOPIC-20261106-e52d89** — Sổ cái thống kê Token Usage & Cost Budget Enforcement theo từng Task và Account  
   Chưa có UsageLedger theo task/account, cũng chưa có max_budget_usd. max_budget hiện có là ngân sách ký tự của context builder, không phải chi phí. Circuit breaker cũ dừng sau hai lần thất bại.

4. **[P2] TOPIC-20261106-e38923** — Thực thi song song Fan-Out / Fan-In MapReduce Node trong Workflow DAG  
   Workflow DAG chưa có node Fan-Out/Fan-In với giới hạn concurrency. Circuit breaker cũ dừng sau hai lần thất bại.

5. **[P2] TOPIC-20261106-2069cb** — Hợp nhất tri thức liên dự án & Suy giảm độ tin cậy bài học cũ (Memory Consolidation & Decay)  
   crates/agent-memory/src/durable/ chưa có consolidate_and_decay_lessons(). BM25 có time-decay khi chấm điểm, chưa hợp nhất bài học trùng. Circuit breaker cũ dừng sau hai lần thất bại.

## Danh sách đề tài đang chờ giải quyết

### [P2] TOPIC-20261108-73897a: Phân tách cấu trúc tệp nguyên khối (392 dòng): crates/agent-runtime/src/ooda/decomposition.rs
- **Phân loại**: `Modularity & Maintainability`
- **Trạng thái**: `PENDING_RESEARCH` ⏳
- **Lý do cần nghiên cứu**: Tệp crates/agent-runtime/src/ooda/decomposition.rs có độ dài 392 dòng (vượt ngưỡng P90 là 350 dòng của toàn bộ dự án). Điều này làm tăng độ phức tạp nhận thức và khó khăn khi kiểm thử đơn vị độc lập.
- **Tiêu chuẩn nghiệm thu**: Tách các struct, impl, hoặc handlers trong crates/agent-runtime/src/ooda/decomposition.rs thành các submodule chuyên biệt theo nguyên tắc đơn nhiệm.
- **Đối chiếu 2026-12-03**: crates/agent-runtime/src/ooda/decomposition.rs còn 392 dòng, vẫn >= 350 (lúc ghi backlog: 392). Chưa tách xong theo tiêu chuẩn nghiệm thu.

## P0/P1 còn chặn

### [P1] TOPIC-20261105-84f251: Tự động che mờ dữ liệu nhạy cảm (Secret Redaction) trong Tool Output Stream

- **Phân loại**: `Feature Expansion / Security & Sandboxing`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: Tiêu chuẩn yêu cầu bộ che secret trên crates/agent-engine/src/process/stream.rs. Trên main, redact_secrets_in_text nằm ở crates/agent-domain và chưa được gọi từ stream engine. Circuit breaker cũ dừng sau hai lần thất bại. PR #6 đang sửa stream/redaction; không làm trùng các file đó.
- **Thứ tự ưu tiên**: 1
- **Lý do cần nghiên cứu**: Trong quá trình chạy lệnh hoặc engine streaming, output stdout/stderr có thể vô tình in ra API keys, private tokens, passwords. Cần bộ lọc Real-Time Secret Redaction tự động che mờ thành [REDACTED].
- **Tiêu chuẩn nghiệm thu**: Xây dựng module `SecretRedactor` với các mẫu regex phổ biến (OpenAI, AWS, JWT, Bearer token); tích hợp vào stream reader trong `crates/agent-engine/src/process/stream.rs`; viết test TDD xác minh các key bị che mờ.

### [P1] TOPIC-20261105-74e5c5: Circuit Breaker Failover tự động chuyển đổi LLM Provider khi Engine chính gặp sự cố

- **Phân loại**: `Feature Expansion / Resilience & Fault Tolerance`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: Chưa có EngineFailoverCoordinator. interactive_fallback trong config engine chỉ là fallback tmux, không chuyển provider khi QuotaExhausted. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 2
- **Lý do cần nghiên cứu**: Hỗ trợ cấu hình Fallback Engine (ví dụ: Antigravity -&gt; Claude -&gt; Codex hoặc Mock) khi primary engine bị cạn quota (HTTP 402/429) hoặc connection timeout liên tục.
- **Tiêu chuẩn nghiệm thu**: Xây dựng `EngineFailoverCoordinator` quản lý danh sách engine ưu tiên; tự động chuyển sang fallback provider khi primary ném `EngineError::QuotaExhausted` hoặc lỗi kết nối; có test TDD xác minh.

### [P1] TOPIC-20261105-72d828: Mở rộng InterAgentBus hỗ trợ Topic-Based Publish/Subscribe Channels

- **Phân loại**: `Feature Expansion / Multi-Agent Collaboration`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: InterAgentBus vẫn publish broadcast (crates/agent-runtime/src/bus/channel.rs). Chưa có subscribe_topic/publish_topic hay khớp wildcard. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 3
- **Lý do cần nghiên cứu**: Hiện tại `InterAgentBus` phát broadcast toàn bộ thông điệp. Cần bổ sung phân luồng theo Topic (Topic-based Pub/Sub) để các agent chuyên môn hóa (Security, QA, Developer) chỉ nhận sự kiện phù hợp.
- **Tiêu chuẩn nghiệm thu**: Bổ sung `subscribe_topic(topic_pattern)` và `publish_topic(topic, event)` trong `InterAgentBus`; hỗ trợ wildcard matching; viết test TDD kiểm thử gửi nhận thông điệp có lọc chủ đề đa luồng an toàn.

### [P1] TOPIC-20261106-cfc0d6: Định tuyến thông minh theo độ phức tạp nhiệm vụ (Complexity-Aware Model Router)
- **Phân loại**: `Feature Expansion / Adaptive Intelligence`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: crates/agent-engine/src/router.rs chưa có TaskComplexity::Low|Medium|High để chọn tier model. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 4
- **Lý do cần nghiên cứu**: Tự động phân tích độ phức tạp của Subtask (Planning/Architecture vs Sửa lỗi nhỏ/Format/Test) trong `crates/agent-engine/src/router.rs` để chọn Tier model tối ưu chi phí và tốc độ.
- **Tiêu chuẩn nghiệm thu**: Nâng cấp `ModelRouter` với bộ ước lượng độ phức tạp (`TaskComplexity::Low | Medium | High`); ánh xạ sang cấu hình engine phù hợp; viết test TDD xác minh phân loại và định tuyến chính xác.

### [P1] TOPIC-20261106-b4d906: Refactor 5 lệnh unwrap() tại crates/agent-runtime/src/execution/tests.rs sang cơ chế xử lý lỗi an toàn
- **Phân loại**: `Reliability / Panic Prevention`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: Vẫn còn 5 lệnh .unwrap() trong crates/agent-runtime/src/execution/tests.rs. Circuit breaker dừng sau hai lần thất bại; các lệnh này nằm trong test, và topic_generator không còn quét tệp test như mã sản xuất.
- **Thứ tự ưu tiên**: 5
- **Lý do cần nghiên cứu**: Phát hiện 5 lệnh unwrap() trong mã sản xuất tại crates/agent-runtime/src/execution/tests.rs. Bất kỳ nhánh lỗi I/O hoặc parse thất bại nào đều có thể làm dừng tiến trình ngoài ý muốn.
- **Tiêu chuẩn nghiệm thu**: Thay thế toàn bộ unwrap() trong crates/agent-runtime/src/execution/tests.rs bằng toán tử ? kết hợp anyhow::Context hoặc domain error tương ứng.

## P2 còn đáng xếp lịch

### [P2] TOPIC-20261106-14baf2: Kiểm soát Outbound Network Egress Policy & Domain Whitelist cho Sandbox
- **Phân loại**: `Feature Expansion / Security & Sandboxing`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: SandboxSpec chưa có NetworkEgressPolicy (Isolated/AllowList/Unrestricted) và chưa áp --unshare-net / --network none theo chính sách đó. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 1
- **Lý do cần nghiên cứu**: Cấu hình chính sách mạng đầu ra (`NetworkEgressPolicy`: `Isolated`, `AllowList`, `Unrestricted`) trong `SandboxSpec` để ngăn chặn mã thực thi trong sandbox rò rỉ dữ liệu ra các máy chủ lạ bên ngoài.
- **Tiêu chuẩn nghiệm thu**: Thêm `NetworkEgressPolicy` vào `crates/agent-runtime/src/sandbox/config.rs`; áp dụng cờ `--unshare-net` trong bubblewrap hoặc `--network none` trong Docker khi ở chế độ `Isolated`; viết test TDD kiểm chứng.

### [P2] TOPIC-20261106-ac92ef: Webhook Trigger Hub có xác thực chữ ký HMAC-SHA256 trong Agent Server
- **Phân loại**: `Feature Expansion / Developer Ergonomics & Event-Driven Automation`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: Chưa có handler /api/v1/webhooks/trigger xác thực HMAC-SHA256. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 2
- **Lý do cần nghiên cứu**: Cho phép GitHub Actions, GitLab hoặc Alertmanager bắn sự kiện trực tiếp vào `/api/v1/webhooks/trigger` (kèm xác thực chữ ký HMAC-SHA256 và chống replay) để tự động khởi tạo Task sửa lỗi.
- **Tiêu chuẩn nghiệm thu**: Xây dựng handler và bộ xác thực chữ ký HMAC-SHA256 cho webhook payload trong `agent-server`; tự động chuyển đổi sự kiện hợp lệ thành Task trong hàng đợi; viết test TDD kiểm thử chữ ký đúng và sai.

### [P2] TOPIC-20261106-e52d89: Sổ cái thống kê Token Usage & Cost Budget Enforcement theo từng Task và Account
- **Phân loại**: `Feature Expansion / Observability & FinOps`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: Chưa có UsageLedger theo task/account, cũng chưa có max_budget_usd. max_budget hiện có là ngân sách ký tự của context builder, không phải chi phí. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 3
- **Lý do cần nghiên cứu**: Theo dõi số lượng prompt/completion tokens, thời gian chạy và chi phí ước tính cho mỗi `task_id` và `account_id`, tự động tạm dừng task nếu vượt hạn mức ngân sách (`max_budget_usd` / `max_tokens_per_task`).
- **Tiêu chuẩn nghiệm thu**: Cài đặt `UsageLedger` lưu trữ thống kê token/chi phí; kiểm tra hạn mức trước mỗi vòng lặp OODA; viết test TDD xác minh task dừng an toàn khi vượt ngưỡng ngân sách cấu hình.

### [P2] TOPIC-20261106-e38923: Thực thi song song Fan-Out / Fan-In MapReduce Node trong Workflow DAG
- **Phân loại**: `Feature Expansion / Multi-Agent Collaboration`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: Workflow DAG chưa có node Fan-Out/Fan-In với giới hạn concurrency. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 4
- **Lý do cần nghiên cứu**: Bổ sung khả năng chia nhỏ một tập dữ liệu đầu vào (Fan-Out / Map) cho nhiều Agent xử lý đồng thời có giới hạn concurrency, sau đó tổng hợp kết quả tại node hội tụ (Fan-In / Reduce) trong `workflow_dag`.
- **Tiêu chuẩn nghiệm thu**: Hỗ trợ thực thi song song các nhánh độc lập và gom kết quả đầu ra theo thứ tự xác định trong `WorkflowDagOrchestrator`; viết test TDD kiểm chứng giới hạn concurrency và tính toàn vẹn dữ liệu gộp.

### [P2] TOPIC-20261106-2069cb: Hợp nhất tri thức liên dự án & Suy giảm độ tin cậy bài học cũ (Memory Consolidation & Decay)
- **Phân loại**: `Feature Expansion / Adaptive Intelligence`
- **Trạng thái**: `BLOCKED` ⚠️ (2026-12-03 - đối chiếu main)
- **Vì sao còn chặn**: crates/agent-memory/src/durable/ chưa có consolidate_and_decay_lessons(). BM25 có time-decay khi chấm điểm, chưa hợp nhất bài học trùng. Circuit breaker cũ dừng sau hai lần thất bại.
- **Thứ tự ưu tiên**: 5
- **Lý do cần nghiên cứu**: Khi kho `DurableMemoryStore` lớn dần, các bài học trùng lặp cần được hợp nhất (deduplicate & merge) và các bài học lâu không sử dụng hoặc thất bại liên tiếp cần được giảm trọng số ưu tiên.
- **Tiêu chuẩn nghiệm thu**: Cài đặt phương thức `consolidate_and_decay_lessons()` trong `crates/agent-memory/src/durable/`; gộp các bài học cùng lỗi và cập nhật điểm tin cậy; viết test TDD kiểm chứng.

## Phần để sau

188 đề tài P2 vẫn mở nhưng không nằm trong vòng ưu tiên. Chi tiết và số liệu theo nhóm: [`docs/backlog/DEFERRED.md`](docs/backlog/DEFERRED.md).
