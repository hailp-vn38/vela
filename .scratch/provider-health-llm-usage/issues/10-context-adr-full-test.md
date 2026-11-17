# 10: CONTEXT.md, ADR 0151/0152, test toàn bộ

**What to build:** Ghi quyết định thành ADR, thêm thuật ngữ vào CONTEXT.md, chạy test toàn bộ.

**Blocked by:** 02, 06, 08, 09

Status: resolved

Spec: [provider-health-llm-usage](../spec.md)

- [x] `docs/adr/0151-in-memory-provider-health-and-usage-based-probe-schedule.md`:
  - health chỉ trong RAM;
  - health là quan sát, không phải admission;
  - probe không tốn token;
  - lịch theo đang dùng / không dùng;
  - phân loại lỗi;
  - gộp vào System Live.
  Kiểm số ADR còn trống lúc làm.
- [x] `docs/adr/0152-llm-usage-ledger-hourly-aggregates.md`:
  - `LlmEvent::Usage`;
  - decorator tại seam materialize;
  - bucket theo giờ trong RAM, flush 30s;
  - usage vắng nghĩa là không biết;
  - không FK;
  - retention 180 ngày.
  Tham chiếu ADR 0102, 0064.
- [x] `CONTEXT.md` thêm **Provider Health**, **Health Probe**, **LLM Usage Ledger**, kèm `_Avoid_`, theo §9 của tài liệu thiết kế.
- [x] Cập nhật [docs/provider-health-and-llm-usage-design.md](../../../docs/provider-health-and-llm-usage-design.md): Status → Implemented, link ADR, ghi các điểm lệch so với thiết kế.
- [x] `scripts/agent-test.sh full` qua. Chạy thêm với `--features qualification-providers`.

## Comments

- Thêm ADR 0151/0152 và ba thuật ngữ trong CONTEXT. Thiết kế chuyển sang Implemented, liên kết ADR và ghi khác biệt triển khai: OpenAI Responses API, bảy provider select có thật, đường Job gateway riêng với WikiChat, cùng giới hạn live/browser acceptance.
- Lần `full` đầu tiên dừng ở compile vì các AppConfig test fixture thiếu `provider_health`; thêm default cho fixture bị báo và rà toàn bộ test initializer. Lần kế tiếp gặp file bindgen SQLite bị thiếu; `scripts/agent-test.sh prune` và `scripts/agent-test.sh run -- cargo clean -p libsqlite3-sys` đã khôi phục build artifact.
- `full` sau đó phát hiện bốn Auth/System Live test nhận một health snapshot lặp do scheduler refresh catalog rỗng và luôn đổi `generated_at`. Sửa `ProviderHealth::sync_catalog` để không publish catalog không đổi và thêm regression test chờ `watch.changed()` có timeout. `scripts/agent-test.sh targeted provider_health_sync_catalog_noop vela-server`: PASS, 1 passed / 941 filtered; `scripts/agent-test.sh targeted health_catalog_sync vela-server`: PASS, 1 passed / 941 filtered.
- Một lần broad targeted/package link và hai lần `full` thất bại vì ENOSPC; không có test assertion failure trong các lần đó. Sau prune, reduced-artifact workspace gate `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 scripts/agent-test.sh full` PASS trong 1207s.
- Qualification gate ban đầu cũng gặp ENOSPC khi link/strip integration targets. Sau `scripts/agent-test.sh run -- cargo clean -p vela-server`, chạy tuần tự bằng `CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 scripts/agent-test.sh run -- cargo test --quiet -p vela-server --features qualification-providers`: PASS trong 1280s. Library target: 934 passed, 10 ignored, 0 failed; integration targets cũng hoàn tất thành công. Wrapper xóa log khi pass nên không còn aggregate count của toàn bộ integration targets.
- `scripts/agent-test.sh run -- git diff --check`: PASS. Scoped `rustfmt --edition 2024 --config skip_children=true --check` trên các file Rust đã sửa: PASS.
- Chưa chạy live upstream OpenCode/ChillAudio hoặc browser/manual acceptance; đây là các ranh giới acceptance được ghi trong thiết kế.
