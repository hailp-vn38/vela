# 04: `wiki`: module `graph` và `maintain`

Status: resolved

**What to build:** Graph liên kết, và các việc bảo trì vault: `index.md`, `log.md`, lint, kế hoạch ingest (dạng dữ liệu, không có prompt), template `SCHEMA.md`, `refresh()`. Sau ticket này caller không phải nhớ thứ tự gọi nào.

Xem spec: [D9](../spec.md#d9-auto-flow-mỗi-source-một-task-tuần-tự-gọi-thẳng-agent-làm-việc-đã-chốt-q1). TK §3.4 (dòng `SCHEMA.md`), §5.1 (`graph`, `maintain`), §5.2 (ví dụ API, bảng `src/prompts/`).

**Blocked by:** 03

## Nguồn

| Phần | Lấy từ |
|---|---|
| Graph | `llm-wiki-rs/src/graph/{analysis,link_resolver}.rs` |
| `index.md`, `log.md` | `llm-wiki-rs/src/wiki/{index_md,log_md}.rs` (`index_md.rs` 665 dòng, phải tách) |
| Lint, ingest planning | `llm-wiki-rs/src/wiki/{linter,ingest}.rs`; `lib.rs::plan_next_autoflow`, `unsynthesized_topics`, `sources_by_frontmatter`, `find_source_by_frontmatter` |
| Template | `llm-wiki-rs/src/prompts/templates.rs`, `apply_template`, `WikiTemplateId` |
| Synthesis, ingest file blocks | `lib.rs::ingest_source_to_wiki`, `apply_ingest_file_blocks`, `file_query_synthesis` (catalog tool cần, ticket 06) |

## Chi tiết

- `wiki.graph()`: `backlinks(path)`, `outgoing(path)`, `orphans()`, `data(focus: Option<&str>) -> GraphData`, `resolve_wikilink(from, target)`. Đủ cho `app/admin/knowledge/{graph,ask,answer_graph}.rs`.
- `wiki.maintain()`:
  - `refresh()`: đồng bộ index → embed phần còn thiếu (`embed_pending`) → cập nhật `index.md`. Thay chuỗi `sync_index()` → `embed_pending()` → `rebuild_or_sync_index_md()` mà Admin đang gọi.
  - `lint() -> LintReport`. Giữ `is_source_pending(path)` trên báo cáo.
  - `ingest_state() -> IngestState`: danh sách source pending (kèm ghi chú ingest dở), `ingested_sources: Vec<SourceEntry { path, modified_ms }>` (source không còn pending; spec D9 mục 4 dùng để dựng ngữ cảnh cùng topic), topic chưa tổng hợp (`unsynthesized_topics`), `status()` (số source, số trang). **Không** dựng prompt. Đây là dữ liệu cho auto-flow của server (ticket 26) thay `plan_next_autoflow`/`build_next_autoflow_prompt`.
  - `sources_by_frontmatter(key) -> Vec<(path, value)>`, `find_source_by_frontmatter(key, value)`.
  - `recent_logs(n)`, `append_log(entry)`.
  - `schema()`/`set_schema(body)`, `apply_template(TemplateId)`. Đổi tên `WikiTemplateId` → `TemplateId`.
- `files().write` (móc ticket 02/03): sau khi cập nhật index của file, cập nhật `index.md` khi file nằm dưới `wiki/` (thay `rebuild_or_sync_index_md()` sau mỗi lần ghi). Ghi log nếu llm-wiki-rs đang ghi log cho thao tác đó.
- Không chuyển: `src/prompts/ingest.rs`, `query_lint.rs`, `language.rs`, `subagents.rs`, `prompts/mod.rs` (TK §5.2). Nếu hàm còn giữ phụ thuộc một hàm trong các file đó (ví dụ hàm parse block file trong `ingest.rs` mà `apply_ingest_file_blocks` dùng), chỉ chuyển đúng phần parser cần thiết vào `maintain/` và ghi vào Comments.
- Ingest/synthesis (`ingest_source_to_wiki`, `apply_ingest_file_blocks`, `file_query_synthesis`) để `pub(crate)` trong `maintain`; ticket 06 dùng cho tool `wiki_ingest_source`, `wiki_file_synthesis`.

## Test

- Chuyển `llm-wiki-rs/tests/autoflow_planning.rs` thành test của `maintain().ingest_state()` (bỏ phần kiểm tra chuỗi prompt, giữ phần chọn source, phát hiện ingest dở, tra nguồn theo `video_id`).
- Chuyển test graph, lint, index.md, log.md trong `llm-wiki-rs/tests/integration_tests.rs`.
- `required_job_skill_prompts.rs` của llm-wiki-rs kiểm tra prompt: không chuyển (prompt về server, ticket 21). Ghi vào Comments.

## Acceptance

- [x] `write_wiki_page_updates_index_md`: `files().write("wiki/rust.md", ..)` rồi đọc `wiki/index.md` thấy mục mới, không gọi hàm nào khác.
- [x] `refresh_embeds_missing_vectors`: sau `refresh()`, `search().run(.., Vec)` trả trang vừa ghi; embedder giả được gọi đúng một lần cho chunk mới.
- [x] `ingest_state_lists_pending_sources`: vault có 3 source, 1 đã có trang → 2 pending, `ingested_sources` có đúng source còn lại kèm `modified_ms`.
- [x] `lint().is_source_pending` cho cùng kết quả như `lint_wiki()` cũ trên vault mẫu.
- [x] `apply_template` tạo `SCHEMA.md` giống bản của llm-wiki-rs cho mỗi `TemplateId`.
- [x] `scripts/agent-test.sh package wiki` xanh.

## Comments

- Review fix (2026-12-06): `apply_ingest_file_blocks` (và `maintain/blocks.rs`) chưa có caller production; catalog tool của ticket 06 không dùng. Giữ theo ticket, đánh dấu `#[cfg_attr(not(test), allow(dead_code))]` thay cho `allow` cả module. Bỏ trường `ParsedMarkdownDoc::line_count` không ai đọc.

- Không chuyển `required_job_skill_prompts.rs` và phần kiểm tra chuỗi prompt của `autoflow_planning.rs`: prompt thuộc server (ticket 21).
- Parser block `---FILE:---` chuyển từ `prompts/ingest.rs` sang `maintain/blocks.rs`; kiểm tra đường dẫn dùng `DocPath::parse` thay `is_safe_ingest_wiki_path`.

## Answer

Đã thêm `wiki.graph()` (`crates/wiki/src/graph/`) và `wiki.maintain()` (`crates/wiki/src/maintain/`), cùng `corpus.rs` (ảnh chụp đã parse của vault, dùng chung).

- `graph`: `backlinks`, `outgoing`, `orphans`, `data(focus)`, `resolve_wikilink`. Tính từ file Markdown mỗi lần gọi, không thêm bảng `graph_links`. `focus` = trang đó cộng các trang liên kết trực tiếp hai chiều. Bậc vào và orphan bỏ qua link xuất phát từ trang `system`.
- `maintain`: `refresh`, `status`, `lint` (giữ `is_source_pending`), `ingest_state` (pending kèm ghi chú ingest dở, `ingested_sources`, `unsynthesized_topics`, `status`), `sources_by_frontmatter`, `find_source_by_frontmatter`, `recent_logs`, `append_log(NewLogEntry)`, `schema`/`set_schema` (`<root>/SCHEMA.md`), `apply_template(TemplateId)` (văn bản chép nguyên từ llm-wiki-rs). `pub(crate)`: `ingest_source_to_wiki`, `apply_ingest_file_blocks`, `file_query_synthesis`.
- `files().write/move_file/delete` tự cập nhật `wiki/index.md` khi đường dẫn nằm dưới `wiki/` (trừ `index.md`, `log.md`). Ghi `index.md` bằng `write_generated`, không phát thêm sự kiện, nên giữ "một thay đổi, một sự kiện".
- `index.md` và `log.md` không còn được đưa vào index search (danh mục sinh tự động), nên `refresh` chỉ embed chunk của trang thật.

Lệch spec: không có path contexts (`apply_template` chỉ ghi `SCHEMA.md`); không chuyển `sanitize_mermaid_fences` và chuẩn hoá link media; không có `docid` và `read_compact_index_md` (ticket 06 thêm nếu catalog cần). Mỗi lệnh graph/lint/ingest_state đọc lại cả vault (O(số file)); cache theo `Revision` nếu thành vấn đề hiệu năng. `maintain/lint.rs` khoảng 340 dòng, hơi quá mức 300.
