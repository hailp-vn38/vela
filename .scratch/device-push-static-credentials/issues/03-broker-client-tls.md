# 03: Client broker của server hỗ trợ `mqtts://`

**What to build:** Server kết nối broker bắt buộc TLS (HiveMQ Cloud) bằng `broker_url = "mqtts://host:8883"` và đăng nhập bằng `broker_username`/`broker_password`.

**Blocked by:** 02: Cấu hình `[device_push]` mới và validation.

Status: resolved

Spec: [device-push-static-credentials](../spec.md) (mục "Client broker của server")

- [ ] Bật feature TLS của `rumqttc` trong `crates/vela-server/Cargo.toml`. Chọn nguồn chứng chỉ gốc (`rustls-native-certs` hay `webpki-roots`), ghi lý do vào Comments. Kiểm tra `Cargo.lock` không kéo thêm OpenSSL.
- [ ] `services/device_push/mqtt.rs`: dùng hàm phân tích `broker_url` từ ticket 02; `mqtts://` đặt `Transport::tls` với xác thực chứng chỉ theo host; `mqtt://` giữ TCP thuần.
- [ ] `BrokerLogin` lấy username/password từ cấu hình thay vì tài khoản dịch vụ dẫn xuất.
- [ ] Không thêm tuỳ chọn bỏ qua xác thực chứng chỉ.
- [ ] Lỗi TLS hoặc lỗi đăng nhập được ghi log với lý do, không lộ mật khẩu, và không làm khởi động thất bại.
- [ ] Test phân tích URL ra host, cổng, TLS. Kết nối thật để ticket 09.
- [ ] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước, rồi `scripts/agent-test.sh check vela-server`.

## Comments
- Chọn `rumqttc` `use-rustls` với `rustls-native-certs`: `Transport::tls_with_default_config()` nạp CA gốc từ trust store của hệ điều hành, phù hợp broker công khai như HiveMQ Cloud và native server trên macOS. `rumqttc` đưa hostname broker làm Rustls `ServerName`, nên SNI và xác thực tên chứng chỉ được giữ nguyên; không có đường bỏ xác thực. Không thêm crate OpenSSL.


- 2026-11-17 — Hoàn tất trong integration branch `feat/device-push-static-credentials`; commit 302d460d. MQTT TCP và MQTT TLS đã triển khai bằng rustls-native-certs. TLS targeted đạt 1/1, filter `mqtt_` đạt 3 lib + 1 integration, `check vela-server` đạt; Cargo.lock không có openssl/openssl-sys.
