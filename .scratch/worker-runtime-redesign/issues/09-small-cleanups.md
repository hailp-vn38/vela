# 09 — Dọn các điểm nhỏ trong `workers`

Status: resolved
Type: task
Phase: B
Blocked by: —

## Việc cần làm

1. `NativeThreads::can_spawn(&mut self, _capacity: usize)`: bỏ tham số không dùng, cập nhật nơi gọi trong ASR/VAD. Nếu ticket 04 đã xong thì chỉ còn một nơi gọi.
2. `ProviderRuntimeAdmission`: viết doc comment cho `ProviderWorkloadClass` nêu rõ `Diagnostic` và `Background` dùng chung bộ đếm `diagnostic` và chung phần capacity không dành cho Voice; chỉ khác ở trường hợp `total == 1`, nơi Diagnostic được dùng chung slot với Voice còn Background thì không. Thêm test khoá trường hợp `total == 1`, nếu `admission/tests.rs` chưa có.
3. `view_usage` dùng `min` còn `active_work` dùng `sum` qua các quota đã ghép: thêm doc comment giải thích vì sao (view so với tổng vật lý).

## Acceptance

- [ ] Không đổi hành vi; chỉ đổi chữ ký nội bộ, doc comment và thêm test.
- [ ] `targeted admission vela-server`, `check vela-server` PASS.

## Comments

### Evidence (2026-11-18)

Commit `8121a3b2` (merged by `2fc74b89`) removes the unused `NativeThreads::can_spawn` parameter, documents workload admission accounting, and adds the `total == 1` Background denial assertion. Follow-up format commit `5dcd2eaf` formats the changed ASR/VAD call sites.

Gates: `targeted admission vela-server` PASS (27s); `check vela-server` PASS (33s). Workspace formatting was normalized in separate commit `b15e99fc`; `cargo fmt --all -- --check` PASS. Final `scripts/agent-test.sh full` PASS (612s).
