# Đánh giá thiết kế flow WebSocket Voice

Ngày: 2026-11-20. Phạm vi: `crates/vela-server/src/app/transport/websocket` (~2k dòng) và `crates/vela-server/src/session/actor` (~10k dòng gồm tests).
Thuật ngữ: **module**, **interface**, **depth**, **seam**, **adapter**, **leverage**, **locality** theo nghĩa của skill `codebase-design`.

## 1. Bản đồ flow hiện tại

```
HTTP upgrade ─► websocket::handler ─► admission::admit ─► Admission::{Voice, Enrollment} | Rejection
                                                               │
                                       on_upgrade ─► session::handle_socket   (≈480 dòng, một hàm)
                                                               │
   ┌───────────────────────────────────────────────────────────┼────────────────────────────────────┐
   │ 1. chờ ClientHello (timeout, close 1002/1009)              │                                    │
   │ 2. tạo 5 channel + GenerationGate + watch shutdown         │                                    │
   │ 3. SessionActor::new_with_runtimes_and_limiter_and_outbound + 27 lần with_*(...)                │
   │ 4. spawn reminder worker (ReminderCoordinator)             │                                    │
   │ 5. gửi ServerHello, start_mcp_discovery, spawn WebSocketWriter                                  │
   │ 6. register ActiveDeviceSessions + DevicePresence          │                                    │
   │ 7. reader loop: close reasons / idle / writer stopped / frame → SessionEvent                    │
   │ 8. teardown theo thứ tự cố định (unregister → actor → reminder → lanes → writer → drain)       │
   └────────────────────────────────────────────────────────────────────────────────────────────────┘

reader ──SessionEvent──► SessionActor::run  (select: ingress | tick 1 ms)
                              │  tick: poll_llm_start_wait, drain_reported_outcomes
                              │        (try_recv: writer, async calls, template prep, ASR, VAD,
                              │         speaker gate, LLM), drain_speech_output
                              ▼
               urgent / control / audio lanes ──► WebSocketWriter (biased select + PlaybackArbiter)
                              ▲                                   │
                              └──────── WriterEvent::TurnClosed ◄─┘
```

## 2. Điểm làm tốt (nên giữ)

| Module | Vì sao nó deep |
|---|---|
| `admission::admit` ([admission.rs](../crates/vela-server/src/app/transport/websocket/admission.rs)) | Mọi quyết định trước 101 nằm sau một hàm trả `Admission` hoặc `Rejection`, và `Rejection` tự mang response và log. Handler không cần biết auth, device kind hay runtime. |
| `PlaybackArbiter` ([writer.rs](../crates/vela-server/src/app/transport/websocket/writer.rs)) | Phần trọng tài playback là pure, không I/O. Bất biến "mỗi turn đóng đúng một `TurnClosed`" nằm ở một chỗ. |
| `WebSocketWriter` + ba lane ưu tiên | Đây là nơi duy nhất gọi `send`. Ưu tiên `urgent > control > audio` và write timeout có locality tốt. |
| `SessionCloseSet` ([close.rs](../crates/vela-server/src/app/transport/websocket/close.rs)) | Bốn nguồn đóng phiên gộp lại thành một `cancelled() -> CloseReason`. |
| `GenerationGate`, `TurnContext` | Generation là epoch hủy và không bị tái dùng. Một turn có một token riêng. |

## 3. Vấn đề, theo thứ tự ưu tiên

### 3.1 Không có module "Voice Session" nào: vòng đời phiên nằm trong hàm transport

[`handle_socket`](../crates/vela-server/src/app/transport/websocket/session.rs) làm cả tám bước ở mục 1 trong cùng một hàm. Vài kiến thức quan trọng chỉ có ở đây:

- Thứ tự teardown. Nếu đổi thứ tự `drop(writer_shutdown_tx)` thì drain bị deadlock, và chỉ có comment cảnh báo điều đó.
- `writer_shutdown_tx` phải sống lâu hơn sender của actor.
- `start_mcp_discovery` phải chạy sau khi ServerHello đã vào lane.
- Reminder là phiên được register hay không (`physical_connection || reminder_session`).

