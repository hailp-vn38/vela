# Cải tiến provider TTS/LLM và luồng test provider

Ngày lập: 2026-11-14. Trạng thái: đã triển khai mã cho mục 1–3; mục 4–5 còn là đề xuất.

Tài liệu mô tả 5 hạng mục cải tiến cho phần provider TTS, provider LLM và tính năng test provider trong Admin. Mỗi hạng mục nêu hiện trạng kèm vị trí code, vấn đề, thay đổi đề xuất, cách kiểm chứng và điều kiện hoàn thành.

Các phần “Hiện trạng” dưới đây ghi nhận mã trước triển khai; ghi chú triển khai ở mục 1–3 mô tả kết quả và giới hạn hiện tại.

Đường dẫn trong tài liệu tính từ `crates/vela-server/src/` trừ khi ghi khác. Số dòng đúng tại thời điểm lập tài liệu.

## Tóm tắt

| # | Hạng mục | Loại | Quy mô | Phụ thuộc |
|---|---|---|---|---|
| 1 | Adapter OpenAI-compatible phân loại lỗi upstream | Lỗi hành vi | Nhỏ | Không |
| 2 | Test provider trả về nguyên nhân thất bại | Lỗi hành vi | Nhỏ đến vừa | Mục 1 |
| 3 | Thu gọn interface `TtsProvider` | Cấu trúc | Vừa | Không |
| 4 | Gộp đăng ký adapter về một chỗ | Cấu trúc | Lớn | Mục 3 |
| 5 | Contract test chung cho adapter | Kiểm thử | Vừa | Mục 3 |

Thứ tự làm: 1, 2, 3, 5, 4.

Thuật ngữ dùng theo `CONTEXT.md` (Provider Adapter, Provider Diagnostic, Provider Instance, Provider Registry) và theo bộ từ thiết kế module: *interface* là mọi điều caller phải biết để dùng module, *seam* là nơi interface đó nằm, module *sâu* là module giấu nhiều hành vi sau interface nhỏ.

## Phần hiện tại nên giữ nguyên

- `ProviderDiagnosticService::execute` (`services/provider/diagnostic/execution.rs`) giấu admission, timeout, huỷ đúng operation, chờ ACK và quarantine sau trait `ProviderDiagnosticOperation` gồm 4 method.
- `ProviderTestRunner::run` (`services/provider/test.rs`) cho Test Draft đi qua cùng Provider Runtime Manager với production, không có đường tắt riêng.
- `LlmProvider` có 3 adapter production và 1 Qualification Provider; `invoke` kiểm tra capability tag trước khi gọi adapter.
- Asset và descriptor nằm cạnh adapter theo ADR 0076.

---

## 1. Adapter OpenAI-compatible phân loại lỗi upstream

### Hiện trạng

`LlmError` (`providers/llm/mod.rs:723`) có các biến thể `RateLimited { retry_after_secs }`, `Transient`, `Unauthorized`, `Timeout`, `Rejected`, `Failed`. Chỉ adapter `llm_gateway` phát ra `RateLimited`, `Transient` và `Unauthorized`. Adapter `openai` và `opencode_free` không phát ra biến thể nào trong ba cái đó.

Ba chỗ đang gộp lỗi:

| Vị trí | Hành vi hiện tại |
|---|---|
| `providers/llm/openai/provider.rs:128` `check_response` | 408 và 504 thành `Failed`; mọi status lỗi khác thành `Rejected`, gồm cả 401, 403, 429, 500, 502, 503 |
| `providers/llm/openai/vision.rs:94` | 401, 403, 429 và mọi 4xx thành `Rejected`; còn lại thành `Failed` |
| `providers/llm/mod.rs:805` `stream_openai_request` | `AuthError`, `InvalidRequest`, `ProviderError`, `ResponseFormatError`, `JsonError` của crate `llm` thành `Rejected`; còn lại thành `Failed` |

