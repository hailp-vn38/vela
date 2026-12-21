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
- Sink chi tiết lỗi thành field riêng của `GatewayCallStream`; thêm `failure_detail()` và constructor cho stream không qua gateway (Direct route trong `task_flow/model_gateway/route.rs`, hiện dựng struct literal với `new_call_detail_sink()`). `collect.rs` dùng `failure_detail()`. Adapter strict của `providers/gateway_llm.rs` (ticket 01) cũng chuyển sang `failure_detail()`.
- `wire` → `pub(crate)`. Caller ngoài crate còn một chỗ: `vela-server/src/providers/llm/openai/responses.rs` dùng `llm_gateway::wire::drain_next_sse_line`. Re-export ở gốc crate (`pub use wire::drain_next_sse_line` trong `lib.rs`) và đổi import đó. Grep `llm_gateway::wire` trước khi đổi để chắc không còn chỗ khác.
- Xoá `LlmGatewayHub::run`; 3 test trong `src/tests/gateway_call.rs` gọi `hub.leases().run`.

**Q4: xoá nhóm ghim account.**
- Xoá `GatewayLeases::pin`, `run_pinned`, `acquire_account_for_polling` (bản ở `leases/mod.rs` và ở `hub/lease.rs`), field `GatewayCallStream.account_key`, cùng test `run_pinned` trong `src/tests/gateway_call.rs`.
- **Không đụng** `GatewayPin` (`hub/pins.rs`) và test `src/tests/account_pins.rs`: đó là ref `@account` (`GatewayBinding::Account`) đang dùng, không thuộc nhóm này dù cùng chữ "pin".
- Cùng commit: sửa `docs/adr/0156-gateway-call-owns-refresh-and-failover.md` mục 5, bỏ `pin`, `run_pinned` khỏi danh sách interface (ghi lý do: ADR 0170 gỡ Job Session của Muse).
- `LeaseMode::Polling` chỉ `pin` dùng: xoá biến thể và nhánh `matches!(.., LeaseMode::Polling)` trong `leases/mod.rs`. Nếu `LeaseMode` chỉ còn `Normal` thì bỏ luôn enum và field `mode`. Hàm/biến thể khác chỉ nhóm này dùng: kiểm tra caller trước khi xoá; còn caller khác thì giữ.

**Bước 6: luật gộp tham số (Q2).**
- Kiểm tra trước: liệt kê các row `llm_gateway_models` mà agent route đang dùng có `max_tokens` hoặc `context_limit_tokens` đặt thấp có chủ ý. Ghi kết quả vào Comments; nếu có, báo người dùng nâng trần của row trước khi merge.
- Mọi caller dùng `effective_generation`; xoá `verbatim_overrides` và `verbatim_generation`.
- Bỏ `strict_completion` khỏi `CallMode`, luôn bật trong gateway trừ `vision` (không stream). `CallMode` chỉ còn `force_reasoning`.
- Files: `crates/llm-gateway/src/gateway/options.rs`, `vela-server/src/providers/gateway_llm.rs`, `vela-server/src/services/task_flow/model_gateway/gateway.rs`, `crates/llm-gateway/src/tests/call_options.rs` (test nội bộ của crate, không phải `crates/llm-gateway/tests/`).

## Test

```bash
scripts/agent-test.sh package llm-gateway
scripts/agent-test.sh targeted model_gateway vela-server
scripts/agent-test.sh targeted gateway_llm vela-server
scripts/agent-test.sh check
```

- Bước 5: test hiện có pass trước và sau, không sửa assertion.
- Q4: chỉ test `run_pinned` bị xoá.
- Bước 6: `crates/llm-gateway/src/tests/call_options.rs` phủ luật gộp chung; bỏ các test `verbatim`; thêm test `max_output_tokens` của agent route bị giới hạn theo `max_tokens` và `context_limit_tokens` của row. `temperature` và `reasoning_effort` của agent route ra như trước.

## Tiêu chí xong

- [ ] Interface data plane public còn `Gateway::new`, `with_endpoint`, `open_chat(ModelRef, …)`, `vision_model(ModelRef, …)` (cộng re-export `drain_next_sse_line`); không caller ngoài crate đọc `wire` hay sink.
- [ ] Không còn `pin`, `run_pinned`, `acquire_account_for_polling`, `account_key`; ADR 0156 mục 5 khớp code.
- [ ] `CallMode` chỉ còn `force_reasoning`; không còn `verbatim_generation`.

## Comments

- Bước 6, kiểm tra trước (chỉ đọc `data/server/voice-agent.db`, bảng `llm_gateway_models`): có 2 row (`gm/gemini-4-argon-high`, `gm/gemini-4-hydrogen-medium`), đều `max_tokens` = 65000 và `context_limit_tokens` = 1000000. Không row nào đặt trần thấp, nên luật gộp mới không cắt `max_output_tokens` của agent route. Chưa kiểm tra DB triển khai khác (nếu có): cần xác nhận trước khi merge.
- Bước 6: wire test gemini cũ dựng fixture không có `finishReason`; ở chế độ strict (luôn bật cho chat) stream đó bị coi là bị cắt. Đã thêm `finishReason: STOP` vào chunk cuối của fixture, không đổi assertion.
