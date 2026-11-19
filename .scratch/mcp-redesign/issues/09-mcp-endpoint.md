# 09 — `McpEndpoint<H>` cho HTTP inbound

Status: ready-for-agent
Type: task
Blocked by: 06, 08

## Bối cảnh

Tài liệu thiết kế mục 6. `app/mcp_server/mod.rs` và `app/mcp_server/knowledge.rs` mỗi file tự viết một `impl ServerHandler`, với cùng việc ánh xạ `list_tools`/`call_tool` sang lõi.

## Việc cần làm

1. Tạo `app/mcp_server/endpoint.rs` với `McpEndpoint<H: ServerToolHost>` và **một** `impl ServerHandler`:
   - `get_info`: chỉ bật tools;
   - `list_tools`: từ chối cursor (`invalid_cursor`), đọc `HostContext` từ extension của request;
   - `call_tool`: gán `cancellation = ctx.ct`, gọi host, ánh xạ `Ok` thành `CallToolResult::structured`, `Err` thành `CallToolResult::error(code)`.
2. `/mcp/system` và `/mcp/knowledge` dùng `McpEndpoint<SystemMcp>` và `McpEndpoint<KnowledgeMcp>`.
3. Giữ nguyên trong từng file: middleware auth, `StreamableHttpServerConfig` (origin, host, body), semaphore, timeout, kiểm tra admission gate.
4. Nếu Knowledge hiện có hành vi riêng trong `ServerHandler` (ví dụ lọc tool theo quyền ghi, chuẩn hoá tham số), chuyển hành vi đó vào `KnowledgeMcp::list_tools`/`call_tool`, không thêm nhánh vào `McpEndpoint`.

## Acceptance

- [ ] Chỉ còn một `impl ServerHandler` trong `app/mcp_server/`.
- [ ] `app/mcp_server/tests.rs` và `app/mcp_server/auth/tests.rs` PASS không sửa assertion.
- [ ] `targeted mcp_server vela-server` PASS; sau đó `package vela-server`.

## Comments