**Deletion test:** nếu xóa `handle_socket`, toàn bộ độ phức tạp trên sẽ xuất hiện lại ở mọi nơi muốn mở một Voice Session. Ví dụ là harness test hoặc một transport khác. Hiện tại cách duy nhất để chạy đủ vòng đời là đi qua socket thật, nên `tests/session_profile/harness.rs` phải dựng TCP listener với `tokio_tungstenite`.

**Đề xuất:** tạo một module `session::VoiceSession` với interface nhỏ:

```rust
let session = VoiceSession::open(admitted, hello.features, deps)?;   // dựng actor, lanes, reminder, registry
let (ingress, outbound) = session.endpoints();                       // reader đẩy SessionEvent; writer đọc lanes
session.close(reason).await;                                         // sở hữu toàn bộ thứ tự teardown
```

Transport chỉ giữ ba việc: handshake hello, vòng đọc frame → `SessionEvent`, và `WebSocketWriter`. Thứ tự teardown khi đó có locality, và test có thể mở phiên mà không cần socket.

### 3.2 Interface dựng `SessionActor` rộng gần bằng implementation

Interface hiện tại có 6 constructor (`new`, `new_with_history`, …, `new_with_runtimes_and_limiter_and_outbound`) và khoảng 25 hàm `with_*`. Có 39 call site (`SessionActor::new*`) trong `src` và `tests`. Caller phải biết những điều sau:

- Thứ tự gọi. `with_delivery_runtime_config` và `with_effective_profile` có thể lỗi, còn `with_pipeline_writer_terminal` phải chạy trước `pipeline_request_epoch`.
- Một số cờ cần ghép từ hai nguồn. Ví dụ `with_device_mcp(features.mcp && assistant_connection.is_none(), …)` và `with_turn_status(assistant && features.turn_status)`.
- Phần nào là tùy chọn. Nhiều tham số là `Option<…>`, còn `with_writer_outcome_probe_opt` chỉ dùng cho test.

Ở đây interface gần như bằng danh sách field. Đây là dấu hiệu của module **shallow**.

**Đề xuất:** dùng một giá trị `SessionSpec` (hoặc `AdmittedVoiceSession`) dựng từ `SocketRuntimes`, `ClientFeatures` và `AppConfig` bằng một hàm pure:

```rust
fn session_spec(runtimes: SocketRuntimes, features: &ClientFeatures, config: &AppConfig) -> SessionSpec
SessionActor::start(spec, outbound: OutboundLanes) -> Result<SessionActor, StartError>
```

Các luật ghép cờ (Web Assistant, Device MCP, tool_status, barge-in) chuyển vào `session_spec` và test được bằng unit test thuần. Test actor dùng `SessionSpec::test_default()` cùng vài field override, thay cho 6 constructor.

### 3.3 `SessionActor` có 110 field: phase cộng với rất nhiều cờ boolean

`SessionPhase` chỉ có 5 trạng thái. Trạng thái thật còn nằm trong các cờ như `listen_arm_pending`, `auto_speech_active`, `auto_reset_pending`, `tts_started`, `llm_finish_pending`, `turn_status_active`, `identification_finished`, cộng khoảng 15 `Option<…>` pending. Tổ hợp hợp lệ của chúng không được mã hóa ở đâu cả. `on_binary` dài khoảng 100 dòng và phải đọc phase, `listening_mode`, `vad_session`, `vad_cycle`, `auto_reset_pending`, `auto_speech_active` và `managed_switch_boundary`.

**Đề xuất:** tách các **internal seam** thành module deep, mỗi module tự sở hữu cờ của mình:

| Module mới | Gom các field | Interface gợi ý |
|---|---|---|
| `Capture` | `uplink_decoder`, `manual_capture`, `vad_*`, `asr_stream`, `auto_*`, `observe_pcm`, `pre_roll_samples` | `push(payload) -> CaptureStep`, `on_vad(ev)`, `on_asr(ev) -> Option<FinalText>` |
| `TurnDelivery` | `speech_output`, `pending_audio`, `pending_delivery`, `tts_started`, `generated_response`, `speech_origin` | `poll(now) -> Vec<Outbound>`, `on_writer(TurnClosed) -> DeliveryOutcome` |
| `LlmRound` | `llm_operation`, `pending_llm_start`, `pending_llm_delta`, `llm_finish_pending`, `llm_round`, `llm_messages` | `start(..)`, `on_event(ev) -> RoundStep` |

