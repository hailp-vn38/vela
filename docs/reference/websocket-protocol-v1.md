# WebSocket Voice Protocol V1

Đặc tả wire contract cho người viết client (firmware, app, trình duyệt). Nguồn đối chiếu: `crates/vela-server/src/protocol/` và `app/transport/websocket/`. Hành vi chi tiết bên trong server: [Flow 01](../flows/01-websocket.md).

## 1. Tổng quan

- Một WebSocket connection = một Voice Session = một Device ID. Không có resume; mất kết nối thì client kết nối lại.
- Text frame mang JSON. Binary frame mang **một gói Opus thô**, không có header ứng dụng.
- Audio cố định (server không negotiate):

| Hướng | Codec | Sample rate | Kênh | Frame |
| --- | --- | --- | --- | --- |
| Uplink (client → server) | Opus | 16 000 Hz | 1 | 60 ms |
| Downlink (server → client) | Opus | 24 000 Hz | 1 | 60 ms |

- Giới hạn frame: `websocket.max_frame_bytes` (mẫu 65 536). Vượt giới hạn đóng kết nối `1009`.

## 2. Kết nối và xác thực

Endpoint: `ws://<host>:8000/voice/v1/` (đặt bởi `server.public_ws_url`). Device thường lấy URL và token từ OTA (`/voice/ota/`).

Header bắt buộc khi upgrade (trình duyệt không đặt được header thì dùng query cùng tên; **không dùng cả hai**, server trả 400 `ambiguous protocol identity`):

| Header / query | Giá trị |
| --- | --- |
| `Protocol-Version` | `1` |
| `Device-Id` | Định danh Device, hợp lệ theo `valid_device_identity` |
| `Client-Id` | Định danh client, cùng quy tắc |
| `Authorization` | `Bearer <auth.token>`, chỉ bắt buộc khi `[auth].token` khác rỗng |

Mỗi header chỉ được xuất hiện một lần. Với Virtual Device của Studio Assistant, thay `Authorization` bằng query `ticket` dùng một lần (hết hạn sau 30 giây), kèm Origin tin cậy; xem [Studio Assistant](../api/studio-assistant.md). Query string thường lọt vào access log của proxy, nên client đặt được header phải dùng header.

### Từ chối trước upgrade (HTTP)

| Status | Nguyên nhân |
| --- | --- |
| 400 | Header trùng/mơ hồ; thiếu hoặc sai `Protocol-Version`, `Device-Id`, `Client-Id` |
| 401 | Bearer sai; thiếu/sai ticket; ticket cần Device được quản lý |
| 403 | Device chưa được admit (enrollment tắt); Origin không tin cậy |
| 429 | Vượt capacity của Studio Assistant |
| 503 | Server đang tắt; admission DB, agent profile hoặc provider runtime bắt buộc không sẵn sàng |

Device chưa đăng ký, khi enrollment bật, vào Enrollment Session riêng (hiển thị/phát mã sáu chữ số) thay vì Voice Session; xem [ADR 0188](../adr/0188-device-admission-and-enrollment.md).

## 3. Handshake

Sau HTTP 101, client phải gửi `hello` là text frame đầu tiên trong `server.hello_timeout_ms` (mẫu 5000 ms). Ping/Pong trước hello không tính.

Client → server:

```json
{
  "type": "hello",
  "version": 1,
  "transport": "websocket",
  "audio_params": { "format": "opus", "sample_rate": 16000, "channels": 1, "frame_duration": 60 },
  "features": { "mcp": false, "aec": false }
}
```

Các field `version`, `transport`, `audio_params`, `features` có mặc định (`1`, `websocket`, uplink chuẩn, mọi feature `false`). `version` khác 1, `transport` khác `websocket` hoặc `audio_params` khác chuẩn uplink là lỗi.

`features` (tất cả mặc định `false`, key lạ được bỏ qua):

| Feature | Ý nghĩa |
| --- | --- |
| `mcp` | Client hỗ trợ Device MCP |
| `aec` | Client khẳng định có AEC; điều kiện để Auto/Realtime cho phép acoustic barge-in (server cũng phải cho phép) |
| `direct_tts` | Client gửi được `direct_speech` |
| `reminders` | Client tham gia đồng bộ reminder |
| `pipeline_status` | Nhận trạng thái pipeline |
| `turn_status` | Nhận `turn_status`; chỉ có hiệu lực với Virtual Device của Studio Assistant |
| `tool_status` | Nhận message `tool` (Studio Assistant luôn nhận) |
| `speaker_status` | Nhận message `speaker` (Observe), không chứa danh tính hay điểm số |

