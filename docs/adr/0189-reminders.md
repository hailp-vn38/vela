# ADR 0189 — Reminder thuộc thiết bị, bền vững và cần xác nhận đã phát

Status: Chấp nhận, đang áp dụng ở server. Firmware cache lịch và đánh thức từ Deep Sleep chưa làm.
Gom từ: 0087, 0089, 0090, 0091.

## Quyết định

### Dữ liệu và lịch

1. Reminder thuộc đúng một Device và nằm trong database server. Đổi Agent không chuyển hay xóa Reminder. Lịch chỉ một lần; lịch lặp thuộc schedule của agent nền ([ADR 0194](0194-background-tasks-orchestrator.md)).
2. Một điều phối viên dùng chung cho Admin API, tool thoại, WebSocket và scheduler. Mọi thay đổi và tăng Schedule Revision nằm cùng transaction. Khóa mutation cho phép gửi lại an toàn.
3. Mỗi process có một scheduler theo sự kiện: ngủ tới hạn kế tiếp và thức khi lịch đổi, thiết bị nối hoặc lượt nói kết thúc.

### Phát và xác nhận

4. Reminder chỉ `completed` khi client gửi `reminder.played` sau khi loa đã phát hết. Writer gửi xong là chưa đủ.
5. Claim có hai bước: giữ chỗ ngắn, rồi khi actor nhận phát mới tính một lần thử. Tối đa 3 lần, chờ 5, 15 rồi 60 giây. Quá hạn 24 giờ thì hết hiệu lực.
6. Reminder phát qua Direct Speech của session đang mở và không cắt lời.
7. Thiết bị không có session thì được gọi dậy bằng Wake Signal ([ADR 0190](0190-device-push-presence-and-firmware.md)).

### Đồng bộ

8. Server gửi snapshot tối đa 64 mục, có revision và token. Client chỉ xác nhận sau khi đã lưu bền. Snapshot chỉ có id, thời điểm và revision, không có nội dung. Firmware không tự phát nội dung cache.

### Quyền

9. Bốn tool `server_create_reminder`, `server_list_reminders`, `server_update_reminder`, `server_cancel_reminder` cần `reminders_enabled` của Agent, mặc định tắt, và được kiểm tra lại trước mỗi lần chạy.
10. Thiết bị đích do server gắn theo session, không lấy từ LLM. Studio Assistant phải chọn thiết bị đích; lựa chọn hết hạn sau 15 phút.
11. Model chỉ được khẳng định đã đặt lịch sau khi database commit.

## Lựa chọn đã loại

- Coi `tts:stop` là đã phát: chỉ chứng minh server đã gửi.
- Một timer cho mỗi Reminder, hoặc quét mỗi giây: tốn tài nguyên và khó đúng sau restart.

## Hệ quả

- Client không hỗ trợ xác nhận thì Reminder của nó hết lượt thử, không được tính là hoàn thành.