`check_response` được gọi từ `audio.rs`, `embedding.rs` và `media.rs`, tức mọi operation không streaming của adapter `openai`.

### Vấn đề

Phía tiêu thụ đã phân biệt các biến thể này:

- `services/task_flow/agent_settings/gateway_executor.rs:367` chuyển `RateLimited` thành `GatewayError::RateLimited`, `Unauthorized` thành `Auth`, `Transient` thành `Provider`, còn `Rejected` thành `InvalidRequest`.
- `services/task_flow/agent_settings/media_backend.rs:335` đánh dấu `RateLimited` và `Transient` là thử lại được, `Rejected` là không.

Vì vậy với Provider Instance dùng adapter `openai`:

- Lỗi 429 hoặc 5xx tạm thời bị coi là yêu cầu không hợp lệ. Background Task không vào `waiting_retry` theo ADR 0133 mà thất bại hẳn.
- Lỗi 401 hoặc 403 không được báo là lỗi xác thực, nên người dùng không biết cần sửa API key.

Voice Session không đổi hành vi: `workers/llm/mod.rs:314` gộp `RateLimited`, `Transient`, `Unauthorized` về `LlmInvokeError::Failed`, và ADR 0023 cấm retry trong Voice Session.

### Thay đổi đề xuất

Thêm một hàm phân loại status dùng chung cho mọi adapter OpenAI-compatible, đặt trong `providers/llm/openai/` và thay cho logic ở `check_response` lẫn `vision.rs`:

| Status upstream | `LlmError` |
|---|---|
| 401, 403 | `Unauthorized` |
| 429 | `RateLimited { retry_after_secs }`, đọc từ header `Retry-After` dạng số giây; không có hoặc không hợp lệ thì `None` |
| 408, 504 | `Timeout` |
| 500, 502, 503 và 5xx khác | `Transient` |
| 4xx còn lại | `Rejected` |

Với đường streaming, sửa bảng ánh xạ trong `stream_openai_request`: `AuthError` thành `Unauthorized`. Crate `llm` 1.3.8 chỉ trả lỗi dạng chuỗi (`HttpError(String)`, `ProviderError(String)`), không trả status code. Trước khi sửa cần đọc source crate tại `~/.cargo/registry/src/*/llm-1.3.8/` để biết 429 và 5xx rơi vào biến thể nào. Nếu crate không phân biệt được thì ghi rõ giới hạn này trong code, không đoán bằng cách dò chuỗi.

`opencode_free` dùng chung `stream_openai_request` nên hưởng luôn thay đổi ở đường streaming.

### Điểm cần quyết định

- `vision.rs:94` liệt kê tường minh 401, 403, 429 thành `Rejected`. Cách viết này có vẻ chủ ý. Cần kiểm tra `tests/vision_provider.rs` và `tests/vision_api.rs` xem có test nào khoá hành vi đó, rồi quyết định đổi cả vision hay để riêng.
- 408 và 504 hiện là `Failed`. Đổi sang `Timeout` làm `gateway_executor` trả `GatewayError::Timeout` thay vì `Protocol`. Cần xác nhận đây là hành vi mong muốn.

### Kiểm chứng

- Test đơn vị cho hàm phân loại: mỗi dòng trong bảng một ca, thêm ca `Retry-After` hợp lệ, thiếu và sai định dạng.
- Test với server HTTP giả cục bộ trong `providers/llm/openai/tests.rs`: upstream trả 429 thì `invoke` trả `RateLimited`; trả 401 thì `Unauthorized`; trả 503 thì `Transient`.
- Chạy: `scripts/agent-test.sh targeted openai vela-server`, sau đó `scripts/agent-test.sh targeted vision vela-server`.

### Hoàn thành khi

Adapter `openai` trả đúng biến thể cho 401, 403, 429, 5xx trên mọi operation không streaming; đường streaming trả `Unauthorized` cho lỗi xác thực; test hiện có vẫn qua.

