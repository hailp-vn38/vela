# Cấu hình MQTT cho Device Push Channel

Device Push Channel chỉ chuyển **Wake Signal** không mang nội dung; server vẫn phát Reminder qua Voice Session. Xem quyết định và rủi ro trong [ADR 0153](adr/0153-device-push-static-broker-credentials.md), cùng các giao thức trong [ADR 0145](adr/0145-device-push-channel-mqtt-wake-signal.md) và [ADR 0150](adr/0150-device-presence-through-device-push-channel.md).

## Kết nối

```text
Firmware ──OTA: push credentials──> Vela server
Firmware ──MQTT: Wake Signal / Presence Beat──> Broker
Web Assistant ──HTTP: push credentials──> Vela server
Web Assistant ──WebSocket MQTT──> Broker
Vela server ──MQTT: publish Wake Signal, subscribe Presence Beat──> Broker
```

Broker xác thực hai tài khoản tĩnh do người vận hành quản lý. Broker không gọi ngược về server; server native trên macOS có thể dùng broker bên ngoài mà không cần Docker hoặc mở cổng inbound. Trong Docker profile `push`, Mosquitto dùng image Eclipse chính thức cùng `password_file` và `acl_file`.

## Cấu hình server

Đặt ở **Hệ thống → Cài đặt hệ thống** → *Device Push*, rồi khởi động lại server ([ADR 0173](adr/0173-system-settings-on-the-admin-web.md)). Tên trường dưới đây là tên trong Admin API (`PUT /api/admin/system/settings/device_push`); ví dụ:

```toml
enabled = true
keepalive_seconds = 60
presence_interval_seconds = 60

# Login server dùng để publish Wake Signal và subscribe Presence Beat.
broker_url = "mqtts://cluster.example.hivemq.cloud:8883"
broker_username = "vela-server"
# broker_password: nhập trên web, hoặc VOICE_DEVICE_PUSH_BROKER_PASSWORD.

# Login chung được gửi trong OTA và API credential của Web Assistant.
endpoint = "cluster.example.hivemq.cloud:8883"
client_username = "vela-device"
# client_password: nhập trên web, hoặc VOICE_DEVICE_PUSH_CLIENT_PASSWORD.
web_endpoint = "wss://cluster.example.hivemq.cloud:8884/mqtt"
```

| Khoá | Bắt buộc khi bật | Ý nghĩa |
| --- | --- | --- |
| `enabled` | Có | Bật Device Push Channel; mặc định tắt. |
| `broker_url` | Có | URL server kết nối broker: `mqtt://host:port`, `mqtts://host:port`, hoặc `host:port` (mặc định MQTT thuần). URL phải có cổng và chỉ chứa host/cổng. |
| `broker_username` | Có | Login riêng cho MQTT client của server. |
| `broker_password` | Có | Mật khẩu của `broker_username`; nên đặt qua biến môi trường. |
| `endpoint` | Có | `host:port` broker đưa cho firmware qua OTA; không có scheme. Firmware bật TLS khi cổng là `8883`. |
| `client_username` | Có | Login dùng chung cho firmware và Web Assistant; phải khác `broker_username`. |
| `client_password` | Có | Mật khẩu client; nên đặt qua biến môi trường. |
| `web_endpoint` | Không | Đường dẫn same-origin như `/mqtt-ws`, hoặc URL tuyệt đối `ws://`/`wss://`. Mặc định `/mqtt-ws`. |
| `keepalive_seconds` | Không | Keepalive MQTT, mặc định `60`, hợp lệ trong `10..=3600`. |
| `presence_interval_seconds` | Không | Chu kỳ Presence Beat, mặc định `60`; `0` tắt Presence Beat, nếu bật phải từ `15` giây trở lên. |

Khi `enabled = true`, thiếu một trong sáu khoá bắt buộc hoặc để trống mật khẩu thì không lưu được. `broker_url` phải dùng scheme `mqtt` hoặc `mqtts` nếu có scheme; TLS luôn xác thực chứng chỉ theo hostname, không có tuỳ chọn bỏ qua kiểm tra.

### Đặt mật khẩu

Nhập trên web (được mã hóa trong DB, cần khóa credential), hoặc đặt hai biến môi trường cho tiến trình server. Biến khác rỗng thắng giá trị đã lưu:

```sh
export VOICE_DEVICE_PUSH_BROKER_PASSWORD='...'
export VOICE_DEVICE_PUSH_CLIENT_PASSWORD='...'
```

Trong production Compose, hai biến nằm trong `docker/secrets.env`, file được `compose.prod.yaml` nạp vào server và bị loại khỏi Git. `scripts/install.sh` sinh hai giá trị ngẫu nhiên khi chưa có và tạo `docker/mosquitto/password_file` chứa hash bằng `mosquitto_passwd`; chạy lại script không thay mật khẩu hay password file đã có.

