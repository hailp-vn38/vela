# ADR 0157 — Session Tool Catalog route mọi Tool Call, Device MCP dùng chung seam bất đồng bộ

Status: Accepted, 2026-11-19.
Amends: [ADR 0148](0148-uniform-tool-result-and-bounded-async-tool-calls.md) quyết định 5 (Device MCP không dùng module call bất đồng bộ), [ADR 0053](0053-external-mcp-is-fail-soft-in-v1.md) về tên `self.<tool>` của Device và về nơi biểu diễn Tool Origin.
Keeps: [ADR 0060](0060-sequential-shared-tool-round-executor.md), [ADR 0026](0026-tool-failure-continuation.md), [ADR 0069](0069-rmcp-external-mcp-protocol-engine.md), [ADR 0059](0059-external-mcp-schema-subset.md).
Design: [mcp-redesign](../mcp-redesign.md). Spec: [mcp-redesign](../../.scratch/mcp-redesign/spec.md).

## Context

Năm nguồn tool (builtin, Device MCP, External MCP, System MCP, Wiki) được liệt kê và route bằng các lần duyệt riêng trong `catalog.rs`. Không có gì bắt buộc "chỉ route được tool đã liệt kê", nên builtin bị tắt vẫn được route và adapter phải tự kiểm tra lại. Trùng tên giữa Device và System được tránh chỉ nhờ admission không bật cả hai cùng lúc; nếu bật, Device sẽ âm thầm che System. `ToolOrigin` có biến thể `Device` không bao giờ được tạo.

ADR 0148 để Device MCP ngoài `spawn_tool_call`, vì Device không spawn task. Kết quả là có hai cơ chế cho cùng một việc (deadline, huỷ theo turn, bỏ response muộn), và Tool Failure Code của Device (`timeout`, `mcp_unavailable`) lệch với các nguồn còn lại.

## Decision

1. **Session Tool Catalog là nơi duy nhất quyết định liệt kê và route.** Nó được dựng một lần lúc admission và nhận thêm tool Device đúng một lần khi discovery xong. Mỗi tên LLM thấy map tới đúng một Tool Origin. Builtin có tên đã biết nhưng không được cấp vẫn route tới một Tool Origin "disabled" với code cố định; không adapter nào kiểm tra lại.
2. **Quy tắc trùng tên giữa các nguồn:** builtin luôn thắng. Hai nguồn không phải builtin trùng tên thì cả hai bị loại và ghi telemetry. Không có thứ tự ưu tiên giữa các nguồn.
3. **Device MCP Tool Call đi qua cùng seam bất đồng bộ** với System và External. Phần riêng của Device chỉ còn discovery và việc ghép request id với response. Deadline vẫn là `min(mcp.call_timeout, budget còn lại)`. Task Suite và việc chuẩn bị template switch vẫn là hai ngoại lệ như ADR 0148.
4. **Tool Failure Code gắn với nguồn có dạng `<source>_tool_<class>`**, sinh từ một kiểu duy nhất. Code không phụ thuộc nguồn (`unknown_tool`, `invalid_arguments`, `*_disabled`, `*_outcome_unknown`, …) giữ nguyên. Device đổi `timeout` thành `device_tool_timeout`, còn `mcp_unavailable` và `request_id_exhausted` thành `device_tool_unavailable`.
5. **Tên LLM-visible của Device là tên gốc đã sanitize, không có tiền tố.** Đây là hành vi hiện tại. Câu "Device MCP dùng `self.<tool>`" của ADR 0053 không còn đúng. Tool của External vẫn có tiền tố `external.<server>.`.

## Considered Options

- **Giữ các lần duyệt riêng, thêm test đồng bộ giữa chúng:** rẻ hơn, nhưng mỗi nguồn mới vẫn phải sửa bốn chỗ, và quy tắc trùng tên vẫn phụ thuộc thứ tự duyệt.
- **Thứ tự ưu tiên cố định giữa các nguồn (Device > System > External):** quyết định được, nhưng một Device có thể che tool quản trị bằng cách đặt tên trùng. Loại cả hai an toàn hơn và khớp ADR 0053.
- **Giữ Device ngoài seam bất đồng bộ như ADR 0148:** không cần `oneshot`, nhưng giữ lại cơ chế trùng lặp và các code lệch. Chi phí của seam chung chỉ là một channel cho mỗi call.
- **Thêm tiền tố `device.` cho tool Device:** khớp câu chữ của ADR 0053, nhưng đổi tên mọi tool Device mà LLM và prompt đang dùng. Không có lợi ích về an toàn, vì External đã có namespace riêng.

## Consequences

- LLM thấy code lỗi mới của Device. Không client nào ngoài server đọc các code này. Prompt và test có nhắc code cũ phải được sửa.
- Thêm một nguồn tool mới chỉ cần một adapter và một nhánh `ToolRoute`.
- `CONTEXT.md` đã cập nhật Tool Origin, Session Tool Catalog, Agent Tool Allowlist và Tool Failure Code theo ADR này.
- Các quyết định trên đã được triển khai qua tickets 01–11 trong `.scratch/mcp-redesign/`. Ticket 12 đang chạy final workspace acceptance trước khi đóng spec.
