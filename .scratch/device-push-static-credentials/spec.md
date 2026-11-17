# Device Push Channel: thông tin kết nối broker lấy từ cấu hình

Status: ready-for-human

Liên quan: [ADR 0145](../../docs/adr/0145-device-push-channel-mqtt-wake-signal.md) (Device Push Channel), [ADR 0150](../../docs/adr/0150-device-presence-through-device-push-channel.md) (Device Presence), spec [device-push-wake](../device-push-wake/spec.md), spec [device-presence](../device-presence/spec.md), [hướng dẫn cài đặt MQTT](../../docs/device-push-mqtt-setup.md). Quyết định của thay đổi này được ghi thành ADR 0153 trong ticket 01.

## Problem Statement

Bật Device Push Channel hiện bắt buộc phải có Mosquitto chạy plugin `mosquitto-go-auth`. Broker không giữ danh sách user: mỗi lần client kết nối hoặc chạm vào một topic, broker gọi HTTP về `/mqtt/auth/*` của server. Mật khẩu của từng Device và của tài khoản `vela-server` được sinh bằng HMAC từ `VOICE_DEVICE_PUSH_SECRET`.

Thiết kế này gây ra mấy vấn đề:

- Không dùng được broker được quản lý sẵn (HiveMQ Cloud, EMQX Cloud…), vì các dịch vụ đó không gọi HTTP về server để hỏi quyền.
- Broker phải gọi được tới server. Khi server chạy native trên một máy cá nhân (macOS, không Docker), việc này cần mở cổng hoặc dùng mạng compose.
- Plugin `mosquitto-go-auth` không có trên Homebrew, phải tự build, và repository của plugin đã bị archive từ 2025-06-08.
- Server kết nối broker bằng TCP thuần (`rumqttc` với `default-features = false`), nên không nối được tới broker bắt buộc TLS.

## Solution

Người vận hành tự quản lý tài khoản trên broker. Server chỉ làm hai việc:

1. **Đọc thông tin kết nối từ cấu hình**: tài khoản server dùng để publish Wake Signal và subscribe Presence Beat, và một tài khoản dùng chung cho mọi client.
2. **Gửi thông tin kết nối cho client**: khối `push` trong OTA (firmware) và API credential của Web Assistant giữ nguyên format, nhưng `username` và `password` lấy từ cấu hình thay vì sinh bằng HMAC.

Server kết nối broker được cả `mqtt://` lẫn `mqtts://` (TLS). Topic theo Device Key, payload Wake Signal và Presence Beat không đổi. Firmware không phải sửa.

Cơ chế HMAC, tài khoản dịch vụ dẫn xuất và các endpoint `/mqtt/auth/*` bị bỏ hẳn. Không giữ hai chế độ song song.

## User Stories

1. As a người vận hành, I want trỏ server tới HiveMQ Cloud chỉ bằng cấu hình, so that tôi không phải tự chạy broker.
2. As a người vận hành, I want chạy server native trên macOS mà broker không cần gọi ngược về server, so that tôi không phải mở cổng cho broker.
3. As a người vận hành, I want server kết nối broker qua TLS bằng `mqtts://`, so that tôi dùng được broker bắt buộc TLS.
4. As a người vận hành, I want mật khẩu broker đặt bằng biến môi trường, so that không có bí mật nào trong file cấu hình.
5. As a người vận hành, I want server từ chối khởi động với thông báo rõ khi cấu hình Device Push còn khoá cũ hoặc thiếu khoá mới, so that tôi biết phải sửa gì khi nâng cấp.
6. As a người vận hành, I want tài khoản của server và tài khoản của client tách riêng, so that tôi phân quyền topic khác nhau cho từng bên trên broker.
7. As a người vận hành, I want Mosquitto trong Docker chạy bằng image chuẩn với file mật khẩu và ACL tĩnh, so that tôi không phụ thuộc plugin đã bị archive.
8. As a người vận hành, I want tài liệu có cấu hình mẫu cho HiveMQ Cloud và cho Mosquitto, so that tôi làm theo được từ đầu đến cuối.
9. As a nhà phát triển firmware, I want khối `push` trong OTA giữ nguyên tên trường, so that firmware đang chạy không phải cập nhật.
10. As a nhà phát triển firmware, I want `endpoint` có cổng 8883 thì firmware bật TLS như hiện nay, so that Device kết nối được HiveMQ Cloud.
11. As a người dùng Web Assistant, I want Floating Chat nhận Wake Signal qua WebSocket của broker bên ngoài, so that lời nhắc vẫn đến khi dùng HiveMQ Cloud.
12. As a người dùng Web Assistant, I want cấu hình proxy same-origin `/mqtt-ws` vẫn chạy như cũ, so that deployment hiện tại không gãy.
13. As a chủ Device, I want server bỏ qua Presence Beat của Device bị chặn, chưa đăng ký hoặc là Web Assistant, so that việc bỏ ACL ở broker không cho phép giả mạo các Device đó.
14. As a Admin, I want chặn một Device thì Device đó không còn nhận được thông tin kết nối mới qua OTA, so that hành vi chặn vẫn có tác dụng ở mức OTA.
15. As a nhà phát triển server, I want một module duy nhất sở hữu quy ước topic và thông tin kết nối, so that OTA, API web và client broker không lệch nhau.