---

### Ghi chú triển khai

- Dùng chung `openai/errors.rs` cho mọi operation HTTP không streaming, gồm Vision. 408/504 trả `Timeout`, phù hợp phân loại `GatewayError::Timeout` hiện có; không thay đổi chính sách retry của Voice Session.
- `Retry-After` chỉ nhận số giây nguyên không âm, trong giới hạn `u64`; ngày HTTP, số âm, số thập phân và giá trị sai/thiếu trả `None`.
- Đã đọc source `llm` 1.3.8: `OpenAI::ensure_success_response` và `OpenAICompatibleProvider::chat_stream_with_tools` đưa status không thành công vào `ResponseFormatError`; các đường khác còn có `HttpError(String)` và `ProviderError(String)`. Streaming ánh xạ được `AuthError` sang `Unauthorized`, nhưng **không bảo đảm nhận diện sai API key từ HTTP 401/403 trong streaming** vì dependency đã làm mất status. Không dò chuỗi upstream để đoán lỗi.

## 2. Test provider trả về nguyên nhân thất bại

### Hiện trạng

`ProviderDiagnosticOperationError` (`services/provider/diagnostic/types.rs:106`) chỉ có `Unavailable`, `InvalidResponse`, `Failed`.

- LLM: `LlmDiagnosticOperation::execute` (`workers/llm/mod.rs:381`, `:404`) chuyển mọi `LlmError` thành `Failed`.
- TTS: `TtsDiagnosticOperation::execute` (`workers/tts/diagnostic.rs`) nhận `TtsWorkerEvent::Failed` không kèm lý do. Trong các adapter TTS có 111 chỗ trả `TtsError::Failed`.
- Admin: `app/admin/providers/diagnostics.rs:343` trả `provider_test_failed` với HTTP 502.

### Vấn đề

Người dùng bấm "Test" trong Admin và chỉ thấy "thất bại". Họ không phân biệt được sai API key, hết quota, upstream sập, timeout, sai model hay sai voice. Đây là thông tin chính mà tính năng test provider phải cung cấp.

### Thay đổi đề xuất

Thêm một mã nguyên nhân thô, không chứa dữ liệu nhạy cảm, đi xuyên từ adapter đến Admin:

```rust
pub enum ProviderDiagnosticFailureCause {
    Auth,            // sai hoặc thiếu credential
    RateLimited,     // hết quota hoặc bị giới hạn tốc độ
    Upstream,        // upstream lỗi tạm thời
    Timeout,
    Rejected,        // upstream từ chối yêu cầu: sai model, sai tham số
    UnsupportedVoice,
    UnsupportedLanguage,
    Unknown,
}
```

- `ProviderDiagnosticOperationError::Failed` mang theo `ProviderDiagnosticFailureCause`.
- LLM: ánh xạ từ `LlmError` (cần mục 1 để adapter `openai` cho ra giá trị có nghĩa).
- TTS: `TtsWorkerEvent::Failed` mang theo `TtsError`, rồi ánh xạ `RemoteConnection` và `RemoteTask` thành `Upstream`, `RemoteTimeout` thành `Timeout`, `UnsupportedVoice` và `UnsupportedLanguage` giữ nguyên, còn lại `Unknown`.
- Admin: giữ mã `provider_test_failed`, thêm trường `cause` trong body lỗi. `ProviderTestPanel.vue` hiển thị thông báo theo `cause`.

Ràng buộc theo ADR 0047 và ADR 0062: không trả chuỗi lỗi thô của upstream, endpoint, đường dẫn file hay credential. Chỉ trả giá trị enum.

### Kiểm chứng

