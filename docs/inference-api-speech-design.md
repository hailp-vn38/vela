# Speech trên Inference API: thiết kế

Status: đã triển khai bước 1–4, 6 và 7 (2026-12-22), xem [ADR 0174](adr/0174-inference-api-speech.md). Chưa có MP3 (bước 5, chờ xác nhận giấy phép); chưa nghe thử với provider thật.
Liên quan: [ADR 0160](adr/0160-inference-api.md) (Inference API), [ADR 0171](adr/0171-web-managed-models-and-providers.md) (provider mặc định), [ADR 0096](adr/0096-background-llm-with-voice-reservation.md) (Voice giữ chỗ), [hướng dẫn Inference API](api/inference-api.md), [Providers](guides/providers.md).

Tài liệu này mô tả cách thêm `POST /v1/audio/speech` theo wire format OpenAI, stream audio trong lúc tổng hợp, và dùng lại các TTS provider đang có.

## 1. Cần gì để stream TTS

Stream ở đây nghĩa là client nghe được câu đầu trong khi server còn đang tổng hợp các câu sau. Cần đủ năm điều kiện:

| # | Điều kiện | Hiện trạng |
|---|---|---|
| 1 | **Nguồn PCM nhả dần** | Có một phần. `TtsWorker::synthesize` đã trả PCM qua `on_pcm`, nhưng nhiều engine chỉ gọi nó khi xong cả đoạn (mục 1.1) |
| 2 | **Chia văn bản thành đoạn ngắn** | Có `SentenceSegmenter`, nhưng private trong `session/speech_output/text.rs` |
| 3 | **Định dạng mã hóa được từng phần** | PCM và WAV chỉ cần code nhỏ. MP3 chưa có bộ mã hóa |
| 4 | **HTTP trả body theo chunk** | Axum hỗ trợ (`Body::from_stream`). Server không có lớp nén hay timeout nào chặn response |
| 5 | **Hủy và backpressure đúng** | Runtime có sẵn `cancel` và kênh PCM có giới hạn. Phần nối với HTTP chưa có |

Không cần WebSocket. Không bắt buộc SSE: mặc định của OpenAI là `stream_format: "audio"`, tức các byte audio trong body HTTP.

### 1.1. Engine nào tự nhả audio dần

| Provider | Khi nào có PCM đầu tiên trong một đoạn |
|---|---|
| ZeroTTS (`delivery_mode = stream`), VieNeu Turbo | Sau vài frame, trong lúc còn suy luận |
| Bambu, Kokoro Lite, ViFastTTS, VieNeu Nano | Sau mỗi mẩu văn bản mà engine tự cắt |
| Kokoro, ZeroTTS (`delivery_mode = file`) | Khi xong cả đoạn |
| Edge, ChillAudio, ChillAudio Task | Khi tải xong và giải mã xong MP3 của cả đoạn |

Vì vậy **chia câu là điều kiện chính**: nó làm mọi provider stream được ở mức câu mà không phải sửa provider. Đoạn ngắn còn tránh hai giới hạn có sẵn: vài engine từ chối văn bản quá 8192 byte, và ZeroTTS dừng với lỗi khi một đoạn vượt giới hạn frame (khoảng 20 giây audio).

### 1.2. Điều quyết định độ trễ và độ mượt

- **Byte đầu tiên** = nạp model (nếu chưa nạp) + chờ chỗ + tổng hợp đoạn đầu. Bật `preload` cho provider hay dùng để bỏ phần nạp model.
- **Phát liền mạch** cần tốc độ tổng hợp nhanh hơn tốc độ phát. Engine chậm hơn thời gian thực vẫn trả đúng audio, nhưng client phải đệm trước khi phát.
- **Reverse proxy** không được gom body. Response gửi kèm `X-Accel-Buffering: no` cho nginx.

## 2. Wire contract

`POST /v1/audio/speech`, header `Authorization: Bearer vela-sk-...`, body JSON.

