# 03: Topic presence, phân quyền broker và khối `presence` trong OTA

**What to build:** Device đã đăng ký nhận topic và chu kỳ Presence Beat trong phản hồi OTA, và broker cho Device ghi lên đúng topic presence của nó.

**Blocked by:** 01: Module `DevicePresence` và khối `presence` trên Admin API (cần ADR 0150 và thuật ngữ).

Status: resolved

Spec: [device-presence](../spec.md) · [ADR 0145](../../../docs/adr/0190-device-push-presence-and-firmware.md)

- [x] `device_push` sở hữu tên topic `vela/v1/devices/{device_key}/presence` và việc nhận diện một topic presence hợp lệ, cạnh quy ước topic `signal` hiện có.
- [x] Cấu hình `[device_push]` thêm `presence_interval_seconds`, mặc định 60. Giá trị 0 tắt Presence Beat; giá trị từ 1 đến 14 làm validation thất bại lúc khởi động. Cập nhật `config.example.toml`.
- [x] `PushCredentials` có thêm khối con tuỳ chọn `presence: { topic, interval }`. Khối con vắng mặt khi chu kỳ bằng 0. Web Assistant Device không nhận khối con.
- [x] `authorize_topic`: Device được ghi lên topic presence của chính nó; không ghi được topic presence của Device khác, không ghi được topic `signal`. Quyền đọc và subscribe của Device không đổi.
- [x] `authorize_topic`: tài khoản dịch vụ được subscribe `vela/v1/devices/+/presence` và đọc mọi topic presence hợp lệ. Quyền ghi của nó vẫn chỉ gồm các topic `signal`.
- [x] Xác nhận theo tài liệu `mosquitto-go-auth` giá trị `acc` plugin gửi cho subscribe có wildcard và cho đọc từng bản tin; ghi kết quả vào Comments.
- [x] Khi chu kỳ bằng 0, mọi quyền mới ở trên bị từ chối.
- [x] Test OTA: có khối con khi bật; không có khi chu kỳ bằng 0, khi Device Push tắt, khi Device chưa đăng ký hoặc bị chặn.
- [x] Test phân quyền theo mẫu test `mqtt_auth` hiện có, gồm cả trường hợp Device bị chặn mất quyền ghi ở lần kiểm kế tiếp. Thông tin lấy từ OTA phải qua được endpoint phân quyền trong cùng một test.
- [x] Cập nhật `docs/operations/device-push-mqtt.md` với topic mới và mục cấu hình mới.
- [x] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments

- 2026-11-16 — Resolved on `feat/device-presence` (`86d1025e`). Added the presence topic and nested OTA grant, interval validation, Device/service ACL rules, and operator setup documentation.
- Plugin documentation: `MOSQ_ACL_SUBSCRIBE` (`acc=4`) is checked when a client requests a subscription; `MOSQ_ACL_READ` (`acc=1`) is checked for each delivered message. The service therefore needs `acc=4` for `vela/v1/devices/+/presence` and `acc=1` for each concrete `.../<device_key>/presence` topic. Source: [mosquitto-go-auth ACL access values](https://github.com/iegomez/mosquitto-go-auth/blob/master/README.md#acl-access-values), lines 512–536. The README says the repository was archived on 2025-06-08.
- Passed: `scripts/agent-test.sh targeted device_push vela-server` (22 tests), targeted `device_push_presence_interval` (1 test), targeted `web_credentials_share` (1 test), `scripts/agent-test.sh check vela-server`, and wrapper `git diff --check`. No live broker run; broker traffic measurement belongs to ticket 04.