- `services/provider/diagnostic/tests.rs`: provider giả trả `LlmError::Unauthorized` thì kết quả có `cause = Auth`; tương tự cho `RateLimited`, `Timeout`.
- `workers/tts/tests.rs`: worker giả trả `UnsupportedVoice` thì diagnostic trả `cause = UnsupportedVoice`.
- `tests/provider_draft_tests.rs`: route test draft trả `cause` trong body.
- `apps/admin-web`: `ProviderTestPanel.test.ts` kiểm tra thông báo theo từng `cause`. Chạy `scripts/agent-test.sh web test`.
- Cập nhật tài liệu API trong `docs/api/`.

### Hoàn thành khi

Test một provider LLM sai API key hiển thị lỗi xác thực trong Admin; test một provider TTS với voice không tồn tại hiển thị lỗi voice; không có chuỗi lỗi upstream nào lọt ra response.

---

### Ghi chú triển khai

- `ProviderDiagnosticFailureCause` đi xuyên cả lỗi operation và lỗi diagnostic, rồi xuất thành `error.cause` dạng `snake_case` cho route saved và draft. Giữ HTTP 502 và `provider_test_failed`; deadline ngoài của diagnostic vẫn giữ HTTP 504 / `provider_test_timeout`.
- LLM coi lỗi `Unauthorized`, `RateLimited`, `Transient` là phản hồi kết thúc, giống `Rejected`, để việc phân loại mới không giữ capacity nhầm sau lỗi upstream đã xác định. `Timeout`, `Failed`, `ToolOutcomeUnknown` vẫn cần ACK hoặc quarantine; engine admission/timeout/cancel không đổi.
- TTS giữ `TtsError` trong sự kiện worker; lỗi voice/language ở bước validate cũng giữ nguyên nguyên nhân. Log outcome của worker chỉ ghi nhãn, không in payload lỗi chứa đường dẫn hoặc tên voice.
- Admin nhận các mã đã biết và hiển thị thông báo tiếng Việt/Anh; mã thiếu hoặc chưa biết dùng thông báo `unknown`. Không hiển thị chuỗi upstream trong nhánh lỗi test provider.
- Giới hạn streaming ở mục 1 vẫn áp dụng cho Test LLM dùng Chat: phản hồi HTTP sai API key chưa chắc hiển thị `auth`; operation HTTP không streaming và provider phát ra `LlmError::Unauthorized` có `cause = auth`.
- Hợp đồng response được cập nhật tại [API manual testing](api/live-testing.md).
- Kiểm chứng mục 1–2: nhóm OpenAI và Vision đạt; 21 test diagnostic, 8 test worker TTS, 694 test Admin Web và typecheck đạt. Sau tích hợp mục 3 (2026-11-15), `scripts/agent-test.sh run -- cargo test --quiet -p vela-server --features qualification-providers --test provider_draft_tests` đạt: route Draft dùng HTTP giả trả đúng `cause`, không lộ nội dung upstream hay giá trị voice/language, và giữ accounting/quarantine đúng thiết kế. Ca timeout chạy cuối để không chiếm capacity của các ca khác. Kiểm tra toàn gói `scripts/agent-test.sh package vela-server` trên trạng thái tích hợp cũng đạt. Provider thật và UI trình duyệt chưa được kiểm chứng trực tiếp.

## 3. Thu gọn interface `TtsProvider`

### Hiện trạng

`TtsProvider` (`providers/tts/mod.rs:60`) có 9 method. Mức sử dụng thực tế trong production:

| Method | Caller production |
|---|---|
| `adapter`, `model_id` | Có |
| `open_worker` | Có: `workers/tts/pool.rs:66` |
| `validate_diagnostic` | Có: `workers/tts/diagnostic.rs` |
| `segment_prebuffer_limit` | Có |
| `synthesize`, `synthesize_stream`, `open_stream` | Chỉ qua `ProviderWorker` ở `pool.rs:68`, tức nhánh dự phòng khi `open_worker` trả `WorkerUnsupported` |
| `synthesize_diagnostic` | Không có. Chỉ `services/task_flow/tests_media.rs` gọi |

