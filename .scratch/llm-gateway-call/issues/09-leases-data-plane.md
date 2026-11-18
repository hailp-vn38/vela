# 09 — Tách data plane `GatewayLeases` khỏi hub

Status: ready-for-agent
Type: task
Blocked by: 05, 08

## Bối cảnh

Mục 2 và mục 7 của tài liệu thiết kế. `LlmGatewayHub` gộp OAuth login, CRUD account/pool, quota, proactive refresh và lease. Provider chỉ cần phần lease.

## Việc cần làm

1. Tạo `services/llm_gateway/leases/` với `GatewayLeases { run, probe, pin, vendor_of, replace_records }`, sở hữu records, Account Health, cursor, quota cache cho việc chọn account và khoá single-flight refresh.
2. `LlmGatewayHub` giữ `Arc<GatewayLeases>`, gọi `replace_records` khi reload và dùng cùng khoá single-flight cho proactive refresh.
3. `ProductionProber` (`services/provider/health/production.rs`) dùng `GatewayLeases::probe`.
4. `provider_catalog/discovery.rs` dùng `vendor_of` thay cho `default_base_url_for_binding`, rồi xoá `default_base_url_for_binding`.
5. Provider và Muse pool phụ thuộc `GatewayLeases`, không phụ thuộc `LlmGatewayHub`.

## Acceptance

- [ ] `providers::llm::gateway` không import `LlmGatewayHub`.
- [ ] Interface công khai của `GatewayLeases` đúng 5 method trên.
- [ ] Toàn bộ test gateway, Muse và `app/admin/llm_gateway/tests.rs` PASS.

## Comments
