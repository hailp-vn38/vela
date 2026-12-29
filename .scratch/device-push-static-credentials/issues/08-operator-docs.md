# 08: Tài liệu vận hành: HiveMQ Cloud, Mosquitto và chạy native

**What to build:** Người vận hành làm theo tài liệu là bật được Device Push Channel với HiveMQ Cloud hoặc Mosquitto, kể cả khi server chạy native trên macOS.

**Blocked by:** 02: Cấu hình `[device_push]` mới và validation; 07: Mosquitto trong Docker dùng file mật khẩu và ACL tĩnh.

Status: resolved

Spec: [device-push-static-credentials](../spec.md)

- [ ] Viết lại `docs/operations/device-push-mqtt.md`: sơ đồ kết nối mới (broker không gọi về server), bảng khoá cấu hình, hai biến môi trường, ghi chú nâng cấp từ `VOICE_DEVICE_PUSH_SECRET`.
- [ ] Thêm mục HiveMQ Cloud: tạo cluster, tạo hai credential, phân quyền topic theo wildcard, giá trị `broker_url`/`endpoint`/`web_endpoint` mẫu (8883 và `wss://…:8884/mqtt`).
- [ ] Thêm mục Mosquitto (Docker profile `push`) theo ticket 07.
- [ ] Mục rủi ro: nêu ngắn gọn rủi ro credential dùng chung và cách giảm, dẫn tới ADR 0153.
- [ ] `README.md`: cập nhật phần Device Push và ghi chú server chạy native không cần Docker khi dùng broker bên ngoài.
- [ ] Kiểm mọi đường dẫn và tên khoá khớp code sau ticket 02–07.

## Comments

- 2026-11-17 — Hoàn tất trong integration branch `feat/device-push-static-credentials`; commit 25586e04, 2cff9059, beabadb8. Hướng dẫn HiveMQ/Mosquitto/native đã cập nhật, có link docs HiveMQ chính thức và các bước xoay password Docker. Link check và diff-check đạt.
