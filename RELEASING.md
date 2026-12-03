# Phát hành

Tuzygent dùng [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Phiên bản nguồn nằm ở `[workspace.package] version` trong `Cargo.toml`.
Mọi crate trong workspace lấy version đó. Một phát hành là một git tag
`vMAJOR.MINOR.PATCH` trên commit đã có cùng số trong `Cargo.toml` và một mục
tương ứng trong `CHANGELOG.md`.

Harness nghiên cứu không phải công cụ phát hành. `./scripts/run_harness.sh`
và vòng nghiên cứu chỉ chạy benchmark. Chúng không tăng version và không tạo
commit `chore(release)`. Lệnh `--release`, `--update` và
`python3 harness/version_manager.py` vẫn bump, commit, cài `agent-ctl` local
và push nhánh hiện tại khi được gọi tường minh. Các lệnh đó không tạo tag và
không mở GitHub Release.

`0.1.1` đến `0.1.159` là bộ đếm patch của harness, không phải các bản đã phát
hành. Repo chưa có tag. Lần gắn tag đầu tiên không phải `v0.1.160`.

## Chọn số phiên bản

Khi version còn `0.x`:

- **PATCH** (`0.2.1`): sửa lỗi, không đổi hợp đồng CLI, HTTP, WebSocket hay schema đã công bố.
- **MINOR** (`0.3.0`): tính năng người dùng nhìn thấy, hoặc thay đổi không tương thích có chủ đích trước `1.0.0`.
- **MAJOR** `1.0.0`: hợp đồng công khai được xem là ổn định. Chưa dùng số này khi còn thay đổi bảo mật chưa đóng.

Sau `1.0.0`, PATCH / MINOR / MAJOR theo semver thông thường: sửa lỗi tương thích, tính năng tương thích, thay đổi không tương thích.

Đề xuất cho lần tag đầu tiên là **0.2.0** (`v0.2.0`). Các thay đổi đã merge thêm API replay (`Last-Event-ID`, `GET /api/v1/events`, `GET /api/v1/task-events`) và backpressure, cùng CI, giấy phép và cách sắp backlog. Đó là một minor, không phải một patch nối tiếp `0.1.159`. Chưa phải `1.0.0` vì hợp đồng công khai chưa đóng băng và việc siết mặc định bảo mật vẫn đang ở pull request #6.

Pull request chuẩn hoá quy trình này không tự tăng số trong `Cargo.toml` và không đẩy tag.

## Cắt một bản

Làm trên một nhánh, mở pull request vào `main`, và chỉ tag sau khi pull request đã được merge.

1. Đổi mục `## [Unreleased]` trong `CHANGELOG.md` thành `## [X.Y.Z] - YYYY-MM-DD` (ngày UTC). Thêm một mục `## [Unreleased]` trống phía trên. Giữ các nhóm Added, Changed, Deprecated, Removed, Fixed, Security của [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
2. Đặt `[workspace.package] version` thành `X.Y.Z` và ghi cùng số ấy cho bảy package workspace trong `Cargo.lock`: `agent-cli`, `agent-core`, `agent-domain`, `agent-engine`, `agent-memory`, `agent-runtime`, `agent-server`. Commit này đi cùng changelog. `python3 harness/version_manager.py --bump minor --no-push` sửa hai file đó khi mức bump khớp, và đồng thời commit `chore(release)`, build rồi cài `agent-ctl`. Dùng lệnh đó khi muốn pipeline local; trước khi mở pull request, kiểm tra diff và changelog vẫn mô tả đúng bản phát hành.
3. Kiểm tra ba lệnh CI:

   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```

4. Merge vào `main`.
5. Trên commit đó, tạo tag và đẩy tag. Không đẩy tag từ nhánh chưa merge.

   ```bash
   git checkout main
   git pull --ff-only origin main
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

6. Workflow `.github/workflows/release.yml` chạy khi tag khớp `v*` được đẩy lên. Job từ chối tag không phải `vMAJOR.MINOR.PATCH`, từ chối khi `Cargo.toml` khác số trong tag, và từ chối khi `CHANGELOG.md` không có mục `## [X.Y.Z]`. Khi hợp lệ, job build `--release --locked` cho `agent-ctl` và `agent-server` trên Linux x86_64, đặt `AGENTCTL_RELEASE_DATE` theo ngày commit, đóng gói `tuzygent-X.Y.Z-linux-x86_64.tar.gz` kèm file `sha256`, rồi tạo GitHub Release với đúng mục changelog đó.

Chỉ có Linux x86_64. `agent-engine` link `nix` trên Unix, SQLite dùng bản bundled (cần C compiler), và `reqwest` dùng TLS của hệ thống. Runner cài `pkg-config`, `libssl-dev` và `cmake` như `Dockerfile`. macOS, Windows và Linux aarch64 chưa được build vì cần toolchain chéo riêng. Thêm target sau khi có image chéo chạy được ba dependency đó.

## Sau khi phát hành

- Bản cài local vẫn có thể build lại từ `main` bằng `agent-ctl update`. Lệnh đó không đọc GitHub Release.
- Việc siết bảo mật ở pull request #6, khi merge, cần một mục Security trong changelog và một số version mới. Không gắn thay đổi đó vào tag đã đẩy.
