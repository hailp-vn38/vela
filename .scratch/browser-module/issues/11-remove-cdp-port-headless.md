# 11 — Gỡ `cdp_port`/`headless` bước 1

Status: ready-for-agent
Type: task
Phase: 4
Blocked by: 05

## Bối cảnh

Mục 8.1 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Lỗi 5: hai field không có tác dụng nhưng UI cho chỉnh. `LlmGatewayConfig` có `deny_unknown_fields` nên phải giữ field để đọc được `config_json` cũ.

## Việc cần làm

1. Giữ `cdp_port`, `headless` trong `LlmGatewayConfig` với `#[serde(default, skip_serializing)]`, bỏ qua giá trị.
2. Gỡ mọi nơi đọc hoặc hiển thị chúng (grep `cdp_port`, `headless` trong `crates/vela-server/src`): `effective_cdp_port`/`effective_headless` và điều kiện `cdp_port >= 1024` trong validate của `gateway/config.rs`; hai `field(...)` trong `gateway/descriptor.rs` (Admin UI render form từ descriptor, `apps/admin-web` không có code riêng cho hai trường này); `MuseCatalogOptions` và `provider_catalog/`, `gateway_executor.rs`, `hub/pools.rs`, `provider/mod.rs`, `vendors/muse.rs`; các test.
3. Giữ nguyên hành vi `muse_options.is_some()` với provider chỉ đặt `account_concurrency` (xem "Cần kiểm tra" ở mục 8.1).
4. Ghi một comment/ticket theo dõi cho bước 2 (xoá hẳn field khi mọi `config_json` đã được ghi lại).

## Acceptance

- [ ] Test: `config_json` cũ có `cdp_port`/`headless` vẫn đọc được; ghi lại không còn hai field.
- [ ] Test: provider chỉ có `account_concurrency` giữ nguyên hành vi.
- [ ] Descriptor của provider `llm_gateway` không còn trường `cdp_port`/`headless` (nên Admin UI không còn hiển thị).- [ ] `targeted llm_gateway vela-server`, `package vela-server` PASS.

## Comments
