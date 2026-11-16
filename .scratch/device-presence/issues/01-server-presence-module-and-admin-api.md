# 01: Module `DevicePresence` và khối `presence` trên Admin API

**What to build:** Server có một module trả Device Presence từ các tín hiệu đã có (phiên mở, phiên đóng, Device gọi OTA), lưu "thấy lần cuối" xuống SQLite, và Admin API trả khối `presence` ở cả danh sách lẫn chi tiết Device.

**Blocked by:** không.

Status: resolved

Spec: [device-presence](../spec.md)

- [x] Viết ADR 0150 ghi các quyết định của spec (bốn giá trị presence, Presence Beat thay cho Last Will, Device được ghi topic presence của mình, sửa ADR 0145). Thêm "Device Presence" và "Presence Beat" vào `GLOSSARY.md`; sửa dòng `_Avoid_: online presence` ở mục Enrollment của `CONTEXT.md` để trỏ sang thuật ngữ mới.
- [x] Module `DevicePresence` trong `services/device/` với interface hai việc như spec: ghi nhận tín hiệu, trả presence của một tập Device. Đồng hồ và nơi lưu được truyền vào.
- [x] Interface nhận đủ mọi loại tín hiệu của spec ngay từ ticket này, kể cả Presence Beat, `paused`, mất và có lại nguồn nhịp, và áp đủ bốn bước của quy tắc presence. Ticket 04 chỉ nối nguồn tín hiệu vào.
- [x] `websocket/session.rs` báo phiên mở và đóng cho module tại đúng hai chỗ đang gọi `register` và `unregister`. Phiên bị thay thế bởi kết nối mới của cùng Device không làm Device rời `in_session`.
- [x] Handler OTA ghi nhận lần gọi của Device đã đăng ký như một tín hiệu cập nhật `last_seen_at`.
- [x] Migration thêm `last_seen_at` và `last_beat_at` (nullable, Unix mili giây) vào `devices`. `last_seen_at` đã có từ migration 0001; migration 0144 thêm `last_beat_at`. Backup và import mang theo hai cột.
- [x] Ghi `last_seen_at` ngay khi phiên đóng; các tín hiệu khác ghi tối đa một lần mỗi 5 phút cho mỗi Device. Không tăng `revision`, không sinh audit. Ghi lỗi chỉ ghi log.
- [x] `list_devices` và `get_device` trả `presence: { state, last_seen_at }` từ cùng một lời gọi module. `ws_online` giữ lại ở `get_device` và bằng `state == "in_session"`; `direct_tts_supported` không đổi.
- [x] Cập nhật `docs/api` nếu có mô tả phản hồi Device.
- [x] Test ở interface module với đồng hồ giả và adapter lưu trong bộ nhớ: mọi trường hợp liệt kê ở mục Testing Decisions của spec.
- [x] Test Admin API: danh sách và chi tiết trả cùng `presence` cho cùng Device; `last_seen_at` còn sau khi dựng lại module từ cùng database.
- [x] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments

- 2026-11-16 — Resolved on `feat/device-presence` (`91b5db6a`). Added ADR 0150, glossary/context terms, the DevicePresence module and SQLite adapter, migration 0144, OTA/session/API wiring, backup/import support, and API docs. `last_seen_at` already existed in migration 0001, so migration 0144 adds only `last_beat_at`.
- Passed: focused DevicePresence tests (including broker loss and `paused` → `in_session`), Admin API list/detail/session/restart test, backup/import timestamp test, `scripts/agent-test.sh check vela-server`, scoped rustfmt, and diff checks. The package gate exited 101 once in unrelated `transcript_archive::drop_policy::a_full_archive_queue_drops_one_record_and_never_the_turn`; its targeted rerun passed 1/1. Workspace rustfmt reports existing issues in `tests/device_push/auth.rs` and `tests/web_assistant.rs`; scoped formatting passed.
