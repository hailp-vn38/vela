# wiki-mcp

Bộ công cụ MCP (`ToolHost`) chạy trên vault Wiki cục bộ, kèm binary `wiki-mcp` cho client agent. Tách ra từ `knowledge_mcp` của `vela-server` để server và binary stdio dùng chung. Thiết kế: [docs/archive/wiki-desktop/mcp.md](../../docs/archive/wiki-desktop/mcp.md) (lưu trữ). Tổng quan MCP: [docs/guides/mcp.md](../../docs/guides/mcp.md).

## Interface (`ToolHost`)

```rust
let host = ToolHost::new(Arc::new(vault), Policy { .. });
host.list_tools(Access::ReadOnly);                  // Access: ReadOnly | ReadWrite
host.call(CallCtx { access, cancel, deadline }, "wiki_query", args).await;
```

`ToolHost` tự xử lý quyền, timeout, hủy, giới hạn đồng thời và cắt kết quả dài. Quản lý token/settings **không** thuộc crate này.

## Tool

`wiki_tree`, `wiki_get`, `wiki_multi_get`, `wiki_query`, `wiki_graph_neighbors`, `wiki_metadata`, `wiki_status`, `wiki_docid`, `wiki_rel_path`, `wiki_scoped_path` (đọc) và `wiki_write_file`, `wiki_patch_file`, `wiki_delete_file`, `wiki_ingest_source`, `wiki_file_synthesis` (ghi, chỉ khi `Access::ReadWrite`). Tên giữ nguyên với `knowledge_mcp` cũ để prompt và kit agent dùng lại được ([client-agent-wiki-kit](../../docs/knowledge/client-agent-wiki-kit/)).

## Binary `wiki-mcp` (stdio)

```bash
wiki-mcp --vault <thư-mục-vault> [--allow-write]
```

- Dùng `wiki_core::Vault` trực tiếp; `WIKI_VAULT_PATH` có thể thay `--vault`.
- Nếu process khác đang giữ lock của vault, binary mở vault ở chế độ chỉ đọc.
- Mặc định chỉ đọc; `--allow-write` bật tool ghi.

Trong `vela-server`, `ToolHost` phục vụ endpoint `/mcp/knowledge` (Streamable HTTP, token riêng).

## Test

```bash
scripts/agent-test.sh targeted tools wiki-mcp
```

`tests/stdio.rs` chạy tiến trình con qua stdio. Phụ thuộc `wiki-core`, `llm-wiki-rs`, `rmcp`.