Mọi adapter production (`zerotts_onnx`, `vieneu`, `kokoro_vi_onnx`, `vifasttts_onnx`, `edge_tts`, `chillaudio_ws`) đều hiện thực `open_worker`. Nhánh `ProviderWorker` chỉ phục vụ test double và `QualificationTts`.

Selection mặc định được biểu diễn bằng sentinel: `TtsBinding::readiness()` trả voice `"__readiness__"` và language `"und"`. Hai chuỗi này bị so sánh trực tiếp ở hơn 10 chỗ, gồm `kokoro_vi/runtime.rs:68`, `edge_tts/provider.rs:96`, `chillaudio/provider.rs:96`, `workers/tts/diagnostic.rs:65` và `:110`, cùng ba file trong `services/task_flow/agent_settings/`.

### Vấn đề

- Interface rộng hơn hành vi thật. Người viết adapter mới phải đọc 9 method và tự đoán cái nào được gọi.
- Có hai đường tổng hợp song song. `kokoro_vi/mod.rs:95-173` viết `synthesize`, `synthesize_stream`, `synthesize_diagnostic`, cả ba đều chỉ mở worker rồi gọi `worker.synthesize`. `vieneu`, `vifasttts`, `chillaudio` và `ConfiguredZeroTts` cũng tự viết `synthesize_diagnostic` không ai gọi.
- Sentinel là quy ước ngầm. Mỗi adapter tự diễn giải, và code ngoài adapter phải nhớ lọc nó ra.

### Thay đổi đề xuất

1. `TtsProvider` còn lại: `adapter`, `model_id`, `segment_prebuffer_limit`, `validate_diagnostic`, `open_worker`. `open_worker` thành method bắt buộc, bỏ `TtsError::WorkerUnsupported`.
2. Xoá `synthesize`, `synthesize_stream`, `synthesize_diagnostic`, `open_stream`, trait `TtsStream` và `ProviderWorker`.
3. Test double và `QualificationTts` hiện thực `TtsWorker` trực tiếp. Thêm một helper trong module test để dựng worker từ một closure, tránh lặp ở khoảng 15 test double trong `session/speech_output/tests.rs` và `workers/tts/tests.rs`.
4. Thay sentinel bằng kiểu có nghĩa:

```rust
pub enum TtsSelection {
    /// Dùng voice và language mặc định của adapter.
    Default,
    Voice { voice: String, language: String },
}
```

`TtsSynthesisRequest.selection` đổi sang `TtsSelection`. Mỗi adapter xử lý `Default` ở một chỗ. Code ngoài adapter không còn so chuỗi.

### Điểm cần kiểm tra trước

- `bin/provider-bench.rs` và ADR 0047 mô tả mode `provider` gọi `TtsProvider::synthesize_stream()`. Bỏ method này thì benchmark phải chuyển sang gọi qua `TtsWorker`, và ADR 0047 cần một ghi chú cập nhật.
- `providers/tts/mod.rs:24` có module tương thích `zerotts_onnx` cho tooling native. Cần xác nhận `bin/zerotts-core-check.rs` không dùng các method bị xoá.

### Kiểm chứng

- Thay đổi này không đổi hành vi, nên mọi test hiện có phải qua mà không sửa phần khẳng định.
- Chạy: `scripts/agent-test.sh targeted tts vela-server`, `targeted speech_output`, rồi `package`.
- `grep` xác nhận không còn `"__readiness__"` ngoài phần chuyển đổi dữ liệu cũ, nếu có.

### Hoàn thành khi

`TtsProvider` còn 5 method; không còn `ProviderWorker`, `TtsStream`, `WorkerUnsupported`; không còn so sánh chuỗi sentinel ngoài adapter; test hiện có qua.

---

### Ghi chú triển khai

