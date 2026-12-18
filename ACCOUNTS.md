# Quản lý & Chuyển đổi Tài khoản Subscription trong Tuzygent

Tài liệu này hướng dẫn cách đăng ký, đăng nhập và chuyển đổi qua lại giữa nhiều **tài khoản subscription** (ví dụ tài khoản công việc ↔ tài khoản cá nhân) cho các CLI engine được hỗ trợ trong Tuzygent.

---

## 1. Tổng quan & Provider hỗ trợ

| Provider (`kind`) | Hỗ trợ đa tài khoản | Cơ chế cô lập | Ghi chú |
| :--- | :--- | :--- | :--- |
| **Codex CLI (`codex`)** | **Có** | Thư mục riêng qua `CODEX_HOME` (chứa `auth.json`); mount rw vào `/root/.codex` trong sandbox | Hỗ trợ đầy đủ trên CLI, config engine, REST API, Desktop UI và SDK |
| **Claude Code (`claude`, `claude_code`)** | **Có** | Thư mục riêng qua `CLAUDE_CONFIG_DIR` (chứa `.credentials.json` / `.claude.json`); mount rw vào `/root/.claude` trong sandbox | Hỗ trợ đầy đủ; yêu cầu credential lưu dạng file trong thư mục profile nếu chạy trong sandbox Bubblewrap/Docker |
| **Antigravity (`antigravity`, `agy`)** | **Không** | Lưu 1 phiên đăng nhập duy nhất trong OS keyring | Tuzygent từ chối chuyển tài khoản cho `antigravity`; hãy dùng `agy logout` rồi `agy login` khi cần đổi tài khoản Google |
| **OpenAI-compatible (`openai_compatible`)** | Dùng API key | Khai báo `credential_profile = "<PROFILE>"` | Đọc cặp biến `TUZYGENT_<PROFILE>_BASE_URL` và `TUZYGENT_<PROFILE>_API_KEY` |

---

## 2. Phạm vi & Điều khoản sử dụng (ToS)

Tính năng này được thiết kế để **chuyển đổi thủ công, tường minh** giữa các tài khoản hợp lệ thuộc sở hữu của chính người vận hành (ví dụ phân tách workspace công việc và workspace cá nhân).

Tuzygent **không** cài đặt cơ chế tự động xoay vòng tài khoản (auto-rotation), gộp hạn mức (quota pooling) hay chia sẻ một gói thuê bao cho nhiều người dùng. Khi cần failover tự động theo quota cho hệ thống dùng chung, hãy dùng engine `openai_compatible` với API key trả phí theo token.

---

## 3. Cơ chế lưu trữ, Phân quyền & Thứ tự ưu tiên

### 3.1. Registry & Thư mục cô lập
- **Tệp registry toàn cục**: `~/.tuzygent/accounts.toml` (có thể đổi đường dẫn qua biến môi trường `TUZYGENT_ACCOUNTS_FILE`, hữu ích cho tự động hoá hoặc kiểm thử).
  - Trên Unix, tệp này được tạo với quyền `0600`.
  - Registry nằm ngoài workspace để tránh vô tình commit cấu hình tài khoản cá nhân vào `tuzygent.toml`.
- **Thư mục dữ liệu tài khoản mặc định**: `~/.tuzygent/accounts/<provider>/<name>/` (quyền `0700` trên Unix), hoặc đường dẫn tuỳ chỉnh truyền qua `--dir`.
- **Quy tắc đặt tên tài khoản**: dài 1–64 ký tự ASCII (`[A-Za-z0-9._-]`), không bắt đầu bằng `.`, không chứa `..`, và không trùng tên dành riêng `default`.

### 3.2. Thứ tự ưu tiên phân giải tài khoản
Khi khởi tạo engine `codex` hoặc `claude`, Tuzygent chọn tài khoản theo thứ tự từ cao xuống thấp:

1. **Override trực tiếp cho lần chạy**: cờ `--account <name>` trên `agent-ctl run` / `agent-ctl engines --test`, hoặc `account_override` trong SDK.
2. **Ghim theo alias engine**: trường `account = "<name>"` dưới `[engines.<tên>]` trong `tuzygent.toml` hoặc `~/.tuzygent/engines.toml`.
3. **Tài khoản đang kích hoạt trong registry**: mục `[active]` của `~/.tuzygent/accounts.toml` (đổi qua `agent-ctl accounts use`, REST API hoặc Desktop UI).
4. **Mặc định hệ thống**: không áp profile riêng (`~/.codex` hoặc `~/.claude`).

Truyền giá trị đặc biệt `default` (ví dụ `--account default` hoặc `agent-ctl accounts use codex default`) sẽ bỏ qua override / xóa trạng thái active để dùng lại cấu hình mặc định hệ thống.

