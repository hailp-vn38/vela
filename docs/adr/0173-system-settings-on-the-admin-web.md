# ADR 0173 — Cài đặt hệ thống nằm trên Admin web, không nằm trong file config

Status: Chấp nhận, đã triển khai, 2026-12-22.
Tiếp nối [ADR 0171](0171-web-managed-models-and-providers.md) và [ADR 0172](0172-background-agents-use-server-default-llm.md).

## Context

File config trộn hai loại giá trị: thứ gắn với máy chạy server (địa chỉ, bí mật, đường dẫn, giới hạn kỹ thuật) và cách server hoạt động (bật tính năng, giới hạn hội thoại, đăng ký thiết bị). Loại thứ hai được đổi thường xuyên, nhưng mỗi lần đổi phải sửa file trên máy chủ.

## Decision

1. Bảy nhóm cài đặt lưu trong bảng một dòng `system_settings`, sửa ở **Hệ thống → Cài đặt hệ thống** hoặc `PUT /api/admin/system/settings/{section}` với `If-Match`:

   | Nhóm | Có hiệu lực |
   | --- | --- |
   | `conversation`, `speaker`, `device_enrollment` | Phiên hoặc yêu cầu mới, không cần restart |
   | `device_push`, `browser`, `history`, `features` | Sau khi restart; web báo nhóm nào đang chờ |

2. Bảng chỉ chứa nhóm đã lưu. Nhóm chưa lưu dùng mặc định trong mã.
3. Khóa đã chuyển mà còn trong file thì server dừng và liệt kê tất cả. Không có thứ tự ưu tiên giữa file và web, nên không có giá trị nào bị bỏ qua âm thầm. Giá trị cũ không tự chuyển sang DB.
4. Nhóm đã lưu nhưng không hợp lệ lúc khởi động thì bị bỏ qua: server chạy bằng mặc định của nhóm đó, ghi cảnh báo, và web hiện ở `rejected_sections`. Nếu dừng server thì không còn web để sửa. Nhóm hợp lệ nhưng không khởi tạo được cũng vậy: thiếu âm thanh đọc mã thì `device_enrollment` về mặc định; agent nền không khởi tạo được thì chỉ agent nền tắt, các tính năng khác trong `features` vẫn chạy. Lưu lại nhóm thì nhóm đó hết bị báo trong `rejected_sections`.
5. Hai mật khẩu Device Push được mã hóa bằng khóa credential và không bao giờ được trả về. `VOICE_DEVICE_PUSH_BROKER_PASSWORD` và `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` vẫn dùng được và thắng giá trị đã lưu, vì `install.sh` dùng chung chúng với broker.
6. `VOICE_INFERENCE_API_ENABLED` hết tác dụng; còn đặt thì server ghi cảnh báo.
7. Địa chỉ, bí mật, đường dẫn, hàng đợi, worker, timeout, số luồng ONNX, số LLM/TTS song song và trần RAM ở lại file. `config.example.toml` liệt kê mọi khóa của file kèm giải thích; test đối chiếu danh sách khóa và mặc định với mã.
8. `features.orchestrator` là công tắc duy nhất của agent nền. Công tắc tạm dừng riêng ở `/jobs/settings/runtime` bị bỏ vì chỉ chặn được một số đường tạo việc.
9. Trang cài đặt có nút **Khởi động lại server** (`POST /api/admin/system/restart`, trả `202`). Server tắt theo đúng trình tự như khi nhận SIGTERM rồi tự chạy lại trong cùng tiến trình (`exec`), nên không cần Docker hay trình quản lý tiến trình bật lại. `boot_id` trong `GET /api/admin/system/settings` đổi sau mỗi lần khởi động để web biết server mới đã chạy.

## Consequences

- Nâng cấp: xóa các khóa được nêu trong thông báo lỗi, khởi động, nhập lại giá trị trên web, rồi restart nếu có nhóm cần restart.
- Cài mới: mọi tính năng trong nhóm `features` đều tắt, kể cả agent nền (file mẫu cũ bật sẵn).
- Database Backup Bundle không chứa bảng này; sao chép file DB thì có.
