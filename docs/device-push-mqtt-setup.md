# Cài đặt MQTT cho Device Push Channel

Tài liệu vận hành cho [ADR 0145](adr/0145-device-push-channel-mqtt-wake-signal.md). MQTT chỉ mang Wake Signal; nội dung Reminder vẫn đi qua Voice Session. Tính năng tắt mặc định.

## 1. Các thành phần và đường kết nối

```
Device ──(OTA: endpoint, username, password, topic)──> server
Device ──MQTT: Presence Beat──> Mosquitto (8883 TLS hoặc 1883 thuần) ──HTTP──> server /mqtt/auth/*
server ──MQTT (mqtt://mosquitto:1883, mạng compose)──> Mosquitto
```

- **Mosquitto** (image `iegomez/mosquitto-go-auth`, đổi bằng `VELA_MOSQUITTO_IMAGE`) nằm trong profile compose `push`. Không bật profile thì không chạy broker.
- **Broker không giữ danh sách người dùng.** Mỗi lần kết nối hay truy cập topic, broker gọi HTTP về server (`/mqtt/auth/user`, `/mqtt/auth/superuser`, `/mqtt/auth/acl`). Trả 200 là cho phép, còn lại là từ chối. Cấu hình ở [auth.conf](../docker/mosquitto/auth.d/auth.conf); cache tắt để Device bị chặn mất quyền ở lần kiểm tra kế tiếp.
- **Server có hai vai:** trả lời câu hỏi xác thực của broker, và là client MQTT riêng (tài khoản `vela-server`) để publish Wake Signal.
- **Device** nhận thông tin kết nối từ khối `push` trong phản hồi OTA (chỉ Device đã đăng ký mới nhận được).

## 2. Cấu hình server

Trong `config.toml` (production: `docker/config.prod.toml`):

```toml
[device_push]
enabled = true
endpoint = "push.example.com:8883"    # host:port công khai mà Device kết nối tới
broker_url = "mqtt://mosquitto:1883"  # địa chỉ broker nhìn từ server
# secret: đặt bằng biến môi trường, xem dưới
keepalive_seconds = 60                # hợp lệ trong 10..=3600
presence_interval_seconds = 60        # 0 tắt Presence Beat; nếu bật phải >= 15
```

| Khoá | Ý nghĩa |
| --- | --- |
| `enabled` | Bật tính năng. Khi `true`, bắt buộc có `endpoint`, `broker_url` và `secret` từ 32 ký tự (thiếu hoặc quá ngắn thì server từ chối khởi động). |
| `endpoint` | Chuỗi `host:port` đưa cho Device trong OTA. Không có tiền tố `mqtt://`. |
| `broker_url` | Địa chỉ server dùng để nối broker; nhận `host:port` hoặc `mqtt://host:port`. Server nối không TLS qua mạng compose. |
| `secret` | Khoá gốc sinh mọi mật khẩu. Đặt qua `VOICE_DEVICE_PUSH_SECRET` trong `docker/secrets.env`, không ghi vào file config. |
| `keepalive_seconds` | Keepalive MQTT cho cả server và Device. |
| `presence_interval_seconds` | Chu kỳ Presence Beat (giây), mặc định 60. Đặt `0` để tắt Presence Beat mà vẫn giữ Wake Signal; giá trị `1..=14` bị từ chối khi server khởi động. |

Khi Device Push và Presence Beat cùng bật, OTA thêm `push.presence` gồm `topic` dạng `vela/v1/devices/<device_key>/presence` và `interval`. Chỉ Device vật lý đã đăng ký nhận khối này; Web Assistant, Device chưa đăng ký hoặc bị chặn, và chu kỳ `0` không nhận. Presence Beat chỉ mang `v` và `type` (`beat` hoặc `paused`), không retained và không chứa nội dung riêng tư.

**Về secret:**

