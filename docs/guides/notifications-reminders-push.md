# Thông báo, nhắc nhở và Device Push

Ba cơ chế liên quan nhưng độc lập:

| Cơ chế | Mục đích |
| --- | --- |
| **Reminder** | Lời nhắc một lần, thuộc một Device, được phát bằng giọng nói tại thời điểm đến hạn |
| **Notification Hub** | Hộp thư thông báo của hệ thống (Studio) và gửi ra kênh ngoài (Telegram, Zalo) |
| **Device Push Channel** | Kết nối MQTT thường trực gửi **Wake Signal** để đánh thức Device khi có Reminder đến hạn |

## 1. Reminders

Thiết kế: [ADR 0087](../adr/0087-device-owned-durable-reminders.md), [ADR 0089](../adr/0089-reminder-snapshot-sync-and-device-wake.md), [ADR 0090](../adr/0090-reminder-playback-ack-and-bounded-attempts.md), [ADR 0091](../adr/0091-reminder-authorization-and-turn-context.md).

**Đặc điểm (V1):**
- Lịch **một lần**, **một Device đích**. SQLite (`vela.db`) là nguồn dữ liệu; Agent chỉ quyết định phạm vi hiển thị và quyền. Đổi Agent/Template của Device không xóa hay chuyển Reminder.
- Thời điểm đến hạn do server tính khi tạo/sửa và lưu UTC; thời gian mơ hồ cần múi giờ rõ.
- Một `reminder_scheduler` sự kiện ngủ chính xác đến mốc tới (không quét mù), thức dậy khi có thay đổi, Device kết nối hoặc hết lượt nói.
- Mọi mutation có khóa idempotency (`request_id` theo caller): cùng payload phát lại trả kết quả cũ, khác payload là xung đột.

