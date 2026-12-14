# 04: `Corpus::load` đọc từ index

Status: ready-for-agent
Blocked by: 02, 03
Spec: ../spec.md (user stories 1, 2, 4, 5)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite (bước 4–5)

## Mục tiêu

`Corpus::load` ([corpus.rs](../../../crates/wiki/src/corpus.rs)) không còn duyệt cây thư mục hay parse file. Kết quả của `Graph` và `Maintain` giữ nguyên.

## Phạm vi

- `Corpus::load` nhận `Index`: chạy `Index::sync()`, rồi truy vấn `documents` + `document_links`.
- `Doc` không còn giữ `ParsedMarkdownDoc` đầy đủ. Thay bằng các trường lấy từ DB: `title`, `tags`, `frontmatter_tags`, `links`, `json_map`, `raw_yaml`, `mtime_ms`. `category()`, `source_rel_path()`, `frontmatter_str()`, `is_system()` giữ nguyên hành vi.
- Body: chỉ nạp `raw_body` khi nơi gọi cần (`lint`, `topics`), ví dụ một hàm nạp body theo danh sách path, hoặc một biến thể `load` có body. Không nạp body cho `graph`, `status`, `info`, `ingest_state`, `index_md`.
- Cập nhật mọi nơi dùng `doc.parsed.*`: `graph/data.rs`, `maintain/{lint,index_md,topics,ingest_state,mod}.rs`, `tools/read/info.rs`.
- Đo thời gian `sync()` giữ mutex của connection trên vault mẫu (ticket 01). Nếu đáng kể so với tổng thời gian gọi, thì `stat` ngoài mutex và chỉ khoá khi ghi DB; nếu không, ghi số đo vào tài liệu và để nguyên.

## Tiêu chí xong

- [ ] Toàn bộ test hiện có của `graph` và `maintain` PASS, không sửa assertion.
- [ ] Test: sửa một file trực tiếp trên đĩa (không qua `Vault`) → `graph().backlinks` và `maintain().status()` thấy thay đổi.
- [ ] Test: `index.md`/`log.md` vẫn có trong corpus (`is_system()` đúng), nhánh trang hệ thống của `graph` và `lint` vẫn chạy.
- [ ] Không còn lời gọi `Files::tree` hay `Files::read` trong `corpus.rs`.
- [ ] `scripts/agent-test.sh` cho `wiki` PASS.
