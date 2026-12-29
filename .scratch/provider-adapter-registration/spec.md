# Provider Adapter Registration: gộp kiến thức về adapter về một chỗ

Status: ready-for-agent

Nguồn: mục 4 của [provider-tts-llm-improvements](../../docs/adr/0183-provider-adapters-models-and-benchmark.md). Phụ thuộc mục 3 (thu gọn `TtsProvider`, đã xong ở commit `9e176fb8`). Quyết định kiến trúc: ADR 0147 (viết ở ticket 01, tham chiếu [ADR 0043](../../docs/adr/0183-provider-adapters-models-and-benchmark.md) và [ADR 0076](../../docs/adr/0183-provider-adapters-models-and-benchmark.md)). Từ vựng: [CONTEXT.md](../../CONTEXT.md) (Provider Adapter, Provider Factory, Provider Registry, Provider Asset Manager).

Đường dẫn tính từ `crates/vela-server/src/`. Số dòng đúng tại ngày lập (2026-11-15).

## Problem Statement

Kiến thức về một Provider Adapter nằm rải ở nhiều file ngoài thư mục adapter, dưới dạng so sánh tên adapter bằng chuỗi. Quên một chỗ không gây lỗi biên dịch, chỉ lộ khi chạy.

Khảo sát lại sau mục 3 cho thấy có **ba** registry compile-time tra theo cùng tên adapter, không phải hai như tài liệu gốc ghi:

| Registry | Vị trí | Giữ gì |
|---|---|---|
| `ProviderAdapterRegistry` | `providers/registry.rs:39` | descriptor, bootstrap inspector, asset manager |
| `ProviderRegistry` | `providers/factory_registry.rs:86` | Provider Factory theo từng loại (VAD/ASR/LLM/TTS) |
| `LocalRuntimeAdapterRegistry` | `providers/local_runtime.rs:25` | planner dựng `LocalRuntimePlan` cho adapter native |

Các chỗ rẽ nhánh theo tên adapter còn lại ngoài thư mục adapter:

| Vị trí | Nội dung |
|---|---|
| `services/provider/runtime/factory/mod.rs:454` `tts_binding` | Chuỗi `if` cho `vieneu`, `edge_tts`, `kokoro_vi_lite_onnx`, `vifasttts_onnx`, `zerotts_onnx`; adapter khác nhận `TtsSelection::Default` |
| `services/provider/runtime/factory/mod.rs:302` | Chỉ `vieneu` có runtime capabilities tính từ config |
| `services/provider/runtime/factory/mod.rs:66` | `kokoro_vi_onnx` cần fingerprint G2P executable |
| `services/provider/runtime/factory/mod.rs:155`, `:507` | `campplus_sherpa`, `silero_onnx` (`vad_timing`) |
| `providers/tts/voice_catalog.rs:257`, `:333`, `:407`, `:452` | `match_adapter_voice`, `catalog_for_adapter`, `is_local_tts_adapter`, nhánh `vieneu` trong `resolve_tts_voice` |
| `workers/tts/diagnostic.rs:81`, `:94` | Suy language theo voice cho `edge_tts`; `zerotts_onnx` validate selection hiệu lực thay vì request thô |
| `database/providers/config.rs:30-66` | `match` theo tên adapter để validate desired configuration |
| `database/security/secrets.rs:60` | `matches!(adapter, "openai" \| "chillaudio_ws")` cho credential |
| `services/task_flow/agent_settings/provider_catalog/resolved.rs:34-66` | `is_tts_adapter`, `is_asr_adapter`, `requires_api_key` liệt kê tên |
| `providers/factory_registry.rs:1012-1062` | `local_model_identity`, `effective_local_config` rẽ nhánh theo tên |
| `config/mod.rs:1352-1360` | Số thread ONNX mặc định theo tên adapter |

Lỗi đang tồn tại do kiểu rải này: `tts_binding` không có nhánh `kokoro_vi_onnx`, dù `KokoroViOnnxConfig` có `voice` và `language` và có `valid_selection()`. Provider Instance dùng `kokoro_vi_onnx` lặng lẽ nhận selection mặc định thay vì voice đã cấu hình.

## Solution

Một `ProviderAdapterRegistration` duy nhất cho mỗi adapter, khai báo trong thư mục adapter và liệt kê một lần trong `REGISTRATIONS` (`providers/registry.rs:89`). Registration chứa mọi thứ hệ thống cần biết về adapter: descriptor, factory, validate desired configuration, credential, kế hoạch runtime cục bộ và các quy tắc riêng của TTS. Code ngoài thư mục adapter hỏi registration thay vì so tên.

