# Chọn model cho từng bước công việc trong Tuzygent

**Phiên bản đầu đã triển khai cho `agent-ctl run` → OODA.** Thiết kế mở rộng: bổ sung một chính sách chọn cặp engine và model ở tầng runtime. Planner mô tả việc phải làm. Runtime chọn trong danh sách model được cấu hình. Một agent có thể dùng các model khác nhau giữa hai bước của cùng một mục tiêu.

## Engine OpenAI-compatible đã có trong mã nguồn

Mỗi mục `[engines.<tên>]` có thể đại diện cho một model trên endpoint Chat Completions. Runtime có thể chọn model bằng tên mục này. Hai mục có thể dùng chung endpoint và khai báo hai model ID khác nhau.

```toml
[engines.tom_tat]
kind = "openai_compatible"
base_url = "http://127.0.0.1:8000/v1"
model = "summary-model-id"

[engines.phan_tich]
kind = "openai_compatible"
base_url = "http://127.0.0.1:8000/v1"
model = "analysis-model-id"
```

URL và model ID trên là ví dụ. Nếu endpoint yêu cầu Bearer token, thay dòng `base_url` ở cả hai mục bằng `credential_profile = "TEAM"`. Tiến trình Tuzygent đọc URL từ `TUZYGENT_TEAM_BASE_URL` và khóa từ `TUZYGENT_TEAM_API_KEY`. Để kiểm tra một mục qua CLI, dùng `cargo run -p agent-cli -- engines --workspace . --test tom_tat`.

Adapter gửi và nhận văn bản, phù hợp với việc lập kế hoạch, phân tích nội dung đã cung cấp và soạn tóm tắt. Một bước cần trực tiếp sửa tệp hoặc chạy test phải được giao cho engine có các công cụ tương ứng. Chọn alias thủ công đã hoạt động trong kiểm thử với máy chủ giả lập. Tự chọn alias theo bước đã có trong phạm vi phiên bản đầu; các mục mở rộng bên dưới vẫn là thiết kế.

## Điểm nối trong hệ thống hiện tại

| Thành phần | Hành vi đọc được từ mã nguồn | Thay đổi đề xuất |
|---|---|---|
| Rig | `KernelOperator::execute_goal` so mục tiêu với từ khóa năng lực để giao việc. Khi không khớp, nó giao cho tất cả seat. Seat có thể khai báo cả engine và model. | Giữ quyết định giao việc riêng. Chọn model sau khi đã biết seat nhận việc và yêu cầu cụ thể của bước. |
| OODA | Trong `crates/agent-runtime/src/ooda/mod.rs`, cả `GoalDecomposer` và `SubtaskExecutor` nhận cùng một engine. | Chọn model lập kế hoạch trước khi tách việc. Sau đó, chọn lại ngay trước mỗi bước cần gọi model. |
| Khởi tạo engine | `crates/agent-engine/src/router.rs` đã có `configured_engine(config, name, model_override)`. Adapter Codex, Claude Code và Antigravity chuyển model thành tham số CLI. Với engine generic, lệnh chạy theo danh sách đối số trong cấu hình. | Tái sử dụng hàm này. Với Ollama qua generic, khai báo từng ứng viên bằng tên cấu hình trỏ đến lệnh có đúng model. |
| Đánh giá | `TournamentExecutor` chạy nhiều ứng viên, còn `AutoJudge` chấm đầu ra sau khi chạy. Khi không có phép kiểm tra, mã thoát 0 có thể được tính là thành công. | Dùng để so model trên bài mẫu có tiêu chí nghiệm thu. Chỉ đưa kết quả đã kiểm chứng vào số liệu chất lượng. |

## Cách ra quyết định

1. **Mô tả bước.** Planner ghi loại việc, tiêu chí hoàn thành và công cụ cần dùng cùng với subtask. Ví dụ, “sửa một lỗi Rust và chạy test hồi quy” đòi hỏi khả năng sửa tệp và chạy lệnh. Runtime bổ sung phạm vi dữ liệu được phép gửi, dung lượng ngữ cảnh cần thiết và ngân sách từ cấu hình tin cậy.
2. **Lọc ứng viên.** Chỉ giữ cặp engine và model thỏa các điều kiện bắt buộc. Nếu người dùng chỉ định engine, giới hạn lựa chọn trong engine đó. Tôn trọng model được ghim rõ cho seat. Báo lý do khi cấu hình chỉ định xung đột hoặc không còn ứng viên.
3. **Chọn theo bằng chứng của cùng loại việc.** Lúc chưa có số liệu, lấy ứng viên đủ điều kiện đầu tiên trong thứ tự ưu tiên do người vận hành cấu hình. Khi đã có đủ bài đã chấm, chỉ xét ứng viên đạt ngưỡng chất lượng của loại việc đó, rồi ưu tiên chi phí thấp hơn hoặc thời gian ngắn hơn theo mục tiêu đã đặt. Chi phí chưa biết phải được ghi là chưa biết.
4. **Ghi nhận kết quả.** Lưu loại việc, cặp engine và model đã yêu cầu, lý do chọn, thời gian chạy, kết quả nghiệm thu và chi phí nếu đo được. Nếu nhà cung cấp trả về tên model thực tế, lưu riêng tên đó.
5. **Xử lý thất bại theo nguyên nhân.** Lỗi dịch vụ trước khi thực thi có thể chuyển sang ứng viên hợp lệ kế tiếp. Nếu bài làm trượt kiểm thử, dùng chẩn đoán và ngân sách còn lại để quyết định sửa bằng model hiện tại hay chuyển model. Với bước có thể đã thay đổi workspace, kiểm tra trạng thái trước khi thử lại.