**Bật cho Agent:** quyền `reminders_enabled` theo Agent: `GET/PATCH /agents/{key}/reminder-policy` ([admin-api](../reference/admin-api.md#11-notifications-và-reminders)). Client khai báo `features.reminders` trong `hello` để tham gia đồng bộ.

**Tạo và quản lý:**

| Cách | Đường |
| --- | --- |
| Giọng nói | Builtin `server_create_reminder`, `server_list_reminders`, `server_update_reminder`, `server_cancel_reminder` (thay các `reminder_*` dự phòng của Task) |
| Studio/API | `GET/POST /devices/{device_id}/reminders`, `PATCH …/{reminder_id}`, `POST …/{reminder_id}/cancel`, và dạng theo Agent `/agents/{key}/devices/{device_id}/reminders…` |

**Vòng đời giao nhận:**
1. Đến hạn: nếu Device có phiên sẵn sàng, server claim và phát bằng Direct Speech; nếu không, phát Wake Signal (mục 3).
2. Claim hai pha: lease ngắn (10 giây) chưa trừ quota; chỉ khi `SessionActor` chấp nhận phát mới tính một lần thử.
3. **Hoàn tất khi client gửi `reminder.played`** sau khi phát hết audio (không dựa vào `tts:stop`). Server kiểm Device, phiên, Reminder, attempt, lease; ACK trùng là idempotent.
4. Thất bại (`reminder.failed`: `output_unavailable`, `playback_aborted`, `decode_failed`, hoặc timeout/đóng socket sau khi bắt đầu phát): thử lại với backoff `5s, 15s, 60s`, tối đa **3 lần**; quá 3 lần hoặc quá cửa sổ trễ 24 giờ ⇒ `expired`.
5. Trạng thái đồng bộ theo mục: `acked`, `pending`, `out_of_window`, `unsupported`, và `wake_on_due` khi Device Push bật.

Protocol message `reminder` (sync_request, sync_ack, played, failed): [protocol §4](../reference/websocket-protocol-v1.md#reminder). Firmware cache lịch và wake timer trong ADR 0089 đã **hoãn**; Device thức nhận Wake Signal rồi mở phiên (ADR 0145).

## 2. Notification Hub

Hộp thư thông báo của hệ thống và kênh gửi ra ngoài.

**Chủ đề (`topic`):** `reminder_due`, `task_completed`, `task_failed`, `schedule_triggered`, `wiki_review_required`, `system_change_request`. **Mức độ:** `info`, `success`, `warning`, `error`. **Nguồn:** `job`, `schedule`, `wiki`, `system`.

**Kênh:**

| Kênh | Mô tả |
| --- | --- |
| Web UI (inbox) | Hộp thư trong Studio, có luồng SSE |
| Telegram | Bot Telegram |
| Zalo | Bot Zalo (token qua `VOICE_NOTIFICATION_ZALO_BOT_TOKEN`) |

Token kênh ngoài được mã hóa (`notification_channel:<kind>`). Gửi ra ngoài dùng hàng đợi `notification_outbox` với trạng thái `pending`, `sending`, `sent`, `failed`; thông báo có `dedup_key` để không trùng.

**Quản lý:**

| Việc | API |
| --- | --- |
| Hộp thư | `GET /notifications`; luồng `GET /notifications/stream` |
| Đánh dấu đã đọc | `POST /notifications/read` |
| Xóa, dọn | `DELETE /notifications/{id}`, `POST /notifications/purge` |
| Cài đặt kênh/chủ đề | `GET/PUT /notifications/settings` |
| Thử kênh | `POST /notifications/channels/{channel}/test` |

Nội dung gửi sang Telegram/Zalo là dữ liệu chuyển ra dịch vụ bên thứ ba; chỉ bật kênh và chủ đề bạn chấp nhận gửi ra ngoài. Crawl cần đăng nhập lại và Wiki cần duyệt cũng phát thông báo ([web-crawl](web-crawl.md)).

## 3. Device Push Channel (MQTT)

Cho Device **đang thức nhưng không có WebSocket** nhận biết khi nào cần mở phiên. Thiết kế: [ADR 0145](../adr/0145-device-push-channel-mqtt-wake-signal.md), presence: [ADR 0150](../adr/0150-device-presence-through-device-push-channel.md), credential: [ADR 0153](../adr/0153-device-push-static-broker-credentials.md) (thay một phần ADR 0145 về xác thực broker).

- **Wake Signal không mang nội dung**: chỉ phiên bản, loại `wake`, `id` Reminder, `at`, mốc hết hiệu lực. Nội dung Reminder chỉ đi qua Voice Session đã admit.
- Phát **lúc đến hạn** (hoặc mốc thử lại) khi Device không có phiên sẵn sàng. Danh tính tín hiệu là cặp (`id`, `at`); Device bỏ qua bản retained giao lại cùng cặp.
- Mỗi Device một topic server→Device (QoS 1, retained), tên theo băm hex của Device ID.
- **Presence Beat** (ADR 0150): Device phát nhịp riêng để server biết trạng thái `reachable` ([device-presence](../api/device-presence.md)).
- Phản hồi OTA mang khối `push` (không phải khóa `mqtt`, vì firmware hiểu khóa đó là giao thức thoại khác). Chỉ trả cho Device đã đăng ký khi tính năng bật.
- Firmware ngắt kênh push trong lúc có Voice Session và nối lại khi phiên đóng.
- Tắt mặc định; khi tắt, OTA/scheduler/đồng bộ giữ nguyên hành vi cũ.

**Cấu hình** (**Hệ thống → Cài đặt hệ thống** → *Device Push*, cần khởi động lại): hai tài khoản broker tĩnh (một cho server, một chung cho Device và Web Assistant). Đầy đủ khóa: [configuration.md](../reference/configuration.md#cài-đặt-trên-admin-web) và [device-push-mqtt-setup.md](../device-push-mqtt-setup.md) (HiveMQ Cloud, Mosquitto, ACL).

```toml
enabled = true
broker_url = "mqtts://<host>:8883"
broker_username = "vela-server"      # password: VOICE_DEVICE_PUSH_BROKER_PASSWORD
endpoint = "<host>:8883"             # gửi cho Device qua OTA
client_username = "vela-device"      # password: VOICE_DEVICE_PUSH_CLIENT_PASSWORD
web_endpoint = "wss://<host>:8884/mqtt"
keepalive_seconds = 60
presence_interval_seconds = 60       # 0 tắt; tối thiểu 15
```

**Rủi ro đã chấp nhận (ADR 0153):** hai tài khoản broker phải khác nhau, và credential client được dùng chung, tĩnh cho mọi Device và Web Assistant. Client có credential vẫn có thể đọc Wake Signal của Device khác, giả Presence Beat của Device đã đăng ký hoặc chiếm `client_id` của Device khác; server chỉ lọc beat theo trạng thái admission và loại Device. Wake Signal không chứa nội dung Reminder. Giảm rủi ro bằng TLS (`8883`), ACL wildcard giới hạn topic, và đổi `client_password` khi nghi lộ. Server hỗ trợ `mqtt://` và `mqtts://` (kiểm chứng chứng chỉ theo hostname, không có chế độ bỏ qua); broker mất kết nối không làm server ngừng khởi động.

**Web Assistant** lấy credential qua `POST /assistant/push-credentials` rồi kết nối MQTT qua WebSocket tới `web_endpoint`.

Chạy broker: profile Compose `push` (Mosquitto) hoặc broker ngoài ([deployment](../operations/deployment.md#4-device-push-mqtt-tùy-chọn)).

## 4. Chọn gì

| Nhu cầu | Dùng |
| --- | --- |
| Nhắc người dùng qua loa vào một giờ cụ thể | Reminder (+ Device Push nếu Device hay ở trạng thái rảnh) |
| Báo kết quả Job/Wiki/crawl tới điện thoại | Notification Hub (Telegram/Zalo) |
| Biết thiết bị có online không | Presence qua Device Push |

## 5. Sự cố

| Triệu chứng | Xử lý |
| --- | --- |
| Reminder không phát | Agent chưa `reminders_enabled`; Device chưa online và chưa bật Device Push; xem trạng thái đồng bộ mục đó |
| Reminder `expired` | Quá 3 lần thử hoặc trễ > 24 giờ; kiểm tra `reminder.played` có về không |
| Device không nhận Wake Signal | Device Push đã bật chưa; credential/ACL broker; firmware nối lại sau phiên; `endpoint` đúng cổng TLS |
| OTA không có khối `push` | Tính năng tắt hoặc Device chưa đăng ký |
| Không gửi được Telegram/Zalo | Token kênh, dùng `…/channels/{channel}/test`; trạng thái outbox `failed` |
| Presence luôn `unknown` | Device Push tắt hoặc firmware chưa gửi Presence Beat |
