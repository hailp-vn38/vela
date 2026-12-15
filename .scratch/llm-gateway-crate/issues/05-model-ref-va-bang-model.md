# 05: `ModelRef` và bảng `llm_gateway_models`

Status: ready-for-agent

**What to build:** Kiểu `ModelRef` (`<mã>/<model>[@<account>]`) và danh mục model `GatewayModels` trong crate, đọc và ghi bảng `llm_gateway_models`. Facade `Gateway` nhận `ModelRef` và tự lấy `CallOptions` từ danh mục.

Xem spec: [Model ref](../spec.md#model-ref), [Danh mục model](../spec.md#danh-mục-model-llm_gateway_models-crate-sở-hữu). Invariant G2, G5.

**Blocked by:** 03, 04

## Chi tiết

- `ModelRef::parse`, `Display`, `binding()`. Bảng mã: `cc`, `cx`, `gm`, `gh`, `mu`. Nhận cả tên dài `GatewayVendor::as_str()`.
- Migration tạo bảng `llm_gateway_models` (lấy số kế tiếp trong `crates/vela-server/migrations`). Chưa chuyển dữ liệu; việc đó thuộc issue 08.
- `GatewayModels`: `list`, `get(model_ref)`, `create`, `update`, `delete`, kiểm tags bằng `llm-types`. Kiểm `options_json` theo vendor: Muse chỉ nhận `account_concurrency` trong khoảng 1–8.
- `Gateway::open_chat(&ModelRef, …)`: model không có hoặc đang tắt thì trả `Rejected` và log `warn` (G5). Có `@account` thì kiểm vendor của tài khoản.

## Acceptance

- [ ] `g2_model_ref_round_trip`: `CX/gpt-6-luna` và `openai_codex/gpt-6-luna` đều ra `cx/gpt-6-luna`.
- [ ] `g2_model_keeps_case_and_inner_slash`: `gm/models/Gemini-3-Pro` giữ nguyên phần `models/Gemini-3-Pro`.
- [ ] Parse lỗi khi: vendor lạ, model rỗng, có khoảng trắng, `@` rỗng.
- [ ] `g5_unknown_model_is_rejected_without_upstream_call`.
- [ ] `g5_account_vendor_mismatch_is_rejected`.
- [ ] `scripts/agent-test.sh package llm-gateway` pass.

## Comments
