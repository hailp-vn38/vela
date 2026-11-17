# 04: OTA và API web trả credential từ cấu hình; bỏ `/mqtt/auth/*`

**What to build:** Device đã đăng ký và tab Web Assistant nhận thông tin kết nối lấy từ cấu hình. Toàn bộ cơ chế HMAC và endpoint xác thực cho broker bị xoá.

**Blocked by:** 02: Cấu hình `[device_push]` mới và validation.

Status: ready-for-agent

Spec: [device-push-static-credentials](../spec.md) (mục "Module `DevicePush`" và "Bỏ endpoint xác thực của broker")

- [ ] `services/device_push/mod.rs`: `credentials_for_ota` và `web_credentials` lấy `username`/`password` từ `client_username`/`client_password`; `endpoint` từ `endpoint` (OTA) và `web_endpoint` (web). `client_id`, `topic`, `keepalive`, `presence` giữ nguyên.
- [ ] Xoá khoá HMAC, `SERVICE_USERNAME`, `SERVICE_KEY_LABEL`, `PASSWORD_VERSION`, `device_password`, `service_password`, `authenticate`, `authorize_topic`, `is_presence_publish`, `BrokerClient`, `TopicAccess`, `unhex`, hằng `WEB_ENDPOINT`, và phụ thuộc `ring` nếu không còn ai dùng.
- [ ] Xoá `app/mqtt_auth.rs` và ba route trong `app/mod.rs`.
- [ ] Cập nhật doc comment đầu module: module còn hai việc (cấp thông tin kết nối, gửi Wake Signal) cộng nhận Presence Beat.
- [ ] Sửa hoặc xoá test bị ảnh hưởng: `services/device_push/tests.rs`, `tests/device_push/auth.rs`, `tests/device_push/ota.rs`, `tests/device_push/harness.rs`, `tests/admin_api/harness.rs`.
- [ ] Test: OTA và web credential trả đúng giá trị cấu hình; Device bị chặn, chưa đăng ký, hoặc Device Push tắt thì không có khối `push`; `POST /mqtt/auth/user` trả 404 khi Device Push bật.
- [ ] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments
