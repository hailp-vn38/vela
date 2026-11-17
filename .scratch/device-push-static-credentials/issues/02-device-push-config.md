# 02: Cấu hình `[device_push]` mới và validation

**What to build:** Server đọc thông tin kết nối broker và thông tin gửi cho client từ `[device_push]`, mật khẩu từ biến môi trường, và từ chối khởi động khi cấu hình thiếu hoặc còn khoá cũ.

**Blocked by:** 01: ADR 0151 và cập nhật thuật ngữ.

Status: ready-for-agent

Spec: [device-push-static-credentials](../spec.md) (mục "Cấu hình `[device_push]`")

- [ ] `DevicePushConfig` (`crates/vela-server/src/config/mod.rs`): bỏ `secret`; thêm `broker_username`, `broker_password` (`SecretString`), `client_username`, `client_password` (`SecretString`), `web_endpoint` (mặc định `/mqtt-ws`). Giữ `enabled`, `endpoint`, `broker_url`, `keepalive_seconds`, `presence_interval_seconds`.
- [ ] Biến môi trường `VOICE_DEVICE_PUSH_BROKER_PASSWORD` và `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` ghi đè TOML khi khác rỗng (cạnh chỗ đọc `VOICE_DEVICE_PUSH_SECRET` hiện tại trong `config/validation.rs`).
- [ ] Bỏ đọc `VOICE_DEVICE_PUSH_SECRET`. Nếu biến này còn đặt, ghi `tracing::warn!` nói biến không còn tác dụng và nêu hai biến mới.
- [ ] `validate_device_push`: khi bật, bắt buộc đủ sáu khoá trong spec; `broker_url` có scheme `mqtt://`, `mqtts://` hoặc không scheme, và có cổng hợp lệ; `web_endpoint` bắt đầu bằng `/`, `ws://` hoặc `wss://`; `client_username != broker_username`. Bỏ kiểm độ dài `secret`.
- [ ] Đưa phần phân tích `broker_url` (host, cổng, TLS hay không) về một hàm dùng chung cho validation và client broker (ticket 03), để hai nơi không lệch nhau.
- [ ] Cập nhật `config.example.toml`, `docker/config.prod.example.toml`, `docker/secrets.env.example`. Không sửa `config.toml` và `docker/config.prod.toml` của người dùng.
- [ ] Test trong `config/validation_tests.rs` theo mục Testing Decisions của spec.
- [ ] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments
