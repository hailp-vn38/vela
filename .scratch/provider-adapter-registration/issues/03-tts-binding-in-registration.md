# 03: TTS binding qua `TtsAdapterRules`, sửa binding của `kokoro_vi_onnx`

**What to build:** Trait `TtsAdapterRules` với `binding` và `runtime_capabilities`, khai báo trong thư mục từng adapter TTS và gắn vào registration. `tts_binding` và nhánh `vieneu` runtime capabilities trong `services/provider/runtime/factory/mod.rs` gọi qua registration. Provider Instance `kokoro_vi_onnx` bind đúng voice đã cấu hình.

**Blocked by:** 01.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Thêm test hồi quy trước khi sửa: `tts_binding` cho mọi adapter TTS với config hợp lệ, config có selection không hợp lệ và JSON hỏng. Test cho `kokoro_vi_onnx` ghi kỳ vọng mới (`TtsSelection::Voice`) và thất bại trước khi sửa.
- [x] Định nghĩa `TtsAdapterRules` trong `providers/tts/` với `binding` và `runtime_capabilities` (mặc định `None`); các method còn lại của spec thêm ở ticket 04 và 05.
- [x] Thêm `tts: Option<&'static dyn TtsAdapterRules>` vào registration.
- [x] Impl cho `vieneu`, `edge_tts`, `kokoro_vi_onnx`, `kokoro_vi_lite_onnx`, `vifasttts_onnx` (đọc config, `valid_selection()`, trả `Voice`), `zerotts_onnx` (chuyển `zerotts_binding` vào adapter), `chillaudio_ws` và `qualification_tts` (trả `Default`).
- [x] `vieneu::descriptor::runtime_capabilities` thành `runtime_capabilities` của impl `vieneu`.
- [x] `tts_binding` thành lời gọi `registry.tts(adapter)?.binding(config_json)`; adapter TTS không có `tts` là lỗi do test coverage bắt, không có fallback lặng lẽ.
- [x] Test coverage registry: mọi registration loại TTS có `tts`.
- [x] Ghi thay đổi hành vi của `kokoro_vi_onnx` vào commit message.
- [x] `scripts/agent-test.sh targeted provider vela-server` qua; `tests/provider_materializer/`, `tests/provider_runtime_manager/` không đổi.

## Comments

2026-11-15: Implemented in commit `fa0dc16c`. Red test reproduced `kokoro_vi_onnx` binding `Default`; the new binding matrix, default/qualification registry coverage, and broad `targeted provider` gate on tickets 02+03 passed (548s). Formatter and staged whitespace checks passed.
