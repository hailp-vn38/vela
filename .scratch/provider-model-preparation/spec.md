# Provider Model Preparation: một lối vào duy nhất để chuẩn bị model của provider

Status: resolved

Nguồn: khảo sát flow tải model ngày 2026-11-16. Giữ nguyên các quyết định của [ADR 0076](../../docs/adr/0183-provider-adapters-models-and-benchmark.md) (provider sở hữu model, boot cài model của mọi provider local đã khai báo, `build()` không tải file, integrity = file thường có size > 0) và phạm vi Speaker của [ADR 0147](../../docs/adr/0183-provider-adapters-models-and-benchmark.md) (Speaker không vào `REGISTRATIONS`). Từ vựng: [CONTEXT.md](../../CONTEXT.md) (Provider Asset Declaration, Provider Asset Manager, Provider Asset Download, Provider Factory, Provider Runtime Manager).

Đường dẫn tính từ `crates/vela-server/src/`. Số dòng đúng tại ngày lập (2026-11-16).

## Problem Statement

Phần dưới của flow có độ sâu tốt. `providers/assets.rs` giấu khoá theo path, file `.part`, rename nguyên tử và việc dọn dẹp sau lỗi sau `ensure_asset`. `assets/download.rs` giấu retry và timeout sau `AssetAcquirer`. Mỗi provider khai báo file của mình trong `assets.rs` riêng.

Phần trên thì nông. Câu hỏi "đảm bảo model của adapter X có trên đĩa" không có module nào sở hữu. Năm caller tự tra registry, tự gọi `ensure_assets()`, tự log và tự map lỗi:

| # | Caller | Tra Asset Manager bằng | Log | Lỗi trả ra |
|---|---|---|---|---|
| 1 | `app/mod.rs:399` `ensure_declared_assets` (boot, mọi instance VAD/ASR/TTS khai báo) | `compiled_provider_adapter_registry().local()` | `provider_assets_ensuring/failed/ready` | `ProviderLoadError`, rồi `app/mod.rs:341-344` đổi thành `BootstrapError::Provider` và **bỏ lý do** |
| 2 | `providers/loader.rs:117-122` helper `ensure_assets`, gọi ở `:131`, `:177`, `:230` | `compiled_provider_adapter_registry().local()` | không | `ProviderLoadError` qua `From<AssetError>` (`providers/error.rs:29`) |
| 3 | `services/provider/runtime/factory/mod.rs:111-153` `prepare_artifacts` | `local_asset_manager()` (có fallback Speaker) | `provider_assets_ensuring/failed/ready` + `duration_ms` | `RuntimeError::ArtifactsNotReady`, lý do chỉ còn trong log |
| 4 | `app/mod.rs:719-725` `prepare_builtin_speaker` | gọi thẳng `speaker::assets::ASSETS` | không | `SpeakerError::Unavailable`, bỏ lý do |
| 5 | `bin/provider-bench.rs:127-136` | `compiled_provider_adapter_registry().local()` | không | `BenchmarkErrorCategory::ModelPreparation` |

Hệ quả:

1. **Locality thấp.** Đổi chính sách chuẩn bị model (thêm field log, đo thời gian, đổi cách báo lỗi) phải sửa 5 chỗ. Khối log ở caller 1 và 3 gần như chép nhau.
2. **Ba cách tra registry.** Chỉ `local_asset_manager()` (`providers/local_runtime.rs:20-34`) thấy Speaker. Caller 4 phải bỏ qua registry để gọi thẳng Speaker.
3. **Lý do lỗi bị mất.** Khi boot không tải được model, operator chỉ thấy `provider_startup_failed`. Adapter nào, file nào, vì sao, đều phải đi tìm trong log.
4. **Việc lặp không có tác dụng.** Caller 2 chạy ngay sau caller 1 trên cùng config (`app/mod.rs:341` rồi `:354`). Chú thích ở `app/mod.rs:349` đã ghi rằng file "already on disk from the pass above". `load_local` chỉ có một caller production (`app/mod.rs:354`).
5. **Interface thật không test được.** Trait method `ProviderAssetManager::ensure_assets()` gắn cứng `http_acquirer()` và `MODELS_ROOT`. Test hiện có (`tests/provider_assets.rs`, `tests/zerotts_assets.rs`, `tests/sensevoice_assets.rs`) chỉ đi qua `ensure_asset` và các free function `ensure_assets_into(acquirer, root)`. Không test nào đi qua đường caller thật sự dùng: tra registry, rồi ensure, rồi báo lỗi.

