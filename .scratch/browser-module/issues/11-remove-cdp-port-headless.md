# 11 — Gỡ `cdp_port`/`headless` bước 1

Status: ready-for-agent
Type: task
Phase: 4
Blocked by: 05

## Bối cảnh

Mục 8.1 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Lỗi 5: hai field không có tác dụng nhưng UI cho chỉnh. `LlmGatewayConfig` có `deny_unknown_fields` nên phải giữ field để đọc được `config_json` cũ.

## Việc cần làm

1. Giữ `cdp_port`, `headless` trong `LlmGatewayConfig` với `#[serde(default, skip_serializing)]`, bỏ qua giá trị.
2. Gỡ mọi nơi đọc hoặc hiển thị chúng (tìm bằng grep `cdp_port` và `headless` trong server và `apps/admin-web`).
3. Giữ nguyên hành vi `muse_options.is_some()` với provider chỉ đặt `account_concurrency` (xem "Cần kiểm tra" ở mục 8.1).
4. Ghi một comment/ticket theo dõi cho bước 2 (xoá hẳn field khi mọi `config_json` đã được ghi lại).

## Acceptance

- [ ] Test: `config_json` cũ có `cdp_port`/`headless` vẫn đọc được; ghi lại không còn hai field.
- [ ] Test: provider chỉ có `account_concurrency` giữ nguyên hành vi.
- [ ] Admin UI không còn trường `cdp_port`/`headless`.
- [ ] `targeted llm_gateway vela-server`, `package vela-server` PASS.

## Comments
