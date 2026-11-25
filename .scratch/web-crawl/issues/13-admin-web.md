# 13 — Admin Web cho Crawl Flow

Status: ready-for-human
Type: task
Phase: F
Blocked by: 08, 10

## Bối cảnh

Admin API có từ ticket 08, 10 và 12. Không có đăng nhập tương tác. Cần người duyệt giao diện. UI theo quy ước của `apps/admin-web` và tài liệu trong `docs/ui/`.

## Việc cần làm

1. Trang danh sách Crawl Flow: id, tên, nguồn (built-in/user), bật/tắt, lịch, trạng thái auth (`Ready`, `NeedsLogin`, `NeedsCredential`), lần chạy gần nhất và `stop_reason`.
2. Trang chi tiết: định nghĩa (TOML, chỉ đọc với built-in; nút "Sao chép thành flow riêng"), lịch sử `crawl_runs`, nút "Chạy ngay".
3. Form credential write-only (chỉ hiện gợi ý đã che), form import cookie (dán JSON hoặc tải file cookies.txt) kèm hướng dẫn ngắn cách xuất cookie từ trình duyệt.
4. Tạo/sửa flow user bằng trình soạn TOML, hiển thị lỗi validate từ API theo trường.
5. Thông báo `needs_login` dẫn tới trang chi tiết của flow.

## Acceptance

- [ ] Không màn hình nào hiển thị giá trị credential hay cookie (S4).
- [ ] Lỗi validate hiện đúng trường.
- [ ] Kiểm tra thủ công trên trình duyệt: tạo flow, import cookie, chạy ngay, xem file trong wiki.

## Comments
