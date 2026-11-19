# 04 — Các luồng Muse dùng Gateway Call

Status: resolved
Type: task
Blocked by: 02

## Bối cảnh

Mục 3 (commit theo loại caller) và mục 10.2, 10.3 của tài liệu thiết kế. Hai vòng lặp trong `provider/muse_ops.rs` failover mà không kiểm tra account mới khác account cũ. `provider/muse_task.rs` map mọi lỗi lease sang `Rejected`.

## Việc cần làm

1. `spawn_muse_chat_stream`: gọi `hub.run` bên trong task đã spawn; `committed = emitted_delta`. Phân loại `WorkflowFailure` sang `FailureKind` bằng một hàm duy nhất, thay cho `is_retryable_muse_failure` và `report_muse_failure_to_hub`. Hai hàm này bị xoá.
2. `execute_muse_with_auth_refresh_and_failover`: thay bằng `hub.run`; `committed = started_running`. Xoá hàm cũ.
3. `run_muse_media`: dùng `hub.run` cho binding chưa ghim; nhánh đã ghim account dùng `pin`.
4. `muse_task.rs::run_turn`: lỗi lease map `NeedsReauth` → `AgentTaskError::NeedsReauth`, `CoolingDown` → `RetryLater`, còn lại → `Rejected`.
5. `muse/pool/job_sessions.rs` và các điểm `reconcile_submitting`/`resume` giữ dùng `pin` (hiện là `acquire_account_for_polling` và `acquire_lease(Account)`), không đổi hành vi.

## Acceptance

- [x] Test mới: pool Muse có a, b; a trả lỗi retryable và `acquire` lại trả a → không thử a lần hai.
- [x] Test mới: `run_turn` khi account cần xác thực lại trả `AgentTaskError::NeedsReauth`.
- [x] Toàn bộ `providers/llm/gateway/muse/tests/` PASS, đặc biệt `chat.rs`, `media.rs`, `durability.rs`, `closer.rs`.
- [x] `provider/muse_ops.rs` không còn vòng `for attempt`.

## Comments

- 2026-11-19: `scripts/agent-test.sh targeted providers::llm::gateway::muse::tests vela-server` lần đầu NOT_PASS: suite chạy 94/95 test; test Muse 503 fake transport mới bị chờ quá 60 giây. Đã dừng wrapper sau khi xác định test bị treo và thay bằng test Gateway Call xác định, không cần chờ VM/transport.
- Test round-robin Muse, task reauth, cooldown 30 giây và giữ lỗi `Transient`: PASS, từng test 1/1. Suite `providers::llm::gateway::muse::tests`: PASS, 94 passed, 1 ignored.
- `targeted providers::llm::gateway vela-server`: PASS, 117 passed, 2 ignored. `check vela-server`, fmt check, clippy `-D warnings`, staged diff check: PASS.
- Lúc kết thúc ticket riêng, `package vela-server` và `full` còn NOT_RUN; hai gate đã PASS trong final integration run bên dưới.
- Review follow-up: durable Muse resume and `run_turn` now route attempts through the shared `GatewayLeases` policy; account-pinned work enters via `pin`/`run_pinned`, with committed failures preventing refresh/failover. `reconcile_submitting` now uses `pin`. No provider-side `report_outcome`, `acquire_lease`, or `acquire_account_for_polling` calls remain. `run_pinned` uses the same private run loop as `run` and keeps the public five-method `GatewayLeases` surface unchanged.
- Review follow-up tests via `scripts/agent-test.sh`: pinned cooldown/committed-401 policy 1/1; Muse durability/resume 21/21; Muse `agent_task::connection` 7/7; Gateway provider module 16/16; full Muse suite 94 passed, 1 ignored; `services::llm_gateway::tests::gateway_call` 13/13. `check vela-server` PASS (49s); fmt check PASS after formatting; clippy all-targets `-D warnings` PASS (80s).
- Review iteration evidence: first pinned-selector run failed at compile (boxed late-bound coercion, captured batch move in `FnMut`, unused import); fixed and selector rerun passed. Initial fmt check found formatting only; wrapper formatter and final check passed. No package/full run in this follow-up.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