## Implementation Decisions

### Cấu hình `[device_push]`

Giữ cấu trúc phẳng như hiện nay (struct có `deny_unknown_fields`):

```toml
[device_push]
enabled = true
keepalive_seconds = 60
presence_interval_seconds = 60

# Server tự kết nối broker
broker_url = "mqtts://xxxx.s1.eu.hivemq.cloud:8883"   # mqtt://host:port hoặc mqtts://host:port
broker_username = "vela-server"
# broker_password: VOICE_DEVICE_PUSH_BROKER_PASSWORD

# Gửi cho client
endpoint = "xxxx.s1.eu.hivemq.cloud:8883"             # firmware: host:port
web_endpoint = "wss://xxxx.s1.eu.hivemq.cloud:8884/mqtt"   # mặc định "/mqtt-ws"
client_username = "vela-device"
# client_password: VOICE_DEVICE_PUSH_CLIENT_PASSWORD
```

- `broker_password` và `client_password` là `SecretString`. Đọc được từ TOML nhưng tài liệu chỉ hướng dẫn đặt qua biến môi trường. Biến môi trường ghi đè TOML khi khác rỗng.
- Khi `enabled = true`, bắt buộc có `broker_url`, `broker_username`, `broker_password`, `endpoint`, `client_username`, `client_password`. Thiếu thì validation thất bại khi khởi động.
- `broker_url` chấp nhận `mqtt://host:port`, `mqtts://host:port`, hoặc `host:port` (coi như `mqtt://`). Scheme khác hoặc không có cổng thì thất bại khi khởi động.
- `web_endpoint` là đường dẫn same-origin (bắt đầu bằng `/`) hoặc URL tuyệt đối `ws://`/`wss://`. Mặc định `/mqtt-ws`.
- `client_username` không được trùng `broker_username`. Hai tài khoản phải tách để broker phân quyền riêng.
- Khoá cũ `secret` bị từ chối nhờ `deny_unknown_fields`. Nếu biến `VOICE_DEVICE_PUSH_SECRET` còn được đặt, server ghi một cảnh báo nói biến này không còn tác dụng và chỉ tới hai biến mới. Không làm khởi động thất bại vì biến môi trường thừa.
- `keepalive_seconds` và `presence_interval_seconds` giữ nguyên quy tắc hiện tại.

### Module `DevicePush`

- `PushCredentials` giữ nguyên các trường: `endpoint`, `client_id`, `username`, `password`, `keepalive`, `topic`, `presence`.
- `credentials_for_ota`: `username`/`password` lấy từ `client_username`/`client_password`, `endpoint` lấy từ `endpoint`. `client_id` vẫn là `vela-<device_key>`, `topic` vẫn là topic `signal` của Device.
- `web_credentials`: giống trên nhưng `endpoint` là `web_endpoint`, `client_id` vẫn là `vela-web-<tab_id>`.
- Bỏ: khoá HMAC, `SERVICE_USERNAME`, `SERVICE_KEY_LABEL`, `device_password`, `service_password`, `authenticate`, `authorize_topic`, `is_presence_publish`, `BrokerClient`, `TopicAccess`, `unhex`. Quy tắc "Device ID `vela-server` không nhận credential" cũng bỏ vì không còn tài khoản dịch vụ dẫn xuất từ Device ID.
- Client broker của server đăng nhập bằng `broker_username`/`broker_password`.

### Client broker của server

- Bật feature TLS của `rumqttc` (`use-rustls`), dùng kho chứng chỉ gốc hệ thống hoặc `webpki-roots`. Chọn một trong hai trong ticket 03 và ghi lý do.
- `mqtts://` dùng TLS với SNI và xác thực chứng chỉ theo host trong URL. Không có tuỳ chọn bỏ qua xác thực chứng chỉ.
- `mqtt://` giữ hành vi TCP thuần như hiện nay.
- Broker không kết nối được thì không làm khởi động thất bại, giữ nguyên hành vi hiện tại (client tự kết nối lại, Device Presence về `unknown`).

### Bỏ endpoint xác thực của broker

- Xoá `app/mqtt_auth.rs` và ba route `/mqtt/auth/user`, `/mqtt/auth/superuser`, `/mqtt/auth/acl`.

### Presence Beat khi broker không còn ACL theo Device

Broker giờ chỉ phân quyền theo wildcard, nên bất kỳ client nào có credential dùng chung đều publish được lên topic presence của Device khác. Server bù lại ở phía nhận:

- Chỉ nhận Presence Beat từ Device Key của Device **đã đăng ký** (không bị chặn) và **là Device vật lý**. Các trường hợp khác bị bỏ qua, ghi log ở mức debug và có giới hạn tần suất.
- Chỉ mục Device Key dùng cho việc nhận beat phải phản ánh trạng thái chặn và loại Device. Chặn một Device thì beat của nó bị bỏ qua ngay sau lần làm mới chỉ mục kế tiếp, không cần khởi động lại.

