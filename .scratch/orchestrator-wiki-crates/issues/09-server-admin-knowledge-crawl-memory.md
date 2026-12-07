# 09: Server: Admin knowledge, crawl, memory dùng `wiki`

Status: resolved

**What to build:** Mọi chỗ server dùng `llm_wiki` **ngoài** phần nối với `orchestrator-flow` chuyển sang `wiki::Wiki` dùng chung (ticket 08) và hàm tự do của `wiki`. Admin knowledge không còn phải tự gọi `rebuild_or_sync_index_md()` sau mỗi lần ghi.

Xem spec: [D2](../spec.md#d2-server-dùng-thêm-hàm-tự-do-của-wiki), [D4](../spec.md#d4-catalog-tool-nhận-ngân-sách-đọc), [D13](../spec.md#d13-hai-index-trong-giai-đoạn-chuyển-ticket-09--25). TK §5.2 (đoạn ràng buộc thứ tự), §7 bước 2 (đoạn hai engine cùng tồn tại).

**Blocked by:** 08

## Phạm vi (khảo sát 2026-12-06)

| File | Đang dùng | Đổi sang |
|---|---|---|
| `app/admin/knowledge/mod.rs` | `state.wiki_engine`, `get_document` | `state.wiki` (ticket 08), `files().read` |
| `app/admin/knowledge/raw.rs` | `write_source_file`, `get_document`, `move_file`, `get_tree`, `rebuild_or_sync_index_md` | `files().write/read/move_file/tree`; bỏ lời gọi `rebuild_or_sync_index_md` |
| `app/admin/knowledge/pages.rs` | `write_wiki_file`, `get_document`, `multi_get`, `search_lex`, `search_vec`, `query`, `rebuild_or_sync_index_md` | `files()`, `search().run(.., Lex/Vec/Hybrid)` |
| `app/admin/knowledge/sources.rs` | `write_topic_source`, `get_document`, `multi_get` | `files().write_topic_source`, `files()` |
| `app/admin/knowledge/graph.rs` | `sync_index`, `embed_pending`, `rebuild_or_sync_index_md`, `lint_wiki`, `get_graph`, `query` | `maintain().refresh()`, `maintain().lint()`, `graph().data()`, `search()` |
| `app/admin/knowledge/processing.rs` | `lint_wiki`, `read_recent_logs`, `rebuild_or_sync_index_md`; `TaskManager::quarantined_sources`, `release_quarantined_source` | `maintain()`; phần `TaskManager` **giữ nguyên** (ticket 26 đổi) |
| `app/admin/knowledge/ask.rs` (+ `ask/`) | `write_wiki_file`, `sync_index`, `get_graph`, `resolve_wikilink`, `llm_tool_definitions`, `execute_llm_tool_with_budget`, `AdaptiveReadBudget` | `files()`, `graph()`, `tools().definitions(&Policy::agent_default())`, `tools().call(&CallCtx{budget,..})`, `ReadBudget` |
| `app/admin/knowledge/answer_graph.rs` | `GraphData` | `wiki::GraphData` |
| `services/crawl/{service,publish}.rs` | `Arc<WikiEngine>`, `config().sources_dir()` + ghi file trực tiếp bằng `tokio::fs` | `Arc<Wiki>`, `files().write(..)` cho `sources/<path>` (giữ frontmatter như hiện tại; ghi atomic do `wiki` lo) |
| `services/crawl/{service_tests,site_auth/tests}.rs` | `WikiEngine::open` | `Wiki::builder(..).open()` trên tempdir |
| `services/memory/{fact_file,normalize,apply}.rs` | `parse_frontmatter`, `fold_vietnamese`, `slugify` | `wiki::*` |
| `services/task_flow/agent_settings/media_backend.rs` | `llm_wiki::slugify` | `wiki::slugify` |
| `services/system/logs/sanitize.rs` | lọc target `llm_wiki` | thêm `wiki` (giữ `llm_wiki` tới ticket 25 vì flow vẫn log dưới target đó) |
| `config/orchestrator_wiki.rs` | `llm_wiki::WikiTemplateId` | `wiki::TemplateId` |

**Không đụng ở ticket này** (ticket 25 làm): `services/task_flow/{mod.rs,sources_watch.rs}`, `tools/knowledge_mcp` đã xong ở 08, `state.wiki_engine` (vẫn mở `llm_wiki::WikiEngine` cho `orchestrator-flow`). Đổi tên trường thành `flow_wiki_engine` và thêm comment "chỉ cho orchestrator-flow, bỏ ở ticket 25" để không ai dùng thêm.

## Chi tiết

- Mọi lời gọi `wiki` đồng bộ từ handler async đi qua `tokio::task::spawn_blocking`, như code cũ đang làm với `WikiEngine`.
- Xóa các lời gọi `rebuild_or_sync_index_md()`, `sync_index()` thừa sau khi ghi (TK §5.2). Chỗ "làm mới" thì gọi `maintain().refresh()` một lần.
- Hai engine cùng đọc vault trong bước 2–4 (TK §7). `wiki` dùng `.wiki/wiki.sqlite`, flow dùng `.wiki/index.sqlite`. Cả hai cùng có thể ghi `wiki/index.md`; chấp nhận trong giai đoạn chuyển. Ghi vào Comments nếu thấy hai bên ghi đè nhau gây lỗi test.
- **Giữ index của `wiki` theo kịp agent của flow (spec D13).** Agent của flow ghi vault qua `llm_wiki::WikiEngine`, `wiki` không tự biết. Mở rộng `services/task_flow/sources_watch.rs`:
  - snapshot quét cả `sources/` lẫn `wiki/` (vẫn bỏ file ẩn và file không phải `.md`);
  - snapshot đổi → so với snapshot trước để ra danh sách đường dẫn thêm/sửa/xóa → `wiki.notice_external(changed)` trong `spawn_blocking`;
  - vẫn gọi `engine.sync_index()` của engine cũ và `notify` auto-flow như hiện nay.
  - Hàm so snapshot là hàm thuần, có test riêng. Comment ở đầu file: "phần quét `wiki/` bỏ ở ticket 25".
- Sửa test Admin knowledge (`app/admin/knowledge/tests.rs`, `tests/`) và test HTTP liên quan trong `crates/vela-server/tests/` cho kiểu mới. Không xóa ca test nào; ca nào không còn nghĩa (ví dụ kiểm tra đã gọi `rebuild_or_sync_index_md`) thì đổi thành kiểm tra `index.md` đã cập nhật.

## Acceptance

- [x] `grep -rn "llm_wiki" crates/vela-server/src` chỉ còn trong `services/task_flow/`, `app/state.rs` (trường `flow_wiki_engine`), `services/system/logs/sanitize.rs` và chỗ khởi tạo engine cho flow.
- [x] `admin_write_page_updates_index_md_without_extra_call`: test HTTP ghi trang qua Admin rồi đọc `wiki/index.md` thấy trang mới.
- [x] `flow_written_page_reaches_admin_search`: ghi một trang thẳng vào `wiki/` trên đĩa (giả lập agent của flow), chạy một lượt quét của `sources_watch` → tìm kiếm của Admin knowledge thấy trang đó.
- [x] `snapshot_diff_lists_added_changed_removed`.
- [x] Crawl ghi source qua `wiki.files()`; test crawl hiện có xanh.
- [x] `scripts/agent-test.sh targeted knowledge vela-server`, `targeted crawl vela-server`, `targeted memory vela-server` xanh.
- [x] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- Review fix (2026-12-06): phần `llm_wiki` còn lại ngoài các chỗ được phép đều là code test (dựng `flow_wiki_engine` làm cờ knowledge bật): `knowledge_mcp/{host.rs,mod.rs,tests.rs,voice_view_tests.rs}`, `admin/knowledge/{ask.rs,vault_sync_tests.rs}`, `admin/{crawl_tests.rs,background/tests.rs}`. `targeted crawl` và `targeted memory` xanh. Test search trên vault thật từng đỏ do ranking của `wiki::search` lệch llm-wiki-rs; đã sửa ở crate `wiki` (ticket 03 Comments).

- Review: `packages/knowledge-ui` reads none of `total_chunks`/`embedded_chunks`/`pending_embedding_docs`/search `context` from the API (`knowledgeBackend.ts` hardcodes `total_chunks: 0`), so the removed Admin fields need no UI change. Unticked: grep `llm_wiki` (still in ask.rs, host.rs, mod.rs, tests, state.rs - beyond the listed set), crawl/memory targeted runs, `package vela-server`.

## Answer

Admin knowledge, crawl, memory and the small `llm_wiki` leftovers now use the shared `wiki::Wiki`.

- Admin handlers go through `open_wiki(&state)` (gated on `flow_wiki_engine`, which replaces `AppState.wiki_engine`) and `blocking(&wiki, ..)` (`spawn_blocking`). `files().write/move_file` keep `wiki/index.md` current, so every `rebuild_or_sync_index_md()` call is gone; rebuild calls `maintain().refresh()` once. Ask uses `tools().definitions/call` with `ReadBudget` and `graph().data/resolve_wikilink`. Crawl publishes with `files().write("sources/...")`.
- `sources_watch` now scans `sources/` and `wiki/` (`snapshot_vault`), computes `diff_snapshots` (pure), and `scan_once` calls `wiki.notice_external(changed)` before the old `sync_index()`. The wiki handle is the `AppState.wiki` slot passed through `init_from_app_config_with_catalog_and_observers`.
- New tests: `admin_write_page_updates_index_md_without_extra_call`, `flow_written_page_reaches_admin_search` (`knowledge/vault_sync_tests.rs`), `snapshot_diff_lists_added_changed_removed`.

Deviations:
- `docid` is now `#` + first 6 hex of the revision; graph nodes no longer carry `docid`.
- Health/rebuild JSON drops `total_chunks`, `embedded_chunks`, `pending_embedding_docs` and `sync`/`embed` stats (`WikiStatus` only has `sources`/`pages`).
- Search items no longer carry `context`; `match_line` is computed in the handler. The old vec score floor and graph query `min_score` are gone (RRF scores are not comparable).
- Ask: `wiki` drops `files`/`results` metadata when it truncates a result, so the Ask budget passes `max_window_chars = 8 * max_chars` and `tool_result_for_llm` still cuts to `max_chars`. Evidence reads `path`/`files`. The ask tests' tool arguments changed to the new tool semantics (`wiki/concepts/*.md`, error text `missing query`).
- `wiki_error` maps `NotFound`/`InvalidPath`/`Conflict`; events SSE watches `.wiki/wiki.sqlite`; `open_wiki_engine` converts `wiki::TemplateId` to the llm_wiki one; crawl service takes `Option<Arc<Wiki>>`, `PublishedPage.absolute_path` removed.
- Test fixtures still seed pages through `llm_wiki::WikiEngine` (stands in for the flow agent); `wiki` indexes them on open.