Nguyên tắc là **trả kết quả, không gây side effect**. Hiện tại `drain_speech_output_at` tự gọi `control_tx.try_send` và `audio_tx.try_send` ở năm chỗ, mỗi chỗ có nhánh lỗi riêng. Nếu `TurnDelivery::poll` trả về danh sách `OutboundMessage`, actor chỉ còn một chỗ đẩy vào lane và một chính sách khi lane đầy. Test kiểm tra kết quả trả về mà không cần channel.

Có thể làm việc này dần theo từng module, không cần viết lại actor. `TurnDelivery` nên đi đầu vì có locality cao nhất và có sẵn 1.4k dòng test trong `speech_output/tests.rs`.

### 3.4 Vòng `run` thức dậy mỗi 1 ms, thứ tự drain là bất biến ẩn

[`SessionActor::run`](../crates/vela-server/src/session/actor/ingress.rs) dùng `interval(1 ms)`, sau đó `try_recv` lần lượt khoảng 8 receiver theo thứ tự cố định trong `drain_provider_events`. Có hai hệ quả:

- Mỗi phiên idle vẫn thức dậy 1000 lần/giây. Đây là giả thuyết, chưa đo. Nên đo CPU với khoảng 50 phiên idle trước khi đổi.
- Thứ tự drain (async call → template prep → ASR → VAD → speaker → switch boundary → LLM) là một phần của interface nhưng chỉ được ghi trong comment.

**Đề xuất:** giữ một hàm `step(now)` deterministic. `pump_workers` đã là bản test của hàm này. Hàm `step` trả `next_deadline()`, tức là lấy min của pacing của SpeechOutput, deadline identification, expiry của MCP/job và voice admission wait. `run` khi đó chỉ chờ `select!` trên các receiver cùng `sleep_until(next_deadline)`. Interface test không đổi (`step` hoặc `pump_workers`), còn thứ tự drain trở thành một hàm có tên và có test.

### 3.5 Seam chỉ dành cho test nằm trong production

- `WriterOutcomeProbe` và `writer_outcomes_withheld()` làm hành vi của `run` thay đổi theo cờ test.
- `writer_events: Option<…>`. Khi `None`, `drain_speech_output_at` tự giả lập `WriterEvent::TurnClosed { Normal }`. Đây là một **adapter** thứ hai của writer nằm ngay trong actor. Production không bao giờ đi qua nhánh này, nhưng mọi người đọc code đều phải hiểu nó.

**Đề xuất:** biến seam actor ↔ writer thành seam thật với hai adapter thật. Actor phát `OutboundMessage` và nhận `WriterEvent`, như hiện tại. Adapter thứ hai là một `FakeWriter` in-memory dựng trên `PlaybackArbiter`, vì phần đó đã I/O-free. Test giữ outcome bằng cách điều khiển `FakeWriter`, không cần hook trong actor. Sau đó có thể xóa nhánh `writer_events.is_none()` và probe.

### 3.6 Giao thức Reminder rò vào reader loop của transport

`handle_socket` biết các việc sau của Reminder:

- route riêng `ClientMessage::Reminder`
- kiểm tra `inbound == session_id`
- spawn một worker
- dựng `ReminderCoordinator` hai lần: một lần lúc mở phiên, một lần lúc `on_session_closed`

Actor cũng có `with_reminder_events`, `with_reminder_tools` và `with_reminder_turn_wakeup`. Như vậy kiến thức về Reminder nằm rải ở ba nơi.

**Đề xuất:** dùng một adapter `SessionReminders` gắn vào `VoiceSession` (xem 3.1), có `on_client_event`, `on_turn_boundary` và `on_closed`. Reader loop chỉ đẩy mọi `ClientMessage` vào ingress.

### 3.7 JSON wire-format được ghép trong actor

Actor dựng `serde_json::json!({"type":"llm",…})`, `{"type":"tts","state":"sentence_start",…}` và `direct_control("start"/"stop")` ngay trong logic delivery. Trong khi đó [`protocol/server.rs`](../crates/vela-server/src/protocol/server.rs) chỉ có 70 dòng. Vì vậy giao thức downlink không có locality: muốn đổi một field thì phải tìm trong `session/actor/*`.