Rủi ro còn lại (chấp nhận, ghi trong ADR 0153): client có credential dùng chung vẫn có thể giả Presence Beat cho một Device đã đăng ký, đọc Wake Signal của Device khác, hoặc chiếm `client_id` của Device khác. Wake Signal không mang nội dung Reminder. Người vận hành giảm rủi ro bằng phân quyền topic trên broker (mẫu trong tài liệu) và bằng cách đổi `client_password` khi nghi lộ.

### Web Assistant

- `pushChannel.ts` hiện luôn ghép `endpoint` với origin của trang rồi đặt giao thức theo `http:`/`https:` của trang. Đổi thành: endpoint bắt đầu bằng `ws://` hoặc `wss://` thì dùng nguyên văn; còn lại giữ cách ghép same-origin hiện tại.

### Mosquitto trong Docker

- Đổi image sang `eclipse-mosquitto:2` (ghim phiên bản cụ thể), bỏ `auth_plugin` và thư mục `auth.d/`.
- Dùng `password_file` và `acl_file`. ACL mẫu:
  - `broker_username`: write `vela/v1/devices/+/signal`, read `vela/v1/devices/+/presence`.
  - `client_username`: read `vela/v1/devices/+/signal`, write `vela/v1/devices/+/presence`.
- `scripts/prod-init.sh` sinh hai mật khẩu, ghi vào `docker/secrets.env` và tạo `password_file` bằng `mosquitto_passwd` chạy trong container. Không ghi mật khẩu dạng rõ vào file cấu hình Mosquitto.
- `compose.dev-push.yaml` không còn cần `extra_hosts: server:host-gateway`.

## Testing Decisions

- Test kiểm hành vi nhìn thấy từ bên ngoài: phản hồi OTA, phản hồi API credential của web, lỗi validation khi khởi động, trạng thái Device Presence sau khi bơm bản tin.
- Config: đủ khoá thì hợp lệ; thiếu từng khoá bắt buộc thì thất bại; `broker_url` sai scheme hoặc thiếu cổng thì thất bại; `client_username` trùng `broker_username` thì thất bại; khoá `secret` cũ thì thất bại; biến môi trường ghi đè mật khẩu. Prior art: `config/validation_tests.rs`.
- OTA và web credential: trả đúng `username`/`password`/`endpoint` từ cấu hình; Device bị chặn, chưa đăng ký, hoặc Device Push tắt thì không có khối `push`. Prior art: `tests/device_push/ota.rs`.
- Route `/mqtt/auth/*` không còn tồn tại (404) khi Device Push bật.
- Presence ingest: beat của Device vật lý đã đăng ký được nhận; beat của Device bị chặn, chưa đăng ký, Web Assistant, hoặc Device Key lạ bị bỏ qua; chặn một Device rồi làm mới chỉ mục thì beat sau đó bị bỏ qua. Prior art: `app/device_presence_ingest_tests.rs`.
- Client TLS: test phân tích `broker_url` ra host, cổng và có TLS hay không. Kết nối TLS thật được kiểm ở ticket nghiệm thu.
- Web: test `pushChannel` với endpoint same-origin, `ws://` và `wss://` tuyệt đối.
- Docker: cập nhật `scripts/tests/test_mosquitto_compose.py` và `scripts/docker/mqtt-broker-smoke.sh` cho file mật khẩu và ACL tĩnh.
- Mọi test server chạy qua `scripts/agent-test.sh`, test mục tiêu trước rồi mới toàn workspace.

## Out of Scope

- Tạo credential riêng cho từng Device qua API quản trị của HiveMQ Cloud hoặc broker khác.
- Giữ chế độ HMAC song song với chế độ cấu hình tĩnh.
- Client certificate (mTLS) cho server hoặc Device.
- Tuỳ chọn bỏ qua xác thực chứng chỉ TLS.
- Đổi format topic, payload Wake Signal hay Presence Beat.
- Sửa firmware, trừ khi nghiệm thu phát hiện bundle chứng chỉ thiếu CA của broker.

## Further Notes

- Firmware đã đọc `endpoint`, `username`, `password` và `topic` từ OTA, và tự bật TLS khi cổng là 8883. Bundle chứng chỉ của ESP-IDF được bật (`CONFIG_MBEDTLS_CERTIFICATE_BUNDLE_*` trong `firmware/esp32/sdkconfig.defaults`). Ticket nghiệm thu kiểm chứng kết nối thật tới HiveMQ Cloud.
- HiveMQ Cloud: MQTT/TLS cổng 8883, WebSocket/TLS cổng 8884 với đường dẫn `/mqtt`. Cần kiểm lại trên console khi nghiệm thu.
- Thứ tự ticket: 01 trước; 02 sau 01; 03 và 04 sau 02, chạy song song được; 05 sau 04; 06 độc lập; 07 sau 04; 08 sau 02 và 07; 09 sau cùng.

## Comments

- 2026-11-17 — Implementation tickets 01–08 đã hoàn tất trên integration branch `feat/device-push-static-credentials`; review hai trục đã xử lý. Ticket 09 còn `ready-for-human`, nghiệm thu HiveMQ/ESP32 là `NOT_RUN`.
