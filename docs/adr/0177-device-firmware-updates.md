# ADR 0177 — Thiết bị tự kéo firmware, server chọn theo mã bản build

Status: Chấp nhận, 2026-12-25. Đã triển khai, chưa thử trên bo thật.

## Context

Server chưa phát hành được firmware: `/voice/ota/` luôn trả `firmware` rỗng, nên đổi firmware phải cắm dây từng thiết bị. Thiết kế đầy đủ: [firmware-update-design.md](../firmware-update-design.md).

## Decision

1. Thiết bị kéo firmware qua `/voice/ota/` đã có. Server không đẩy, vì thiết bị rảnh không giữ kết nối và MQTT chỉ mang tín hiệu ([ADR 0145](0145-device-push-channel-mqtt-wake-signal.md)).
2. So bản bằng `build_id`, không so số phiên bản. Bo phải khớp cả `board_type` lẫn `board_name`, vì hai bo cùng chip thì bootloader nhận cả ảnh của nhau.
3. Admin chọn bản cho từng thiết bị. Không có kênh phát hành.
4. Bản phát hành chỉ nằm trên đĩa, ở `data/firmware/<release_id>/`. Bảng `device_firmware` giữ điều thiết bị báo và bản được chọn, và không vào gói sao lưu.
5. Tải đủ mà vẫn báo bản cũ thì tính một lần hỏng. Ba lần thì server thôi mời, để bản hỏng không bị cài và rollback mãi.
6. Panel giữ hai bản. Bản mới phải gọi được server thì mới được giữ lại.
7. Chưa ký firmware, theo mô hình LAN tin cậy của [ADR 0008](0008-trusted-lan-authentication.md). Trước khi mở ra Internet phải có HTTPS và chữ ký.

## Consequences

- URL tải chứa ticket ngẫu nhiên thay cho header, vì hàm tải của ESP32 không gửi `Device-Id`.
- Bo ESP32 flash 4 MB chỉ có một phân vùng ứng dụng nên chỉ nạp được qua USB.
- Mỗi panel phải chạy `scripts/install.sh` mới một lần trước khi cập nhật được qua mạng.
