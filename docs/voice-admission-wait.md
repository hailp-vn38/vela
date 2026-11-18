# Admission Wait cho Voice

Trạng thái: Accepted, 2026-11-18. ADR đi kèm: [ADR-0155](adr/0155-bounded-admission-wait-for-voice.md). Sửa một phần [ADR-0009](adr/0009-bounded-concurrency-overload.md). Tracker: [`.scratch/voice-admission-wait/`](../.scratch/voice-admission-wait/spec.md).

Tài liệu dùng thuật ngữ của `CONTEXT.md`: Provider Capacity, Workload Class, Reserved Voice Capacity, Admission Wait, Capacity Refusal, Conversational Turn, Generation ID, Speech Segment, LLM Operation, Active Turn Limiter. Thuật ngữ thiết kế: Module, Interface, Seam, Depth, Locality.

## 1. Bối cảnh

ADR-0009 chọn fail-fast: Voice operation không có Provider Capacity thì bị từ chối ngay, và Conversational Turn đó kết thúc như khi provider lỗi. Quyết định này hợp lý khi capacity rộng và hiếm khi hết.

Hiện có ba điểm Voice xin Provider Capacity theo từng operation, cả ba đều gọi `ProviderRuntimeAdmission::try_admit`:

| Điểm | Code | Khi hết capacity |
|---|---|---|
| Bắt đầu LLM Operation | `workers/llm/mod.rs` `LlmRuntime::start` | `delivery.rs` dọn turn, ghi `llm_operation_start_failed` |
| Mỗi Speech Segment của TTS | `workers/tts/stream.rs` `start_internal` | `SpeechOutputError::Synthesis`, cả generation bị huỷ |
| Mở ASR/VAD/Speaker | `workers/slot`, `workers/speaker.rs` | Không nghe được |

Bước 1–4 của đợt tối ưu capacity ([CapacityPlan](../crates/vela-server/src/providers/capacity.rs)) cho phép thu hẹp pool TTS theo số core (`workers.tts.replicas = "host_budget"`). Pool hẹp hơn thì hết capacity thường xuyên hơn, nên fail-fast trở thành rào cản để bật tuỳ chọn đó.

## 2. Vấn đề

### P1. Quá tải thoáng qua giết cả turn

Hai Voice Session cùng trả lời, mỗi bên giữ một worker TTS. Session thứ ba có Speech Segment đầu tiên sẵn sàng 200 ms trước khi một worker rảnh. Hiện tại session thứ ba mất cả câu trả lời, dù chờ 200 ms là đủ.

### P2. Capacity và worker của TTS lệch nhau giữa các Speech Segment

Một TTS stream giữ (bind) một worker suốt Generation: `release_terminal` chỉ gỡ worker khỏi stream khi stream đóng. Nhưng permit Voice được xin lại cho **từng** Speech Segment và nhả ra khi segment xong.

Giữa hai segment, session khác có thể lấy permit vừa nhả. Session đó không tìm được worker chưa bind nên bị từ chối, permit được nhả lại. Nếu đúng lúc đó segment tiếp theo của turn đầu xin permit, nó bị từ chối và turn bị huỷ giữa chừng, dù worker của nó vẫn đang chờ sẵn. Đây là lỗi tiềm ẩn đã có, không phải do Admission Wait gây ra.

### P3. Không có thứ tự

Fail-fast không cần thứ tự. Khi đã cho chờ, nếu không có thứ tự thì một operation mới đến có thể vượt operation đã chờ lâu, và một Provider Diagnostic có thể lấy mất capacity vừa nhả trong khi Voice đang chờ.

## 3. Kịch bản

Mỗi kịch bản là một test qua Interface ở ticket tương ứng.

