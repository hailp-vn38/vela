# 01: `prepare_models` và trait `ProviderAssetManager` nhận acquirer, root từ ngoài

**What to build:** Module Provider Model Preparation trong `providers/assets.rs` với `prepare_models(adapter)` và seam nội bộ `prepare_models_in(acquirer, models_root, adapter)`. Trait `ProviderAssetManager` có `directory()` và `ensure_into(acquirer, root)`. Chưa đổi caller nào.

**Blocked by:** —

Status: resolved

Spec: [provider-model-preparation](../spec.md)

- [x] Thêm `directory()` và `ensure_into(acquirer, root)` vào trait. `ensure_assets()` tạm thành method mặc định: `self.ensure_into(http_acquirer(), &Path::new(MODELS_ROOT).join(self.directory()))`. Ticket 03 xoá nó.
- [x] Mỗi provider (gipformer, sensevoice, zipformer, kokoro_vi, kokoro_vi_lite, vieneu, vifasttts, zerotts, silero) và Speaker khai báo hằng `DIRECTORY`. `directory()` trả hằng này, `ensure_into` gọi free function `ensure_assets_into` hiện có, `model_dir()` dựng từ `DIRECTORY`. Bỏ impl `ensure_assets()` riêng của từng provider.
- [x] Speaker: `DIRECTORY = "Speaker/campplus-198893102"`, giữ nguyên thư mục hiện tại. Thêm `ensure_assets_into(acquirer, root)` cho Speaker để cùng dạng với provider khác.
- [x] `model_path(kind, provider)` thành `model_path(directory)`.
- [x] Thêm `ModelPreparation { NotRequired, Ready { duration } }`, `ModelPreparationError { adapter, source }`, `prepare_models`, `prepare_models_in` (`pub(crate)`). Tra Asset Manager qua `local_registration()` (`providers/local_runtime.rs:20`), có fallback Speaker.
- [x] `prepare_models_in` phát `provider_assets_ensuring`, `provider_assets_ready` (kèm `duration_ms`), `provider_assets_failed` (kèm `reason`), với cùng field `subsystem`, `outcome`, `provider` như log hiện tại ở `app/mod.rs:410-430`. `NotRequired` không phát event.
- [x] Test trong crate (`providers/assets/tests.rs` hoặc `#[cfg(test)] mod`) qua `prepare_models_in`, fake acquirer, thư mục tạm:
  - `openai` trả `NotRequired`, không gọi acquirer;
  - adapter local thiếu file: tải đủ vào `models_root/<directory>`, trả `Ready`;
  - gọi lần hai không gọi acquirer;
  - acquirer lỗi: lỗi có đúng `adapter`, `source` giữ lỗi gốc, không còn file `.part`;
  - `campplus_sherpa` tìm thấy được;
  - tên adapter không tồn tại trả `NotRequired`.
- [x] Test coverage: với mọi local registration và Speaker, `Path::new(MODELS_ROOT).join(directory())` bằng `model_dir()` của provider.
- [x] `tests/provider_assets.rs`, `tests/zerotts_assets.rs`, `tests/sensevoice_assets.rs`, `providers/tts/vieneu/assets_tests.rs` qua không đổi.
- [x] `scripts/agent-test.sh targeted provider vela-server` qua.

## Comments

Resolved in commit `f68c3183`. Added the injectable preparation seam and registry-directory coverage tests. `scripts/agent-test.sh targeted provider vela-server`, `scripts/agent-test.sh targeted assets vela-server`, scoped rustfmt, and whitespace checks passed.
