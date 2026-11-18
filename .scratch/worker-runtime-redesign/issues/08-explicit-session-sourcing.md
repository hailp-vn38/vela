# 08 — Constructor theo `SessionSourcing` tường minh

Status: resolved
Type: task
Phase: D
Blocked by: 05

## Bối cảnh

Mỗi runtime có 4–5 constructor che mất hai chế độ On-demand và Retained, vốn khác nhau về thời điểm phát event kết thúc (P5, mục 3.7 của tài liệu thiết kế). `new` panic khi config sai và đang được dùng trong production ở `app/state.rs` và `providers/runtime_catalog.rs`.

## Quyết định cần người chốt

1. Với các chỗ production đang gọi `new` (chế độ triển khai legacy, runtime "unavailable"): chuyển sang `on_demand(...)?` và trả lỗi cấu hình lên caller, hay giữ panic với `expect` có thông điệp rõ?
2. Có giữ `new`/`try_new` dưới dạng `#[deprecated]` một bản phát hành không, hay xoá ngay vì crate không phải thư viện công khai?
3. Có áp dụng cùng mẫu cho `TtsWorkerRuntime` (`new_with_binding`, `try_new_with_binding`, `try_new_with_admission_and_binding`) trong ticket này không?

## Việc cần làm (sau khi chốt)

1. Thêm `SessionSourcing` và các constructor `on_demand`, `retained` cho ASR và VAD.
2. Cập nhật mọi chỗ gọi trong `src/` và `tests/` (khoảng 21 file tạo `AsrWorkerRuntime::new`/`VadWorkerRuntime::new`; kiểm tra lại bằng grep).
3. Doc comment của từng constructor nêu rõ thời điểm phát event kết thúc.

## Acceptance

- [ ] Các câu hỏi trên có câu trả lời ghi trong `## Comments`.
- [ ] `full` PASS.

## Comments

### Quyết định maintainer (2026-11-18)

1. Các điểm production gọi constructor sẽ truyền lỗi cấu hình lên caller.
2. Xoá `new`/`try_new` ngay; không giữ lớp deprecated.
3. Áp dụng mẫu `SessionSourcing` tường minh cho cả `TtsWorkerRuntime`.

### Implementation evidence

- Commit `81e49bf1` (`refactor(workers): make session sourcing explicit`), merged into integration as `69408804`.
- Added fallible `SessionSourcing` constructors for ASR/VAD and explicit retained constructors for TTS (which remains a retained-pool runtime); migrated source and test call sites and propagated loaded-provider construction errors through `BootstrapError`.
- Grep found no remaining `AsrWorkerRuntime`, `VadWorkerRuntime`, or `TtsWorkerRuntime` legacy `new`/`try_new` constructor calls in `src/` or tests.
- Targeted PASS: characterization (12/12), `asr`, `manual_stt` (15/15), `worker_runtime` (5/5), `provider_worker_unload` (4/4), `session_profile` (27/27), `tts_worker_runtime` (15 passed/1 ignored), `provider_runtime_manager` (28/28), `provider_load_plan` (8/8), `config_provider_bindings` (9/9), `database_bootstrap` (11/11), and final ASR background tests (6/6). `check vela-server`, scoped rustfmt, `git diff --check`, and final `package vela-server` (584s): PASS.
- Workspace formatting was normalized in separate style commit `b15e99fc`; `cargo fmt --all -- --check` PASS. Final `scripts/agent-test.sh full` PASS (612s). Clippy `-D warnings` still reports existing diagnostics outside ticket 08; the changed ASR background test warning was fixed and retested.
