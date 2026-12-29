# 03: Index lưu link, frontmatter và trang hệ thống

Status: resolved
Spec: ../spec.md (user stories 1, 2, 3)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite (bước 1–3, 7)

## Mục tiêu

Bảng `documents` chứa đủ dữ liệu để dựng `Corpus` mà không đọc file (bảng "`Corpus` đang dùng gì từ trang" trong tài liệu thiết kế).

## Phạm vi

- Schema ([index/schema.rs](../../../crates/wiki/src/index/schema.rs)):
  - bảng `document_links(document_id REFERENCES documents(id) ON DELETE CASCADE, raw_target, target_path_spec, target_heading, display_alias, link_type, line_number)`, kèm index theo `document_id`. Đây là đủ các trường của `ExtractedLink` mà `build_edges` ([graph/data.rs](../../../crates/wiki/src/graph/data.rs)) đưa vào `GraphEdge`; `target_heading` và `display_alias` có thể NULL; `link_type` lưu bằng `ExtractedLinkType::as_str()`;
  - thêm vào `documents` các cột `frontmatter_json` (NULL nếu không có frontmatter), `raw_yaml` (NULL nếu không có), `tags` (JSON array của `parsed.tags`), `frontmatter_tags` (JSON array của `frontmatter.tags`);
  - tăng `INDEX_SCHEMA_VERSION` để index cũ được dựng lại.
- Không dùng `document_metadata` thay cho `frontmatter_json`: bảng này chỉ có `qmd_metadata` (giá trị scalar hoặc mảng cùng kiểu), giá trị đã lowercase, nên mất khoá lồng nhau và mất chữ hoa mà `info`, `index_md`, `topics` cần. Lý do đã ghi trong tài liệu thiết kế.
- `aliases`, `category`, `source_file` không cần cột riêng: ticket 04 suy ra chúng từ `frontmatter_json` bằng cùng hàm với parser.
- `upsert_document` ([index/store.rs](../../../crates/wiki/src/index/store.rs)) ghi các cột và link mới; `remove_document` xoá link (qua cascade hoặc tường minh).
- Trang hệ thống (`wiki/index.md`, `wiki/log.md`): có dòng trong `documents` và `document_links`, nhưng không có dòng trong `documents_fts`, `content_chunks`, `chunk_vectors`, `document_metadata`, và `needs_embedding = 0`. Bỏ chỗ `sync`/`index_from_disk` đang loại chúng.
- `index/embedding.rs` có lệnh `UPDATE documents SET needs_embedding = 1` cho mọi dòng khi đổi embedder: thêm điều kiện để trang hệ thống giữ `needs_embedding = 0`.
- Tìm kiếm lexical (`search/lex.rs`) và vector (`search/vector.rs`) join qua `documents_fts`/`chunk_vectors`, nên trang hệ thống tự không lọt vào; chỉ cần test xác nhận. `vela-server` không truy vấn trực tiếp `documents`.

## Tiêu chí xong

- [x] Test: upsert một trang có frontmatter và wikilink (có heading, alias, và một embed) → đọc lại đúng `frontmatter_json`, `raw_yaml`, `tags`, và đủ 6 trường của từng link kèm số dòng.
- [x] Test: sửa trang bỏ một link → link đó mất khỏi `document_links`; xoá file → không còn dòng nào của trang.
- [x] Test: `index.md` có trong `documents` nhưng không có trong kết quả `search` (lexical và vector), và `embed_pending` không đụng tới nó, kể cả sau khi đổi embedder.
- [x] Test: index với schema version cũ được dựng lại khi mở.
- [x] `scripts/agent-test.sh` cho `wiki` PASS.

## Comments

- Added persisted frontmatter, tags and link projections; system pages now remain in `documents` while staying out of search and embedding projections.
- Verified with `scripts/agent-test.sh targeted index_stores_frontmatter_tags_and_every_link_field wiki`, `scripts/agent-test.sh package wiki`, `scripts/agent-test.sh run -- cargo fmt --all -- --check`, and `scripts/agent-test.sh run -- git diff --check`; all passed.