Server → client:

```json
{
  "type": "hello",
  "transport": "websocket",
  "session_id": "…",
  "audio_params": { "format": "opus", "sample_rate": 24000, "channels": 1, "frame_duration": 60 }
}
```

`session_id` là định danh phiên, không phải credential.

### Lỗi handshake

| Close code | Khi nào |
| --- | --- |
| 1002 | Frame đầu là binary, JSON hỏng, không phải `hello`, sai version/transport/profile, hoặc hết hạn hello |
| 1009 | Frame vượt `max_frame_bytes` |
| 1011 | Hello hợp lệ nhưng server không khởi tạo được audio runtime/profile |

## 4. Message client → server

Mọi command có thể mang `session_id`. Vắng mặt hoặc rỗng được chấp nhận; chuỗi không rỗng phải khớp phiên, nếu không bị bỏ qua.

### `listen`

```json
{ "type": "listen", "session_id": "…", "state": "start", "mode": "auto" }
```

| `state` | Field thêm | Hành vi |
| --- | --- | --- |
| `start` | `mode`: `manual` \| `auto` \| `realtime` | Bắt đầu hoặc reset capture cycle. Sau đó client gửi binary Opus |
| `stop` | none | Kết thúc capture; chỉ có nghĩa với Manual |
| `detect` | `text` (chuỗi) | Đưa text đã nhận diện sẵn vào actor, bỏ qua ASR |

Manual: client gửi `start`, audio, rồi `stop`. Auto/Realtime: server tự phát hiện điểm kết thúc bằng VAD và tự re-arm sau mỗi lượt. Manual không có acoustic barge-in.

### `abort`

```json
{ "type": "abort", "session_id": "…" }
```

Ngắt capture hoặc lượt đang chạy; idempotent. Auto/Realtime re-arm về nghe, Manual về `Ready`.

### `direct_speech`

Yêu cầu `features.direct_tts=true`. Đọc nguyên văn `text` qua TTS, không qua ASR/LLM.

```json
{ "type": "direct_speech", "request_id": "r1", "text": "Xin chào" }
```

`request_id` và `text` đều là chuỗi bắt buộc; thiếu hoặc sai kiểu thì message bị bỏ qua. Các frame `tts` của lượt mang `request_id` và `source: "client_direct"`. Nếu bị từ chối, server trả `tts` với `state: "result"`, `outcome: "rejected"` và `reason`. Giới hạn 1 yêu cầu/giây mỗi Device (dùng chung với Admin `/speak`); nội dung sai trả `invalid_text` trước khi xét giới hạn.

### `mcp`

Chuyển JSON-RPC của Device MCP: `{ "type": "mcp", "session_id": "…", "payload": { … } }`. Chỉ có tác dụng khi `features.mcp=true`. Xem [Flow 07](../flows/07-device-mcp.md).

### `reminder`

Yêu cầu `session_id` không rỗng và field `event`:

| `event` | Field |
| --- | --- |
| `sync_request` | `known_revision` (số nguyên, tùy chọn) |
| `sync_ack` | `snapshot_id` (1–128 ký tự), `revision` (≥ 0), `next_wake_at_ms` (tùy chọn) |
| `played` | `reminder_id`, `attempt_id` (1–128 ký tự mỗi field) |
| `failed` | `reminder_id`, `attempt_id`, `reason`: `output_unavailable` \| `playback_aborted` \| `decode_failed` |

### Binary

Một gói Opus uplink (16 kHz, mono, 60 ms) mỗi frame. Chỉ được nhận khi đang `Listening` (hoặc khi `Speaking` với barge-in Watch đã arm).

Message sai schema, sai phase hoặc `type` lạ sau handshake chỉ bị log và bỏ qua, không đóng phiên ([ADR 0180](../adr/0180-voice-protocol-and-session.md)).

## 5. Message server → client

