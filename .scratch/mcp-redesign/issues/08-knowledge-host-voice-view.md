# 08 — Knowledge là `ServerToolHost`, Wiki qua `KnowledgeVoiceView`

Status: resolved
Type: task
Blocked by: 06, 07

## Bối cảnh

Tài liệu thiết kế mục 6; spec Q4; invariant M3, M7. Hiện Wiki trong Voice Session là `BuiltinTool::Wiki`, với các hằng `WIKI_CALL_BUDGET = 5s`, `WIKI_RESULT_MAX_CHARS = 6_000`, `WIKI_READ_MAX_LINES = 80` trong `session/actor/tools/wiki.rs`. Wiki tự gọi `KnowledgeMcp::call_tool` và không đi qua seam chung của Host.

## Việc cần làm

1. `KnowledgeMcp` implement `ServerToolHost`. `HostContext` mang `KnowledgeMcpAccess`. Lỗi trả `ToolFailure`, chuỗi code giữ nguyên (kể cả thông điệp kèm theo của `invalid_arguments: …` và `knowledge_tool_error: …`).
2. Tạo `tools/knowledge_mcp/voice_view.rs` với `KnowledgeVoiceView: ServerToolHost`. View này:
   - liệt kê đúng `server_wiki_search` và `server_wiki_read` với schema hiện tại (`wiki_tool_definitions`);
   - dịch sang tool của Knowledge và áp `parse_wiki_*_args`, giới hạn dòng và ký tự như `wiki.rs` hiện nay;
   - giữ các event log `voice_wiki_tool_*` (không ghi query hay nội dung).
3. Catalog: Wiki thành `ToolRoute::Host` với `requires_llm_continuation = true`, `budget_cap = Some(5s)`, và vẫn ở vị trí thứ 5 trong M3. Tên Wiki vẫn được coi là builtin khi xét trùng tên (M2).
4. Xoá `BuiltinTool::Wiki` và `session/actor/tools/wiki.rs`. Chuyển `wiki_tests.rs` sang test của `KnowledgeVoiceView` và test catalog.

## Acceptance

- [x] Kết quả `server_wiki_search` và `server_wiki_read` giống hệt trước, so bằng test snapshot trên cùng một vault fixture.
- [x] K4 và K10 của ticket 01 PASS.
- [x] `targeted knowledge_mcp vela-server`, `targeted session::actor::tools vela-server`, `targeted builtin_tools vela-server` PASS; sau đó `package vela-server`.

## Comments
- 2026-11-19: K4/K10 and same-vault pre-view result regression pass. Targeted `knowledge_mcp` 20/20, `session::actor::tools` 79 passed / 1 ignored, `builtin_tools` 4/4; `package vela-server` PASS (1274s, serial test threads).
- `ToolFailure::code()` remains canonical and static. `message()` retains the existing Knowledge detail for HTTP transport; `KnowledgeVoiceView` removes detail before returning actor outcomes so filesystem paths are not exposed in Voice ToolResult.