| Trường | Bắt buộc | Quy tắc |
|---|---|---|
| `model` | có | `tts/<provider key>` cho một provider TTS đang bật. `tts` hoặc `tts-1` cho provider TTS mặc định của server |
| `input` | có | 1–4096 ký tự, có ít nhất một chữ hoặc số |
| `voice` | không | ID giọng hoặc `female`/`male` theo voice catalog của adapter. Thiếu, `default` hoặc `alloy`: giọng trong cấu hình provider. Giọng khác: 400, `param: "voice"` |
| `response_format` | không | `mp3` (mặc định), `wav`, `pcm`. `opus`, `aac`, `flac`: 400. Khi chưa có MP3: thiếu trường này hoặc `mp3` cũng là 400 |
| `stream_format` | không | `audio` (mặc định). `sse`: 400 ở bản đầu (mục 7) |
| `speed` | không | Chỉ `1.0`. Tốc độ hiện là cấu hình của provider, không phải của từng lần đọc |
| `instructions` | không | Chuỗi rỗng được bỏ qua; có nội dung thì 400 |

OpenAI bắt buộc có `voice`. Ở đây trường này không bắt buộc, vì mỗi provider đã có sẵn một giọng.

Audio luôn là mono 24 kHz:

| Format | Content-Type | Chi tiết |
|---|---|---|
| `mp3` | `audio/mpeg` | CBR 64 kbps |
| `wav` | `audio/wav` | PCM 16-bit. Độ dài trong header là `0xFFFFFFFF` vì chưa biết trước |
| `pcm` | `audio/pcm` | 16-bit little-endian, không header |

`GET /v1/models` thêm mỗi provider TTS đang bật với id `tts/<key>`, và `tts` khi server có TTS mặc định. API Model Alias ở bản đầu vẫn chỉ dành cho Gateway Model.

### 2.1. Lỗi

Dùng nguyên `InferenceError` và JSON lỗi đang có.

| Tình huống | HTTP | `code` |
|---|---|---|
| Không có provider, hoặc provider tắt, hoặc chưa đặt TTS mặc định | 404 | `model_not_found` |
| Trường sai kiểu, `input` rỗng hoặc quá dài, giọng không có | 400 | `invalid_request` |
| Format hoặc tham số không hỗ trợ | 400 | `unsupported_parameter` |
| Hết chỗ tạm thời | 429 | `rate_limited` |
| Provider không bao giờ có chỗ cho `/v1`, hoặc runtime chưa sẵn sàng | 503 | `model_unavailable` |
| Tổng hợp lỗi hoặc quá giờ | 502 | `upstream_error` |

Server chỉ gửi status 200 **sau khi có khối audio đầu tiên**. Lỗi sau đó làm body kết thúc bất thường: client thấy lỗi đọc chunked, không phải một file ngắn trông như thành công.

## 3. Module và seam

```
app/inference_api/speech.rs                 HTTP: đọc body, chọn Content-Type, trả Body
  ├── translate/speech.rs                   JSON → SpeechRequest (hàm thuần)
  ├── speech_encoder.rs                     PCM 24 kHz → pcm | wav | mp3 (không I/O)
  ▼
InferenceApi::speak(caller, request) → SpeechStream          ◄── external seam
  services/inference_api/speech/
  ├── catalog.rs     model → dòng providers type='tts'
  ├── segment.rs     văn bản → các đoạn
  └── pump.rs        lease, xin chỗ, tổng hợp, resample, timeout, hủy, usage
        ▼
  ProviderRuntimeManager::acquire_until → TtsWorkerRuntime     (dùng chung với Voice)
```

### 3.1. Interface của module speech

