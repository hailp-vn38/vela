# 05 — Chi tiết lỗi theo từng Gateway Call

Status: ready-for-agent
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

- [ ] Test mới: hai lần gọi song song trên cùng provider, một lỗi với detail "A", một lỗi với detail "B"; mỗi caller nhận đúng detail của mình.
- [ ] Test của `gateway_executor` hiện có PASS (sửa cách lấy detail nếu cần, ghi lý do).
- [ ] `rg last_error_detail crates/vela-server/src` không còn kết quả.

## Comments
