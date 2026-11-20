# 02 — SessionSpec thay 6 constructor và chuỗi with_*

Status: resolved
Type: task
Blocked by: 01

## Bối cảnh
Review mục 3.2.

## Việc cần làm
- Thêm hàm pure ghép cờ từ `ClientFeatures` + loại kết nối + config (`turn_status`, `tool_status`, `device_mcp`, `direct_metadata`, reminder registration) và unit test nó.
- `handle_socket` dùng hàm đó thay vì tự ghép biểu thức.
- Gom các tham số `with_*` mà handle_socket truyền thành một struct options; constructor test giữ API nhỏ.

## Xong khi
Luật ghép cờ có test riêng; handle_socket không còn biểu thức ghép cờ inline.

## Comments

- Xong phần luật ghép cờ. `session/features.rs` có `SessionFeatures::negotiate(ConnectionKind, &ClientFeatures)` và 5 unit test, thay cho `tool_status_enabled` và các biểu thức inline trong `handle_socket`. Phần gom các lệnh `with_*` chuyển sang ticket 03: `VoiceSession::open` sẽ là chỗ dựng duy nhất, nên không cần thêm một struct options trung gian.