```rust
pub struct SpeechRequest {
    pub model: String,
    pub voice: Option<String>,
    pub input: String,
}

impl InferenceApi {
    /// Trả về khi đã có khối audio đầu tiên, nên mọi lỗi trước đó là một `Err` ở đây.
    pub async fn speak(
        &self,
        caller: &Caller,
        request: SpeechRequest,
    ) -> Result<SpeechStream, InferenceError>;
}

/// PCM mono 24 kHz theo thứ tự. Kết thúc bằng `None` là trọn vẹn; `Err` là bị cắt.
impl Stream for SpeechStream {
    type Item = Result<Vec<i16>, InferenceError>;
}
```

Caller chỉ cần biết ba điều: `Ok` nghĩa là đã có audio, `None` nghĩa là đủ audio, và drop stream là hủy. Đây là một deep module: chia câu, chờ chỗ, sample rate, timeout, dọn worker và usage đều nằm sau interface này.

**Deletion test:** bỏ module này thì HTTP handler phải tự quản lý lease, worker, resample và việc hủy. Nếu sau này `tts_synthesize` cũng cần stream, phần đó sẽ bị lặp lại.

### 3.2. Các seam đã có và seam không tạo thêm

- **`TtsProvider`/`TtsWorker`** là seam thật, đã có nhiều adapter. Không sửa trait này.
- **Không thêm trait cho encoder.** Ba format là một `enum` với `push(&[i16]) -> Vec<u8>` và `finish() -> Vec<u8>`. Không ai ngoài HTTP handler cần thay nó.
- **Không đưa audio vào `InferenceStream` hay `FrameEncoder`.** Hai kiểu đó gắn với `LlmEvent`; ép chung sẽ làm interface của cả hai rộng ra.

### 3.3. Vì sao không dùng `synthesize_background_wav`

Hàm này phục vụ tool `tts_synthesize` và không hợp cho client bên ngoài:

- Khi không có chỗ Background, nó lấy chỗ Voice.
- Khi future bị drop, nó không gọi `cancel`. Slot chỉ được giải phóng qua `poll`, nên worker có thể bị giữ mãi.
- Giọng không khớp được đổi âm thầm sang giọng khác.
- Nó gom cả clip vào RAM, tối đa 16 MiB, rồi mới trả.

Lỗi thứ hai cũng ảnh hưởng tool hiện tại khi tool hết giờ. Nên sửa riêng, không gộp vào việc này.

## 4. Luồng xử lý

```
speak()
 1. catalog      model → DesiredProvider; không có → ModelNotFound
 2. lease        acquire_until(snapshot, admission_deadline)
 3. voice        khớp chặt với voice catalog → TtsSelection; không khớp → InvalidRequest(voice)
 4. pump task    lặp từng đoạn:
      a. chờ bộ đệm còn dưới 5 giây audio
      b. xin một chỗ Background và một worker rảnh
      c. poll PCM → resample về 24 kHz → i16 → bộ đệm
      d. gặp Finished thì trả worker
 5. chờ khối audio đầu tiên rồi trả SpeechStream
```

### 4.1. Chia đoạn

Tách `SentenceSegmenter` ra module dùng chung ở mức crate, cho cả Voice lẫn speech; hành vi của Voice giữ nguyên. Speech dùng giới hạn mặc định: tối đa 160 ký tự, ưu tiên cắt ở cuối câu.

Speech **không** áp dụng TTS Plain Text (`sanitize_tts_text`). Quy tắc đó bỏ các ký tự như `%` và `/`, làm mất nội dung client gửi. Chỉ chuẩn hóa NFC và bỏ các đoạn không có chữ hoặc số.

### 4.2. Chia chỗ với Voice

**Mỗi đoạn xin chỗ riêng rồi trả lại.** Voice Session mới vì thế chờ tối đa một đoạn, không phải cả văn bản 4096 ký tự. Đổi lại, audio của `/v1` có thể khựng giữa hai câu khi Voice đang bận.

- Đoạn đầu không có chỗ: trả 429 ngay.
- Các đoạn sau không có chỗ: chờ, tối đa 30 giây, rồi kết thúc bằng lỗi.
- Không bao giờ dùng `ProviderWorkloadClass::Voice`.

