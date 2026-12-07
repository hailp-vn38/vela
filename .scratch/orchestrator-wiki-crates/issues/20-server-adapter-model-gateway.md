# 20: Server: adapter `ModelGateway` trên `providers/llm`

Status: ready-for-agent

**What to build:** Một adapter ở server cài `orchestrator::ModelGateway` cho mọi `ResolvedLlmProvider`, cả provider gắn gateway lẫn provider OpenAI-compatible gọi trực tiếp bằng API key. Ticket này chỉ viết và test adapter; chưa nối vào runtime đang chạy (ticket 25 nối).

Xem spec: [D8](../spec.md#d8-gateway-mới-là-modelgateway-duy-nhất). TK §4.2 (bỏ crate `llm`), §6 (`model_gateway.rs`), §8 (rủi ro gateway: stream, tool call, usage).

**Blocked by:** 15

## Hiện trạng

- `services/task_flow/agent_settings/provider_catalog/resolved.rs::to_orchestrator_provider_with_context_and_observers` dựng `LlmProviderConfig` của lib:
  - có `gateway_binding` → `ProviderAuth::CustomExecutor(GatewayOrchestratorExecutor)` (`agent_settings/gateway_executor.rs`, 689 dòng, đã gọi `providers/llm` qua `LlmGatewayProvider`, có usage ledger và health observer);
  - không có → `LlmBackend::OpenAiCompatible` + `ProviderAuth::ApiKey`: **lib** tự gọi HTTP bằng crate `llm` (`orchestrator_agent_rs/src/gateway/{client,collect,convert}.rs`), gồm stream, gom tool call, đếm usage, phân loại lỗi.
- `providers/llm/mod.rs` của server đã có client OpenAI-compatible dùng crate `llm` (`ChatProvider`, `classify_openai_stream_error`, khoảng dòng 890–1060).

## Chi tiết

- Module mới `services/task_flow/model_gateway/`:
  ```text
  mod.rs        // ServerModelGateway: cài orchestrator::ModelGateway, giữ map alias → route
  route.rs      // enum Route { Gateway(..), Direct(..) } dựng từ ResolvedLlmProvider
  gateway.rs    // đường gateway: chuyển phần lõi của GatewayOrchestratorExecutor sang đây
  direct.rs     // đường trực tiếp: ModelRequest → providers/llm, stream → StreamSink, usage
  convert.rs    // ModelMessage/ModelTool/ModelToolCall ↔ kiểu của providers/llm
  tests.rs
  ```
- `providers()` trả `ModelProvider { id: provider_ref, fingerprint }`. Fingerprint không chứa secret, đổi khi endpoint, model hay binding đổi (lấy công thức từ `provider_fingerprint` của lib hoặc từ `resolved.rs` nếu đã có).
- `complete()`:
  - Chỉ trả `Ok` khi response hoàn tất. Lỗi giữa stream, hủy (`CancellationToken`), timeout → `Err(GatewayError)`. Không trả phần dở.
  - Preview stream đẩy vào `StreamSink`.
  - Tool call: gom delta theo index như `collect.rs` của lib; tham số JSON hỏng → lỗi rõ ràng (đối chiếu hành vi lib, ghi vào Comments).
  - Usage: lấy từ response; thiếu thì `ModelUsage::estimate`/`or_estimated`. Ghi usage ledger và health observer cho **cả hai** đường (trước đây đường trực tiếp không đi qua ledger của server: ghi vào Comments thay đổi này).
  - `strip_thinking_blocks` áp dụng như lib.
  - `ReasoningEffort`, `max_output_tokens`, `request_timeout_ms` từ `RequestLimits` của request.
- `take_last_error_detail`: dùng cơ chế `PendingCallDetails` theo task hiện có ở `gateway_executor.rs`.
- Phân loại lỗi: map `providers/llm::LlmError` → `GatewayError` sao cho mã lỗi orchestrator thấy giữ dạng `PROVIDER_*`/`MODEL_*` như lib cũ (auto-flow của server dựa vào tiền tố này, spec D9). Bảng map ghi vào Comments.
- `ServerModelGateway::new(catalog: &[ResolvedLlmProvider], ctx: &ProviderBuildContext, usage_ledger, health_observer)` và `reload(catalog)` để ticket 25 dùng cho `agents().reconfigure` (D10): `providers()` đọc từ map hiện hành.
- Chưa xóa `gateway_executor.rs` hay `to_orchestrator_provider*` (ticket 25 xóa khi chuyển). Nếu chuyển code lõi sang `model_gateway/gateway.rs`, để `GatewayOrchestratorExecutor` gọi lại phần lõi đó để không trùng code.
- `vela-server/Cargo.toml` thêm `orchestrator = { path = "../orchestrator" }` (và `features = ["test-support"]` trong dev-dependencies). Hai crate `orchestrator` và `orchestrator-agent` cùng tồn tại tới ticket 25; dùng đường dẫn đầy đủ `orchestrator::` để không lẫn.

## Test

- Server HTTP giả (theo cách các test `providers/llm` hiện có dựng mock server) trả SSE OpenAI-compatible:
  - `direct_text_stream_completes`.
  - `direct_tool_call_deltas_are_assembled`.
  - `direct_stream_error_midway_is_err_not_partial`.
  - `cancel_aborts_request`.
  - `usage_falls_back_to_estimate`.
  - `error_codes_keep_provider_prefix`.
- `gateway_route_uses_lease_and_records_usage`: dùng `LlmGatewayHub` giả như test hiện có của `gateway_executor.rs`.
- `providers_fingerprint_changes_with_endpoint`.
- Một test chạy `orchestrator` thật (`Orchestrator::builder` + `ServerModelGateway` trỏ mock server) cho một turn có một tool call.

## Acceptance

- [x] Test trên xanh: `scripts/agent-test.sh targeted model_gateway vela-server`.
- [x] Không có tên vendor trong tên module/kiểu mới (`ServerModelGateway`, `Route::Direct`, không `OpenAi…`), trừ chỗ gọi translator wire format sẵn có của `providers/llm`.
- [ ] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- Thêm dependency nội bộ `orchestrator` và bật `test-support` cho dev-dependency. Runtime cũ vẫn dùng `GatewayOrchestratorExecutor`, chia sẻ cấu hình và đường mở stream lấy lease với adapter mới.
- Đường trực tiếp giữ wire `/responses` của `llm` 1.3.8 mà agent cũ dùng. Translator ở `providers/llm` giữ HTTP status, usage, ghép tool delta theo output index và đòi sự kiện `response.completed`. Đường gateway bật kiểm tra terminal riêng cho adapter mới. Đóng stream trước terminal hoặc JSON tool arguments hỏng trả `PROVIDER_PROTOCOL_ERROR`, cùng hành vi với collector của lib cũ. Arguments trống được hiểu là `{}`.
- Cả hai đường gọi observer và ledger. `ModelResponse` ước lượng nếu thiếu usage. Ledger ghi nhận lượt gọi và đánh dấu usage chưa biết khi upstream thiếu số đo. Đường trực tiếp trước đây không vào ledger của server.
- Chi tiết lỗi dùng vùng nhớ theo task và alias. Chi tiết đưa sang orchestrator là thông báo cố định hoặc loại lỗi đã phân loại, tránh mang nội dung lỗi thô từ upstream.

| Lỗi | Mã orchestrator |
|---|---|
| Alias, model hoặc route thiếu cấu hình | `MODEL_NOT_CONFIGURED` |
| `Unauthorized`, lease cần đăng nhập lại | `PROVIDER_AUTH_FAILED` |
| `RateLimited`, lease đang chờ | `PROVIDER_RATE_LIMITED` |
| `Transient`, pool không có lease | `PROVIDER_UNAVAILABLE` |
| `Rejected`, capability không hỗ trợ | `PROVIDER_INVALID_REQUEST` |
| `Timeout` từ upstream | `PROVIDER_TIMEOUT` |
| `Failed`, `ToolOutcomeUnknown`, stream/arguments lỗi | `PROVIDER_PROTOCOL_ERROR` |
| Hết first-byte/idle, hết deadline tổng, hủy | `PROVIDER_STALLED`, `REQUEST_LIMIT_EXCEEDED`, `CANCELLED` |

- `scripts/agent-test.sh targeted model_gateway vela-server` xanh, 11 test. Gate package chờ chạy trên nhánh tích hợp.