Nâng cấp từ cấu hình cũ:

1. Xoá cả mục `[device_push]` khỏi file config; còn mục này thì server không khởi động. Nhập lại các giá trị trên web.
2. Bỏ `VOICE_DEVICE_PUSH_SECRET`. Nếu biến cũ vẫn còn, server chỉ ghi cảnh báo; biến đó không cấp credential.
3. Tạo tài khoản broker riêng cho server và client, đặt `broker_username`/`client_username` cùng hai mật khẩu mới.
4. Cập nhật ACL ở broker để khớp hai tài khoản. Client password mới được cấp ở lần OTA/API credential tiếp theo.

#### Xoay client password của Mosquitto Docker

`install.sh` giữ nguyên `password_file` đã có, nên chỉ sửa `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` trong `docker/secrets.env` sẽ làm credentials server và broker lệch nhau. Để xoay password an toàn:

1. Dừng server và Mosquitto để không nhận kết nối trong lúc cập nhật.
2. Đổi `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` trong `docker/secrets.env`; giữ nguyên `VOICE_DEVICE_PUSH_BROKER_PASSWORD` nếu không cần xoay login server.
3. Xoá `docker/mosquitto/password_file`, rồi chạy lại `install.sh` với `--dir <thư mục cài> --version <tag đang dùng>`. Script tạo lại hash cho cả hai tài khoản từ các giá trị hiện có trong `docker/secrets.env`.
4. Khởi động lại server và Mosquitto. Với production Compose: `COMPOSE_PROFILES=push docker compose up -d` trong thư mục cài.

Lần OTA hoặc API credential kế tiếp sẽ gửi password mới cho client. Với HiveMQ Cloud, thay `client_password` ở Access Management và ở **Hệ thống → Cài đặt hệ thống**; không có `password_file` để cập nhật.

`presence_interval_seconds` giữ nguyên quy tắc cũ. Chỉ Device vật lý đã đăng ký và đang được cho phép mới được server tính Presence Beat; beat từ Device bị chặn, chưa đăng ký hoặc Web Assistant bị bỏ qua sau lần làm mới chỉ mục kế tiếp (tối đa 30 giây khi có beat).

## HiveMQ Cloud

