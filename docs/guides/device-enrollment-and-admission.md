# Device: admission và enrollment

Hướng dẫn đưa một Device (firmware, app, trình duyệt) vào hệ thống. Quyết định thiết kế: [ADR 0073](../adr/0073-required-database-and-device-admission.md), [ADR 0072](../adr/0072-sqlite-device-enrollment.md), [ADR 0074](../adr/0074-websocket-enrollment-session.md).

## 1. Khái niệm

| Khái niệm | Ý nghĩa |
| --- | --- |
| Device ID | Chuỗi định danh client gửi trong header `Device-Id`; khớp chính xác với bản ghi trong database |
| Admission | Mọi kết nối voice phải qua kiểm tra database: Device phải tồn tại, enabled và gán cho Agent enabled. Không có chế độ bỏ qua |
| Voice bearer | `[auth].token`; token chung, không phải quyền dùng Agent. Rỗng nghĩa là tắt kiểm bearer nhưng admission vẫn bắt buộc |
| Enrollment | Cơ chế tùy chọn cho Device chưa đăng ký tự nhận mã sáu chữ số để Admin claim |
| Virtual Device | Device do hệ thống quản lý cho Studio Assistant (`kind = web_assistant`, singleton), dùng ticket một lần thay bearer |

Quy tắc kết quả khi Device kết nối:

| Trạng thái Device | OTA | WebSocket |
| --- | --- | --- |
| Đã đăng ký, enabled | Trả URL WS và token | Voice Session đầy đủ (resolve profile, acquire runtime) |
| Disabled, hoặc Agent disabled | 403 | 403 |
| Chưa đăng ký, enrollment tắt | 403 | 403 |
| Chưa đăng ký, enrollment bật | Theo `transport` (mục 3) | Enrollment Session nếu `transport = "websocket"`, ngược lại 403 |
| Database lỗi | 503 | 503 (không fallback) |

## 2. Cách A: tạo Device thủ công (đơn giản nhất)

1. Studio → Agents: tạo Agent, enabled. Gắn Template và provider bindings nếu cần; slot trống dùng provider mặc định của server (trang Providers).
2. Studio → Devices → Thêm Device: nhập **Device ID đúng bằng giá trị client gửi**, chọn Agent, enabled. Tùy chọn: tên, mô tả, `template_key` ghi đè Template, `memory_mode`.
3. Client kết nối `ws://<host>/voice/v1/` với `Protocol-Version: 1`, `Device-Id`, `Client-Id` và bearer nếu `auth.token` được đặt ([protocol](../reference/websocket-protocol-v1.md)).

Tương đương API: `POST /api/admin/devices` với `{device_id, agent_key, name?, description?, metadata_json?, template_key?, memory_mode?}`.

`auto_register = true` (tự đăng ký Device lạ) chỉ dành cho dev/migration; không bật cùng enrollment, không dùng ở production.

## 3. Cách B: enrollment bằng mã sáu chữ số

Dùng khi muốn Device tự hiện mã để bạn gán vào Agent từ Studio.

Điều kiện: `api.enabled = true`, `database.devices.auto_register = false`.

Bật ở **Hệ thống → Cài đặt hệ thống** → *Đăng ký thiết bị* và chọn cách nhận mã. Có hiệu lực ngay, không cần khởi động lại. Các giới hạn kỹ thuật còn lại nằm trong `[database.devices.enrollment]` của file config.

### Transport `websocket` (mặc định)

1. Cần 11 clip WAV tiếng Việt (thiếu hoặc sai thì không lưu được cài đặt): repo có sẵn trong `assets/enrollment/vi-VN/`; có thể thay bằng bản ghi âm riêng cùng định dạng ([assets/enrollment/README.md](../../assets/enrollment/README.md)).
2. Device chưa đăng ký kết nối WS. OTA trả cấu hình WS và không trả activation, để firmware thoát vòng OTA.
3. Server mở **Enrollment Session**: gửi `hello`, `stt` hiển thị mã, rồi phát giọng đọc mã (`tts:start`, Opus 24 kHz, `tts:stop`). Phiên này không chạy provider hội thoại, MCP hay transcript, không tạo Device.
4. Bạn nhập mã trong Studio (Devices → Claim) hoặc `POST /api/admin/device-enrollments/claim` với `{code, agent_key, name?, template_key?}`. Claim chạy một transaction: tạo đúng một Device enabled, tiêu thụ mã, ghi audit.
5. Server thông báo cho socket đang chờ rồi đóng `1000`. **Client phải kết nối lại** (bấm nút/wake hoặc tự reconnect) để bắt đầu Voice Session; server không giả định firmware tự reconnect, và claim không có nghĩa là Device online.

