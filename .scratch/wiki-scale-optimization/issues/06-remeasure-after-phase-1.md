# 06: Đo lại sau giai đoạn 1 và quyết định giai đoạn 2

Status: ready-for-agent
Blocked by: 01, 04, 05
Spec: ../spec.md (user story 8)
Thiết kế: docs/knowledge/wiki-scale-optimization.md#thứ-tự-đề-xuất

## Mục tiêu

Biết giai đoạn 2 (cache graph) có cần không.

## Phạm vi

- Chạy lại test đo của ticket 01 và ghi cột "sau giai đoạn 1" vào bảng số đo trong tài liệu.
- Ghi một dòng kết luận: dựng graph (`graph().data`, `backlinks`) còn chiếm bao nhiêu trong thời gian gọi tool, và có nên làm ticket 07 không.
- Nếu không làm: đặt ticket 07 thành `wontfix`, kèm lý do dưới `## Comments`. Nếu làm: đặt `ready-for-agent`.

## Tiêu chí xong

- [ ] Bảng số đo có hai cột trước/sau.
- [ ] Ticket 07 đã được chuyển trạng thái.