HiveMQ có hướng dẫn chính thức về [tạo broker và credentials](https://docs.hivemq.com/hivemq-cloud/quick-start-guide.html) và [Access Management, roles và permissions](https://docs.hivemq.com/hivemq-cloud/authn-authz.html). Các tuỳ chọn phân quyền phụ thuộc plan; tạo custom permission theo topic nếu plan hỗ trợ.

1. Tạo cluster HiveMQ Cloud và tạo **hai** user/password độc lập: một cho server và một cho client.
2. Cấu hình quyền theo các topic MQTT dưới đây. Dùng topic filter wildcard `+`; không cấp quyền `#` nếu broker cho phép giới hạn hẹp hơn.
3. Lấy hostname cluster từ console. HiveMQ Cloud nhận MQTT/TLS trên `8883` và WebSocket/TLS trên `8884` với path `/mqtt`.
4. Đặt sáu giá trị kết nối ở **Hệ thống → Cài đặt hệ thống** → *Device Push* như ví dụ ở trên.
5. Khởi động server bình thường. Có thể chạy native bằng lệnh hiện có, ví dụ `VELA_CONFIG=config.toml cargo run --locked -p vela-server --bin vela-server`; broker không cần địa chỉ hay cổng của server.

| Tài khoản | Quyền cần cấp |
| --- | --- |
| `broker_username` (`vela-server`) | Publish/write `vela/v1/devices/+/signal`; subscribe/read `vela/v1/devices/+/presence`. |
| `client_username` (`vela-device`) | Subscribe/read `vela/v1/devices/+/signal`; publish/write `vela/v1/devices/+/presence`. |

Topic bao gồm `device_key` dạng băm SHA-256, không Device ID dạng rõ. ACL wildcard cho phép client chung giả Presence Beat cho Device đã đăng ký, đọc Wake Signal của Device khác hoặc chiếm `client_id` của client khác. Vela server lọc beat theo admission và loại Device, nhưng không thể xác minh client nào đã gửi beat của một Device hợp lệ. Wake Signal chỉ chứa định danh Reminder và mốc thời gian, không có nội dung Reminder. Hãy giới hạn ACL trong khả năng broker, bảo vệ client password và xoay `VOICE_DEVICE_PUSH_CLIENT_PASSWORD` nếu nghi bị lộ.

Để Floating Chat kết nối trực tiếp HiveMQ Cloud, đặt `web_endpoint` thành `wss://<cluster-host>:8884/mqtt`. Nếu Web Assistant dùng proxy same-origin của deployment, để `web_endpoint = "/mqtt-ws"` thay vào đó.

## Mosquitto trong Docker

Profile `push` dùng `eclipse-mosquitto:2.0.22`, hai file cấu hình [test](../docker/mosquitto/mosquitto.test.conf) và [production](../docker/mosquitto/mosquitto.prod.conf), [ACL tĩnh](../docker/mosquitto/acl_file) và password file được sinh cục bộ. Không còn `mosquitto-go-auth`, `auth.d/` hay HTTP auth routes.

### Development với server native

Tạo password file một lần (mật khẩu đi qua stdin, chỉ hash được ghi ra file):

```sh
for pair in vela-server:"$BROKER_PASSWORD" vela-device:"$CLIENT_PASSWORD"; do
  user=${pair%%:*}; flag=$([ "$user" = vela-server ] && echo -c)
  printf '%s\n%s\n' "${pair#*:}" "${pair#*:}" | docker run --rm -i --user "$(id -u):$(id -g)" \
    --entrypoint mosquitto_passwd -v "$PWD/docker/mosquitto:/mosquitto/config" eclipse-mosquitto:2.0.22 \
    $flag /mosquitto/config/password_file "$user"
done
docker compose -f compose.yaml -f compose.dev-push.yaml --profile push up -d mosquitto
```

Compose development bind `1883` và WebSocket `9001` vào loopback. Dùng `broker_url = "mqtt://127.0.0.1:1883"` cho server native. Listener này chỉ dành cho máy phát triển; firmware ngoài máy không thể truy cập broker qua loopback. Đặt `VOICE_DEVICE_PUSH_BROKER_PASSWORD`/`VOICE_DEVICE_PUSH_CLIENT_PASSWORD` trong môi trường server trùng với `BROKER_PASSWORD`/`CLIENT_PASSWORD` dùng ở trên.

### Production bằng Compose

1. Cài bằng `install.sh` ([deployment](operations/deployment.md)): script tạo config/secrets, hai mật khẩu và password file đã hash.
2. Nhập các giá trị Device Push ở **Hệ thống → Cài đặt hệ thống**, với hostname công khai trong `endpoint`; ACL user/password phải khớp trong broker.
3. Chuẩn bị cert/key (`MQTT_TLS_CERT`, `MQTT_TLS_KEY`) theo [`compose.prod.yaml`](../compose.prod.yaml); profile `push` bắt buộc có hai file này. Rồi bật profile:

   ```sh
   COMPOSE_PROFILES=push docker compose up -d   # trong thư mục cài
   ```

   `COMPOSE_PROFILES=push` có thể lưu trong `.env`. Mosquitto lắng nghe TLS `8883`; server trong cùng Compose dùng `mqtt://mosquitto:1883` trên mạng nội bộ. Listener `1883` bind loopback theo mặc định; chỉ bind vào IP LAN tin cậy nếu cần client trong LAN kết nối không TLS. WebSocket `9001` không publish ra host.

Với Compose, nhập trên web: `broker_url = "mqtt://mosquitto:1883"`, `broker_username = "vela-server"`, `endpoint = "<public-host>:8883"`, `client_username = "vela-device"`, `web_endpoint = "/mqtt-ws"`. Các password tương ứng phải khớp với `docker/secrets.env` và `docker/mosquitto/password_file`. ACL mẫu cấp quyền wildcard theo bảng HiveMQ ở trên. `install.sh` và `docker/mosquitto/acl_file` dùng cố định hai username `vela-server` và `vela-device`; nếu đổi username trong config, phải sửa cả hai file này, nếu không broker sẽ từ chối kết nối.

`docker/nginx.conf` giữ `location = /mqtt-ws` để proxy WebSocket same-origin tới broker. Các path `/mqtt/` khác trả 404; server không còn broker-auth API.

## Kiểm tra và xử lý sự cố

- Cấu hình broker/profile: `docker compose --profile push config --quiet` trong thư mục cài.
- Khi broker không tới được, server không dừng khởi động; Presence sẽ là `unknown` cho tới khi nguồn broker khả dụng. Kiểm tra `broker_url`, username/password server, listener và profile.
- Khi client bị từ chối, kiểm tra `endpoint`/cổng TLS, username/password client, ACL và password file. Cổng `8883` là TLS cho firmware; URL trình duyệt trực tiếp cần `wss://<host>:8884/mqtt`.
- Nếu OTA không có `push`, kiểm tra `enabled`, cấu hình đủ sáu giá trị, Device đã đăng ký và chưa bị chặn.
- Nếu `VOICE_DEVICE_PUSH_SECRET` vẫn tồn tại, server sẽ cảnh báo và bỏ qua nó. Xoá biến cũ cùng khoá `secret` trong TOML.
