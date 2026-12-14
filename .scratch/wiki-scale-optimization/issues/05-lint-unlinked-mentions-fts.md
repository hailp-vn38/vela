# 05: Unlinked mention trong `lint` dùng FTS5

Status: ready-for-agent
Blocked by: 04
Spec: ../spec.md (user story 3)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#giai-đoạn-1-link-và-frontmatter-vào-sqlite

## Mục tiêu

Bước tìm unlinked mention ([maintain/lint.rs](../../../crates/wiki/src/maintain/lint.rs), quanh `contains_whole_word`) không còn quét body của mọi trang với mọi entity/concept.

## Phạm vi

- Với mỗi entity/concept, chạy một truy vấn FTS5 trên cột `body` của `documents_fts` theo stem và title (dạng phrase query, đã `fold_text` và escape dấu nháy), giới hạn ở trang wiki không phải hệ thống.
- Với các trang trúng, kiểm tra lại bằng `contains_whole_word` trên `raw_body`, như logic hiện nay, để kết quả không đổi (FTS bỏ dấu, `contains_whole_word` so khớp ASCII lowercase).
- Giữ các điều kiện hiện có: độ dài ≥ 3, bỏ qua chính trang đó, bỏ qua cặp đã có link.

## Tiêu chí xong

- [ ] Test hiện có cho unlinked mention PASS, không sửa assertion.
- [ ] Test mới: tên có dấu tiếng Việt, tên có gạch nối hoặc dấu nháy, tên trùng một phần từ khác (không được báo).
- [ ] Số đo `maintain().lint()` trên vault mẫu (ticket 01) được ghi vào tài liệu.
- [ ] `scripts/agent-test.sh` cho `wiki` PASS.
