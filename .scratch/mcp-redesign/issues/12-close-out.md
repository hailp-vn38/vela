# 12 — Đóng: tài liệu, ADR, dọn dẹp

Status: resolved
Type: task
Blocked by: 05, 09, 11

## Việc cần làm

1. Xoá các re-export tạm của `tools::round` (ticket 03) và mọi alias cũ còn lại. Sắp lại module theo mục 8 của thiết kế.
2. ADR-0157: đổi `Status` thành `Accepted` kèm ngày. Ghi chú trong ADR-0148 và ADR-0053 rằng phần bị sửa đã được triển khai.
3. `docs/adr/0187-tools-and-mcp.md`: thêm một dòng ở đầu, trỏ tới `docs/adr/0187-tools-and-mcp.md` cho phần Device và catalog.
4. `docs/adr/0187-tools-and-mcp.md`: thêm mục "Kết quả", liệt kê vấn đề nào đã được xử lý bởi ticket nào.
5. Kiểm tra lại `CONTEXT.md` (Tool Origin, Session Tool Catalog, Tool Failure Code, Agent Tool Allowlist) khớp với code cuối cùng.
6. Đặt `Status: resolved` cho spec.

## Acceptance

- [x] `scripts/agent-test.sh full` PASS trên integration HEAD `a131dcb0` (1099s).
- [x] Không còn link hỏng trong các tài liệu đã sửa.

## Comments

- 2026-11-19: Full workspace gate PASS trên integration `a131dcb0` (1099s). Wrapper format check, staged/unstaged diff checks và relative Markdown link check PASS. Ticket 12 được resolve sau khi gate toàn workspace thành công.
