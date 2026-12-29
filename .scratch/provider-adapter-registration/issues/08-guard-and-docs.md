# 08: Test khoá chặn tên adapter TTS và cập nhật tài liệu

**What to build:** Một test quét source khẳng định tên adapter TTS chỉ xuất hiện ở các vị trí được phép, để lần thêm adapter sau không tái tạo nhánh theo tên. Cập nhật tài liệu và chạy toàn bộ test.

**Blocked by:** 03, 04, 05, 06, 07.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Test trong `tests/provider_registry.rs`: lấy tên adapter TTS từ `REGISTRATIONS`, quét `crates/vela-server/src/**/*.rs` tìm chuỗi `"<adapter>"`; chỉ cho phép module sở hữu đúng adapter, `providers/registry.rs`, `config/providers.rs`, file `tests*.rs`/thư mục `tests/` và khối `#[cfg(test)]`. Lỗi liệt kê `file:dòng`.
- [x] Sửa mọi vị trí còn lại test tìm ra.
- [x] Thử thêm tạm `if adapter == "edge_tts"` ở `providers/database_loader.rs`, xác nhận test thất bại tại `providers/database_loader.rs:561`, rồi hoàn tác.
- [x] Đánh dấu mục 4 đã triển khai trong `docs/adr/0183-provider-adapters-models-and-benchmark.md` kèm giới hạn Speaker và ủy quyền credential qua LLM Gateway.
- [x] Cập nhật workflow thêm adapter thành ba bước; ADR 0147 cũng ghi cùng workflow.
- [x] `scripts/agent-test.sh full` qua.

## Comments

2026-11-15: Implemented in commit `46ec0352` on `feat/provider-adapter-registration-08`. Moved `qualification_tts` under its adapter directory and moved ZeroTTS implementation under `providers/tts/zerotts/`. Adapter-specific credential handling now uses typed TTS config methods, and the runtime bench checks credential support through registration.

Validation: targeted source guard PASS; exact-owner allowlist test PASS; qualification-provider feature guard PASS; `cargo fmt --all -- --check` PASS; staged `git diff --cached --check` PASS. The negative-control injection failed at the expected source line and was removed. `scripts/agent-test.sh full` PASS in 908 seconds. The owner allowlist was tightened after that full run; both targeted guard tests passed on the final code.

2026-11-15 review follow-up: commit `d966cee7` makes the test-only scanner ignore Rust comments and literals when measuring `#[cfg(test)]` blocks, dispatches VAD logical timing through the registered factory, and shares typed ChillAudio credential access. Focused gates on the final code: `targeted provider_registry` PASS (18 passed, 1 ignored), shared Silero runtime view PASS (1), ChillAudio credential materialization PASS (1), and rustfmt PASS. `targeted provider` retried twice and failed at link time with ENOSPC (`memory_admin`, then `config_audio`); wrapper prune freed space, but a retry still hit ENOSPC. The earlier full workspace gate passed before these review-only fixes.