`ProviderRegistry` và `LocalRuntimeAdapterRegistry` bị bỏ. Một test duyệt `REGISTRATIONS` khẳng định mỗi adapter có đủ phần bắt buộc theo loại, và một test khác chặn chuỗi tên adapter TTS xuất hiện ngoài các vị trí được phép.

Adapter vẫn được chọn lúc biên dịch. Không có plugin, discovery hay nạp code runtime.

## User Stories

1. As a nhà phát triển provider, I want thêm adapter TTS mới chỉ bằng thư mục adapter, một dòng trong `REGISTRATIONS` và một nhánh trong enum typed config, so that tôi không phải dò hơn chục file.
2. As a nhà phát triển provider, I want thiếu một phần bắt buộc của adapter làm test registry thất bại với tên adapter và phần còn thiếu, so that lỗi lộ trong CI thay vì khi chạy.
3. As a nhà phát triển provider, I want quy tắc chọn voice, binding và validate config của một adapter nằm cạnh adapter, so that đọc một thư mục là hiểu adapter.
4. As an Admin, I want Provider Instance `kokoro_vi_onnx` dùng đúng voice tôi cấu hình, so that giọng nói khớp với lựa chọn trong Admin.
5. As an Admin, I want danh sách adapter, descriptor, kết quả validate config và Test Provider giữ nguyên, so that việc gộp registry không đổi hành vi tôi thấy.
6. As a người vận hành, I want biến môi trường credential `VOICE_PROVIDER_<KEY>_API_KEY` vẫn áp dụng đúng adapter như trước, so that deployment hiện có không phải sửa.
7. As a người vận hành, I want số thread ONNX mặc định và kế hoạch runtime cục bộ không đổi, so that tài nguyên đã qualify giữ nguyên.
8. As a người review, I want mỗi bước gộp là một commit riêng có test qua, so that có thể dừng hoặc revert từng bước.

## Implementation Decisions

### Registration mở rộng

```rust
pub struct ProviderAdapterRegistration {
    pub descriptor: &'static ProviderDescriptor,
    pub bootstrap_inspector: Option<&'static dyn BootstrapCapabilityInspector>,
    pub factory: AdapterFactory,
    /// Canonical hoá desired configuration đã qua kiểm tra hình dạng chung.
    pub validate_config: fn(&Value) -> Result<String, ProviderConfigError>,
    /// Adapter nhận credential lưu trữ hoặc từ biến môi trường.
    pub supports_credential: bool,
    /// Bổ sung cấu hình do deployment sở hữu vào effective config (ví dụ `ws_url`).
    pub deployment_config: Option<fn(&mut Map<String, Value>, &RuntimeConfig)>,
    /// Chỉ adapter nạp model file trên host này.
    pub local: Option<LocalAdapterRegistration>,
    /// Chỉ adapter TTS.
    pub tts: Option<&'static dyn TtsAdapterRules>,
}

pub enum AdapterFactory {
    Vad(&'static dyn VadFactory),
    Asr(&'static dyn AsrFactory),
    Llm(&'static dyn LlmFactory),
    Tts(&'static dyn TtsFactory),
}

pub struct LocalAdapterRegistration {
    pub assets: &'static dyn ProviderAssetManager,
    pub planner: &'static dyn LocalRuntimeAdapter,
    pub model_identity: &'static str,
    pub default_threads: i32,
}
```

- `assets` hiện có chuyển vào `local`. ADR 0076 giữ nguyên: `local.is_none()` vẫn là cách Provider Runtime Manager biết adapter không có gì để chuẩn bị.
- Biến thể của `AdapterFactory` phải khớp `descriptor.provider_type`. Test registry khẳng định điều này; không dùng kiểm tra runtime.
- `ProviderAdapterRegistry` thêm accessor có kiểu: `vad_factory(adapter)`, `asr_factory`, `llm_factory`, `tts_factory`, `validate_config`, `supports_credential`, `local`, `tts`. Chữ ký trả về giống `ProviderRegistry` hiện tại (`Result<_, ProviderLoadError>` cho factory) để caller đổi ít nhất.
- Ngoại lệ `vieneu` khi validate (`if value.get("num_threads").is_none()`) chuyển vào hàm `validate_config` của `vieneu`. Kiểm tra hình dạng chung (`shape`, `protected`, giới hạn byte) giữ ở `database/providers/config.rs` và chạy trước `validate_config` của adapter.

### Quy tắc TTS

