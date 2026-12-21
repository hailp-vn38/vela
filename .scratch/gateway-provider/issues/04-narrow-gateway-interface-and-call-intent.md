# 04: Thu hẹp interface của `Gateway`, xoá nhóm ghim account, một luật gộp tham số

Status: ready-for-agent
Blocked by: 01
Spec: ../spec.md (user stories 28–32)
Thiết kế: docs/gateway-provider-implementation.md, bước 5, 6; Q2, Q4 (đã quyết định)

Gộp vì cả ba đụng interface public của `llm-gateway` và `task_flow/model_gateway`: một vòng `package llm-gateway` + build `vela-server`. Chặn bởi 01 vì bỏ `strict_completion` chỉ đúng sau khi mọi caller chạy strict.

Thứ tự commit: (1) bước 5 thu hẹp interface, không đổi hành vi; (2) Q4 xoá nhóm ghim account + sửa ADR 0156; (3) bước 6 luật gộp tham số. Test pass sau mỗi commit.

## Phạm vi

**Bước 5: thu hẹp interface (không đổi hành vi).**
- `open_chat_on_binding`, `vision(binding, opts)`, `CallOptions`, `ensure_bound_vendor`, `http_client` → `pub(crate)`, bỏ khỏi `pub use` trong `lib.rs`.
- Sink chi tiết lỗi thành field riêng của `GatewayCallStream`; thêm `failure_detail()` và constructor cho stream không qua gateway (Direct route trong `task_flow/model_gateway/route.rs`). `collect.rs` dùng `failure_detail()`. `wire` → `pub(crate)`. Adapter strict của `providers/gateway_llm.rs` (ticket 01) cũng chuyển sang `failure_detail()`.
- Xoá `LlmGatewayHub::run`; 3 test trong `src/tests/gateway_call.rs` gọi `hub.leases().run`.

**Q4: xoá nhóm ghim account.**
- Xoá `GatewayLeases::pin`, `run_pinned`, `acquire_account_for_polling` (bản ở `leases` và ở `hub`), field `GatewayCallStream.account_key`, cùng test `run_pinned` trong `src/tests/gateway_call.rs`.
- Cùng commit: sửa `docs/adr/0156-gateway-call-owns-refresh-and-failover.md` mục 5, bỏ `pin`, `run_pinned` khỏi danh sách interface (ghi lý do: ADR 0170 gỡ Job Session của Muse).
- Nếu xoá xong còn hàm/biến thể chỉ nhóm này dùng (ví dụ nhánh của `LeaseMode::Polling`), kiểm tra caller trước khi xoá; còn caller khác thì giữ.

**Bước 6: luật gộp tham số (Q2).**
- Kiểm tra trước: liệt kê các row `llm_gateway_models` mà agent route đang dùng có `max_tokens` hoặc `context_limit_tokens` đặt thấp có chủ ý. Ghi kết quả vào Comments; nếu có, báo người dùng nâng trần của row trước khi merge.
- Mọi caller dùng `effective_generation`; xoá `verbatim_overrides` và `verbatim_generation`.
- Bỏ `strict_completion` khỏi `CallMode`, luôn bật trong gateway trừ `vision` (không stream). `CallMode` chỉ còn `force_reasoning`.
- Files: `gateway/options.rs`, `providers/gateway_llm.rs`, `task_flow/model_gateway/gateway.rs`, `tests/call_options.rs`.

## Test

```bash
scripts/agent-test.sh package llm-gateway
scripts/agent-test.sh targeted model_gateway vela-server
scripts/agent-test.sh targeted gateway_llm vela-server
scripts/agent-test.sh check
```

- Bước 5: test hiện có pass trước và sau, không sửa assertion.
- Q4: chỉ test `run_pinned` bị xoá.
- Bước 6: `tests/call_options.rs` phủ luật gộp chung; thêm test `max_output_tokens` của agent route bị giới hạn theo `max_tokens` và `context_limit_tokens` của row. `temperature` và `reasoning_effort` của agent route ra như trước.

## Tiêu chí xong

- [ ] Interface data plane public còn `Gateway::new`, `with_endpoint`, `open_chat(ModelRef, …)`, `vision_model(ModelRef, …)`; không caller ngoài crate đọc `wire` hay sink.
- [ ] Không còn `pin`, `run_pinned`, `acquire_account_for_polling`, `account_key`; ADR 0156 mục 5 khớp code.
- [ ] `CallMode` chỉ còn `force_reasoning`; không còn `verbatim_generation`.

## Comments
