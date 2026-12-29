# 04: `Corpus::load` đọc từ index

Status: resolved
Blocked by: 02, 03
Spec: ../spec.md (user stories 1, 2, 4, 5)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite (bước 4–5)

## Mục tiêu

`Corpus::load` ([corpus.rs](../../../crates/wiki/src/corpus.rs)) không còn duyệt cây thư mục hay parse file. Kết quả của `Graph` và `Maintain` giữ nguyên.

## Phạm vi

- `Corpus::load` nhận `&Index`: chạy `Index::sync()`, rồi truy vấn `documents` + `document_links`, `ORDER BY rel_path` với collation mặc định (BINARY, sắp theo byte như `Vec::sort()` hiện nay; không dùng `NOCASE`).
- Đưa `Index` tới mọi nơi gọi `Corpus::load` qua `Files`: `Files` ([vault/files.rs](../../../crates/wiki/src/vault/files.rs)) thêm trường `&'a Index`, và `Wiki::files()` (chỗ duy nhất gọi `Files::new`) truyền `&self.index` vào. Nhờ đó `Graph`, `Maintain`, `tools/read/info.rs` và `index_md::sync` (được gọi từ `Files::after_change`) đều có index mà không đổi interface công khai.
  - Không chuyển `index_md::sync` vào change hook của `Vault`: hook đó chạy cả cho thay đổi từ ngoài ([vault/events.rs](../../../crates/wiki/src/vault/events.rs)), nên sẽ đổi hành vi.
  - Mutex của connection không khoá lồng được: không gọi `Corpus::load` khi đang giữ `Index::conn()`. Change hook (`reindex_paths`) trả mutex trước khi `Files::after_change` chạy; giữ đúng thứ tự này.
- `Doc` không còn giữ `ParsedMarkdownDoc` đầy đủ. Thay bằng các trường lấy từ DB: `title`, `tags`, `frontmatter_tags`, `links`, `json_map`, `raw_yaml`, `mtime_ms`, và các trường suy ra từ `json_map`: `aliases`, `category`, `source_file`.
- Suy ra `aliases`, `category`, `source_file` bằng cùng code với parser: tách phần dẫn xuất các trường này trong `parse_frontmatter` ([markdown/frontmatter.rs](../../../crates/wiki/src/markdown/frontmatter.rs)) thành một hàm nhận `json_map`, cho cả parser và `Corpus` dùng. Không viết lại logic (`trim`, fallback `source`, mảng `sources`/`source_files`, làm sạch wikilink).
- `category()`, `source_rel_path()`, `frontmatter_str()`, `is_system()` giữ nguyên hành vi. `Resolver` ([graph/resolve.rs](../../../crates/wiki/src/graph/resolve.rs)) vẫn khớp theo alias.
- Body: chỉ nạp `raw_body` khi nơi gọi cần (`lint`, `topics`), ví dụ một hàm nạp body theo danh sách path, hoặc một biến thể `load` có body. Không nạp body cho `graph`, `status`, `info`, `ingest_state`, `index_md`.
- Cập nhật mọi nơi dùng `doc.parsed.*`: `graph/{data,resolve}.rs`, `maintain/{lint,index_md,topics}.rs`, `tools/read/info.rs`.
- `sync()` đã `stat` ngoài mutex; trong mutex chỉ có đọc các file đã đổi và ghi DB. Không đổi phần này.

## Tiêu chí xong

- [x] Toàn bộ test hiện có của `graph`, `maintain` và `vault` PASS, không sửa assertion.
- [x] Test: sửa một file trực tiếp trên đĩa (không qua `Vault`) → `graph().backlinks` và `maintain().status()` thấy thay đổi.
- [x] Test: `resolve_wikilink` tìm được trang theo alias trong frontmatter.
- [x] Test: ghi một trang qua `Vault` vẫn cập nhật `wiki/index.md` như trước.
- [x] Test: `index.md`/`log.md` vẫn có trong corpus (`is_system()` đúng), nhánh trang hệ thống của `graph` và `lint` vẫn chạy.
- [x] Không còn lời gọi `Files::tree` hay `Files::read` trong `corpus.rs`.
- [x] `scripts/agent-test.sh` cho `wiki` PASS.

## Comments

- `Corpus` đọc projection từ SQLite; lint nạp body khi cần, còn `index_md` và topics chỉ truy vấn snippet hoặc kiểm tra topic trực tiếp trong DB.
- Targeted Graph (7), Maintain (26), Vault (5), snippet fallback (1), topic body matching (1), package `wiki`, `scripts/agent-test.sh run -- cargo fmt --all -- --check` và `scripts/agent-test.sh run -- git diff --check` đều PASS.
- User confirmed preserving `index_md` fallback summaries and `ingest_state.unsynthesized_topics` with narrow SQLite reads; full page bodies stay out of `Corpus`.