```rust
pub trait TtsAdapterRules: Sync {
    /// Selection mà Provider Instance bind lúc materialize. Mặc định `Some(TtsSelection::Default)`.
    fn binding(&self, config_json: &str) -> Option<TtsSelection>;
    /// Capabilities phụ thuộc config (chỉ `vieneu`). Mặc định `None`, dùng descriptor.
    fn runtime_capabilities(&self, config_json: &str) -> Option<Value> { None }
    /// Danh mục voice theo model hoặc voice spec.
    fn voice_catalog(&self, model_or_voice_spec: Option<&str>, runtime_default: Option<&str>) -> VoiceCatalog;
    /// Khớp một ứng viên với Voice ID chuẩn của adapter.
    fn match_voice(&self, model_or_voice_spec: Option<&str>, runtime_default: Option<&str>, candidate: &str) -> Option<(String, VoiceGender)>;
    /// Giới tính suy từ tên voice của họ model khác (chỉ `vieneu`, Turbo ↔ Nano). Mặc định `None`.
    fn family_gender(&self, candidate: &str) -> Option<VoiceGender> { None }
    /// Language suy từ voice khi diagnostic không ghi language (chỉ `edge_tts`). Mặc định `None`.
    fn diagnostic_language(&self, voice: &str) -> Option<&'static str> { None }
    /// Diagnostic validate selection hiệu lực thay vì request thô (chỉ `zerotts_onnx`). Mặc định `false`.
    fn validates_effective_selection(&self) -> bool { false }
}
```

- Thuật toán `resolve_tts_voice` (default → khớp trực tiếp → ý định giới tính → fallback) giữ một bản trong `providers/tts/voice_catalog.rs`. Chỉ dữ liệu và luật khớp của từng adapter chuyển vào adapter.
- `is_local_tts_adapter` (chấp nhận alias `alloy`) thay bằng "registration có `tts`". Danh sách hiện tại trùng đúng tập adapter TTS, kể cả `qualification_tts`, nên hành vi không đổi.
- `ResolvedLlmProvider::is_tts_adapter` / `is_asr_adapter` dùng `descriptor.provider_type`; giữ nhánh `provider_ref.starts_with("config:tts:")` vì đó là provider từ `config.toml`, không phải tên adapter.
- `requires_api_key` dùng `supports_credential`; nhánh `llm_gateway` và `gateway_binding` giữ nguyên (xem Out of Scope).

### Hành vi thay đổi có chủ ý

Chỉ một: `kokoro_vi_onnx` bind `TtsSelection::Voice` từ config khi `valid_selection()` đúng, giống `kokoro_vi_lite_onnx`. Config không hợp lệ cho `None` như các adapter khác. Mọi hành vi khác phải giữ nguyên, được khẳng định bằng test hiện có.

### Thứ tự và ranh giới commit

Mỗi ticket là một commit, test qua trước khi sang ticket sau: credential → validate config → TTS binding → voice catalog → diagnostic → local runtime → factory → khoá chặn. Thứ tự này đi từ phần ít caller đến nhiều caller; dừng ở bất kỳ ticket nào cũng để lại code nhất quán.

Trong lúc chuyển, registration mới và registry cũ có thể cùng tồn tại; ticket 07 bỏ `ProviderRegistry`, ticket 06 bỏ `LocalRuntimeAdapterRegistry`.

### Quan hệ với ADR

- Không mâu thuẫn ADR 0043: adapter vẫn chọn lúc biên dịch, Provider Registry vẫn là tập factory compile-time. Ba registry gộp thành một. ADR 0147 ghi nhận việc gộp và cập nhật định nghĩa Provider Registry trong `CONTEXT.md` ("tập Provider Adapter Registration compile vào binary").
- Không mâu thuẫn ADR 0076: asset manager vẫn nằm cạnh adapter, chỉ chuyển vào `local`.
- ADR 0043 và ADR 0062 về Typed Provider Configuration giữ nguyên: `config/providers.rs` không đổi.

## Testing Decisions

- **Test hành vi qua interface**, không test cấu trúc nội bộ. Test đi qua `compiled_provider_adapter_registry()` hoặc qua module dùng nó (validate config, Provider Runtime Manager, voice catalog).
- **Test coverage registry** trong `tests/provider_registry.rs` (mới): với mỗi registration,
  - biến thể `factory` khớp `descriptor.provider_type`;
  - loại TTS có `tts`;
  - adapter có model cục bộ (`descriptor` khai báo model asset) có `local`, và `local.model_identity` khớp một Provider Asset Declaration của adapter;
  - `validate_config` chấp nhận config mặc định của descriptor.
  Thông báo lỗi nêu tên adapter và phần thiếu.
