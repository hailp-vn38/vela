# ADR 0190 — Gọi thiết bị dậy, trạng thái hiện diện và cập nhật firmware

Status: Chấp nhận, đang áp dụng. Cập nhật firmware chưa thử trên bo thật.
Gom từ: 0145, 0150, 0153, 0177.

## Quyết định

### Device Push Channel

1. Kênh MQTT tùy chọn chỉ mang Wake Signal và Presence Beat. Giọng nói và nội dung Reminder chỉ đi qua Voice Session.
2. Mỗi Device có một topic `signal`, QoS 1, retained. Topic dùng Device Key là giá trị băm của Device ID.
3. Wake Signal được phát khi Reminder đến hạn hoặc đến mốc thử lại mà không có session. Danh tính của nó là cặp `(id, at)`; Device bỏ qua bản trùng và bản đã hết hiệu lực.
4. OTA trả thông tin kết nối trong khối `push`. Không dùng khóa `mqtt`, vì firmware hiểu khóa đó là chuyển giọng nói sang MQTT.
5. Broker dùng tài khoản tĩnh: một cho server, một chung cho client. Người vận hành quản lý ACL trên broker. Server hỗ trợ `mqtt://` và `mqtts://`, không có tùy chọn bỏ kiểm tra chứng chỉ. Broker chết không làm server ngừng chạy.

### Presence

6. Trạng thái là `in_session`, `reachable`, `offline` hoặc `unknown`. Session đang mở được ưu tiên. `offline` chỉ được báo khi nguồn beat đang hoạt động; sau khi server hoặc broker khởi động lại, mọi thứ là `unknown` trong một chu kỳ.
7. Cửa sổ sống là 2,5 lần chu kỳ beat. Server lọc beat và chỉ nhận của Device vật lý đã đăng ký.
8. Presence chỉ để quan sát, không quyết định admission.

### Firmware

9. Thiết bị kéo firmware qua OTA; server không đẩy. Admin chọn bản cho từng thiết bị, không có kênh phát hành.
10. So bằng `build_id`, và khớp cả `board_type` lẫn `board_name`.
11. File nằm ở `data/firmware/<release_id>/`, ngoài mọi bản sao lưu. Đường tải dùng vé ngẫu nhiên.
12. Tải đủ mà vẫn báo bản cũ là một lần hỏng; ba lần thì thôi mời. Panel giữ hai bản và chỉ giữ bản mới khi nó gọi được server.
13. Firmware chưa được ký, theo mô hình LAN. Mở ra Internet phải có HTTPS và chữ ký.

## Lựa chọn đã loại

- Mật khẩu MQTT dẫn xuất theo từng Device, với broker hỏi ngược server: broker thuê ngoài không gọi vào LAN được.

## Hệ quả

- Client dùng chung tài khoản broker có thể đọc Wake Signal hoặc giả beat của Device khác. Wake Signal không chứa nội dung.
- Bo ESP32 flash 4 MB chỉ có một phân vùng ứng dụng nên vẫn nạp qua USB.