### 3.3. Bảo vệ billing Subscription & Hành vi trong Sandbox
- **Chế độ Host (`sandbox_driver = "host"`)**:
  - Đặt `CODEX_HOME=<account_dir>` (cho Codex) hoặc `CLAUDE_CONFIG_DIR=<account_dir>` (cho Claude Code).
  - Tự động gỡ các biến API key có sẵn trong shell (`OPENAI_API_KEY`, `CODEX_API_KEY` cho Codex; `ANTHROPIC_API_KEY` cho Claude) trừ khi bạn khai báo tường minh biến đó trong `[engines.<tên>.env]`. Nhờ vậy phiên làm việc không bị tính phí nhầm sang API key.
- **Chế độ Sandbox (`bubblewrap` / `docker`)**:
  - `SandboxConfig::for_engine_with_account` thay thế mount mặc định (`~/.codex/auth.json` hoặc `~/.claude`) bằng mount trực tiếp `<account_dir> -> /root/.codex` hoặc `/root/.claude` với quyền ghi (`readonly = false`) để CLI có thể làm mới OAuth token / ghi state phiên làm việc.
  - Gỡ `CODEX_HOME`, `CLAUDE_CONFIG_DIR` và các biến API key của provider đó khỏi whitelist môi trường truyền vào sandbox.
- **An toàn khi xóa (`--purge`)**: `remove --purge` chỉ cho phép xóa thư mục nằm hoàn toàn bên trong `~/.tuzygent/accounts/`. Mọi thư mục bên ngoài được gắn qua `--dir` sẽ bị từ chối xóa trên đĩa.

---

## 4. Hướng dẫn CLI (`agent-ctl accounts`)

| Lệnh con | Vai trò |
| :--- | :--- |
| `agent-ctl accounts list [--provider codex\|claude] [--probe] [--json]` | Liệt kê các tài khoản đã đăng ký (`--probe` gọi CLI để kiểm tra trạng thái đăng nhập thực tế) |
| `agent-ctl accounts add <provider> <name> [--dir PATH] [--label TEXT] [--activate]` | Đăng ký profile tài khoản mới và tạo thư mục cô lập |
| `agent-ctl accounts use <provider> <name\|default>` (alias: `switch`) | Chuyển tài khoản active mặc định cho provider (dùng `default` để quay về hệ thống) |
| `agent-ctl accounts login <provider> [name] [--device-auth] [--email ADDR] [--sso]` | Mở luồng đăng nhập trong thư mục riêng của tài khoản (`--device-auth` cho Codex; `--email` / `--sso` cho Claude) |
| `agent-ctl accounts logout <provider> [name]` | Đăng xuất tài khoản tại thư mục riêng tương ứng |
| `agent-ctl accounts status [--provider codex\|claude] [--json]` | Kiểm tra trực tiếp trạng thái đăng nhập CLI của từng tài khoản |
| `agent-ctl accounts remove <provider> <name> [--purge]` | Gỡ tài khoản khỏi registry (`--purge` xóa luôn thư mục quản lý dưới `~/.tuzygent/accounts/`) |

### Ví dụ thao tác end-to-end

```bash
# 1. Đăng ký 2 tài khoản cho Codex và 2 tài khoản cho Claude Code
agent-ctl accounts add codex work --label "Codex Work" --activate
agent-ctl accounts add codex personal --label "Codex Personal"

agent-ctl accounts add claude work --label "Claude Work" --activate
agent-ctl accounts add claude personal --label "Claude Personal"

# 2. Đăng nhập từng tài khoản (chạy tương tác trong terminal)
agent-ctl accounts login codex work
agent-ctl accounts login codex personal
agent-ctl accounts login claude work
agent-ctl accounts login claude personal

# 3. Kiểm tra trạng thái đăng nhập và danh sách
agent-ctl accounts status
agent-ctl accounts list --json

# 4. Chuyển tài khoản mặc định cho các lần chạy sau
agent-ctl accounts use codex personal
agent-ctl accounts use claude work

# 5. Ghi đè tài khoản cho riêng 1 lần chạy hoặc khi test engine
agent-ctl run --agent-id coder --engine codex --account work --workspace . --goal "Kiểm tra test"
agent-ctl engines --workspace . --test claude --account personal
```

---

## 5. Cấu hình trong `tuzygent.toml` / `~/.tuzygent/engines.toml`

Bạn có thể tạo nhiều alias engine trỏ tới các tài khoản khác nhau để dùng cố định trong `[model_routing]` hoặc cho từng seat của Rig:

```toml
[engines.codex_work]
kind = "codex"
output_parser = "codex_jsonl"
account = "work"

[engines.claude_personal]
kind = "claude_code"
binary_path = "claude"
args = ["-p", "{prompt}", "--output-format", "json"]
permission_mode = "acceptEdits"
account = "personal"
```

