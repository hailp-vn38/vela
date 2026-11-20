# MCP Redesign

Status: resolved.

Thiết kế: [docs/mcp-redesign.md](../../docs/mcp-redesign.md). Đánh giá gốc: [docs/mcp-flow-design-review.md](../../docs/mcp-flow-design-review.md). ADR: [ADR-0157](../../docs/adr/0157-session-tool-catalog-routes-every-tool-call.md) (Accepted, sửa một phần ADR-0148 và ADR-0053). Thuật ngữ: `CONTEXT.md` (Session Tool Catalog, Tool Origin, Tool-round Executor, Tool Execution Budget, External Tool Call, Tool Failure Code).

Khi file này lệch với tài liệu thiết kế, tài liệu thiết kế là nguồn đúng.

## Mục tiêu

- Session Tool Catalog là Module duy nhất quyết định liệt kê, route và xử lý trùng tên.
- Mọi Tool Call bất đồng bộ, kể cả Device MCP, đi qua `spawn_tool_call`.
- System MCP và Knowledge MCP cùng implement `ServerToolHost`, dùng chung một `McpEndpoint<H>` cho HTTP inbound.
- Actor gọi External MCP qua `SessionExternalMcp::call`. Client giao thức không phụ thuộc database. Việc nhận External MCP vào phiên nằm trong `ExternalMcpAdmission`.
- Tool Failure Code sinh từ một kiểu duy nhất.

## Không thuộc mục tiêu

- Đổi wire format MCP với Device, External hay client inbound.
- Đổi tên, schema hay thứ tự tool LLM thấy (trừ trường hợp trùng tên ở M2).
- Cache catalog External giữa các phiên, retry External, circuit breaker.
- Đổi auth, origin/host policy, body limit hay concurrency của `/mcp/system` và `/mcp/knowledge`.
- Đưa builtin của actor (exit, switch template, Memory, Reminder, Task Suite) sang `ServerToolHost`.
- Đổi nội dung thông điệp lỗi của Knowledge (`invalid_arguments: …`, `knowledge_tool_error: …`).

## Invariant phải giữ

- **M1** Mọi tên trong `definitions()` đều `resolve` được. Một tên không được liệt kê chỉ resolve được khi nó là builtin đã biết; khi đó nó tới `ToolRoute::Disabled` với code giữ nguyên như hiện nay (`memory_disabled`, `wiki_disabled`, `reminders_disabled`, `unknown_tool` cho Task Suite). Tên khác trả `unknown_tool`.
- **M2** Builtin luôn thắng khi trùng tên. Hai nguồn không phải builtin trùng tên thì cả hai bị loại, ghi `session_tool_name_collision`. Trùng tên trong một nguồn vẫn do nguồn đó xử lý.
- **M3** Thứ tự tool LLM thấy giữ nguyên: exit, Task Suite, Reminder, Memory, Wiki, switch template, Device, External, System.
- **M4** Catalog bất biến sau admission, trừ một lần thêm tool Device khi discovery xong. Discovery lỗi thì phiên không có tool Device.
- **M5** Mọi Tool Call bất đồng bộ có đúng một cơ chế deadline, huỷ theo turn và bỏ completion muộn. Ngoại lệ chỉ có Task Suite (`job_mailbox`) và chuẩn bị template switch (ADR-0148). External còn giữ deadline nội bộ `min(budget, call_timeout)` để chặn lúc chờ limiter; xem mục 4 của tài liệu thiết kế.
- **M6** Deadline của Device Tool Call là `min(mcp.call_timeout, budget còn lại)`. Response Device đến sau khi turn bị huỷ không khởi động lại LLM; thiết bị có thể vẫn đã thực hiện side effect.
- **M7** Delivery giữ nguyên: System và External `LlmThenTts` không ép continuation; Wiki, Memory, Reminder, Task Suite `LlmThenTts` có ép continuation; Device theo `tool_delivery`/`result_delivery`; direct response của Device như hiện nay.
- **M8** External Tool Call: tối đa một outbound attempt; permit của limiter có trước request; kiểm tra quyền và bắt đầu request diễn ra trong lúc giữ khoá publication, khoá được nhả trước khi chờ response (ADR-0069).
- **M9** External admission giữ ngữ nghĩa fail-soft: lỗi database hay snapshot cho catalog rỗng và Voice Session vẫn chạy. Exclusion `CatalogRejected`, `ToolNameCollision`, `ToolsListInvalid` vẫn block observation.
- **M10** Tool Failure Code theo bảng ở mục 5 của tài liệu thiết kế. Chỉ Device đổi code.
- **M11** Không log tham số hay nội dung kết quả tool (ADR-0024).

