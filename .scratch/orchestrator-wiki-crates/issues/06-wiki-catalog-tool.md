# 06: `wiki`: catalog tool hợp nhất

Status: ready-for-agent

**What to build:** Một catalog 19 tool wiki, mỗi tool một định nghĩa và một implementation, dùng chung cho agent, Admin knowledge Ask và MCP. Thay `llm-wiki-rs/src/tools` và `crates/wiki-mcp` (dispatch).

Xem spec: [D4](../spec.md#d4-catalog-tool-nhận-ngân-sách-đọc), [Interface đích](../spec.md#interface-đích). TK §3.2 (ràng buộc 2: tên tool), §5.1 (`tools`), §5.3.

**Blocked by:** 04

## Nguồn

| Phần | Lấy từ |
|---|---|
| Bản agent (16 tool) | `llm-wiki-rs/src/tools/{definitions,executor}.rs`, `is_read_only_wiki_tool`, `AdaptiveReadBudget` (`fs/file_ops.rs`), `LlmToolOutcome` |
| Bản MCP (15 tool) | `crates/wiki-mcp/src/{dispatch,schema,paths,tree,result,types}.rs` |
| Test | `crates/wiki-mcp/src/tests/*.rs`, test tool trong `llm-wiki-rs/tests/integration_tests.rs` |

## Chi tiết

- Danh sách (TK §5.3):
  - Đọc: `wiki_tree`, `wiki_get`, `wiki_multi_get`, `wiki_query`, `wiki_graph_neighbors`, `wiki_metadata`, `wiki_status`, `wiki_docid`, `wiki_rel_path`, `wiki_scoped_path`, `wiki_log`, `wiki_schema`, `wiki_markdown_body`, `wiki_lint`.
  - Ghi (chỉ khi `Access::ReadWrite`): `wiki_write_file`, `wiki_patch_file`, `wiki_delete_file`, `wiki_ingest_source`, `wiki_file_synthesis`.
- Cấu trúc gợi ý: `crates/wiki/src/tools/{mod.rs, catalog.rs, policy.rs, budget.rs, result.rs, paths.rs, read/*.rs, write/*.rs, tests/}`. Một file cho một nhóm tool nhỏ, không một file cho cả catalog.
- API:
  ```rust
  let tools = wiki.tools();                       // WikiTools, rẻ, clone được
  tools.definitions(&Policy) -> Vec<ToolSpec>     // name, description, JSON Schema
  tools.call(&CallCtx, name, args: Value).await -> Result<ToolResult, ToolError>
  pub fn is_read_only(name: &str) -> bool
  ```
  - `CallCtx { access: Access, cancel: CancellationToken, budget: ReadBudget }`. Không có `deadline`.
  - `Policy { allow_write: bool, max_result_chars: usize, hidden: BTreeSet<&'static str> }`. `Policy::mcp_default()` ẩn `wiki_lint`, `wiki_log`, `wiki_schema`, `wiki_markdown_body` (TK §5.3). `Policy::agent_default()` không ẩn tool nào.
  - **Timeout và giới hạn đồng thời không nằm trong `wiki`** (TK §5.1). `Policy.max_concurrency` và `call_timeout` của wiki-mcp chuyển cho caller: binary `wiki-mcp` (ticket 07) và `tools/knowledge_mcp` của server (ticket 08).
  - `call` là async vì có cancel; phần đụng SQLite chạy qua `tokio::task::spawn_blocking`. Hủy trước khi xong trả `ToolError::Cancelled`.
  - `ReadBudget::for_context_limit(tokens)` giữ công thức của `AdaptiveReadBudget`. Kết quả dài bị cắt theo `min(budget, policy.max_result_chars)`, đánh dấu đã cắt như bản MCP (`result.rs`).
  - `ToolError` giữ các biến thể và chuỗi hiển thị của wiki-mcp (`knowledge_tool_denied`, …), vì client MCP có thể dựa vào chuỗi đó.
- `tools` không phụ thuộc `orchestrator`, `rmcp`. Dependency thêm ở ticket này: feature `rt` của `tokio` (cho `spawn_blocking`) và `tokio-util` (chỉ dùng `CancellationToken`; nếu muốn tránh, dùng kiểu cancel riêng và ghi vào Comments).
- Hợp nhất 12 tool trùng tên: với mỗi tool, so schema và hành vi hai bản.
  - Giống nhau → giữ một bản.
  - Khác nhau → **chọn bản MCP** (TK §5.3). Viết một test tên `<tool>_matches_mcp_contract` ghi lại schema/hành vi đã chọn.
  - Mỗi lần bỏ bản agent: tìm tên tool trong `crates/vela-server/builtin-skills/`, prompt của lib (`orchestrator_task_rs/src/prompts.rs`, `llm-wiki-rs/src/prompts/subagents.rs`) và `docs/knowledge/client-agent-wiki-kit/`. Ghi vào Comments danh sách chỗ cần sửa theo schema mới. Ticket 25 sửa prompt theo danh sách này (spec D14).
- Ghi bảng so sánh 12 tool (tool, khác ở đâu, chọn bản nào) vào Comments.
- Bề mặt public: thêm `crates/wiki/tests/public_api.rs` dùng `Wiki`, `WikiConfig`, `files()`, `search()`, `graph()`, `maintain()`, `tools()`, `sync()`, `subscribe()`, `slugify`, `fold_vietnamese`, `parse_frontmatter`, `TemplateId`, `EmbeddingProvider`, `VaultRemote`, `ReadBudget`, `Policy`, `Access`, `CallCtx`. Test chỉ cần biên dịch và gọi mỗi handle một lần.

## Acceptance

- [ ] `definitions(&Policy::agent_default())` trả đúng 19 tên ở trên; `Policy::mcp_default()` trả 15 tên, đúng bằng danh sách `list_tools` của `wiki_mcp::ToolHost` hiện tại.
- [ ] `Access::ReadOnly` gọi tool ghi → `ToolError::Denied`; vault reader gọi tool ghi → `ToolError::ReadOnly`.
- [ ] Mọi test trong `crates/wiki-mcp/src/tests/` (access, calls, lifecycle, writes, locking) có bản tương ứng ở `crates/wiki/src/tools/tests/` và xanh. Riêng phần timeout/concurrency chuyển sang ticket 07, ghi vào Comments.
- [ ] `cancelled_call_returns_cancelled`.
- [ ] `long_result_is_truncated_by_budget`.
- [ ] Mỗi tool trùng tên có `<tool>_matches_mcp_contract` hoặc ghi chú "hai bản giống nhau" trong bảng ở Comments.
- [ ] `scripts/agent-test.sh package wiki` xanh; `cargo tree -p wiki -e normal` không có `rmcp`, `orchestrator`, `sqlx`.

## Comments
