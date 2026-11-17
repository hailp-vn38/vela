# 07: Mosquitto trong Docker dùng file mật khẩu và ACL tĩnh

**What to build:** Profile `push` chạy image Mosquitto chuẩn với tài khoản và ACL tĩnh khớp hai tài khoản trong cấu hình server, không còn plugin `mosquitto-go-auth`.

**Blocked by:** 04: OTA và API web trả credential từ cấu hình; bỏ `/mqtt/auth/*`.

Status: resolved

Spec: [device-push-static-credentials](../spec.md) (mục "Mosquitto trong Docker")

- [ ] `compose.yaml`: đổi `VELA_MOSQUITTO_IMAGE` mặc định sang `eclipse-mosquitto` với phiên bản 2.x cụ thể; mount `password_file` và `acl_file` thay cho `auth.d/`.
- [ ] `docker/mosquitto/mosquitto.test.conf` và `mosquitto.prod.conf`: bỏ `auth_plugin`/`auth_opt_*`, thêm `password_file`, `acl_file`, giữ `allow_anonymous false`, giữ các listener hiện có (1883, 8883 TLS, 9001 WebSocket).
- [ ] Tạo ACL mẫu theo spec cho `vela-server` và `vela-device`. Xoá `docker/mosquitto/auth.d/`.
- [ ] `scripts/prod-init.sh`: sinh `VOICE_DEVICE_PUSH_BROKER_PASSWORD` và `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` vào `docker/secrets.env` nếu chưa có; tạo `password_file` bằng `mosquitto_passwd` chạy trong container. Không ghi đè mật khẩu đã có.
- [ ] `compose.dev-push.yaml`: bỏ `extra_hosts: server:host-gateway`; cập nhật chú thích đầu file.
- [ ] `docker/nginx.conf`: giữ `location = /mqtt-ws`; sửa chú thích nếu nhắc tới xác thực qua server.
- [ ] Xoá `scripts/docker/mqtt_auth_stub.py`; cập nhật `scripts/docker/mqtt-broker-smoke.sh` và `scripts/tests/test_mosquitto_compose.py`.
- [ ] Chạy smoke broker và test Python qua `scripts/agent-test.sh`, báo kết quả tóm tắt.

## Comments

- 2026-11-17 — Hoàn tất trong integration branch `feat/device-push-static-credentials`; commit b31ed0ed. Mosquitto 2.0.22, password_file và ACL tĩnh đã triển khai. Python/Compose đạt 14 test; broker smoke đạt; `bash -n` và diff-check đạt.