## Solution

Thêm một module **Provider Model Preparation** trong `providers/assets.rs`, có interface một hàm:

```rust
pub fn prepare_models(adapter: &str) -> Result<ModelPreparation, ModelPreparationError>;
```

Hàm này sở hữu cả chuỗi: tra Asset Manager (gồm cả Speaker), dựng thư mục model, gọi ensure, đo thời gian, phát event log và gắn tên adapter vào lỗi. Năm caller gọi hàm này thay vì tự làm. Caller 2 bị xoá vì boot đã chuẩn bị model trước khi `load_local` chạy.

Trait `ProviderAssetManager` đổi để nhận `acquirer` và `root` từ ngoài. Vì vậy module mới có một seam nội bộ (`prepare_models_in`), và test đi qua seam đó với fake acquirer và thư mục tạm.

Hành vi người dùng thấy giữ nguyên: boot vẫn thất bại khi không tải được model, tên event log giữ nguyên, Admin vẫn thấy `provider_artifacts_not_ready`. Thay đổi duy nhất người dùng thấy được là lỗi boot nay nêu adapter và lý do.

## User Stories

1. As a người vận hành, I want lỗi boot do không tải được model nêu adapter và lý do, so that tôi không phải dò log để biết model nào hỏng.
2. As a người vận hành, I want event `provider_assets_ensuring`, `provider_assets_ready`, `provider_assets_failed` giữ tên và field như cũ, so that dashboard và alert hiện có không phải sửa.
3. As a nhà phát triển provider, I want thêm provider local chỉ cần khai báo `assets.rs` và registration, so that tôi không phải biết có bao nhiêu nơi gọi ensure.
4. As a nhà phát triển, I want test được toàn bộ đường chuẩn bị model (tra registry, tải, báo lỗi) bằng fake acquirer và thư mục tạm, so that không cần mạng hay thư mục `models/` thật.
5. As a nhà phát triển, I want Speaker đi cùng đường với provider khác, so that không có nhánh riêng phải nhớ.
6. As a người review, I want mỗi bước là một commit có test qua, so that có thể dừng hoặc revert từng bước.

## Implementation Decisions

### Interface của module

```rust
// providers/assets.rs

/// Kết quả chuẩn bị model của một adapter.
pub enum ModelPreparation {
    /// Adapter không có Provider Asset Declaration (mọi adapter remote).
    NotRequired,
    /// Mọi file khai báo đã có trên đĩa.
    Ready { duration: Duration },
}

#[derive(Debug, thiserror::Error)]
#[error("provider {adapter} model preparation failed: {source}")]
pub struct ModelPreparationError {
    pub adapter: String,
    #[source]
    pub source: AssetError,
}

/// Đảm bảo mọi file model mà adapter khai báo có trên đĩa. Tải file còn thiếu.
/// Blocking: caller phải chạy trên thread blocking hoặc thread native riêng.
/// An toàn khi gọi đồng thời và gọi lặp lại; file đã sẵn sàng thì không tải lại.
pub fn prepare_models(adapter: &str) -> Result<ModelPreparation, ModelPreparationError> {
    prepare_models_in(http_acquirer(), Path::new(MODELS_ROOT), adapter)
}

/// Seam nội bộ cho test. Không xuất ra ngoài crate.
pub(crate) fn prepare_models_in(
    acquirer: &dyn AssetAcquirer,
    models_root: &Path,
    adapter: &str,
) -> Result<ModelPreparation, ModelPreparationError>;
```

