# 04: Voice catalog qua `TtsAdapterRules`

**What to build:** Danh mục voice và luật khớp voice của từng adapter chuyển vào impl `TtsAdapterRules` trong thư mục adapter. `providers/tts/voice_catalog.rs` giữ một bản thuật toán `resolve_tts_voice` và gọi qua registration; không còn `match` theo tên adapter.

**Blocked by:** 03.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Thêm test hồi quy trước khi sửa: `resolve_tts_voice` và `catalog_for_adapter` cho mọi adapter TTS, với `None`, `default`, `alloy`, một voice chuẩn, `nữ`/`nam`, một voice của họ `vieneu` khác (Turbo ↔ Nano) và một chuỗi lạ. Ca adapter không biết giữ hành vi hiện tại.
- [x] Thêm `voice_catalog`, `match_voice` và `family_gender` (mặc định `None`) vào `TtsAdapterRules`.
- [x] Hằng danh sách voice (`VIENEU_TURBO_*`, `VIFASTTTS_*`, …) và `match_edge_voice`, `vieneu_family_gender`, `resolve_vieneu_model` chuyển về thư mục adapter tương ứng.
- [x] `match_adapter_voice` và `catalog_for_adapter` gọi qua registration; adapter không có `tts` dùng nhánh `_` hiện tại.
- [x] `is_local_tts_adapter` thay bằng "registration có `tts`".
- [x] Nhánh `adapter == "vieneu"` trong `resolve_tts_voice` thay bằng `family_gender`.
- [x] `voice_catalog.rs` chỉ còn phần dùng chung: `VoiceCatalog`, `VoiceGender`, `parse_gender_intent`, `normalize_voice_token`, `match_canonical`, `split_*`, `resolve_tts_voice`.
- [x] `scripts/agent-test.sh targeted voice_catalog vela-server` và `targeted provider vela-server` qua; `services/task_flow/tests_media.rs` không đổi.

## Comments

2026-11-15: Implemented in commit `5d539852`. The catalog characterization, qualification-feature catalog test, `targeted voice_catalog` (4 tests), broad `targeted provider` (449s), formatter, and staged whitespace checks passed.
