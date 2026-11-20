# 03 — VoiceSession sở hữu vòng đời, reminder và close

Status: resolved
Type: task
Blocked by: 02

## Bối cảnh
Review mục 3.1, 3.6, 3.8. Bất biến V3.

## Việc cần làm
- Tách khỏi `handle_socket`: dựng lanes + actor + writer + reminder + registry thành `VoiceSession::open`, teardown thành `VoiceSession::close`.
- Reminder: một adapter `SessionReminders` (worker, route event, on_session_closed) thay cho code rải trong reader loop.
- Revoked: chỉ actor phát Close(1008).

## Xong khi
handle_socket chỉ còn hello + vòng đọc frame; ws_protocol, web_assistant, device_push, lifecycle tests xanh.

## Comments

- Xong. `app/transport/websocket/voice_session.rs` có `VoiceSession::open/end/end_idle/on_text/on_binary/close`, cùng hai module nội bộ `SessionReminders` và `DeviceRegistration`. Thứ tự teardown V3 được ghi ở module doc. `handle_socket` chỉ còn handshake và vòng đọc frame.
- Mục 3.8 (Revoked) cố ý giữ nguyên hành vi: transport đẩy `Close(1008)` thẳng vào lane urgent vì revocation không được chờ khi mailbox đầy. Quyết định này giờ chỉ nằm ở `VoiceSession::end` và có comment giải thích.
- Package test PASS.