Những gì caller cần biết là toàn bộ interface: một tên adapter vào; `NotRequired`, `Ready` hoặc lỗi có tên adapter ra; hàm blocking; gọi lặp lại an toàn. Những gì bị giấu: tra registry nào, fallback Speaker, thư mục model, event log, đo thời gian.

`prepare_models_in` là `pub(crate)`. Test của module đặt trong crate (`providers/assets/tests.rs`), không qua `tests/`, để seam nội bộ không lộ ra interface.

### Tra Asset Manager

`prepare_models_in` tra qua `local_registration()` (`providers/local_runtime.rs:20`), hàm đã có fallback Speaker. Speaker vẫn không vào `REGISTRATIONS`, đúng phạm vi ADR 0147.

`local_asset_manager()` (`providers/local_runtime.rs:32`) chỉ còn caller ở `services/provider/runtime/factory/mod.rs:498` để lấy `revision()`. Giữ nguyên hàm này.

### Trait `ProviderAssetManager`

```rust
pub trait ProviderAssetManager: Send + Sync {
    /// Thư mục của provider, tương đối với models root, ví dụ `TTS/zerotts`.
    fn directory(&self) -> &'static str;

    /// Tải file còn thiếu vào `root`. Phép chuyển đổi riêng (Zipformer tokens, Kokoro
    /// voicepack) vẫn nằm ở đây, đúng ADR 0076.
    fn ensure_into(&self, acquirer: &dyn AssetAcquirer, root: &Path) -> Result<(), AssetError>;

    /// Revision upstream đã pin. Tham gia Physical Resource Key.
    fn revision(&self) -> &'static str;
}
```

`ensure_assets()` bị xoá khỏi trait. Mỗi provider giữ free function `ensure_assets_into(acquirer, root)` hiện có, và `ensure_into` chỉ gọi nó. Test hiện có gọi free function nên không phải sửa.

Mỗi provider khai báo một hằng `DIRECTORY` (ví dụ `"TTS/zerotts"`). `directory()` trả hằng này, và `model_dir()` của provider dựng từ chính hằng này, nên chỉ có một nguồn sự thật cho thư mục. `model_path(kind, provider)` được thay bằng `model_path(directory)`.

Speaker hiện dùng thư mục `Speaker/campplus-198893102`. Giữ nguyên tên thư mục đó để model đã tải không bị tải lại.

### Log

`prepare_models_in` phát ba event hiện có ở một chỗ:

| Event | Field |
|---|---|
| `provider_assets_ensuring` | `subsystem = "system"`, `provider` |
| `provider_assets_ready` | `subsystem`, `outcome = "success"`, `provider`, `duration_ms` |
| `provider_assets_failed` | `subsystem`, `outcome = "failure"`, `provider`, `reason` |

`NotRequired` không phát event. Event `provider_asset_download_*` theo từng file trong `ensure_asset` giữ nguyên.

Field `provider_key` hiện chỉ có ở caller 3. Caller 3 mở `tracing::info_span!("provider_assets", provider_key = %snapshot.key)` quanh lời gọi, nên field vẫn đi kèm event qua span. Trước khi gộp, cần kiểm tra không có test hoặc pipeline log nào đọc `provider_key` như field của event thay vì của span.

### Caller sau khi đổi