**Đề xuất:** `OutboundMessage` mang enum typed `ServerMessage`, và chỉ writer (hoặc `protocol::server`) serialize. Việc này cũng giúp phiên bản V2 của giao thức sau này.

### 3.8 Hai nơi cùng phát Close cho một lý do đóng

Với `CloseReason::Revoked`, transport tự đẩy `Close(1008)` vào urgent lane rồi gửi thêm `SecurityInvalidated`, và actor cũng gửi `Close(1008)`. Actor còn tự kiểm tra `speaker_security_revoked()` trên mỗi frame. Nên để **actor là nơi duy nhất quyết định close frame**, còn transport chỉ chuyển lý do vào. Vấn đề này nhỏ và có thể làm cùng 3.1.

## 4. Lộ trình gợi ý

| Bước | Thay đổi | Rủi ro | Lợi ích |
|---|---|---|---|
| 1 | 3.5 `FakeWriter` dựa trên `PlaybackArbiter`, bỏ nhánh `writer_events: None` và probe | Thấp | Gỡ adapter ẩn, test rõ hơn |
| 2 | 3.2 `SessionSpec` + hàm pure ghép cờ | Thấp–vừa (39 call site) | Interface dựng actor từ khoảng 30 bước còn 1 |
| 3 | 3.1 + 3.6 + 3.8 `VoiceSession::open/close` | Vừa | Vòng đời và teardown có locality, test không cần socket |
| 4 | 3.3 tách `TurnDelivery`, sau đó `Capture`, rồi `LlmRound` | Vừa, làm dần | Actor nhỏ lại, các module trả kết quả |
| 5 | 3.4 `step(now) -> next_deadline` | Vừa, cần đo trước | Bỏ tick 1 ms, thứ tự drain có tên |
| 6 | 3.7 typed `ServerMessage` | Thấp | Giao thức downlink có locality |

Bước 1–2 nên làm trước vì chúng là nền cho việc test các bước sau qua interface mới.

## 5. Kết quả sau khi triển khai

Ticket nằm trong `.scratch/ws-voice-redesign/issues/01–08`, branch `feat/ws-voice-redesign`.

| Mục | Kết quả |
|---|---|
| 3.1 | [`voice_session.rs`](../crates/vela-server/src/app/transport/websocket/voice_session.rs) chứa `VoiceSession::open/end/on_text/on_binary/close`, giữ thứ tự teardown ở module doc. `handle_socket` chỉ còn handshake và vòng đọc frame. |
| 3.2 | [`session/features.rs`](../crates/vela-server/src/session/features.rs) có `SessionFeatures::negotiate`, gom luật ghép cờ, có unit test. `VoiceSession::open` là chỗ dựng actor duy nhất. |
| 3.3 | Tách được hai module trả kết quả, mỗi module có unit test riêng: [`VadCapture`](../crates/vela-server/src/session/actor/vad_capture.rs) cho chu kỳ VAD và [`LlmTextBacklog`](../crates/vela-server/src/session/actor/llm_backlog.rs) với seam `DeltaSink`. Delivery tách thành một handler cho mỗi `SpeechOutputEvent`. `TurnDelivery` như một struct riêng chưa làm. |
| 3.4 | `step(now)` có tên. Phiên quiescent step mỗi 20 ms thay vì 1 ms, nên CPU của 50 phiên idle giảm 84% (đo trên debug build). Cách event-driven hoàn toàn vẫn để mở. |
| 3.5 | [`WriterLink`](../crates/vela-server/src/session/actor/writer_link.rs) có hai adapter `Socket` và `Loopback`. Actor không còn đọc probe trực tiếp. |
| 3.6 | Reminder được gom vào `SessionReminders` trong `voice_session.rs`. |
| 3.7 | [`protocol/downlink.rs`](../crates/vela-server/src/protocol/downlink.rs) có các frame typed, output giống từng byte với `json!` cũ. |
| 3.8 | Cố ý giữ: revocation đẩy `Close(1008)` thẳng vào lane urgent để không chờ mailbox đầy. Quyết định này chỉ nằm ở `VoiceSession::end`. |
