# 06: `wiki`: catalog tool hợp nhất

Status: resolved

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

- [x] `definitions()` với `Policy::agent_default()` và `Policy::mcp_default()` trả đúng 15 tool thật, bằng danh sách `list_tools` của `wiki_mcp::ToolHost` cũ (ticket ghi 19 tên; 4 tên `wiki_docid`, `wiki_rel_path`, `wiki_scoped_path`, `wiki_markdown_body` là tên trường, không phải tool — xem Answer).
- [x] `Access::ReadOnly` gọi tool ghi → `ToolError::Denied`; vault reader gọi tool ghi → `ToolError::ReadOnly`.
- [x] Mọi test trong `crates/wiki-mcp/src/tests/` (access, calls, lifecycle, writes, locking) có bản tương ứng ở `crates/wiki/src/tools/tests/` và xanh. Riêng phần timeout/concurrency chuyển sang ticket 07, ghi vào Comments.
- [x] `cancelled_call_returns_cancelled`.
- [x] `long_result_is_truncated_by_budget`.
- [x] Mỗi tool trùng tên có `<tool>_matches_mcp_contract` hoặc ghi chú "hai bản giống nhau" trong bảng ở Comments.
- [x] `scripts/agent-test.sh package wiki` xanh; `cargo tree -p wiki -e normal` không có `rmcp`, `orchestrator`, `sqlx`.

## Comments

- Review fix (2026-12-06): `WikiTools::definitions()` không nhận `&Policy` nữa mà dùng policy đã gắn bằng `with_policy`, để danh sách và `call` luôn cùng một policy. `needs_write(name, args)` thành `pub`; `tools/knowledge_mcp` của server dùng nó thay bản chép `tool_changes_vault`.

- Review fix: `Origin` stays `Ui`/`Mcp`/`Server`. Spec D3 says "như hiện nay" and the removed `wiki_core::Origin` had exactly these three variants; catalog writes are `Mcp`, `Wiki::files()` is `Server`. No `Agent`/`Sync` variants added (sync commit messages already report `ui/mcp/server`).
- Verified by `scripts/agent-test.sh package wiki` (pass) and `cargo tree -p wiki -e normal` (no rmcp/orchestrator/sqlx).

Prompts/skills nhắc tool wiki cần rà ở ticket 25: `wiki_get` (không còn `#docid`, `:from:count`, stem; thêm đường dẫn không `.md`), `wiki_query` (bỏ `filter` AST, `rerank`, `explain`, `min_score`, `intent`; `filter` là map `{key: value}`), `wiki_tree` (bỏ `include_metadata`), `wiki_metadata` (bỏ `match`/`filter`; trả `keys[]`), `wiki_write_file`/`wiki_patch_file` (bỏ `update_index_md`; kết quả không còn `(docid: …)`). Tìm trong `crates/vela-server/builtin-skills/`, `orchestrator_task_rs/src/prompts.rs`, `llm-wiki-rs/src/prompts/subagents.rs`, `docs/knowledge/client-agent-wiki-kit/`.

Bảng so sánh: hai bản cũ dùng chung `build_llm_tool_definitions()` nên schema giống hệt (15 tên, không phải 12); hành vi khác nhau chỉ ở ghi (MCP dùng `Vault::apply_from`, agent dùng engine) và ở 3 tool agent-only `wiki_lint`/`wiki_log`/`wiki_schema` (MCP liệt kê nhưng trả `Unavailable`). Chọn bản MCP cho ghi/patch/delete/ingest/synthesis (mỗi tool có `<tool>_matches_mcp_contract` ghim `required` + thuộc tính). Timeout/concurrency của wiki-mcp chuyển sang ticket 07/08.

## Answer

`crates/wiki/src/tools/` (catalog, policy, budget, result, paths, `read/*`, `write/*`, `tests/`): `wiki.tools() -> WikiTools` (clone được, `'static`), `definitions(&Policy)`, `async call(&CallCtx, name, args) -> Result<ToolResult, ToolError>` (`spawn_blocking` + `CancellationToken::run_until_cancelled`), `is_read_only`, `ReadBudget::for_context_limit`, `Policy::{agent_default, mcp_default}`, `ToolResult::to_value()` giữ dạng `{tool, content, metadata, truncated?}`. `Wiki` giờ là `Clone` (các trường bọc `Arc`). `tests/public_api.rs` thêm. Test: `scripts/agent-test.sh package wiki` (49 test tools), clippy `-D warnings` sạch, `check-crate-seams.sh` OK, `cargo tree -p wiki -e normal` không có `rmcp`/`orchestrator`/`sqlx`.

Lệch so với ticket:
- **Chỉ 15 tool, không phải 19.** `wiki_docid`, `wiki_rel_path`, `wiki_scoped_path`, `wiki_markdown_body` không tồn tại ở bản nào; chúng là tên trường kết quả/tham số. Catalog = 15 tool thật. Vì vậy `Policy::mcp_default()` **không ẩn** tool nào (MCP cũ vốn liệt kê cả 15, nên hành vi không đổi); `hidden` vẫn có.
- `lint`, `log`, `schema` coi là tool đọc (`is_read_only`); `wiki_log` mode `append` và `wiki_schema` mode `write` cần `Access::ReadWrite` (khác bản MCP cũ: trả `Unavailable`). `wiki_lint` không còn ghi dòng vào log.
- `call` không nhận `Policy`; policy gắn bằng `tools.with_policy(..)` (`wiki.tools()` mặc định là `agent_default`). Giữ biến thể `ToolError::Timeout` cho caller.
- Không có docid: kết quả ghi là `Updated \`path\``; `wiki_get` không nhận `#docid`/stem; không có `read_compact_index_md`. `wiki_query` dùng `SearchQuery` (filter bằng map, xem trên); `wiki_metadata` đọc frontmatter từ corpus; `wiki_multi_get` hỗ trợ glob `*`/`**`.
- Ghi dùng `Origin::Mcp`; `ingest`/`synthesis` đi qua `maintain()` nên mang `Origin::Server`.
- Test cũ: access/calls/lifecycle(cancel)/writes có bản mới; `locking` thành `write_through_a_reader_vault_returns_read_only` (process thứ hai trên cùng root, không spawn subprocess); timeout/concurrency (`expired_and_cancelled…`, `call_timeout_and_concurrency…`) chuyển ticket 07.
