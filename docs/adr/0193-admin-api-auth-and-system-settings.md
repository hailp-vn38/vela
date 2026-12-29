# ADR 0193 — Admin API, đăng nhập, stream và cài đặt hệ thống

Status: Chấp nhận, đang áp dụng.
Gom từ: 0051, 0054, 0058, 0065, 0100, 0141, 0146, 0173.

## Quyết định

### Bề mặt API

1. Admin API ở `/api/admin`, chỉ mount khi `api.enabled`. Nó tách hoàn toàn khỏi token của Voice. CORS chỉ nhận origin trong mạng nội bộ, không dùng cookie.
2. Đọc trả revision; ghi cần `If-Match`. Revision cũ trả 409. News là ngoại lệ, dùng lần ghi cuối ([ADR 0199](0199-news-and-web-collection.md)).
3. Body JSON tối đa 256 KiB, chỉ `application/json`, không nhận nội dung nén.
4. Mutation thành công ghi audit trong cùng transaction. Audit chỉ có metadata, không có nội dung hay secret.

### Đăng nhập

5. Một Admin, một mật khẩu. Cài mới có mật khẩu `admin` và buộc đổi trước khi dùng. Hash PBKDF2-HMAC-SHA256.
6. Đăng nhập cấp JWT HS256, mặc định 7 ngày, ký bằng secret trong config. Đổi mật khẩu hoặc đăng xuất mọi nơi thì tăng revision và mọi token cũ mất hiệu lực. Admin có thể tắt yêu cầu mật khẩu.
7. Route đăng nhập có giới hạn số lần sai chung, không theo IP.
8. Quên mật khẩu thì chạy lệnh con `reset-admin-password`.

### Stream

9. Stream dùng SSE. Stream của Task chỉ báo có thay đổi; trình duyệt đọc lại qua REST. Mất tín hiệu không làm sai dữ liệu.
10. `/system/live` gửi nguyên snapshot. Phần trạng thái tổng hợp mỗi 15 giây và chỉ khi có người xem.
11. Stream kiểm tra lại đăng nhập mỗi 5 giây và đóng khi token hết hạn hoặc bị thu hồi.

### Cài đặt hệ thống

12. Bảy nhóm nằm trong bảng `system_settings` và sửa trên web:

    | Nhóm | Có hiệu lực |
    | --- | --- |
    | `conversation`, `speaker`, `device_enrollment` | Session hoặc yêu cầu mới |
    | `device_push`, `browser`, `history`, `features` | Sau khi restart |

13. File config giữ địa chỉ, secret, đường dẫn, hàng đợi, worker, timeout và trần RAM. Khóa đã chuyển mà còn trong file thì server dừng và liệt kê tất cả. Không có thứ tự ưu tiên giữa file và web.
14. Nhóm đã lưu mà không hợp lệ thì bị bỏ qua, dùng mặc định và báo trên web, để người vận hành còn web mà sửa.
15. Mật khẩu Device Push được mã hóa và không trả ra; biến môi trường tương ứng thắng giá trị đã lưu.
16. Nút khởi động lại tắt đúng trình tự rồi `exec` lại trong cùng process. `boot_id` đổi để web biết server mới đã chạy.

## Lựa chọn đã loại

- Token tĩnh trong config: không hết hạn và phải dán vào trình duyệt.
- WebSocket hoặc polling cho Admin web: thêm giao thức, hoặc thêm truy vấn đều đặn khi không ai cần.

## Hệ quả

- Cài mới có mọi tính năng trong `features` đều tắt.
- Tắt mật khẩu nghĩa là ai vào được mạng đều quản trị được server.