- `TtsProvider` còn đúng 5 method; `open_worker` bắt buộc. Xoá các method tổng hợp trên provider, trait `TtsStream`, wrapper `ProviderWorker` và lỗi `WorkerUnsupported`.
- `TtsSelection::{Default, Voice { voice, language }}` thay `TtsBinding` và sentinel trong cả runtime, warmup, diagnostic, Background TTS, loader, factory và benchmark. Caller đọc selection qua `voice()`/`language()`; adapter giải quyết mặc định khi tổng hợp.
- Tất cả adapter production, gồm `kokoro_vi_lite_onnx`, cùng Qualification Provider đều mở `TtsWorker` trực tiếp. Test double dùng helper closure chỉ có trong module test; giữ nguyên nội dung khẳng định hành vi, chỉ điều chỉnh cách dựng worker và truy cập enum.
- Đường tổng hợp đồng bộ của `SpeechOutput::with_config` cũng đi qua worker. `provider-bench` đã dùng worker trước thay đổi này; tiếp tục giữ open/reset và các ranh giới đo, cập nhật ADR 0047 và [Flow 05](flows/05-tts.md). `zerotts-core-check` dùng trực tiếp native runtime nên không phụ thuộc method bị xoá.
- Kiểm chứng (2026-11-15): `scripts/agent-test.sh targeted tts vela-server`, `targeted speech_output vela-server` và `package vela-server` đều qua. Kiểm tra `cargo check --all-targets --features qualification-providers,real-model-gate` qua wrapper cũng đạt. Kiểm tra cấu trúc xác nhận đúng 5 method và không còn các kiểu/sentinel đã xoá trong mã Rust; `git diff --check` đạt. Model thật và upstream thật chưa chạy; các test bị ignore vẫn giữ gate riêng.

---

## 4. Gộp đăng ký adapter về một chỗ

### Hiện trạng

Thêm adapter `kokoro_vi_onnx` phải sửa khoảng 14 file ngoài thư mục adapter:

- `config/mod.rs`, `config/defaults.rs`, `config/validation.rs`, `config/providers.rs`
- `database/providers/config.rs`
- `providers/registry.rs`, `providers/factory_registry.rs`, `providers/local_runtime.rs`, `providers/loader.rs`
- `providers/tts/mod.rs`, `providers/tts/voice_catalog.rs`
- `services/provider/runtime/plan.rs`, `services/provider/runtime/factory/mod.rs`
- `services/task_flow/agent_settings/provider_catalog/resolved.rs`

Nguyên nhân:

- Có hai registry. `ProviderAdapterRegistration` (`providers/registry.rs:10`) giữ descriptor, inspector và asset manager. `ProviderRegistry` (`providers/factory_registry.rs:85`) giữ factory. Cả hai cùng tra theo tên adapter.
- Logic riêng của từng adapter nằm ngoài adapter dưới dạng rẽ nhánh theo tên:

| Vị trí | Nội dung |
|---|---|
| `services/provider/runtime/factory/mod.rs:454` `tts_binding` | Chuỗi `if adapter == "vieneu"`, `"edge_tts"`, `"vifasttts_onnx"`, `"zerotts_onnx"`; adapter còn lại nhận `readiness()` |
| `providers/tts/voice_catalog.rs` | 4 khối `match` theo tên adapter (dòng 255, 322, 392, 433) |
| `workers/tts/diagnostic.rs:72`, `:80` | Nhánh riêng cho `edge_tts` và `zerotts_onnx` |
| `database/providers/config.rs:31-60` | `match` theo tên adapter để validate config |
| `providers/factory_registry.rs:964-1000` | `local_model_identity` và `effective_local_config` rẽ nhánh theo tên |
| `database/security/secrets.rs:60` | `matches!(adapter, "openai" \| "chillaudio_ws")` để biết adapter có credential |

### Vấn đề

