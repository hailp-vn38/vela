# 05: Quy tắc TTS diagnostic qua `TtsAdapterRules`

**What to build:** Hai nhánh theo tên trong `workers/tts/diagnostic.rs` (`edge_tts` suy language theo voice, `zerotts_onnx` validate selection hiệu lực) chuyển thành `diagnostic_language` và `validates_effective_selection` của `TtsAdapterRules`. Worker hỏi registration qua `provider.adapter()`.

**Blocked by:** 03.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Thêm test hồi quy trước khi sửa cho `effective_diagnostic_request`: `edge_tts` có voice và không có language lấy locale của voice; `edge_tts` có language giữ language; `zerotts_onnx` validate selection đã bind khi request không có voice; adapter khác validate request thô.
- [x] Thêm `diagnostic_language` (mặc định `None`) và `validates_effective_selection` (mặc định `false`) vào `TtsAdapterRules`.
- [x] Impl `edge_tts` gọi `edge_tts::voices::voice_locale`; impl `zerotts_onnx` trả `true`.
- [x] `workers/tts/diagnostic.rs` tra rules một lần qua `compiled_provider_adapter_registry().tts(self.provider.adapter())`; không có rules thì dùng mặc định.
- [x] Không còn chuỗi tên adapter trong `workers/tts/`.
- [x] `scripts/agent-test.sh targeted diagnostic vela-server` qua; `tests/provider_draft_tests.rs` không đổi.

## Comments

2026-11-15: Implemented in commit `85876e3b`. The red metadata test confirmed missing diagnostic rules; the six-case diagnostic matrix, `targeted diagnostic` (184s), and `targeted provider` (270s) passed. Formatter and staged whitespace checks passed.
