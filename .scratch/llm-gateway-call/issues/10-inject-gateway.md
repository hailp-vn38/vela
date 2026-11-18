# 10 — Inject gateway lúc build, bỏ `SharedGatewayHub`

Status: ready-for-agent
Type: task
Blocked by: 07, 09

## Bối cảnh

Mục 7 của tài liệu thiết kế. `SharedGatewayHub::global()` mặc định là hub không DB. `app/mod.rs` gọi `set_global` sau `apply_load_plan_with_metering`; tính đúng đắn phụ thuộc vào việc provider gateway được build lười. Global còn được dùng ở `muse/pool/connect.rs`, `muse/pool/job_sessions.rs`, `task_flow/agent_settings/resolution.rs` và `gateway_executor.rs`.

## Việc cần làm

1. Thêm `ProviderBuildContext { gateway: Arc<GatewayLeases>, … }` và đổi `LlmFactory::build(&self, config, ctx)`. Có 4 impl cần đổi.
2. Tạo `GatewayLeases` trước khi load provider trong `app/mod.rs` và các đường dựng `AppState` khác (3 chỗ đang gọi `set_global`), rồi truyền vào.
3. Muse pool nhận handle lưu credential mới phát hiện thay vì gọi global.
4. `task_flow` nhận `GatewayLeases` qua state.
5. Xoá `SharedGatewayHub` và `GLOBAL_GATEWAY_HUB`.

## Acceptance

- [ ] `rg SharedGatewayHub crates/vela-server/src` không còn kết quả.
- [ ] Test mới: provider gateway build ở bootstrap gọi được account đã nạp từ DB mà không cần bước `set_global`.
- [ ] `package vela-server` và `full` PASS.

## Comments
