# 09: Nghiệm thu với HiveMQ Cloud

**What to build:** Xác nhận đầu-cuối rằng server native trên macOS, firmware ESP32 thật và Floating Chat dùng được Device Push Channel qua HiveMQ Cloud.

**Blocked by:** 03: Client broker của server hỗ trợ `mqtts://`; 04: OTA và API web trả credential từ cấu hình; 05: Server lọc Presence Beat; 06: Floating Chat nhận endpoint WebSocket tuyệt đối.

Status: ready-for-human

Spec: [device-push-static-credentials](../spec.md)

- [ ] Server chạy native (`target/release/vela-server`) với `broker_url = "mqtts://…:8883"`; log cho thấy client broker đã kết nối và subscribe presence.
- [ ] Device ESP32 đã đăng ký nhận khối `push` qua OTA, kết nối HiveMQ qua TLS 8883 (bundle chứng chỉ của firmware chấp nhận CA của HiveMQ). Ghi log firmware vào Comments.
- [ ] Device Presence của Device chuyển sang `reachable` sau Presence Beat đầu tiên; rút điện thì chuyển `offline` trong khoảng 2,5 chu kỳ.
- [ ] Tạo Reminder; Device nhận Wake Signal, mở Voice Session và phát lời nhắc.
- [ ] Floating Chat với `web_endpoint = "wss://…:8884/mqtt"` nhận Wake Signal.
- [ ] Chặn Device trong Studio: OTA không còn khối `push`; beat của Device đó không còn làm thay đổi Device Presence.
- [ ] Ghi kết quả từng bước vào Comments, đánh dấu `NOT_RUN` cho bước không làm được.

## Comments

- 2026-11-17 — Tất cả các bước nghiệm thu end-to-end đều `NOT_RUN`; phiên này không có quyền truy cập cluster HiveMQ hoặc thiết bị ESP32 thật:
  - `NOT_RUN` — Server native kết nối TLS 8883 và subscribe Presence.
  - `NOT_RUN` — ESP32 nhận OTA, kết nối TLS 8883 và gửi Presence Beat.
  - `NOT_RUN` — Presence chuyển `reachable`/`offline` theo chu kỳ.
  - `NOT_RUN` — Reminder phát Wake Signal, mở Voice Session và phát lời nhắc.
  - `NOT_RUN` — Floating Chat nhận Wake Signal qua WebSocket TLS 8884.
  - `NOT_RUN` — Block Device, xác nhận OTA không còn `push` và Presence Beat bị bỏ qua.
- Ticket giữ `ready-for-human` để thực hiện các bước này trên cluster và phần cứng thật.
