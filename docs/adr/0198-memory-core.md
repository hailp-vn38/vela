# ADR 0198 — Memory Core: dữ kiện cá nhân theo thiết bị

Status: Chấp nhận, đang áp dụng.
Gom từ: 0119, 0135.

## Quyết định

1. Memory tách khỏi Wiki: vault riêng, index riêng, luật riêng. Nội dung wiki, suy luận hay kết quả Task không âm thầm thành Memory.
2. `MemoryCore` là đường đọc và ghi duy nhất, dùng chung cho Voice, Task và Admin.
3. Mỗi Device một phân vùng. Mặc định tắt: `features.memory` trên hệ thống và `memory_mode` (`off`, `read`, `read_write`) trên từng Device.
4. File Fact là nguồn sự thật. `MEMORY.md` được sinh từ các Fact đang hiệu lực; index dựng lại được.
5. Device ở `read_write` thì model tự quyết Nhớ, Sửa hay Quên theo lời người dùng. Bộ chặn secret và giới hạn kích thước luôn áp dụng.
6. Quên để lại dấu (tombstone) dạng HMAC, không chứa nội dung, để Fact không quay lại. Người dùng nói rõ muốn nhớ lại thì dấu được gỡ; sửa file bằng tay thì không.
7. Qua điểm commit thì thao tác luôn báo thành công; phần dọn còn dở để `reconcile` hoàn tất.
8. Vault của Device chỉ bị xóa sau khi xóa Device thành công.
9. Log không chứa nội dung Fact. Thư mục dùng hash thay cho Device ID.

## Lựa chọn đã loại

- Dùng chung engine wiki: tách từ không gấp được `đ`, và dễ lộ dữ kiện cá nhân qua tool wiki.
- Dò từ khóa để đoán ý định: từ chối cả lượt người dùng đã xác nhận, khiến model hỏi lặp vô hạn. Đã thử và gỡ.

## Hệ quả

- **Phân vùng theo Device không phải bảo mật.** Ai trong LAN biết Device ID có thể nghe được Memory của nó ([ADR 0188](0188-device-admission-and-enrollment.md)).
- Memory Vault không nằm trong bản sao lưu nào của server. Sao lưu tay phải gồm cả khóa tombstone trong `_deployment`.