## Quyết định đã chốt

- **Q1 — Trùng tên giữa hai nguồn không phải builtin** (chốt 2026-11-19): loại cả hai, không có thứ tự ưu tiên. Lý do: thứ tự ưu tiên cho phép một Device che tool quản trị bằng cách đặt tên trùng.
- **Q2 — Builtin bị tắt** (chốt 2026-11-19): không liệt kê nhưng vẫn route tới `Disabled{code}` với code cũ. Lý do: lịch sử hội thoại có thể chứa tool call của template trước khi switch; code cụ thể giúp LLM hiểu hơn `unknown_tool`.
- **Q3 — Tên tool Device** (chốt 2026-11-19): giữ tên gốc đã sanitize, không thêm `device.`/`self.`. ADR-0157 sửa câu chữ của ADR-0053.
- **Q4 — Wiki trong Voice Session** (chốt 2026-11-19): đi qua `KnowledgeVoiceView: ServerToolHost`, giữ nguyên tên `server_wiki_search`/`server_wiki_read`, schema, budget 5 s, giới hạn 6.000 ký tự và 80 dòng. Các hằng nằm trong view, không thêm cấu hình mới.

## Tickets

| # | Ticket | Phụ thuộc | Status |
|---|---|---|---|
| 01 | [Test đặc tả Session Tool Catalog](issues/01-catalog-characterization.md) | — | resolved |
| 02 | [`SessionToolCatalog` và `ToolRoute`](issues/02-session-tool-catalog.md) | 01 | resolved |
| 03 | [Tool Failure Code và tách `round.rs`](issues/03-tool-failure-code.md) | — | resolved |
| 04 | [`SessionExternalMcp::call` và `ToolAuthority`](issues/04-external-session-call.md) | 02 | resolved |
| 05 | [`ExternalMcpAdmission`](issues/05-external-mcp-admission.md) | 04 | resolved |
| 06 | [`ServerToolHost` và System MCP](issues/06-server-tool-host-system.md) | 02, 03 | resolved |
| 07 | [Tách `KnowledgeMcpAdmin`](issues/07-knowledge-admin-split.md) | — | resolved |
| 08 | [Knowledge là `ServerToolHost`, Wiki qua `KnowledgeVoiceView`](issues/08-knowledge-host-voice-view.md) | 06, 07 | resolved |
| 09 | [`McpEndpoint<H>` cho HTTP inbound](issues/09-mcp-endpoint.md) | 06, 08 | resolved |
| 10 | [Test đặc tả Device Tool Call](issues/10-device-call-characterization.md) | 03 | resolved |
| 11 | [`DeviceMcpLink`: Device qua `spawn_tool_call`](issues/11-device-mcp-link.md) | 02, 10 | resolved |
| 12 | [Đóng: tài liệu, ADR, dọn dẹp](issues/12-close-out.md) | 05, 09, 11 | resolved |

Thứ tự: 01, 03 và 07 bắt đầu song song được (file khác nhau). Sau 01 là 02. Sau 02 có ba nhánh:

- 04 → 05;
- 06 (cần 03) → 08 (cần 07) → 09;
- 10 (cần 03) → 11.

Ticket 04 và 06 cùng sửa `catalog/route.rs` ở nhánh `ToolRoute`. Nếu chạy song song, ticket nào vào sau thì rebase. Ticket 12 làm cuối.

## Gate chung cho mọi ticket code

- Test chạy qua `scripts/agent-test.sh`. Chạy test hẹp trước (filter ghi trong từng ticket, crate `vela-server`), sau đó `package vela-server`, cuối cùng `full` trước khi resolve.
- Không in toàn bộ log. Khi fail, đọc log đã lưu có chọn lọc.
- Ticket chạm Device MCP (10, 11) còn phải qua Reference Client MCP Gate: `targeted device_mcp vela-server` và `targeted protocol_e2e vela-server`.
- Không đổi test đang có để cho qua, trừ khi ticket ghi rõ hành vi đổi theo mục 9 của tài liệu thiết kế.
