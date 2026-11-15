# 07: Provider Factory qua registration, bỏ `ProviderRegistry`

**What to build:** Mỗi Provider Factory chuyển về thư mục adapter và gắn vào registration qua `AdapterFactory`. `ProviderAdapterRegistry` có accessor factory theo loại. `ProviderRegistry` trong `providers/factory_registry.rs` thành lớp tra cứu mỏng trong một commit trung gian, rồi bị bỏ.

**Blocked by:** 06.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Thêm `factory: AdapterFactory` (`Vad`, `Asr`, `Llm`, `Tts`) vào registration.
- [x] Thêm `vad_factory`, `asr_factory`, `llm_factory`, `tts_factory` vào `ProviderAdapterRegistry`, cùng chữ ký và lỗi `ProviderLoadError` như `ProviderRegistry` hiện tại; `admin_adapters` suy từ `list()`.
- [x] Commit trung gian: `ProviderRegistry` uỷ quyền sang registry chung; test qua.
- [x] Mỗi `*Factory` (`providers/factory_registry.rs`) chuyển về thư mục adapter; helper dùng chung (`validate_threads`, `path`, `resolve`, `build_*_recognizer`) đặt ở module dùng chung của loại provider.
- [x] Caller của `compiled_provider_registry()` (`providers/loader.rs`, `providers/database_loader.rs`, `providers/mod.rs`, `services/provider/runtime/factory/mod.rs`, `bin/provider-bench*.rs`, …) chuyển sang registry chung; xoá `ProviderRegistry`, `compiled_provider_registry` và các mảng `*_FACTORIES`.
- [x] `SpeakerFactory` và `speaker_factory` chuyển sang `providers/speaker/`; Speaker vẫn ngoài `REGISTRATIONS`.
- [x] Test coverage registry: biến thể `factory` khớp `descriptor.provider_type`.
- [x] Test qua cả mặc định và `--features qualification-providers`; `cargo build` cho các binary `bin/`.
- [x] `scripts/agent-test.sh targeted provider vela-server` qua.

## Comments

2026-11-15: Implemented in commit `8d2116f6`. Factory kind/adapter registry coverage passed in default and qualification builds; `provider_registry` passed (14 passed, 1 ignored), broad `targeted provider` passed (437s), and `cargo build -p vela-server --bins` passed. Formatting and staged whitespace checks passed. Old `ProviderRegistry`, factory arrays, and `LocalRuntimeAdapterRegistry` references were removed.