## Ví dụ trên một yêu cầu

Người dùng giao “sửa lỗi tính thuế và viết ghi chú phát hành”. Bảng dưới minh họa quyết định mong muốn. Các mô tả năng lực là tiêu chí tuyển chọn, chưa phải xếp hạng model đã đo.

| Bước | Điều quyết định lựa chọn | Cách biết lựa chọn có hiệu quả |
|---|---|---|
| Phân tích lỗi và xác định phạm vi | Model đọc đủ quy tắc thuế và các nơi gọi hàm. Ưu tiên ứng viên từng xác định đúng nguyên nhân trên bài tương tự. | Kế hoạch đưa ra được ca kiểm thử phân biệt kết quả đúng và sai. |
| Sửa và kiểm thử | Cặp engine và model có thể sửa tệp, chạy test trong môi trường cho phép, đã đạt chất lượng yêu cầu ở bài sửa lỗi. | Ca hồi quy thể hiện lỗi trước khi sửa và chạy đạt sau khi sửa. Các test liên quan vẫn đạt. |
| Viết ghi chú phát hành | Model nhanh, chi phí thấp, đủ khả năng tóm tắt thay đổi đã xác minh. | Ghi chú nêu đúng tác động với người dùng và không thêm hành vi ngoài bản sửa. |

## Phạm vi phiên bản đầu

Áp dụng trước cho `agent-ctl run` → OODA. Khi workspace bật chọn model tự động, planner phân loại bước theo công việc cần làm. Runtime tra danh sách alias đã cấu hình cho loại việc đó ngay trước khi gọi model. Tách riêng lần chọn model lập kế hoạch ban đầu. Ghi lại loại việc, alias, model ID nếu biết, và lý do chọn cho mỗi lần gọi. Một endpoint có thể phục vụ nhiều alias.

**Nghiệm thu phiên bản đầu**

- Một mục tiêu có bước phân tích và bước tóm tắt. Máy chủ giả lập nhận đúng hai model ID theo cấu hình. Dấu vết thực thi cho biết vì sao mỗi bước chọn model đó.
- Khi một bước yêu cầu ghi tệp hoặc chạy lệnh, engine OpenAI-compatible chỉ nhận văn bản phải bị loại trước khi gửi yêu cầu HTTP. Nếu không còn ứng viên hợp lệ, báo lý do.
- Chỉ định thủ công bằng `--engine` vẫn được ưu tiên. Workspace chưa bật tự chọn và dữ liệu subtask cũ thiếu trường phân loại vẫn dùng được theo hành vi tương thích.
- Kiểm tra đường chạy với endpoint giả lập. Giữ việc xếp hạng từ lịch sử, tính chi phí và mở rộng sang Rig, REST, workflow cho giai đoạn sau.

**Cần đo trước khi chốt tên model** — Cấu hình engine trên máy có Antigravity, Claude và Codex nhưng không ghim model ID. Cấu hình repo còn có fast_echo để kiểm tra đường chạy. Mẫu Ollama trong thư mục examples chỉ ra cách gọi một model cụ thể. Chưa có lần chạy so sánh nào trong lần khảo sát này.

## Cấu hình phiên bản đầu

Thiết lập trong `tuzygent.toml` của workspace (các alias khai báo dưới `[engines.*]`):

```toml
[model_routing]
enabled = true

tool_engines = ["my_tool_cli"] # Chỉ khai báo generic CLI thực sự có quyền sửa tệp và chạy lệnh

[model_routing.routes]
planner = ["phan_tich"]
analysis = ["phan_tich"]
summary = ["tom_tat"]
implementation = ["codex"]
```

`agent-ctl run` chọn alias đầu tiên hợp lệ theo thứ tự mỗi danh sách. Planner trả `work_type` và `required_tools`; Loại việc khác `analysis`/`summary`, danh sách công cụ không rỗng, bước khắc phục hoặc phép kiểm tra có cấu trúc sẽ loại các engine chỉ có văn bản (`openai_compatible`, `local`, `omniroute`); engine generic phải được khai báo trong `tool_engines`. Bước mới thiếu phân loại được coi là cần công cụ; subtask cũ đã lưu thiếu trường được định tuyến như bước cần công cụ khi bật chọn tự động; khi tắt, hành vi cũ giữ nguyên. `--engine` chọn trực tiếp alias đó, kể cả khi không nằm trong danh sách, và vẫn phải thỏa yêu cầu công cụ. Đặt `RUST_LOG=info` để xem tracing lựa chọn với loại việc, alias, model cấu hình (hoặc `unknown`) và lý do. Cấu hình không có ứng viên phù hợp dừng bước với lỗi. Chưa có xếp hạng lịch sử, chi phí hay hỗ trợ Rig, REST, workflow. Việc nhận diện công cụ phụ thuộc phân loại của planner; không phải cơ chế bảo mật để ngăn model phân loại sai.
