# 05 — Chi tiết lỗi theo từng Gateway Call

Status: resolved
Type: task
Blocked by: 03, 04

## Bối cảnh

Mục 1 của tài liệu thiết kế; G7. `LlmGatewayProvider::last_error_detail` là slot dùng chung trên provider được chia sẻ qua `Arc`. `services/task_flow/agent_settings/gateway_executor.rs` đọc nó qua `take_last_error_detail` và `clear_last_error_detail`.

## Việc cần làm

1. Thêm method `pub(crate)` trên provider trả `Result<_, GatewayCallError>` cho chat và vision, để `gateway_executor` lấy `detail` từ chính lỗi của lần gọi.
2. `gateway_executor.rs` chuyển sang các method đó; bỏ `take_last_error_detail`/`clear_last_error_detail`.
3. Đường `LlmProvider` map `GatewayCallError` sang `LlmError` và ghi `detail` vào log có `account_key`.
4. Xoá `ErrorDetailSlot`, `record_wire_detail`, `new_error_detail_slot` và field `last_error_detail`. Wire nhận chi tiết lỗi bằng cách trả về trong `AttemptFailure.detail` (Gemini và Codex hiện ghi vào slot).
5. Thu hẹp `acquire_lease`, `try_refresh_on_unauthorized`, `report_outcome` về private trong `services::llm_gateway`, trừ các điểm dùng `pin`.

## Acceptance

- [x] Test mới: hai lần gọi song song trên cùng provider, một lỗi với detail "A", một lỗi với detail "B"; mỗi caller nhận đúng detail của mình.
- [x] Test của `gateway_executor` hiện có PASS (sửa cách lấy detail nếu cần, ghi lý do).
- [x] Không còn slot chi tiết lỗi mutable dùng chung trên provider; `CustomModelExecutor::take_last_error_detail` chỉ còn làm bridge tương thích upstream theo task.

## Comments

- Implemented per-call `GatewayCallError` results for chat and vision. Codex/Gemini opening failures now flow through `AttemptFailure.detail`; chat streams also carry their own detail sink and account key for mid-stream failures.
- Removed provider `last_error_detail`, clear/take helpers, and the executor's shared detail slot. `CustomModelExecutor::take_last_error_detail` remains as a compatibility bridge because `orchestrator-agent 0.7.1` calls it immediately after `complete()` fails in the same task (`orchestrator-agent/src/gateway/client.rs`, around lines 251–264). The bridge stores pending details by `tokio::task::Id`; the added isolation test confirms concurrent tasks retrieve only their own detail. This is the sole remaining `last_error_detail` symbol; no `clear_last_error_detail`, provider slot, `ErrorDetailSlot`, `new_error_detail_slot`, or `record_wire_detail` references remain.
- Validation via `scripts/agent-test.sh`: `targeted concurrent_gateway_calls_keep_their_own_error_details vela-server` PASS (1); `targeted pending_call_details_are_scoped_to_the_calling_task vela-server` PASS (1); `targeted providers::llm::gateway vela-server` PASS (118 passed, 2 ignored); `targeted gateway_executor vela-server` PASS (3); `check vela-server` PASS; `run -- cargo fmt --all` PASS; `run -- cargo clippy -p vela-server --all-targets -- -D warnings` PASS. `git diff --check` PASS. Package/full ban đầu được để dành cho final integration validation; cả hai đã PASS trong gate cuối bên dưới.

- Acceptance #3 được diễn đạt theo trạng thái thật: upstream `CustomModelExecutor` cần method bridge theo task, còn provider-shared mutable detail slot đã bị loại bỏ.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.

- Review follow-up: the upstream bridge now clears leftovers at the start of each `complete()`, keys entries by `Option<TaskId>` so a call outside a tokio task is not dropped, and caps the map. Muse streams record a per-call failure summary in their own sink. `take_last_error_detail` stays because `orchestrator-agent` calls it; removing the symbol needs an upstream release (AGENTS.md patch flow) and is out of scope here.
- Review follow-up: `acquire_lease`, `report_outcome`, `try_refresh_on_unauthorized` and the refresh persistence helpers are `pub(in crate::services::llm_gateway)`. Hub keeps `#[cfg(test)]` wrappers for fixtures outside the module.