Kiến thức về một adapter bị rải ra. Quên một chỗ không gây lỗi biên dịch: ví dụ `tts_binding` không có nhánh cho `kokoro_vi_onnx`, nên adapter này lặng lẽ nhận selection mặc định. Lỗi kiểu này chỉ lộ khi chạy.

### Thay đổi đề xuất

Mở rộng `ProviderAdapterRegistration` để một bản đăng ký chứa mọi thứ hệ thống cần biết về adapter:

```rust
pub struct ProviderAdapterRegistration {
    pub descriptor: &'static ProviderDescriptor,
    pub bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
    pub assets: Option<&'static dyn ProviderAssetManager>,
    pub factory: AdapterFactory,                 // enum theo ProviderType
    pub validate_config: fn(&Value) -> Result<String, ConfigError>,
    pub supports_credential: bool,
    pub tts: Option<&'static dyn TtsAdapterTraits>,
}

pub trait TtsAdapterTraits: Sync {
    fn binding(&self, config_json: &str) -> Option<TtsSelection>;
    fn resolve_voice(&self, model: Option<&str>, requested: Option<&str>) -> Option<String>;
    fn diagnostic_language(&self, voice: &str) -> Option<&'static str>;
}
```

Sau đó:

- `ProviderRegistry` trong `factory_registry.rs` thành lớp tra cứu mỏng trên registry chung, rồi bỏ hẳn. Mỗi factory chuyển về thư mục adapter của nó.
- `tts_binding`, các khối `match` trong `voice_catalog.rs`, hai nhánh trong `workers/tts/diagnostic.rs` và `match` trong `database/providers/config.rs` thay bằng lời gọi qua registration.

Làm theo từng bước, mỗi bước một commit và test qua trước khi sang bước sau: `supports_credential`, rồi `validate_config`, rồi `tts.binding`, rồi voice catalog, cuối cùng là factory.

Phần `config/providers.rs` (enum typed config cho `config.toml`) nằm ngoài phạm vi. Typed Provider Configuration là quyết định của ADR 0043 và ADR 0062, và enum đó cho lỗi biên dịch khi thiếu nhánh.

### Quan hệ với ADR

Không mâu thuẫn ADR 0043: adapter vẫn được chọn lúc biên dịch, không có plugin runtime. Thay đổi chỉ gộp hai registry compile-time thành một. Nên viết một ADR mới ghi nhận việc gộp và tham chiếu ADR 0043.

### Kiểm chứng

- `tests/provider_registry.rs`: thêm test duyệt mọi registration loại TTS và khẳng định có `factory`, `validate_config` và `tts`. Test này thay cho việc phải nhớ sửa nhiều file.
- `tests/admin_api/provider_descriptors.rs`, `tests/provider_materializer/`, `tests/provider_runtime_manager/` phải qua không đổi.
- Chạy `scripts/agent-test.sh targeted provider vela-server` sau mỗi bước, `full` ở bước cuối.

### Hoàn thành khi

Thêm một adapter TTS mới chỉ cần: thư mục adapter, một dòng trong `REGISTRATIONS`, và một nhánh trong enum typed config. Không còn so sánh tên adapter bằng chuỗi ngoài thư mục adapter, trừ `config/providers.rs`.

---

## 5. Contract test chung cho adapter

### Hiện trạng

Số test chạy được không cần model thật hay mạng, đếm theo thư mục adapter:

| Adapter | Số test | Ghi chú |
|---|---|---|
| `llm_gateway` | 112 | 3 test bị gate |
| `vieneu` | 31 | 1 test bị gate |
| `zerotts_onnx` | 10 | 4 test bị gate |
| `edge_tts` | 7 | Có server giả cục bộ |
| `openai` | 4 | Có server giả cục bộ |
| `kokoro_vi_onnx` | 4 | 1 test bị gate |
| `chillaudio_ws` | 0 | |
| `vifasttts_onnx` | 0 | Chỉ có `tests/vifasttts.rs`, bị gate |
| `opencode_free` | 0 | |

