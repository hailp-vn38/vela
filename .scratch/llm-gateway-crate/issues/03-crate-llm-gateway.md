# 03: Crate `llm-gateway` từ `services/llm_gateway`

Status: ready-for-agent

**What to build:** `services/llm_gateway` trở thành `crates/llm-gateway`, kèm repo `database/llm_gateway/accounts.rs`, truy vấn `list_llm_configs` và `unix_seconds`. `vela-server` giữ `services::llm_gateway` làm re-export.

Xem spec: [Crate `llm-gateway`](../spec.md#crate-llm-gateway) và mục 7.4–7.5 của tài liệu đánh giá. Invariant G3.

**Blocked by:** 02

## Chi tiết

- `load_bound_providers` vẫn đọc bảng `providers` (cách "đơn giản" ở mục 7.5 bước 2). Issue 08 mới đổi nguồn.
- `database/llm_gateway/pools.rs`, trừ `list_llm_configs`, đi theo `services/pool_models` và ở lại `vela-server`.
- Feature `test-support` mở `FakeOAuthVendorDriver`, `GatewayRecords`, `GatewayLeases::replace_records`.
- Test của `services/llm_gateway/tests*` chuyển vào crate. Test nào cần DB của `vela-server` thì chuyển sang `crates/llm-gateway/tests/` và dựng schema tối thiểu, hoặc ở lại `vela-server` nếu cần toàn bộ migration. Ghi lựa chọn vào Comments.
- Chuyển code, không đổi hành vi.

## Acceptance

- [ ] `crates/llm-gateway` không phụ thuộc `vela-server` (G3).
- [ ] `scripts/agent-test.sh package llm-gateway` pass.
- [ ] `scripts/agent-test.sh package vela-server` pass.

## Comments
