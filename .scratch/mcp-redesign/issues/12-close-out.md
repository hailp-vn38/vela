# 12 — Đóng: tài liệu, ADR, dọn dẹp

Status: ready-for-agent
Type: task
Blocked by: 05, 09, 11

## Việc cần làm

1. Xoá các re-export tạm của `tools::round` (ticket 03) và mọi alias cũ còn lại. Sắp lại module theo mục 8 của thiết kế.
2. ADR-0157: đổi `Status` thành `Accepted` kèm ngày. Ghi chú trong ADR-0148 và ADR-0053 rằng phần bị sửa đã được triển khai.
3. `docs/tool-round-dispatch-redesign.md`: thêm một dòng ở đầu, trỏ tới `docs/mcp-redesign.md` cho phần Device và catalog.
4. `docs/mcp-flow-design-review.md`: thêm mục "Kết quả", liệt kê vấn đề nào đã được xử lý bởi ticket nào.
5. Kiểm tra lại `CONTEXT.md` (Tool Origin, Session Tool Catalog, Tool Failure Code, Agent Tool Allowlist) khớp với code cuối cùng.
6. Đặt `Status: resolved` cho spec.

## Acceptance

- [ ] `scripts/agent-test.sh full` PASS.
- [ ] Không còn link hỏng trong các tài liệu đã sửa.

## Comments