| # | Caller | Sau khi đổi |
|---|---|---|
| 1 | `ensure_declared_assets` | Duyệt adapter đã dedupe, gọi `prepare_models(adapter)?`. Lỗi đi lên thành `BootstrapError::ProviderModels(ModelPreparationError)` (biến thể mới, `#[error("provider_models_startup_failed: {0}")]`). `app/mod.rs:341-344` không còn `map_err(\|_\| ...)` cho lỗi này. |
| 2 | `loader.rs` helper `ensure_assets` | Xoá helper và ba lời gọi. Doc comment của `load_local` ghi rõ điều kiện: model của mọi adapter local đã được chuẩn bị. Thiếu file thì Provider Factory trả `ProviderLoadError::MissingArtifact` như hiện nay. |
| 3 | `prepare_artifacts` | Giữ kiểm tra `local_runtime_plan` trước. Sau đó gọi `prepare_models`. `Ready { duration }` thành `PreparedRuntime::Local { ensure: duration }`. `NotRequired` với một plan local thành `RuntimeError::Configuration` (giống nhánh `None` hiện nay). Lỗi thành `RuntimeError::ArtifactsNotReady`. Vẫn tăng `asset_ensures`. |
| 4 | `prepare_builtin_speaker` | Gọi `prepare_models(speaker::local::ADAPTER_ID)`. Lỗi vẫn thành `SpeakerError::Unavailable` (Speaker là tuỳ chọn, không được làm hỏng boot), nhưng event `provider_assets_failed` nay ghi lý do. |
| 5 | `provider-bench` | Gọi `prepare_models(factory.adapter())`. Bỏ điều kiện `model_identity.is_some()` vì `NotRequired` đã thể hiện điều đó. Lỗi vẫn thành `BenchmarkErrorCategory::ModelPreparation`. |

### Hành vi thay đổi có chủ ý

- Lỗi boot do model nay hiển thị `provider_models_startup_failed: provider <adapter> model preparation failed: <lý do>` thay vì `provider_startup_failed`.
- Speaker khi tải model thất bại nay có event `provider_assets_failed`. Trước đây nó im lặng.
- Boot không còn kiểm tra file lần hai trong `load_local`.

Mọi hành vi khác giữ nguyên.

### Phương án đã cân nhắc và loại

- **Gộp vòng lặp tải của 9 provider thành một `AssetSet` dùng chung.** Bị loại. Vòng lặp chỉ 3–6 dòng mỗi provider, và Zipformer, Kokoro VI có bước chuyển đổi riêng mà ADR 0076 đặt trong provider. Deletion test: xoá vòng lặp của một provider không làm độ phức tạp hiện ra ở đâu khác, nên không có gì đáng gộp.
- **Provider Factory tự ensure trong `build()`.** Bị loại vì trái ADR 0076 và định nghĩa Provider Factory trong CONTEXT.md.
- **Token chứng minh đã ensure (`ModelsReady`) truyền vào `build()`.** Bị loại. Token phải đi qua boot, `load_local`, Provider Runtime Manager và bench, đổi chữ ký của mọi factory. Nó cũng không chứng minh được file còn trên đĩa lúc build. `MissingArtifact` từ `required()` đã báo đúng trường hợp này.
- **Đưa Speaker vào `REGISTRATIONS`.** Ngoài phạm vi theo ADR 0147. Dùng `local_registration()` là đủ.

### Thứ tự và ranh giới commit

Mỗi ticket là một commit có test qua.

1. Đổi trait sang `directory()` + `ensure_into()`, thêm hằng `DIRECTORY` cho 9 provider và Speaker, thêm `prepare_models` và `prepare_models_in` cùng test ở seam. `ensure_assets()` tạm là method mặc định của trait để caller cũ vẫn biên dịch. Trait mới phải có trước thì `prepare_models_in` mới test được với fake acquirer và thư mục tạm.
2. Chuyển caller 1 và thêm `BootstrapError::ProviderModels`. Xoá caller 2.
3. Chuyển caller 3, 4, 5. Xoá khối log trùng ở caller 3. Xoá `ensure_assets()` khỏi trait.
4. Cập nhật CONTEXT.md (Provider Asset Manager) và ADR 0076 (phần Consequences nêu `prepare_models` là lối vào duy nhất).

