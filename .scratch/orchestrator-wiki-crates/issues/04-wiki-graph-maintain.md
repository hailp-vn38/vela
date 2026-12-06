# 04: `wiki`: module `graph` và `maintain`

Status: ready-for-agent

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

- [ ] `write_wiki_page_updates_index_md`: `files().write("wiki/rust.md", ..)` rồi đọc `wiki/index.md` thấy mục mới, không gọi hàm nào khác.
- [ ] `refresh_embeds_missing_vectors`: sau `refresh()`, `search().run(.., Vec)` trả trang vừa ghi; embedder giả được gọi đúng một lần cho chunk mới.
- [ ] `ingest_state_lists_pending_sources`: vault có 3 source, 1 đã có trang → 2 pending, `ingested_sources` có đúng source còn lại kèm `modified_ms`.
- [ ] `lint().is_source_pending` cho cùng kết quả như `lint_wiki()` cũ trên vault mẫu.
- [ ] `apply_template` tạo `SCHEMA.md` giống bản của llm-wiki-rs cho mỗi `TemplateId`.
- [ ] `scripts/agent-test.sh package wiki` xanh.

## Comments