| # | Tình huống | Kết quả mong muốn |
|---|---|---|
| S1 | TTS hết capacity, một worker rảnh sau 200 ms, hạn chờ 1000 ms | Segment được admit, chờ khoảng 200 ms; turn tiếp tục |
| S2 | TTS hết capacity suốt 1000 ms | Capacity Refusal; turn kết thúc như provider lỗi (ADR-0009) |
| S3 | Người dùng barge-in khi turn đang chờ | Chờ bị bỏ ngay, không phát Capacity Refusal, không ghi lỗi |
| S4 | Turn A chờ trước, turn B chờ sau, một permit được nhả | A được admit; B vẫn chờ |
| S5 | Voice đang chờ, Provider Diagnostic xin capacity | Diagnostic bị từ chối ngay, kể cả khi permit vừa được nhả |
| S6 | Segment thứ hai của turn đang phát, session khác đang chờ | Segment thứ hai không chờ và không bị từ chối: stream đã giữ permit |
| S7 | `limits.voice_admission_wait_ms = 0` | Hành vi y hệt ADR-0009 hiện tại |
| S8 | Quota ghép (logical ∧ global ∧ physical), A chờ quota X, B chỉ cần quota Y còn trống | B được admit ngay: không ai chờ trước B trên Y |
| S9 | Một VAD Capture Cycle mở khi VAD hết capacity | Từ chối ngay như hiện tại; ASR/VAD không có Admission Wait |
| S10 | Shutdown khi có operation đang chờ | Mọi Admission Wait kết thúc là Capacity Refusal ngay khi admission đóng |

## 4. Thiết kế

### 4.1 Phạm vi

Admission Wait chỉ áp cho hai Voice operation ngắn, có điểm kết thúc rõ:

- Bắt đầu một LLM Operation.
- Lấy TTS stream cho Speech Segment đầu tiên của một Generation (xem 4.5).

Không áp cho:

- **ASR, VAD**: worker được pin cho cả stream hoặc cả VAD Capture Cycle (ADR-0040, ADR-0041). Capacity nhả ra theo nhịp phiên, hiếm khi trong vòng một giây, trong khi người dùng đang nói và audio không chờ được.
- **Speaker**: đi theo Voice Pipeline Processing Permit của pilot, có admission riêng.
- **Diagnostic, Background**: Admin và Background Task tự thử lại; chúng tiếp tục fail-fast.

### 4.2 Interface

Một Module duy nhất là `ProviderRuntimeAdmission` sở hữu thứ tự, ưu tiên và hạn chờ. Caller không tự viết vòng lặp thử lại.

```rust
impl ProviderRuntimeAdmission {
    /// Không đổi: Diagnostic và Background vẫn fail-fast.
    pub fn try_admit(&self, class: ProviderWorkloadClass)
        -> Result<ProviderCapacityPermit, ProviderAdmissionError>;

    /// Voice: admit ngay nếu được, nếu không thì xếp hàng tới `deadline`.
    pub fn admit_voice(&self, now: Instant, deadline: Instant) -> VoiceAdmission;
}

pub enum VoiceAdmission {
    Admitted(ProviderCapacityPermit),
    Waiting(AdmissionWait),
    Refused,
}

/// Một chỗ trong hàng. Drop là bỏ chỗ (barge-in, generation mới).
pub struct AdmissionWait { /* ticket, deadline */ }

impl AdmissionWait {
    /// Không block. Gọi lại ở mỗi lượt poll của caller.
    pub fn poll(&mut self, now: Instant) -> AdmissionWaitPoll; // Admitted(permit) | Pending | Refused
    /// Thời gian đã chờ, dùng cho log và histogram.
    pub fn waited_ms(&self, now: Instant) -> u64;
}

/// Kết quả LLM/TTS trả cho SessionActor; caller không thấy permit.
pub enum VoiceStart<Started, Wait> { Started(Started), Waiting(Box<Wait>), Refused, Failed }
pub enum VoiceStartPoll<Started> { Started(Started), Pending, Refused, Failed }
```

`Refused` luôn là Capacity Refusal. `Failed` là lỗi khởi động không do capacity: không có async runtime, stream không tồn tại, worker không healthy sau khi đã có permit, hoặc segment sau của một stream đã giữ permit (W7). `Failed` vẫn đi failure path của turn nhưng không tính là refusal.

Cấu hình `voice_admission_wait_ms = 0` được thực hiện bằng `deadline = now`: `admit_voice` admit ngay hoặc trả `Refused`, không tạo Admission Wait (W6). Vì vậy LLM và TTS chỉ có một đường gọi.

Thời điểm `now` do caller truyền vào, nên test kiểm tra hạn chờ mà không cần đồng hồ giả hay `sleep`.