Permit chưa đủ để bảo vệ Voice. Với `workers.tts.replicas = "host_budget"`, pool có thể chỉ có một worker trong khi quota vẫn là hai. Khi đó `/v1` được cấp permit và chiếm worker duy nhất; Voice cũng được cấp permit nhưng không có worker, và lượt nói bị lỗi. Quy tắc thêm: **một đoạn chỉ được bắt đầu khi sau đó còn ít nhất một worker rảnh cho Voice**, kiểm trong cùng lock với lúc chọn worker. Pool chỉ có một worker thì trả 503.

Với mặc định (`tts_concurrency = 2`, `workers.tts.max_workers = 2`), toàn server tổng hợp một đoạn `/v1` tại một thời điểm. Tăng cả hai giá trị nếu cần nhiều hơn.

### 4.3. Backpressure

PCM của đoạn đang chạy luôn được nhận hết vào bộ đệm, kể cả khi client đọc chậm. Pump chỉ bắt đầu đoạn mới khi bộ đệm còn dưới 5 giây. Nhờ vậy client chậm không giữ worker, và RAM mỗi request bị chặn ở 5 giây cộng một đoạn (khoảng 1–2 MB).

### 4.4. Hủy và timeout

- **Client ngắt kết nối:** Axum drop body, `SpeechStream` drop theo và báo hủy cho pump. Pump gọi `cancel(lease)` rồi **tiếp tục poll** tới sự kiện kết thúc hoặc `CleanupTimedOut`, sau đó mới nhả `ResourceLease`.
- **Engine không có tiến triển:** runtime dùng `tts.timeout_ms` (mặc định 15 giây), gia hạn mỗi khi có PCM. Timeout tính theo đoạn.
- **Tổng thời gian:** 600 giây mỗi request, tính cả lúc client không đọc.
- **Server dừng:** pump theo token dừng chung của server.

### 4.5. Resample

`DownlinkResampler` chỉ đổi 48 kHz sang 24 kHz và giữ trạng thái, nên dùng một instance cho cả request. PCM 24 kHz đi thẳng. Sample rate khác bị coi là lỗi, giống `canonical_downlink.rs`; bản đầu không thêm resampler tổng quát.

## 5. Thay đổi ở `TtsWorkerRuntime`

| Thay đổi | Lý do |
|---|---|
| `start_background(text, selection)` thay cho `start_background(text)` | Nhận giọng theo request. Hiện chỉ có test gọi hàm này |
| `start_background` từ chối khi không còn worker rảnh cho Voice | Mục 4.2 |
| `has_background_capacity()` trả `false` khi pool chỉ có một worker | Phân biệt 503 với 429. Tool `tts_synthesize` không bị ảnh hưởng vì đọc thẳng admission |
| `background_selection(voice) -> Result<TtsSelection, TtsError>` | Khớp giọng chặt, dùng voice catalog và `validate_diagnostic` có sẵn |

## 6. Usage

Migration mới thêm cột vào bảng có sẵn:

```sql
ALTER TABLE inference_api_usage_hourly ADD COLUMN input_characters INTEGER NOT NULL DEFAULT 0;
```

- Ghi một lần cho mỗi request, cùng quy tắc `UsageRecorder`: chỉ stream đi tới cuối là thành công; lỗi hoặc client ngắt là `failures`.
- `input_characters` là số ký tự của những đoạn đã bắt đầu tổng hợp.
- Không tăng `unknown_usage` và không ghi vào `input_tokens`: speech không có token.
- Admin API và trang Usage hiện thêm số ký tự.
- Không ghi `input` vào log, giống nội dung chat.

## 7. Quyết định và phần để sau