- Mật khẩu Device là `HMAC-SHA256(secret, "v1:<device_id>")`. Mật khẩu của tài khoản `vela-server` dùng một khoá dẫn xuất riêng nên không thể trùng với mật khẩu Device.
- Đổi secret làm mất hiệu lực mọi mật khẩu Device cũ; Device nhận mật khẩu mới ở lần OTA kế tiếp.
- Secret phải dài ít nhất 32 ký tự (server từ chối khởi động nếu ngắn hơn). Sinh bằng `openssl rand -hex 32`.
- Device ID `vela-server` bị từ chối cấp thông tin kết nối để không trùng tài khoản dịch vụ.

## 3. Cấu hình broker và compose

| Môi trường | File | Listener |
| --- | --- | --- |
| Dev/test | [mosquitto.test.conf](../docker/mosquitto/mosquitto.test.conf) | `1883` thuần, chỉ trong mạng compose, không publish cổng |
| Production | [mosquitto.prod.conf](../docker/mosquitto/mosquitto.prod.conf) | `8883` TLS (TLS 1.2+) và `1883` thuần |

Cả hai đều `allow_anonymous false` và dùng chung `auth.d/`.

Biến trong `.env` của production ([compose.prod.yaml](../compose.prod.yaml)):

| Biến | Mặc định | Tác dụng |
| --- | --- | --- |
| `COMPOSE_PROFILES` | (trống) | Đặt `push` để chạy broker (hoặc dùng `--profile push`). |
| `MQTT_BIND` | `0.0.0.0` | Địa chỉ host bind cho cổng TLS. |
| `MQTT_PORT` | `8883` | Cổng host cho TLS. |
| `MQTT_TLS_CERT` | `./docker/mosquitto/tls/fullchain.pem` | Chứng chỉ (fullchain). |
| `MQTT_TLS_KEY` | `./docker/mosquitto/tls/privkey.pem` | Khoá riêng; phải đọc được bởi root. |
| `MQTT_PLAIN_BIND` | `127.0.0.1` | Địa chỉ host bind cho cổng không TLS. Chỉ đổi khi dùng trong LAN tin cậy. |
| `MQTT_PLAIN_PORT` | `1883` | Cổng host cho cổng không TLS. |

## 4. Hai chế độ kết nối của Device

### 4.1. Công khai, có TLS (khuyến nghị)

1. Có domain trỏ về máy chủ và chứng chỉ hợp lệ cho domain đó.
2. `.env`: `COMPOSE_PROFILES=push`, `MQTT_TLS_CERT`, `MQTT_TLS_KEY`.
3. Config: `endpoint = "push.example.com:8883"`.
4. Mở cổng `8883` trên firewall.

### 4.2. Trong LAN, không TLS

Dùng khi Device và máy chủ cùng mạng LAN tin cậy và không muốn quản lý chứng chỉ.

1. `.env`: `COMPOSE_PROFILES=push` và `MQTT_PLAIN_BIND=<IP LAN của máy chủ>`, ví dụ `192.168.1.10`.
2. Config: `endpoint = "192.168.1.10:1883"`.
3. Cho phép cổng `1883` trong firewall nội bộ (chỉ từ dải LAN).
4. Khởi động lại: `docker compose -f compose.yaml -f compose.prod.yaml --profile push up -d`.

Firmware chọn TLS theo cổng (8883 là TLS, cổng khác là kết nối thuần), nên không cần đổi firmware. Hành vi này suy ra từ comment trong [device_push_channel.cc](../firmware/esp32/main/push/device_push_channel.cc); cần xác nhận trên thiết bị thật trước khi dựa vào.

**Giới hạn của chế độ LAN:**

- Mật khẩu Device đi dưới dạng văn bản thuần trong LAN. Ai bắt được gói tin sẽ lấy được mật khẩu và đọc được topic `signal` của Device đó (chỉ gồm định danh Reminder và mốc thời gian, không có nội dung).
- Mật khẩu chỉ cho phép subscribe đúng topic của chính Device; không thể publish hay đọc topic của Device khác.
- Không đặt `MQTT_PLAIN_BIND=0.0.0.0` trên máy có địa chỉ công khai: cổng 1883 sẽ ra Internet không mã hoá.
- Hai chế độ có thể chạy song song, nhưng mỗi Device chỉ nhận một `endpoint` từ OTA, nên cả hệ thống hiện dùng một chế độ tại một thời điểm.