---

## 6. REST API (`agent-server`)

Mọi endpoint dưới `/api/v1/accounts*` đều đi qua middleware xác thực `Authorization: Bearer <token>` (khi server cấu hình token):

| Phương thức & Đường dẫn | Tham số / Body | Vai trò |
| :--- | :--- | :--- |
| `GET /api/v1/accounts` | Query `?provider=codex\|claude&probe=false` | Trả về `{ "providers": [...] }` gồm trạng thái từng provider và danh sách tài khoản |
| `POST /api/v1/accounts` | `{ "provider", "name", "config_dir?", "label?", "activate?" }` | Thêm tài khoản mới và trả về danh sách cập nhật |
| `POST /api/v1/accounts/switch` | `{ "provider", "name": "<tên>" \| "default" \| null }` | Đổi tài khoản active (hoặc bỏ active nếu truyền `null` / `"default"`) |
| `POST /api/v1/accounts/remove` | `{ "provider", "name", "purge?": false }` | Xóa tài khoản khỏi registry |

Ví dụ gọi qua `curl`:

```bash
curl -fsS -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  "http://127.0.0.1:8080/api/v1/accounts?probe=true"

curl -fsS -X POST -H "Authorization: Bearer $TUZYGENT_API_TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"provider":"codex","name":"personal"}' \
  "http://127.0.0.1:8080/api/v1/accounts/switch"
```

---

## 7. Ứng dụng Desktop (`tuzygent-desktop`)

Trong màn hình **6. Engine & Sandbox**, mục **Chuyển đổi tài khoản Subscription (Codex & Claude Code)** cho phép:

- Chọn nhanh tài khoản đang dùng cho `codex` và `claude` qua `ComboBox` (**Mặc định hệ thống** hoặc các profile đã lưu).
- Xem huy hiệu trạng thái chứng thực (`READY` / `CHƯA ĐĂNG NHẬP`), email/trạng thái CLI và bấm **Kiểm tra đăng nhập** để probe trực tiếp.
- Bấm **Dùng** / **Xóa** nhanh trên từng tài khoản, hoặc điền form **Tên / Nhãn / Thư mục** để thêm tài khoản mới (kèm gợi ý lệnh `agent-ctl accounts login ...` để đăng nhập OAuth trong terminal).
- Hỗ trợ đồng bộ cả chế độ **Local SDK** lẫn **Daemon REST+WS**.

---

## 8. SDK Rust (`agent-core` / `agent-engine`)

```rust
use agent_core::prelude::*;

let mut registry = AccountsRegistry::load_default();
registry.set_active(AccountProvider::Codex, Some("work")).map_err(anyhow::Error::msg)?;
registry.save_default().map_err(anyhow::Error::msg)?;

let config = EnginesConfig::load_hierarchical(Some(std::path::Path::new(".")));
let engine = configured_engine_with_account(&config, "codex", None, Some("work"))?;
```

Khi chạy toàn bộ vòng OODA từ SDK, dùng `resolve_engine_for_run_with_account(&config, requested_engine, requested_model, requested_account, &persona_defaults)` hoặc `ModelRouter::with_account_override(...)`.

---

## 9. Xử lý sự cố thường gặp

- **`Provider 'antigravity' does not support multi-account switching`**: `agy` chỉ lưu 1 phiên trong OS keyring, không có biến môi trường đổi thư mục auth. Chạy `agy logout && agy login` để đổi tài khoản Google.
- **Claude Code báo chưa đăng nhập trong sandbox dù host đã đăng nhập**: Trên một số hệ thống Linux, Claude Code lưu token vào Secret Service (keyring) thay vì tệp `.credentials.json` trong `$CLAUDE_CONFIG_DIR`; container Bubblewrap/Docker không truy cập được keyring của host. Hãy đảm bảo tệp credential tồn tại trong thư mục profile hoặc dùng `sandbox_driver = "host"` khi được phép.
- **Lo ngại bị trừ tiền vào `ANTHROPIC_API_KEY` / `OPENAI_API_KEY` trong shell**: Khi dùng profile subscription, Tuzygent tự động loại bỏ các biến API key ambient này trước khi gọi CLI. Chỉ khi bạn khai báo tường minh trong `[engines.<tên>.env]` thì giá trị đó mới được giữ lại.
- **`Refusing to purge external directory ...`**: Bảo vệ an toàn của `--purge` từ chối xóa thư mục đăng ký qua `--dir` nằm ngoài `~/.tuzygent/accounts/`. Hãy gỡ bằng `remove` không kèm `--purge` rồi tự xóa thư mục thủ công nếu cần.
