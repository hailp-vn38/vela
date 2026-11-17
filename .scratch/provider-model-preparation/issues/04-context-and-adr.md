# 04: Cập nhật CONTEXT.md và ADR 0076, chạy test toàn bộ

**What to build:** Tài liệu domain nêu `prepare_models` là lối vào duy nhất để chuẩn bị model của provider. Test toàn workspace qua.

**Blocked by:** 02, 03.

Status: resolved

Spec: [provider-model-preparation](../spec.md)

- [x] CONTEXT.md, mục **Provider Asset Manager**: thay "Provider Runtime Manager calls `ensure_assets()`" bằng mô tả mới. Mọi caller (boot, Provider Runtime Manager, Speaker, bench) gọi `prepare_models(adapter)`; Asset Manager khai báo `directory()` và `ensure_into(acquirer, root)`.
- [x] Thêm mục **Provider Model Preparation** vào CONTEXT.md: một hàm, nhận tên adapter, trả `NotRequired`, `Ready` hoặc lỗi có tên adapter; blocking; gọi lặp lại an toàn. _Avoid_: model loader, asset service.
- [x] ADR 0076, phần Consequences: thêm đoạn nêu `prepare_models` là lối vào duy nhất, lỗi boot giữ tên adapter và lý do, `load_local` không tự ensure. Không đổi quyết định của ADR.
- [x] Đánh dấu spec `Status: resolved` sau khi mọi ticket xong.
- [x] `scripts/agent-test.sh full` qua.

## Comments

Resolved in commit `b23ec115`. CONTEXT.md and ADR 0076 now describe `prepare_models` as the single preparation entry point. `scripts/agent-test.sh full` passed in default mode (exit 0, 668s) after test stabilization: transcript archive now waits for the session receive loop before locking SQLite, and wiki-core handoff tests allow up to one second for the OS writer lock to become available. Targeted transcript archive tests passed 15/15; the default-concurrency wiki-core lib stress passed 20/20. Final two-axis review found no spec findings or documented-standard violations; the possible Middle Man judgement call is required by the spec seam.
