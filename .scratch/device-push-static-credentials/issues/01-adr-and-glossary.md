# 01: ADR 0151 và cập nhật thuật ngữ

**What to build:** Ghi quyết định bỏ xác thực HMAC qua HTTP, chuyển sang thông tin kết nối broker lấy từ cấu hình, kèm rủi ro chấp nhận.

**Blocked by:** —

Status: resolved

Spec: [device-push-static-credentials](../spec.md) · [ADR 0145](../../../docs/adr/0145-device-push-channel-mqtt-wake-signal.md) · [ADR 0150](../../../docs/adr/0150-device-presence-through-device-push-channel.md)

- [ ] Tạo `docs/adr/0151-device-push-static-broker-credentials.md` theo mẫu các ADR hiện có: bối cảnh (broker được quản lý, server native, plugin bị archive, thiếu TLS), quyết định, hệ quả.
- [ ] Ghi rõ rủi ro chấp nhận: credential dùng chung cho phép đọc Wake Signal của Device khác, giả Presence Beat cho Device đã đăng ký, chiếm `client_id`. Ghi biện pháp giảm: ACL wildcard trên broker, lọc beat ở server, đổi `client_password`.
- [ ] Ghi phương án đã cân nhắc và bị loại: giữ hai chế độ; credential từng Device qua API của broker; extension HiveMQ gọi về `/mqtt/auth/*`.
- [ ] Đánh dấu ADR 0145 (phần xác thực và ACL) và ADR 0150 (phần ACL presence) là bị thay thế một phần bởi 0151, theo cách các ADR cũ trong repo đã làm.
- [ ] `GLOSSARY.md`: cập nhật **Device Push Channel** nếu định nghĩa nhắc tới broker của deployment; thêm thuật ngữ cho hai tài khoản (ví dụ **Broker Service Login** và **Push Client Login**) nếu cần để code và tài liệu dùng cùng tên. Theo `docs/agents/domain.md`.
- [ ] `CONTEXT.md:775`: thêm ADR 0151 và `.scratch/device-push-static-credentials/`.

## Comments

- 2026-11-17 — Hoàn tất trong integration branch `feat/device-push-static-credentials`; commit da0a724f. ADR 0151, ADR 0145/0150, glossary và CONTEXT được cập nhật; kiểm tra diff/whitespace đạt.
