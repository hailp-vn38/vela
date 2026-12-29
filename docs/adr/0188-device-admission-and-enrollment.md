# ADR 0188 — Nhận thiết bị và đăng ký bằng mã

Status: Chấp nhận, đang áp dụng.
Gom từ: 0008, 0049, 0072, 0073, 0074.

## Quyết định

1. **Mô hình tin cậy là mạng nội bộ.** `auth.token` là token chung tùy chọn cho Voice. Device ID và Client ID là metadata, không phải bằng chứng danh tính. OTA trả token này, nên OTA không phải ranh giới bảo mật. Ra Internet cần WSS, reverse proxy hoặc VPN và bật token.
2. **Admission luôn qua database.** Không có chế độ tắt database. Thiết bị hoặc Agent bị tắt nhận 403. Database, profile hoặc runtime không dùng được thì 503 trước khi upgrade. Không có đường dự phòng bỏ qua admission.
3. **Thiết bị lạ vào Enrollment Session** khi bật đăng ký qua WebSocket; tắt thì nhận 403. Session này có giới hạn kết nối riêng, chỉ hiển thị và đọc mã sáu chữ số, và không dùng Agent, provider, MCP hay lịch sử.
4. **Nhận mã là một transaction** `BEGIN IMMEDIATE`: tạo đúng một Device, tiêu mã và ghi audit. TTL được kiểm tra lúc cấp, lúc nhận và lúc hỏi trạng thái, không dựa vào bộ dọn.
5. Nhận mã xong, server báo và đóng kết nối 1000. Thiết bị phải nối lại mới vào Voice; socket chờ không được nâng cấp thành Voice.
6. Chế độ `ota` giữ hợp đồng cũ: OTA trả mã kích hoạt, không trả địa chỉ WebSocket.
7. Âm thanh đọc mã là file ghi sẵn, kiểm tra lúc start. Thiếu file thì nhóm cài đặt đăng ký về mặc định và web báo lý do ([ADR 0193](0193-admin-api-auth-and-system-settings.md)).
8. **Studio Assistant** là một Device `web_assistant` duy nhất. Nó dùng vé một lần do Admin cấp và kiểm tra Origin, không dùng token chung hay mã đăng ký. Sau admission nó dùng chung Voice Session.

## Lựa chọn đã loại

- Credential riêng cho từng thiết bị: firmware hiện có không giữ được, và mô hình LAN chưa cần.
- Tự đăng ký mọi thiết bị lạ: ai trong mạng cũng dùng được Agent.

## Hệ quả

- Người trong LAN biết Device ID có thể giả thiết bị đó. Dữ liệu theo Device (Reminder, Memory) không được coi là bí mật với người cùng mạng.
