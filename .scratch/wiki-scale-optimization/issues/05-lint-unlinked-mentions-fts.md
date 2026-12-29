# 05: Unlinked mention trong `lint` dùng FTS5

Status: resolved
Blocked by: 04
Spec: ../spec.md (user story 3)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite

## Mục tiêu

Bước tìm unlinked mention ([maintain/lint.rs](../../../crates/wiki/src/maintain/lint.rs), quanh `contains_whole_word`) không còn quét body của mọi trang với mọi entity/concept.

## Phạm vi

- Với mỗi entity/concept, chạy một truy vấn FTS5 trên cột `body` của `documents_fts` theo stem và title (dạng phrase query, đã `fold_text` và escape dấu nháy), giới hạn ở trang wiki không phải hệ thống.
- Với các trang trúng, kiểm tra lại bằng `contains_whole_word` trên `raw_body`, như logic hiện nay, để kết quả không đổi (FTS bỏ dấu, `contains_whole_word` so khớp ASCII lowercase).
- Giữ các điều kiện hiện có: độ dài ≥ 3, bỏ qua chính trang đó, bỏ qua cặp đã có link.
- `lint::run(docs, root)` hiện là hàm thuần: truyền thêm một cách lấy ứng viên (ví dụ `&Index`, có sẵn qua `self.index` của `Maintain`), giữ phần còn lại của `run` không đổi.
- Tên mà sau khi `fold_text` và tách token theo `unicode61` không còn token nào (ví dụ `---`): không chạy truy vấn FTS (một `MATCH` rỗng sẽ lỗi), mà kiểm tra tên đó bằng `contains_whole_word` trên body của mọi trang như hiện nay. Tên như `c++` còn token `c`, vẫn dùng FTS.
- FTS phải trả tập ứng viên rộng hơn hoặc bằng kết quả hiện tại: `unicode61` tách ở `_`, `-`, `'`, còn `contains_whole_word` coi `_` là ký tự của từ; phrase query theo token nên vẫn trúng, bước kiểm tra lại lọc phần thừa.

## Tiêu chí xong

- [x] Test hiện có cho unlinked mention PASS, không sửa assertion.
- [x] Test mới: tên có dấu tiếng Việt, tên có gạch nối, dấu nháy hoặc `_`, tên chỉ gồm dấu câu, tên trùng một phần từ khác (không được báo).
- [x] Số đo `maintain().lint()` trên vault mẫu (ticket 01) được ghi vào tài liệu.
- [x] `scripts/agent-test.sh` cho `wiki` PASS.

## Comments

- `maintain().lint()` trên cùng fixture 5.000 file: 2.955 s sau ticket 04, 1.212 s sau FTS.
- EXPLAIN xác nhận FTS5 phải là bảng ngoài của phép nối; `CROSS JOIN` giữ truy vấn trên virtual index trước khi tra path theo khóa chính.
- Targeted lint tests, package `wiki`, and `scripts/agent-test.sh run -- cargo fmt --all -- --check` đều PASS.
