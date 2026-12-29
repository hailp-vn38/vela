# ADR 0192 — Database, credential, riêng tư và sao lưu

Status: Chấp nhận, đang áp dụng.
Gom từ: 0024, 0048, 0055, 0057, 0061, 0063, 0064, 0070, 0083, 0131.

## Quyết định

### Database

1. SQLite là bắt buộc. Mở file, PRAGMA và migration phải xong trước khi bind; lỗi thì server không chạy.
2. Migration chỉ tiến. Database mới hơn binary thì dừng với `database_schema_incompatible`. Lùi phiên bản nghĩa là khôi phục bản sao lưu tương thích.
3. Chờ khóa chỉ bằng `busy_timeout` (mặc định 5 giây). Ứng dụng không tự thử lại transaction. Quá hạn thì API trả 503.
4. `SessionActor` không chờ SQLite. Transaction không chờ việc bên ngoài.

### Credential

5. Credential của provider, MCP, tài khoản gateway và kênh thông báo nhập qua Admin, lưu mã hóa, gắn với khóa của tài nguyên. API chỉ nhận vào, không bao giờ trả ra; chỉ có metadata đã che.
6. Runtime và session giữ bản credential lúc bắt đầu. Đổi credential không sửa runtime đang chạy.
7. Khóa mã hóa nằm ngoài database. Mất khóa thì credential đã lưu không đọc được.

### Riêng tư

8. Log và telemetry chỉ có metadata: không có audio, transcript, prompt, tham số hay kết quả tool, Device ID gốc hoặc secret.
9. Lưu transcript mặc định tắt, bật ở nhóm `history` của cài đặt hệ thống, giữ từ 1 đến 365 ngày. Chỉ lưu câu của người dùng và câu trả lời đã phát xong. Ghi lỗi thì bỏ bản ghi, không ảnh hưởng hội thoại.
10. Ngoại lệ có chủ đích được lưu nội dung: Memory Fact, hội thoại Wiki Chat và lịch sử Task.

### Xóa

11. Xóa cứng tài nguyên cấu hình cần `If-Match` và chỉ thành công khi không còn liên kết hay lịch sử. Còn thì trả 409 `*_in_use`. Không tự gỡ liên kết.
12. Transcript chỉ bị xóa qua lệnh purge, với đúng một phạm vi, và qua thời hạn lưu.

### Sao lưu

13. Server tự sao lưu mỗi ngày vào `data/backups/<ngày>/` và giữ 7 bản. Mỗi bản gồm database server, `orchestrator.db`, `news.sqlite`, `agent_settings.json` và `knowledge_mcp_settings.json`. Khôi phục bằng lệnh con `restore-database` khi server đã dừng.
14. Admin còn xuất được hai định dạng: bundle `.json` theo khóa nghiệp vụ và snapshot `.db` bằng `VACUUM INTO`. Cả hai nhập trực tuyến trong một transaction, có bước xem trước và ghi audit. Nhập không thay file database đang mở.
15. Credential trong bản sao lưu vẫn mã hóa. Khác khóa thì có tùy chọn xóa phần không đọc được.
16. Nhập trực tuyến không gồm: mật khẩu Admin, cài đặt hệ thống, provider mặc định, key và alias của Inference API, audit, dữ liệu crawl, hội thoại wiki, tiến độ thu thập nguồn, usage, Task và tin tức. Cần cả những phần đó thì dùng bản sao lưu hằng ngày.
17. Vault Wiki, Memory Vault, model, firmware và khóa mã hóa không nằm trong bản sao lưu nào. Người vận hành sao lưu riêng.

## Lựa chọn đã loại

- Credential chỉ qua biến môi trường: mỗi tài nguyên mới phải sửa deployment.
- Thay file database khi server đang chạy: hỏng WAL và dùng lại phiên bản provider cũ.

## Hệ quả

- Không ghép được `orchestrator.db` cũ với database đã nhập ở máy khác, vì id Device có thể đổi.