- **Test hồi quy hành vi** đặt trước khi chuyển mỗi phần, chạy qua cùng chữ ký công khai, so trước/sau:
  - `database::provider_config::validate` cho mọi adapter với một config hợp lệ và một không hợp lệ;
  - `adapter_supports_credential` / `provider_secret_env` cho mọi adapter;
  - `resolve_tts_voice` cho mọi adapter TTS với `default`, `alloy`, voice chuẩn, ý định giới tính và chuỗi lạ;
  - `local_model_identity`, `effective_local_config` và `threads_for` cho mọi adapter;
  - `tts_binding` cho mọi adapter TTS, gồm ca mới `kokoro_vi_onnx`.
- **Test khoá chặn** (ticket 08): quét source trong `crates/vela-server/src/`, khẳng định chuỗi tên adapter TTS chỉ xuất hiện trong `providers/tts/<adapter>/`, `config/providers.rs`, `providers/registry.rs` và file test.
- Test hiện có phải qua không đổi: `tests/provider_registry.rs`, `tests/admin_api/provider_descriptors.rs`, `tests/provider_materializer/`, `tests/provider_runtime_manager/`, `tests/provider_assets.rs`, `tests/provider_load_plan.rs`.
- Chạy `scripts/agent-test.sh targeted provider vela-server` sau mỗi ticket; `scripts/agent-test.sh full` ở ticket cuối. Thêm `--features qualification-providers` khi ticket đụng registration qualification.

## Out of Scope

- `config/providers.rs`: enum Typed Provider Configuration cho `config.toml` (ADR 0043, ADR 0062). Enum đó đã cho lỗi biên dịch khi thiếu nhánh.
- Provider Speaker (`campplus_sherpa`, `qualification_speaker`). Speaker có `REGISTRATION` trong `providers/speaker/descriptor.rs` nhưng không nằm trong `REGISTRATIONS`, và `SpeakerFactory` tách riêng. Ticket 02 chỉ chuyển nhánh validate của Speaker sang `providers/speaker/`; không đưa Speaker vào `REGISTRATIONS`.
- Ủy quyền credential qua LLM Gateway: các nhánh `adapter == "llm_gateway"` và `adapter == "openai" && gateway_binding` trong `providers/database_loader.rs`, `app/admin/providers/mod.rs`, `services/provider/test.rs`, `database/security/secrets.rs:78`, `services/task_flow/agent_settings/gateway_executor.rs:68`. Đây là quy tắc liên adapter, cần thiết kế riêng.
- `services/task_flow/agent_settings/provider_catalog/discovery.rs`: dựng catalog LLM từ `config.toml` theo tên.
- Interface của provider ASR, VAD, Speaker. Chúng dùng chung registration nhưng không đổi trait.
- Contract test cho `TtsWorker` (mục 5).

## Further Notes

- Tài liệu gốc liệt kê `local_runtime.rs` như một file phải sửa khi thêm adapter, nhưng không nhắc `LocalRuntimeAdapterRegistry` là registry thứ ba. Spec này gộp luôn nó (ticket 06).
- `kokoro_vi_lite_onnx` được thêm sau khi tài liệu gốc lập và đã có nhánh trong `tts_binding`; `kokoro_vi_onnx` thì chưa.
- Test khoá chặn chỉ áp cho tên adapter TTS. Mở rộng cho LLM/ASR/VAD cần xử lý xong phần ủy quyền credential qua LLM Gateway trước.

## Tickets

| # | Ticket | Blocked by |
|---|---|---|
| 01 | [ADR 0147 và `supports_credential`](issues/01-adr-and-credential-in-registration.md) | — |
| 02 | [Validate desired configuration](issues/02-validate-config-in-registration.md) | 01 |
| 03 | [TTS binding, sửa `kokoro_vi_onnx`](issues/03-tts-binding-in-registration.md) | 01 |
| 04 | [Voice catalog](issues/04-voice-catalog-in-registration.md) | 03 |
| 05 | [Quy tắc TTS diagnostic](issues/05-tts-diagnostic-rules.md) | 03 |
| 06 | [Runtime cục bộ và cấu hình deployment](issues/06-local-runtime-in-registration.md) | 02 |
| 07 | [Provider Factory, bỏ `ProviderRegistry`](issues/07-factory-in-registration.md) | 06 |
| 08 | [Test khoá chặn và tài liệu](issues/08-guard-and-docs.md) | 03–07 |