Interface dạng poll vì cả hai caller đều chạy trong SessionActor. SpeechOutput vốn dùng mô hình kéo (ADR-0006), được drive bởi `worker_tick` 1 ms. Block actor để chờ capacity sẽ làm mất barge-in và control message. Nếu sau này có caller async thì thêm một hàm `async` mỏng trên cùng hàng đợi; hàng đợi không đổi.

### 4.3 Thứ tự và ưu tiên

- Mỗi `AdmissionWait` có một số thứ tự toàn cục, cấp khi bắt đầu chờ.
- Một Voice operation được admit khi mọi quota của nó còn chỗ, **và** không có operation nào chờ trước nó trên bất kỳ quota nào trong số đó. Quy tắc này cho FIFO trên từng quota dùng chung, nhưng không bắt B chờ A khi hai bên không chung quota nào (S8).
- `admit_voice` gọi lần đầu cũng tuân theo quy tắc trên: operation mới không vượt operation đang chờ (S4).
- Khi một quota có Voice đang chờ, `try_admit(Diagnostic)` và `try_admit(Background)` trên quota đó bị từ chối (S5). `try_admit(Voice)` giữ fail-fast như cũ cho caller chưa chuyển sang `admit_voice` (ASR, VAD, Speaker). Đây là mở rộng tự nhiên của Reserved Voice Capacity: capacity vừa nhả thuộc về Voice đang chờ trước.
- Admission đóng (shutdown, unload) thì mọi wait trả `Refused` (S10).

### 4.4 Hạn chờ

- Config: `limits.voice_admission_wait_ms`. Giá trị `0` giữ đúng hành vi ADR-0009 (S7).
- Mặc định: `1000` (đã chốt). Lâu hơn khoảng một giây thì người dùng nghe như hệ thống treo, và trả lời bằng lỗi rõ ràng sẽ tốt hơn. Vì mặc định đã bật, deployment nâng cấp sẽ chuyển từ fail-fast sang chờ có hạn mà không cần sửa config; muốn giữ hành vi cũ thì đặt `0`.
- Hạn tính từ lúc operation bắt đầu chờ. Nó không cộng vào và không thay thế `tts.timeout_ms`: timeout TTS chỉ bắt đầu khi worker nhận việc.
- Validation nằm trong `CapacityPlan` cùng các giới hạn capacity khác.

### 4.5 TTS: permit theo stream, không theo Speech Segment

Để sửa P2, permit Voice của TTS được xin một lần khi stream nhận Speech Segment đầu tiên, và giữ tới khi stream đóng (Generation kết thúc hoặc bị huỷ). Admission khi đó khớp với việc worker đã bind vào stream:

- Chỉ segment đầu tiên có thể chờ hoặc bị Capacity Refusal.
- Các segment sau không bao giờ thiếu capacity (S6).
- Throughput không giảm: worker vốn đã bị bind suốt stream, permit chỉ phản ánh đúng điều đó.

Background TTS (`start_background`) không dùng stream và giữ nguyên.

### 4.6 Huỷ

SessionActor drop `AdmissionWait` khi Generation ID đổi (barge-in, turn mới, đóng session). Drop gỡ ticket khỏi hàng đợi và đánh thức operation kế tiếp. Không có Capacity Refusal và không ghi lỗi (S3).

### 4.7 Phía thiết bị

Wire protocol không đổi. Trong khi chờ, Voice Session vẫn ở Processing. `tts:start` vẫn chỉ gửi khi có AudioPacket đầu tiên (ADR-0031), nên thời gian chờ chỉ thể hiện là độ trễ trước câu trả lời.

### 4.8 Quan sát

| Event | Trường | Khi nào |
|---|---|---|
| `voice_admission_waiting` | `subsystem` (`voice.llm`/`voice.tts`), `workload` (`llm`/`tts`), `turn_id`, `generation` | Bắt đầu chờ |
| `voice_admission_granted` | Các trường trên cùng `waited_ms` | Được admit sau khi đã chờ |
| `voice_admission_refused` | Các trường trên cùng `waited_ms` | Capacity Refusal, kể cả khi bị từ chối ngay (`waited_ms = 0`). Lỗi khởi động `Failed` không phát event này |

