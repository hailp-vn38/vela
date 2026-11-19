# 03 — Tool Failure Code và tách `round.rs`

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Tài liệu thiết kế mục 5; ADR-0157 quyết định 4; invariant M10. Ticket này **chưa** đổi code của Device. Việc đổi code Device diễn ra ở ticket 11, khi Device chuyển sang seam bất đồng bộ. Ở đây chỉ dựng kiểu và chuyển các nguồn đang đúng quy tắc sang dùng kiểu đó.

## Việc cần làm

1. Tách `tools/round.rs` thành:
   - `tools/outcome.rs`: `ToolOutcome`, `ToolFailure`, `ToolSource`, `FailureClass`, `external_tool_error_class`;
   - `tools/limits.rs`: `ToolRoundLimits`, `ToolRoundFailure`.
   Giữ re-export tạm từ `tools::round` nếu cần để diff nhỏ; ticket 12 xoá.
2. `ToolFailure::code() -> &'static str` sinh `<source>_tool_<class>` theo bảng ở mục 5 của thiết kế. Thêm `ToolOutcome::failure(ToolFailure)`.
3. Chuyển External (`external_tool_error_class`), System (`SystemToolError` các biến thể có source) và Knowledge (`Denied`, `Unavailable`, `Cancelled`, `Timeout`, `ReadOnly`) sang sinh code qua `ToolFailure`. Chuỗi kết quả phải giống hệt hiện tại.
4. Thêm test bảng: mọi cặp `(ToolSource, FailureClass)` hợp lệ cho đúng một code; không hai cặp nào cho cùng một code.

## Acceptance

- [x] Không chuỗi code nào của External, System, Knowledge thay đổi (test hiện có giữ nguyên).
- [x] Test bảng mới PASS.
- [x] `targeted tools::outcome vela-server`, `targeted tool_round_executor vela-server`, `targeted system_mcp vela-server`, `targeted knowledge_mcp vela-server` PASS; sau đó `package vela-server`.

## Comments

- 2026-11-19: `tools::outcome` 9 passed; `tool_round_executor` 12 passed; `system_mcp` 3 passed; `knowledge_mcp` 11 passed; `package vela-server` PASS.