Giới hạn Enrollment Session:

| Khóa | Mẫu | Ý nghĩa |
| --- | --- | --- |
| `code_ttl_seconds` | 600 | Hạn của mã (đặt trên web) |
| `ws_max_connections` | 32 | Số phiên enrollment đồng thời |
| `ws_timeout_seconds` | 120 | Hạn tuyệt đối mỗi phiên (bị chặn bởi TTL) |
| `ws_poll_interval_ms` | 2000 | Chu kỳ server kiểm tra đã claim chưa |
| `ws_prompt_repeat_seconds` | 60 | Chờ tối thiểu giữa các lần đọc lại mã |
| `max_pending` | 1000 | Số enrollment chờ |

### Transport `ota`

OTA trả `activation` (`code`, `challenge`, `timeout_ms`) cho Device lạ; client poll `POST /voice/ota/activate`. Polling chỉ quan sát, không cấp token và không tiêu thụ mã. Không cần audio assets.

Reverse proxy chịu trách nhiệm rate limiting cho OTA/activate/WS.

## 4. OTA

`/voice/ota/` luôn mounted; handler quyết định theo trạng thái Device. Phản hồi gồm `server_time`, `firmware`, và tùy trường hợp: `websocket` (`url`, `token`), `activation`, `push` (credential MQTT khi `device_push.enabled`). `url` lấy từ `server.public_ws_url`, nên đặt đúng địa chỉ Device truy cập được.

## 5. Quản lý Device

| Việc | Cách |
| --- | --- |
| Đổi Agent/Template | `PATCH /devices/{device_id}` hoặc Studio; thay đổi chỉ áp dụng cho phiên mới |
| Tạm khóa | Đặt `enabled = false`: kết nối mới bị 403; phiên đang chạy giữ snapshot cho đến khi kết thúc hoặc bị thu hồi |
| Xóa | `DELETE /devices/{device_id}` |
| Xem trạng thái | `presence.state`: `in_session`, `reachable`, `offline`, `unknown`; `last_seen_at` có thể trễ tới 5 phút sau restart ([device-presence](../api/device-presence.md)) |
| Cập nhật firmware | Studio → Thiết bị → Firmware ([thiết kế](../firmware-update-design.md)). Device chỉ nhận bản khi đã đăng ký và hỏi `/voice/ota/` của server này |
| Phát thử | `POST /devices/{device_id}/speak` (1 yêu cầu/giây/Device) |

Một Device ID chỉ có một phiên: kết nối mới của cùng ID thay phiên cũ.

## 6. Studio Assistant (Virtual Device)

Studio → System → Assistant: chọn Agent/Template, bật Virtual Device. Trình duyệt xin ticket (`POST /assistant/ws-ticket`, dùng một lần, 30 giây, gắn Origin) rồi mở WS; không dùng voice bearer. Xem [studio-assistant](../api/studio-assistant.md).

## 7. Sự cố thường gặp

| Triệu chứng | Nguyên nhân |
| --- | --- |
| 403 `device not admitted` | Device ID không khớp, Device hoặc Agent disabled, enrollment tắt |
| Server không lên sau khi bật enrollment | Thiếu/sai WAV trong `prompt_assets_dir` |
| Claim xong nhưng Device vẫn "offline" | Client chưa kết nối lại |
| Mã hết hạn | Quá `code_ttl_seconds`; kết nối lại để lấy mã mới |

Xem thêm [troubleshooting](../operations/troubleshooting.md).