| `type` | Field | Ghi chú |
| --- | --- | --- |
| `stt` | `session_id`, `text` | Văn bản người dùng đã được chấp nhận. Một final ASR không rỗng phát đúng một `stt` trước khi LLM chạy |
| `llm` | `session_id`, `text` | Một đoạn câu trả lời của model sẽ được đọc |
| `tts` | `session_id`, `state`, tùy trường hợp: `text`, `request_id`, `source`, `outcome`, `reason`, `reminder_id`, `attempt_id` | `state`: `start`, `sentence_start` (kèm `text`), `stop`, `result` |
| `mcp` | `session_id`, `payload` | JSON-RPC của Device MCP |
| `tool` | `session_id`, `turn_id`, `name`, `state` | `state`: `started` \| `completed` \| `failed`. Không có tham số hay kết quả. Chỉ gửi khi `features.tool_status` (Studio Assistant luôn nhận) |
| `turn_status` | `session_id`, `state`, `turn_id`, `outcome`, `reason` | Chỉ Studio Assistant. `completed` luôn có `outcome: "normal"`. `listening_ready` gửi sau khi ASR worker mở |
| `speaker` | `state` | Chỉ khi `features.speaker_status`; không có danh tính hay điểm |

Thứ tự phát một lượt trả lời bình thường:

```text
tts:start → tts:sentence_start (0..n) → binary Opus (n gói) → tts:stop
```

- `tts:start` chỉ gửi khi đã có audio phát được; `tts:stop` chỉ sau gói cuối đã gửi hết.
- Khi `abort` hoặc barge-in thắng race, server bỏ phần còn lại của lượt cũ và gửi tối đa một `tts:stop` nếu đã gửi `tts:start`. Gói đã gửi không thu hồi được; sau `tts:stop` không có Opus cũ nào nữa.
- Các frame text của server liệt kê field theo thứ tự chữ cái; client không nên phụ thuộc thứ tự key.

## 6. State của phiên

```text
AwaitHello → Ready → Listening → Processing → Speaking → (Ready | Listening)
```

`Ready` nghĩa là socket còn sống nhưng không thu micro (khác "idle timeout"). Manual quay về `Ready` sau mỗi lượt; Auto/Realtime quay về `Listening`.

## 7. Đóng kết nối

| Close code | Ý nghĩa |
| --- | --- |
| 1000/1001 | Đóng bình thường; `1001` còn dùng cho Idle Close (`websocket.idle_timeout_ms`, mẫu 300 000 ms, `0` tắt) và drain khi server tắt |
| 1002 | Lỗi protocol trong handshake |
| 1008 | Snapshot bảo mật mà phiên giữ bị thu hồi (System MCP grant, External MCP tool, speaker policy) |
| 1009 | Frame hoặc message ghép vượt `max_frame_bytes` |
| 1011 | Khởi tạo runtime phiên thất bại |
| 1013 | Hàng đợi điều khiển của phiên đầy |

Kết nối mới của cùng Device ID thay thế phiên cũ, nhưng kết nối mới lỗi khởi tạo không làm hỏng phiên đang khỏe. `websocket.write_timeout_ms` (mẫu 10 000) giới hạn mỗi lần gửi tới peer ngừng đọc; `websocket.ping_interval_ms` mặc định `0` (không heartbeat, [ADR 0180](../adr/0180-voice-protocol-and-session.md)), nếu bật phải nhỏ hơn `idle_timeout_ms`.

## 8. Ví dụ phiên Auto

```text
C→S  (HTTP upgrade với Protocol-Version/Device-Id/Client-Id/Authorization)
C→S  {"type":"hello","version":1,"transport":"websocket","audio_params":{…}}
S→C  {"type":"hello","session_id":"abc","transport":"websocket","audio_params":{…24000…}}
C→S  {"type":"listen","state":"start","mode":"auto"}
C→S  <binary Opus> × n          (người dùng nói)
S→C  {"type":"stt","session_id":"abc","text":"mấy giờ rồi"}
S→C  {"type":"tts","session_id":"abc","state":"start"}
S→C  {"type":"tts","session_id":"abc","state":"sentence_start","text":"Bây giờ là chín giờ."}
S→C  <binary Opus> × m
S→C  {"type":"tts","session_id":"abc","state":"stop"}
     (server tự re-arm, tiếp tục ở Listening)
```

## Liên quan

[Flow 01](../flows/01-websocket.md) · [VAD](../flows/02-vad.md) · [ASR](../flows/03-asr.md) · [TTS](../flows/05-tts.md) · [Interrupt](../flows/06-interrupt-cancellation.md) · [ADR 0180](../adr/0180-voice-protocol-and-session.md) · [Studio Assistant](../api/studio-assistant.md)
