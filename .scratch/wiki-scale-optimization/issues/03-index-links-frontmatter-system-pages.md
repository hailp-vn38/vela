# 03: Index lưu link, frontmatter và trang hệ thống

Status: ready-for-agent
Spec: ../spec.md (user stories 1, 2, 3)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite (bước 1–3, 7)

## Mục tiêu

Bảng `documents` chứa đủ dữ liệu để dựng `Corpus` mà không đọc file (bảng "`Corpus` đang dùng gì từ trang" trong tài liệu thiết kế).

## Phạm vi

- Schema ([index/schema.rs](../../../crates/wiki/src/index/schema.rs)):
  - bảng `document_links(document_id REFERENCES documents(id) ON DELETE CASCADE, target_spec, line_number)`, kèm index theo `document_id`. Giữ đủ trường của `ExtractedLink` mà `graph/data.rs` dùng;
  - thêm vào `documents` các cột `frontmatter_json` (NULL nếu không có frontmatter), `raw_yaml`, `tags` (JSON array của `parsed.tags`), `frontmatter_tags` (JSON array của `frontmatter.tags`);
  - tăng `INDEX_SCHEMA_VERSION` để index cũ được dựng lại.
- `upsert_document` ([index/store.rs](../../../crates/wiki/src/index/store.rs)) ghi các cột và link mới; `remove_document` xoá link (qua cascade hoặc tường minh).
- Trang hệ thống (`wiki/index.md`, `wiki/log.md`): có dòng trong `documents` và `document_links`, nhưng không có dòng trong `documents_fts`, `content_chunks`, `chunk_vectors`, `document_metadata`, và `needs_embedding = 0`. Bỏ chỗ `sync`/`index_from_disk` đang loại chúng.
- Rà mọi truy vấn trên `documents` (`search/lex.rs`, `search/vector.rs`, `index/embedding.rs`, và trong `vela-server`) để trang hệ thống không lọt vào kết quả tìm kiếm hay hàng đợi embed.
- Quyết định có dùng `document_metadata` thay cho `frontmatter_json` không. Nếu không thay được (ví dụ vì mất kiểu giá trị hoặc mất khoá không thuộc `qmd_metadata`), ghi lý do một dòng vào tài liệu thiết kế.

## Tiêu chí xong

- [ ] Test: upsert một trang có frontmatter và wikilink → đọc lại đúng `frontmatter_json`, `tags`, các link kèm số dòng.
- [ ] Test: sửa trang bỏ một link → link đó mất khỏi `document_links`; xoá file → không còn dòng nào của trang.
- [ ] Test: `index.md` có trong `documents` nhưng không có trong kết quả `search` (lexical và vector), và `embed_pending` không đụng tới nó.
- [ ] Test: index với schema version cũ được dựng lại khi mở.
- [ ] `scripts/agent-test.sh` cho `wiki` PASS.
