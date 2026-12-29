# 07: Cập nhật tài liệu và chấp nhận ADR 0159

**What to build:** Tài liệu mô tả đúng module mới: ADR 0159 thành Accepted, ADR 0047 thành Superseded, mục Provider Benchmark trong `CONTEXT.md` viết lại cho mọi loại provider.

**Blocked by:** 05

Status: resolved

Spec: [provider-benchmark-module](../spec.md) · ADR: [0159](../../../docs/adr/0183-provider-adapters-models-and-benchmark.md)

- [x] `docs/adr/0183-provider-adapters-models-and-benchmark.md`: `Status: Accepted, <ngày>`. Sửa mục Decision nếu triển khai lệch spec, và ghi lý do.
- [x] `docs/adr/0183-provider-adapters-models-and-benchmark.md`: Status thành `Superseded by [ADR 0159](0183-provider-adapters-models-and-benchmark.md)`. Giữ nguyên nội dung.
- [x] `CONTEXT.md` mục **Provider Benchmark** (`:377-379`): viết lại cho năm target, một CLI, `cold` và `metrics`, quy tắc p95/p99, quy tắc bảo mật cho mọi target. Giữ ranh giới đo TTS và dòng `_Avoid_`. Giữ câu về model đã kiểm tra và model đã tải là một khái niệm.
- [x] `CONTEXT.md:274` (Provider Model Preparation): ghi rằng provider-bench gọi `prepare_models` cho mọi target.
- [x] `docs/adr/0183-provider-adapters-models-and-benchmark.md:209` và `:229` nhắc ADR 0047: thêm dẫn chiếu ADR 0159.
- [x] Đánh dấu `Status: resolved` cho spec khi mọi ticket đã resolved.

## Comments

- 2026-11-22: Resolved on `feat/provider-benchmark-module`; documentation commit `29c34d70`, integrated by `0c24e3df`. Markdown link checks and `git diff --check` passed.