## Testing Decisions

- **Test qua interface.** Test mới gọi `prepare_models_in` với fake acquirer (cùng kiểu `FixtureAcquirer` trong `tests/provider_assets.rs`) và thư mục tạm. Test không đọc state nội bộ, chỉ kiểm file trên đĩa, giá trị trả về và số lần acquire.
- **Các ca bắt buộc:**
  - adapter remote (ví dụ `openai`) trả `NotRequired` và không gọi acquirer;
  - adapter local thiếu file: tải đủ file vào `models_root/<directory>`, trả `Ready`;
  - gọi lần hai: không gọi acquirer;
  - acquirer lỗi: `ModelPreparationError.adapter` đúng tên adapter, `source` giữ lỗi gốc, không còn file `.part`;
  - `campplus_sherpa` được tìm thấy (fallback Speaker);
  - tên adapter không tồn tại trả `NotRequired`.
- **Test coverage registry:** với mọi local registration (cả Speaker), `models_root.join(directory())` trùng `model_dir()` của provider khi `models_root = MODELS_ROOT`. Test này chặn trường hợp hai nguồn thư mục lệch nhau.
- **Test boot:** lỗi chuẩn bị model làm boot trả `BootstrapError::ProviderModels` có tên adapter. Nếu dựng boot trong test quá nặng, test ở mức `ensure_declared_assets` với seam tương tự (`ensure_declared_assets_in`).
- **Test hiện có phải qua không đổi:** `tests/provider_assets.rs`, `tests/zerotts_assets.rs`, `tests/sensevoice_assets.rs`, `tests/provider_materializer/`, `tests/provider_runtime_manager/`, `tests/provider_load_plan.rs`, test trong `providers/tts/vieneu/assets_tests.rs`.
- Chạy `scripts/agent-test.sh targeted provider vela-server` sau mỗi ticket; `scripts/agent-test.sh full` ở ticket cuối. Thêm `--features qualification-providers` cho ticket đụng `loader.rs` (test `qualification_defaults_load_without_openai_configuration`).

## Out of Scope

- Integrity model (size > 0, không checksum). Giữ theo ADR 0076.
- Phép chuyển đổi riêng của Zipformer và Kokoro VI.
- `HttpAssetAcquirer`: retry, timeout, resume, tải song song nhiều file, báo tiến độ tải.
- Lỗi của `RuntimeError::ArtifactsNotReady` hiển thị cho Admin (`app/admin/providers/diagnostics.rs:297`). Mã trạng thái giữ nguyên; thêm lý do vào Admin cần thiết kế riêng vì có thể lộ URL hoặc đường dẫn.
- Gộp các hàm `resolve_assets*` của provider. Chúng trả struct typed khác nhau và thuộc về Provider Factory.

## Further Notes

- Bỏ `ensure_assets` trong `load_local` dựa trên việc `load_local` chỉ có một caller production. Nếu sau này có caller mới, caller đó phải gọi `prepare_models` trước, hoặc `load_local` phải lấy lại bước này.
- Nhánh `managed_startup` (`app/mod.rs:345-347`) cũng chạy sau `ensure_declared_assets`, nên vẫn được bảo đảm như nhánh không managed.

## Tickets

| # | Ticket | Blocked by |
|---|---|---|
| 01 | [`prepare_models` và trait nhận acquirer, root](issues/01-prepare-models-and-trait.md) | — |
| 02 | [Boot dùng `prepare_models`, xoá ensure trong `load_local`](issues/02-boot-uses-prepare-models.md) | 01 |
| 03 | [Runtime factory, Speaker, bench dùng `prepare_models`; xoá `ensure_assets()`](issues/03-runtime-speaker-bench-use-prepare-models.md) | 01 (xoá `ensure_assets()` cần cả 02) |
| 04 | [CONTEXT.md, ADR 0076, test toàn bộ](issues/04-context-and-adr.md) | 02, 03 |
