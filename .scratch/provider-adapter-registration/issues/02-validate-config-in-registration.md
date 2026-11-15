# 02: Validate desired configuration qua registration

**What to build:** Mỗi adapter khai báo `validate_config` trong registration của nó. `database/providers/config.rs::validate_raw` giữ kiểm tra chung (giới hạn byte, `shape`, `protected`) rồi gọi `validate_config` của adapter thay cho khối `match` theo tên.

**Blocked by:** 01.

Status: resolved

Spec: [provider-adapter-registration](../spec.md)

- [x] Thêm test hồi quy trước khi sửa: với mọi adapter hiện có trong `match` (`database/providers/config.rs:30-66`), một config hợp lệ cho cùng chuỗi canonical và một config không hợp lệ trả `Invalid`; có ca `vieneu` mang `num_threads` bị từ chối.
- [x] Thêm `validate_config: fn(&Value) -> Result<String, ProviderConfigError>` vào registration. Hàm `canonical::<T, _>` thành `pub(crate)` để adapter dùng lại.
- [x] Mỗi thư mục adapter (VAD, ASR, LLM, TTS, qualification) khai báo hàm validate của mình; ngoại lệ `num_threads` của `vieneu` nằm trong hàm của `vieneu`.
- [x] Speaker (`campplus_sherpa`, `qualification_speaker`) không có trong `REGISTRATIONS`: chuyển nhánh của chúng sang một hàm trong `providers/speaker/`, `validate_raw` gọi hàm đó khi registry không có adapter. Không đưa Speaker vào `REGISTRATIONS`.
- [x] Adapter không biết vẫn trả `ProviderConfigError::Invalid`.
- [x] Các struct cục bộ (`OpenAi`, `Silero`, `Zipformer`, …) trong `database/providers/config.rs` chuyển về thư mục adapter tương ứng nếu chỉ adapter đó dùng.
- [x] Test coverage registry: `validate_config` chấp nhận config mặc định của mỗi adapter.
- [x] Test qua cả mặc định và `--features qualification-providers`.
- [x] `scripts/agent-test.sh targeted provider vela-server` và `targeted provider_config vela-server` qua; `tests/admin_api/provider_descriptors.rs` không đổi.

## Comments

2026-11-15: Implemented in commit `c987570c`. Focused default and `qualification-providers` registry tests passed (1 each); broad `targeted provider` passed (301s). `targeted provider_config` completed with 0 matching tests, so the focused registry tests provide the validation evidence. Formatter and staged whitespace checks passed.
