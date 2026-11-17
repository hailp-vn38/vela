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