## 4b. Floating Chat (web) nhận Wake Signal

Floating Chat là Virtual Device (`kind=web_assistant`) nên có cùng Device Push Channel như firmware ESP32: giữ kết nối MQTT, subscribe topic `signal` của Device, nhận Wake Signal thì mở Voice Session để server phát Reminder.

```
Browser ──WSS /mqtt-ws──> nginx ──ws──> Mosquitto :9001 ──HTTP──> server /mqtt/auth/*
Browser ──POST /api/admin/assistant/push-credentials──> server (Admin bearer, Origin tin cậy)
```

- **Listener WebSocket nội bộ.** Cả hai file broker có `listener 9001` + `protocol websockets`. Cổng này không publish ra host; chỉ nginx trong mạng compose tới được. Xác thực và ACL dùng chung backend HTTP.
- **nginx** ([docker/nginx.conf](../docker/nginx.conf)) proxy `/mqtt-ws` tới `mosquitto:9001`. Upstream được phân giải theo từng request nên web vẫn khởi động khi không bật profile `push`. Trình duyệt dùng cùng origin và chứng chỉ của trang web, nên không phải mở thêm cổng hay xin thêm chứng chỉ.
- **Thông tin đăng nhập** lấy từ `POST /api/admin/assistant/push-credentials` (cùng điều kiện với `ws-ticket`: Admin bearer, Origin tin cậy, Virtual Device đã cấu hình và bật). Kết quả giống khối `push` của OTA, nhưng `endpoint` là `/mqtt-ws` và `client_id` riêng cho từng tab (`vela-web-<id>`) để hai tab không đá nhau khỏi broker. Username, mật khẩu và topic là của Virtual Device. Lỗi `409 device_push_disabled` nghĩa là tính năng tắt; web ngừng thử.
- **Hành vi giống firmware** ([pushChannel.ts](../apps/admin-web/src/lib/assistant/pushChannel.ts)):
  - nối lại với backoff 2 s đến 60 s;
  - bỏ qua tín hiệu sai định dạng, thiếu `id`/`at`, hoặc đã hết hạn;
  - bỏ qua tín hiệu đã xử lý theo cặp (`id`, `at`), lưu trong `localStorage` để các tab dùng chung;
  - rời broker khi có Voice Session và nối lại khi phiên đóng.
- **Nhiều tab:** một Web Lock chọn một tab dẫn đầu giữ kết nối MQTT; tab khác ở trạng thái chờ và tiếp quản khi tab dẫn đầu đóng.
- **Khi nhận Wake Signal:** widget mở ra, tạo Voice Session không bật mic, server phát Reminder bằng Direct Speech. Phiên do tín hiệu mở tự đóng sau khi nói xong và im lặng 3 s, trừ khi người dùng đã gõ hoặc bật mic.
- **Giới hạn:** trình duyệt chỉ cho phát âm thanh sau một thao tác của người dùng. Nếu loa còn tắt hoặc chưa được mở khoá, Reminder hiện dưới dạng chữ trong widget thay vì phát tiếng. Floating Chat chỉ nhận tín hiệu khi có tab Admin đang mở.
- **Chế độ LAN không TLS:** không ảnh hưởng, vì trình duyệt đi qua nginx (ws hoặc wss theo origin trang), không dùng cổng 1883/8883.

## 5. Mô hình xác thực và phân quyền