Các event không ghi nội dung hội thoại. Admit ngay không phát event; huỷ wait chỉ phát event `waiting` đã ghi lúc bắt đầu, không phát kết quả giả.

Histogram cố định `provider_runtime.metrics.voice_admission_wait_ms` được export cùng snapshot Provider Runtime Manager. Các mẫu được chia theo `workloads.llm|tts.granted|refused`; mỗi summary có `count`, `sum_ms` và `buckets`, dùng chung `upper_bounds` với duration metric hiện có. Hai nhãn workload và hai outcome có cardinality cố định. S1 tạo mẫu `tts.granted`, S2 tạo mẫu `tts.refused`; cùng số liệu LLM cho biết khi nào pool quá hẹp. Đây là bằng chứng cần có trước khi bật `host_budget` ở production.

## 5. Ngoài phạm vi

- Admission Wait cho ASR, VAD, Speaker, Diagnostic, Background.
- Báo cho thiết bị biết đang chờ (ví dụ một control message "busy").
- Đổi Active Turn Limiter: đó là capacity domain riêng, vẫn fail-fast.
- Đổi mặc định `workers.tts.replicas` sang `host_budget`: quyết định sau khi có số liệu `waited_ms`.

## 6. Kế hoạch triển khai

Ticket 04 sửa lỗi P2 và làm trước, độc lập: nó không cần hàng đợi và đúng cả khi `voice_admission_wait_ms = 0`.

| Ticket | Kết quả | Phụ thuộc |
|---|---|---|
| 04 | TTS: permit theo stream (4.5), kèm test hồi quy cho P2. Làm trước, merge riêng | — |
| 01 | Test đặc tả S1–S10 qua Interface của `ProviderRuntimeAdmission` với đồng hồ giả | — |
| 02 | Hàng đợi, `admit_voice`, `AdmissionWait`, ưu tiên Voice trong `try_admit` | 01 |
| 03 | `limits.voice_admission_wait_ms` và validation trong `CapacityPlan` | — |
| 05 | SpeechOutput và LLM start dùng `admit_voice`; huỷ khi Generation ID đổi | 02, 03, 04 |
| 06 | Log event và histogram `waited_ms` | 05 |

## 7. Kiểm thử

- Chạy qua `scripts/agent-test.sh`, test hẹp trước (`targeted workers::admission vela-server`, `targeted workers::tts vela-server`, `targeted tts_worker_runtime vela-server`), sau đó `package vela-server`.
- Test hàng đợi dùng đồng hồ do test điều khiển, không `sleep` thật.
- S6 và P2 cần một test tái hiện xen kẽ: segment 1 xong, session khác xin capacity, segment 2 xin capacity.
- Không chạy được test nào thì ghi NOT_RUN, không ghi PASS.

## 8. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Hàng đợi trên quota ghép gây chờ chéo khó hiểu | Quy tắc 4.3 chỉ xét quota dùng chung; S8 khoá hành vi bằng test |
| Ticket bị bỏ quên làm nghẽn hàng | Ticket gắn với `AdmissionWait`, Drop luôn gỡ; hạn chờ là chặn trên |
| Giữ permit TTS theo stream làm turn dài chiếm capacity lâu | Worker vốn đã bị bind suốt stream; không có capacity thật nào bị mất thêm |
| Chờ làm che mất pool quá hẹp | `waited_ms` và `voice_admission_refused` được log và đo |
| Poll 1 ms tốn CPU khi nhiều session cùng chờ | Poll chỉ đọc trạng thái dưới một mutex ngắn; số session bị chặn bởi Active Turn Limiter |

## 9. Câu hỏi mở

Đã chốt:

- Mặc định `voice_admission_wait_ms = 1000` (mục 4.4).
- LLM Operation có Admission Wait như TTS (mục 4.1). Dù LLM từ xa thường có capacity lớn, `llm_concurrency` mặc định chỉ là 2, nên turn thứ ba đến cùng lúc vẫn cần được chờ thay vì bị từ chối.
- Ticket 04 (permit theo stream) tách ra làm trước như một bản sửa lỗi độc lập cho P2 (mục 6).

Không còn câu hỏi mở.