Không có bộ test nào kiểm tra cùng một hợp đồng trên mọi adapter. Mỗi adapter tự chọn kiểm tra gì.

### Vấn đề

Worker runtime (`workers/tts/`) và `SpeechOutput` dựa vào các bất biến của `TtsWorker` mà trait không ép được: PCM hữu hạn, sample rate không đổi giữa các chunk, dừng khi bị huỷ, dùng lại được sau `reset`. Adapter vi phạm một bất biến sẽ chỉ lộ ra khi chạy thật. Ba adapter không có test nào trong CI.

### Thay đổi đề xuất

Viết một bộ contract test nhận vào một hàm dựng `TtsWorker`:

```rust
pub fn tts_worker_contract(open: impl Fn() -> Box<dyn TtsWorker>, case: ContractCase)
```

Các ca kiểm tra:

1. Tổng hợp một câu ngắn cho ra ít nhất một chunk PCM, mọi mẫu hữu hạn.
2. Mọi chunk trong một lần tổng hợp có cùng sample rate, và sample rate khớp descriptor.
3. Đặt cờ `cancelled` giữa chừng thì `synthesize` trả về trong thời hạn cho trước và không gọi `on_pcm` thêm.
4. `on_pcm` trả lỗi thì `synthesize` dừng và trả lỗi.
5. Sau `reset`, lần tổng hợp tiếp theo thành công và không mang trạng thái lần trước.
6. Voice không tồn tại trả `UnsupportedVoice`; language không hỗ trợ trả `UnsupportedLanguage`.
7. Selection mặc định tổng hợp được.

Áp dụng:

- Adapter remote (`edge_tts`, `chillaudio_ws`): chạy trong CI mặc định với server WebSocket giả cục bộ. `edge_tts` đã có sẵn mẫu server giả.
- Adapter native (`zerotts_onnx`, `vieneu`, `kokoro_vi_onnx`, `vifasttts_onnx`): chạy sau feature `real-model-gate`, vì cần model thật.
- `QualificationTts` và test double: chạy trong CI mặc định, để bảo đảm double dùng trong test khác cũng tuân hợp đồng.

Với LLM, viết bộ tương tự ở seam `LlmProvider` cho hai adapter OpenAI-compatible, dùng server HTTP giả: stream văn bản kết thúc bằng `Finished`; tool call có JSON hợp lệ; operation thiếu capability tag trả `UnsupportedCapability` trước khi gọi mạng; các status lỗi cho ra đúng biến thể theo bảng ở mục 1. `opencode_free` cần thêm ca cho `reject_placeholder_call`.

Bộ contract test phải viết sau mục 3. Trước đó có hai đường tổng hợp, và bộ test sẽ phải chọn một hoặc viết hai lần.

### Kiểm chứng

- Cố tình làm hỏng một adapter (ví dụ bỏ kiểm tra `cancelled` trong `edge_tts`) và xác nhận contract test bắt được, rồi hoàn tác.
- Chạy `scripts/agent-test.sh targeted contract vela-server`.
- Cập nhật `docs/testing/04-llm.md` và `docs/testing/05-tts.md`.

### Hoàn thành khi

Mọi adapter TTS chạy qua cùng một bộ contract test; `chillaudio_ws`, `vifasttts_onnx` và `opencode_free` có test; adapter remote chạy trong CI mặc định.

---

## Ngoài phạm vi

- Provider ASR, VAD và Speaker. Chúng dùng chung registry nên hưởng lợi từ mục 4, nhưng tài liệu này không đánh giá interface của chúng.
- Nội bộ `llm_gateway` (Muse, OAuth, account pool).
- Thay đổi chính sách retry. ADR 0023 và ADR 0133 giữ nguyên; mục 1 chỉ làm cho adapter `openai` cung cấp đúng đầu vào cho chính sách đã có.
