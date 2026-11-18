# 03 — Config `limits.voice_admission_wait_ms`

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Mục 4.4 của tài liệu thiết kế; quyết định 1 của ADR-0155; invariant W6. Mặc định đã chốt là 1000 ms.

## Việc cần làm

1. Thêm `limits.voice_admission_wait_ms: u64`, mặc định `1000`, vào config `limits` (cạnh `llm_concurrency`, `tts_concurrency`).
2. `CapacityPlan` (`src/providers/capacity.rs`) đọc giá trị này và cung cấp `voice_admission_wait() -> Option<Duration>`: `None` khi `0`, `Some(..)` khi khác 0. Đây là nơi duy nhất caller lấy hạn chờ.
3. Validation trong `CapacityPlan::validate`: giới hạn trên hợp lý (đề xuất 10 000 ms) để tránh cấu hình làm thiết bị như treo; vượt thì thêm biến thể mới của `CapacityError`.
4. Ghi chú trong `config.example.toml` dưới `[limits]`: ý nghĩa, mặc định, `0` là fail-fast như ADR-0009.

## Acceptance

- [x] Unit test của `CapacityPlan`: mặc định là `Some(1000ms)`; `0` cho `None`; vượt giới hạn trên thì `validate` lỗi.
- [x] `targeted providers::capacity vela-server`, `targeted config_audio vela-server`, `package vela-server` PASS.
- [x] Config cũ không có trường này vẫn parse được.

## Comments

- Red: `targeted providers::capacity vela-server` failed because `voice_admission_wait()` and `CapacityError::VoiceAdmissionWait` were not implemented yet.
- Green: `targeted providers::capacity vela-server` PASS (14 passed); `targeted config_audio vela-server` PASS (18 passed). The default test parses the legacy `[limits]` table without `voice_admission_wait_ms`.
- At ticket 03 commit time, `package vela-server` was NOT_RUN pending the serialized integration slot; final result is recorded below.
- `git diff --check`: PASS.

2026-11-18 — integration gates:

- `targeted providers::capacity vela-server`: PASS (14 passed); `targeted config_audio vela-server`: PASS (18 passed).
- Final `package vela-server`: PASS (589s); workspace `full`: PASS (628s).
- `check vela-server`, `cargo fmt --all -- --check`, and clippy via `scripts/agent-test.sh`: PASS.