| Quyết định | Lý do |
|---|---|
| **Có MP3 ngay bản đầu** | OpenAI SDK không gửi `response_format` thì chờ MP3 |
| Bộ mã hóa MP3 là LAME, qua crate `mp3lame-encoder` | Đây là lựa chọn đề xuất, **cần xác nhận giấy phép**: crate ghi LGPL-3.0 và link tĩnh, còn project này là MIT. Khi phân phối binary phải đáp ứng điều khoản LGPL. Cũng cần thử mã hóa từng phần trước khi chốt |
| Mọi provider TTS đang bật đều lộ trên `/v1` | Giống Gateway Model đang bật. Key `/v1` vốn có toàn quyền |
| Lỗi giữa chừng thì ngắt body | Format audio không có chỗ để chèn lỗi |

Để sau, khi có nhu cầu thật:

- **`stream_format: "sse"`**: event `speech.audio.delta` chứa audio base64 và `speech.audio.done`. Lợi ích là báo được lỗi giữa chừng. Chỉ thêm một cách đóng gói ở HTTP, không đổi `speak()`.
- **Opus**: đã có encoder, còn thiếu đóng gói Ogg.
- **`speed` theo request**: phải thêm vào `TtsSynthesisRequest` và từng adapter.
- **Edge và ChillAudio nhả MP3 dần**: giảm độ trễ của đoạn đầu, không đổi interface.
- **Alias cho TTS**, và `/v1/audio/transcriptions`.

## 8. Các bước triển khai

Mỗi bước là một commit chạy được. Test chạy qua `scripts/agent-test.sh`.

1. **Tách `SentenceSegmenter`** ra module dùng chung. → Test speech output hiện có vẫn pass.
2. **Sửa `TtsWorkerRuntime`** (mục 5). → Test: pool một worker bị từ chối; pool hai worker còn một rảnh cũng bị từ chối; giọng lạ báo lỗi.
3. **Module speech và `speak()`**. → Test ở mục 9, qua interface `speak()`.
4. **HTTP với `wav` và `pcm`**, cùng `/v1/models`. → Test request thật qua router, gồm lỗi 400, 404, 429, 503.
5. **MP3**, sau khi xác nhận giấy phép. → Test: giải mã lại bằng `symphonia`, đúng sample rate và độ dài.
6. **Usage**, Admin API và Admin Web. → Test migration và tổng hợp usage.
7. **Tài liệu**: ADR mới, `api/inference-api.md`, GLOSSARY (định nghĩa Inference API và API Model Id hiện chỉ nói về Gateway Model), CHANGELOG.

## 9. Kiểm thử

Test đi qua `speak()` với một `TtsProvider` giả, vì đó là seam đã có.

| Kịch bản | Kết quả cần thấy |
|---|---|
| Hai đoạn, đoạn hai bị giữ lại | Nhận được audio đoạn một trước khi đoạn hai xong |
| Drop stream giữa đoạn | Worker nhận cờ hủy, slot và permit được trả lại |
| Client không đọc | Đoạn đang chạy xong, worker rảnh, đoạn mới chưa bắt đầu |
| Voice cần chỗ giữa hai đoạn | Voice vào trước, speech chờ rồi chạy tiếp |
| Pool một worker | `Unavailable`, Voice vẫn bắt đầu được |
| Lỗi ở đoạn đầu | `speak()` trả `Err`, không có 200 |
| Lỗi ở đoạn hai | Item cuối là `Err`, usage ghi một failure |
| PCM 48 kHz chia chunk tùy ý | Tổng số mẫu bằng một nửa, không reset filter giữa các chunk |

Kiểm bằng tay trước khi xong: OpenAI SDK Python với `with_streaming_response`, `curl -N` phát qua `ffplay`, và nghe chỗ nối câu với ZeroTTS. Khi mỗi đoạn là một lượt riêng, ZeroTTS không tự chèn 320 ms im lặng giữa hai đoạn như trong Voice Session, nên có thể phải chèn khoảng nghỉ trong pump.