- **Xác thực:** username là Device ID, password là HMAC hex. Server kiểm bằng so sánh thời gian hằng (`ring::hmac::verify`).
- **Device phải đang đăng ký:** ngoài HMAC, server tra Device Admission ở mỗi câu hỏi. Chặn Device trong Admin có hiệu lực ở lần kết nối hoặc kiểm tra topic kế tiếp, không cần đồng bộ sang broker.
- **ACL:**
  - Device: chỉ đọc hoặc subscribe đúng topic `vela/v1/devices/<device_key>/signal` của mình; chỉ được publish lên topic Presence Beat của chính nó khi `presence_interval_seconds` khác `0`.
  - `vela-server`: chỉ publish lên topic `signal` đúng định dạng (`device_key` là 32 ký tự hex); được subscribe `vela/v1/devices/+/presence` và đọc các topic Presence Beat hợp lệ khi Presence Beat được bật.
  - Superuser: luôn từ chối, nên không ai bỏ qua ACL.
- Topic Presence Beat là Device→server, không retained. Device không thể đọc hoặc subscribe topic Presence Beat, publish lên `signal`, hay ghi lên topic của Device khác. Khi chu kỳ bằng `0`, mọi quyền Presence Beat đều bị từ chối còn quyền Wake Signal giữ nguyên.
- **Device Key** là 32 ký tự hex đầu của SHA-256(Device ID), vì Device ID có thể chứa `/`, `+`, `#`.
- Mọi lỗi (body sai, lỗi DB, tính năng tắt) đều trả 403 với body rỗng.

## 6. Kiểm tra

- Test cấu hình compose và broker: `scripts/agent-test.sh run -- python3 -m unittest scripts/tests/test_mosquitto_compose.py`.
- Smoke test với broker thật (cần Docker): `scripts/docker/mqtt-broker-smoke.sh`. Script dùng [mqtt_auth_stub.py](../scripts/docker/mqtt_auth_stub.py) thay cho server.
- Test Rust của xác thực nằm ở `crates/vela-server/tests/device_push/auth.rs`.
- Thủ công: xem log Mosquitto và log server; Device thành công in `Push channel connected, subscribed to ...` trong log firmware.

## 7. Xử lý sự cố

| Triệu chứng | Nguyên nhân thường gặp |
| --- | --- |
| Server không khởi động, báo `device_push.enabled requires ...` hoặc `device_push.secret must be at least 32 characters` | Thiếu giá trị hoặc secret quá ngắn; kiểm tra `VOICE_DEVICE_PUSH_SECRET` trong `docker/secrets.env`. |
| `broker not connected` khi publish | Server chưa nối được broker: sai `broker_url`, hoặc chưa bật profile `push`. |
| Device bị từ chối kết nối | Sai secret (đã đổi sau khi Device lấy OTA), Device chưa đăng ký hoặc bị chặn, hoặc Device ID là `vela-server`. |
| Device kết nối TLS thất bại | Chứng chỉ không khớp host trong `endpoint`, hoặc dùng IP với chứng chỉ cấp cho domain. Dùng chế độ LAN hoặc domain nội bộ. |
| Kết nối được nhưng không nhận Wake Signal | Topic không khớp `signal_topic(device_id)`, hoặc Device chưa có Reminder đến hạn. |
| Không thấy Device Presence | Kiểm tra `presence_interval_seconds` có khác `0` và Device đang dùng firmware gửi Presence Beat; firmware cũ vẫn nhận Wake Signal nhưng trạng thái khi rảnh là `unknown`. |

## 8. Lưu ý bảo mật

- Các route `/mqtt/auth/*` không có xác thực riêng; chúng dựa vào việc chỉ broker trong mạng compose gọi tới. `docker/nginx.conf` trả 404 cho mọi đường dẫn `/mqtt/`, nên các route này không đi qua web proxy; nếu thêm reverse proxy khác phía trước cổng 8000 của server, cũng phải chặn chúng.
- Listener `1883` bên trong compose không TLS; mật khẩu dịch vụ của server đi trên mạng compose dưới dạng thuần.
- Mật khẩu Device xác định theo Device ID và secret, nên không hết hạn; thu hồi bằng cách chặn Device, hoặc đổi secret để thu hồi tất cả.
