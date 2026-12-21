# Provider `gateway:<ref>`: đúng, rõ lỗi, có giới hạn

Status: ready-for-agent

Thiết kế chi tiết (luồng hiện tại, bảng lỗi, từng bước, số dòng code): `docs/gateway-provider-implementation.md`. Spec này dùng số bước của tài liệu đó ("bước 9", …) để tham chiếu.
Liên quan: ADR 0169, ADR 0156, ADR 0160, ADR 0132, ADR 0170, ADR-0023, ADR-0031.

## Problem Statement

Gateway Model (`gateway:<ref>`) là cách duy nhất server gọi LLM qua Gateway Account. Ba nhóm caller (Voice Session, Inference API, agent route/News) dùng nó, nhưng hiện có các lỗi người dùng thấy được:

- Upstream đóng stream giữa chừng thì Voice đọc ra một câu cụt và lưu nó như một Delivered Assistant Response; client `/v1` nhận `finish_reason: stop` cho câu trả lời cụt.
- Voice báo cùng một lỗi chung cho rate limit, account cần đăng nhập lại hay model bị tắt. Upstream treo thì người dùng đứng chờ đủ 60 s; `first_byte`/`idle` của row không có tác dụng.
- Inference API không có giới hạn số stream đồng thời, không có timeout tổng; nhiều request `/v1` có thể làm pool bị cooldown và Voice đến sau thất bại. Account cần đăng nhập lại trả `502` như thể lỗi upstream; pool cooldown trả `429` không có `Retry-After`.
- Trên Admin Web, mọi Gateway Model hiện "● Chưa rõ / configuration unavailable" cho tới khi có traffic. Model đang chọn mà bị tắt hoặc thiếu tag chỉ hiện "(Không khả dụng)", không nói lý do. Model gõ tay ngoài preset được lưu với tag `chat` mặc định mà không có cảnh báo.
- Interface public của `llm-gateway` rộng hơn cần thiết, còn các hàm ghim account không ai dùng, và `CallMode` là ba cờ bool cho ba caller với hai luật gộp tham số khác nhau cho cùng một row.

## Solution

- Gateway luôn chạy strict: một stream chỉ thành công khi upstream báo xong. Mọi caller coi stream kết thúc im lặng là lỗi.
- Voice phân loại lỗi theo `LlmError`, có trần timeout riêng (`first_byte` ≤ 30 s, `idle` ≤ 30 s, tổng ≤ 60 s; row chỉ làm chặt hơn).
- Inference API xin permit `Background` của `LlmRuntime` (không bao giờ chiếm chỗ dành cho Voice), có watchdog theo limits của row, trả `503` khi account cần đăng nhập lại và `429 + Retry-After` khi pool cooldown.
- Admin Web probe health của Gateway Model từ trạng thái lease, nói lý do khi option không dùng được, và bắt xác nhận tags cho model ngoài preset.
- Thu hẹp interface của `Gateway`, xoá nhóm hàm ghim account, và dùng một luật gộp tham số (`effective_generation`) cho mọi caller. Agent route giữ đường riêng (không qua `LlmRuntime`). Catalog snapshot chỉ thêm khi số đo cho thấy cần.

## User Stories

1. As a người dùng Voice, I want turn kết thúc bằng lỗi khi upstream cắt stream giữa chừng, so that trợ lý không lưu một câu cụt vào lịch sử hội thoại.
2. As a người dùng Voice, I want trợ lý báo lỗi sau tối đa 30 s khi upstream không trả token nào, so that tôi không phải đứng chờ đủ 60 s.
3. As a người dùng Voice, I want không có Gateway Model nào làm tôi chờ quá 60 s cho một round, so that cấu hình row của agent không ảnh hưởng tới hội thoại trực tiếp.
4. As a người dùng Voice, I want trợ lý nói khác nhau giữa "dịch vụ đang quá tải" và "model không còn khả dụng", so that tôi biết nên thử lại hay báo admin.
5. As a operator, I want log `llm_stream_failed` ghi đúng lý do (`rate_limited`, `unauthorized`, `rejected`, `transient`, `truncated`, `timed_out`), so that tôi chẩn đoán được turn thất bại mà không cần tái hiện.
6. As a operator, I want stream chỉ phát `Activity` vẫn bị coi là chưa có phản hồi với Voice, so that deadline phản hồi của Voice giữ đúng ADR 0132.
7. As a client của `/v1`, I want nhận frame lỗi trong stream khi upstream cắt giữa chừng, so that tôi không xử lý câu cụt như câu trả lời hoàn chỉnh.
8. As a client của `/v1`, I want nhận `502 upstream_error` khi stream rỗng trước byte đầu tiên, so that lỗi trước byte đầu tiên luôn là HTTP status (invariant 5).
9. As a client của `/v1`, I want `429` kèm `Retry-After` khi pool đang cooldown, so that tôi biết chờ bao lâu rồi thử lại.
10. As a client của `/v1`, I want `503 model_unavailable` khi account của gateway cần đăng nhập lại, so that tôi không nhầm lỗi cấu hình của server với lỗi upstream tạm thời.
11. As a client của `/v1`, I want nhận `429 rate_limited` khi server hết chỗ cho stream mới, so that tôi có thể backoff.
12. As a client của `/v1`, I want nhận `503` (không phải 429) khi server cấu hình `llm_concurrency = 1`, so that tôi không retry vô ích.
13. As a client của `/v1`, I want stream bị dừng với lỗi `Timeout` khi vượt limits của row, so that một request treo không giữ chỗ mãi.
14. As a người dùng Voice, I want luôn còn ít nhất một chỗ LLM cho Voice dù `/v1` đang bận, so that hội thoại không bị từ chối vì traffic API.
15. As a operator, I want một cảnh báo lúc khởi động khi Inference API bật mà `llm_concurrency < 3`, so that tôi biết `/v1` chạy được bao nhiêu stream.
16. As a operator, I want tài liệu Inference API ghi rõ giới hạn đồng thời và cách tăng, so that tôi cấu hình đúng trước khi mở `/v1` cho client.
17. As a Admin, I want một Gateway Model có account `Active` hiện "● Hoạt động" ngay mà không cần call trước, so that tôi chọn model với thông tin đúng.
18. As a Admin, I want Gateway Model có account cần đăng nhập lại hiện `down` với lý do `unauthorized`, so that tôi biết phải đăng nhập lại account.
19. As a Admin, I want pool đang cooldown hiện `degraded` nhưng vẫn chọn được, so that tôi không bỏ một model chỉ vì bị rate limit tạm thời.
20. As a Admin, I want model bị tắt hiện `provider_disabled` thay vì "configuration unavailable", so that thông báo đúng với nguyên nhân.
21. As a Admin, I want dropdown hiện "tên model (model) · đã tắt" khi model đang chọn bị tắt, so that tôi hiểu vì sao agent không chạy.
22. As a Admin, I want dropdown hiện "thiếu tag `vision`" khi model đang chọn thiếu tag agent cần, so that tôi sửa tag thay vì đoán.
23. As a Admin, I want một link sang trang sửa Gateway Model khi option đang chọn bị tắt hoặc thiếu tag, so that tôi sửa trong một bước.
24. As a Admin, I want model tắt vẫn không được gọi dù hiện trong dropdown, so that hiển thị không làm đổi routing.
25. As a Admin, I want cảnh báo và nút Lưu bị khoá khi tạo model ngoài preset mà chưa xác nhận tags, so that model không bị lọc mất khỏi dropdown sau này.
26. As a Admin, I want model trong preset lưu được ngay như hiện nay, so that luồng thường không thêm bước.
27. As a Admin, I want chế độ sửa model không đổi gì, so that sửa row cũ không bị chặn.
28. As a maintainer, I want interface public của `llm-gateway` chỉ còn `Gateway::new`, `with_endpoint`, `open_chat`, `vision_model` cho data plane, so that caller không phụ thuộc vào chi tiết wire.
29. As a maintainer, I want chi tiết lỗi của wire lấy qua `GatewayCallStream::failure_detail()`, so that không caller nào phải đụng tới sink nội bộ.
30. As a maintainer, I want mọi caller dùng chung `effective_generation`, so that mỗi row chỉ có một luật gộp tham số và không caller nào vượt được trần của row.
31. As a maintainer, I want xoá nhóm hàm ghim account không có caller, so that interface của `GatewayLeases` và ADR 0156 chỉ mô tả thứ đang dùng.
32. As a Admin, I want được biết trước row nào sẽ bắt đầu cắt `max_output_tokens` của agent, so that tôi nâng trần của row trước khi luật gộp đổi.
33. As a maintainer, I want đo thời gian đọc catalog trên hot path của Voice trước khi thêm cache, so that không thêm trạng thái khi không cần.
34. As a maintainer, I want mọi LLM provider khác qua `LlmRuntime` vẫn hoạt động sau khi `None` thành lỗi, so that thay đổi strict không làm hỏng provider ngoài gateway.

## Implementation Decisions

Các quyết định Q5, Q6, Q7 trong tài liệu thiết kế đã chốt và được áp dụng nguyên vẹn.

**Strict completion (bước 9, Q7).**
- `GatewayLlmProvider::stream` chạy strict và bọc stream bằng một adapter: kết thúc mà chưa có `Finished` thì phát `Err(LlmError::Failed)` trước khi kết thúc, ghi log chi tiết lỗi từ sink của wire.
- Voice `run_operation`, `LlmDiagnosticOperation` và Inference API `respond` coi `None` trước `Finished` là lỗi. `respond`: lỗi giữa stream đi qua `encoder.fail(upstream_error)`; `None` ở event đầu tiên trả HTTP `502`.
- Codex `response.incomplete` luôn là lỗi.
- Trước khi đổi caller, xác nhận các LLM provider khác (`openai`, `opencode_free`, bridge crate `llm`) luôn phát `Finished`; provider nào không thì sửa trong cùng ticket.

**Lý do lỗi của Voice (bước 11).**
- `LlmFailureReason` thêm `RateLimited`, `Unauthorized`, `Rejected`, `Transient`, `Truncated`; vẫn `Copy`, không mang text upstream. Map từ `LlmError` khi mở stream và khi đang stream.
- `terminalize_llm_failure` chọn thông điệp theo reason nếu delivery đã có chỗ; nếu chưa, chỉ đổi log/telemetry.

**Timeout (bước 10, Q5).**
- `LlmRuntime` giữ `RequestLimits` thay cho một `Duration`. Provider không phải gateway giữ hành vi cũ (`first_byte = idle = max_total = timeout_ms`).
- `materialize_gateway_model` tính limits của Voice = min(row, trần `Interactive`) cho `first_byte`/`idle`, và min(row, `timeout_ms`) cho `max_total`.
- `run_operation` áp ba giới hạn; chỉ `TextDelta`/`ToolCall` tính là hoạt động. Hết giới hạn là `Failed { TimedOut }`.
- Inference API dùng nguyên limits của row; watchdog nằm trong `InferenceStream`, `Activity` tính là hoạt động, hết giới hạn kết thúc stream bằng lỗi `Timeout`.

**Lỗi của Inference API (bước 4).**
- `map_llm_error`: `LlmError::Unauthorized` → `503 model_unavailable`.
- `NoLease::CoolingDown` mang `retry_after_secs: Option<u64>` (cooldown nhỏ nhất trong binding); `llm_error` chuyển sang `RateLimited { retry_after_secs }`.
- Q1 (`NoLease::Unavailable` → 503) không làm: giữ 502.

**Admission của Inference API (bước 12, Q6).**
- `LlmRuntime::admit_background()` theo mẫu `admit_diagnostic`. `InferenceApi::start` xin permit trước khi stream; `InferenceStream` giữ permit cùng `ResourceLease`, trả cả hai khi kết thúc hoặc bị drop.
- Hết permit → `429 rate_limited`. Không bao giờ có background capacity (`llm_concurrency = 1`) → `503 model_unavailable`.
- `CapacityWarning` lúc khởi động khi `inference_api_enabled` và `llm_concurrency < 3`.
- **Giả định:** giữ mặc định `llm_concurrency = 2`; ghi rõ giới hạn trong `docs/api/inference-api.md` thay vì tăng mặc định (tăng mặc định đụng `CapacityPlan` của mọi LLM provider).

**Health của Gateway Model (bước 1).**
- `ProductionProber` nhận `Arc<GatewayLeases>`; nhánh `ProviderOrigin::Gateway` đặt đầu `probe_provider`, đọc row bằng `GatewayModels::get` (không dùng `served`).
- Không có row → `Unsupported("provider_configuration_unavailable")`; row tắt → `Unsupported("provider_disabled")`; row bật → `GatewayLeases::probe`, map `Ok`/`CoolingDown`/`NeedsReauth`/`Unavailable` → `Success("lease_available")`/`RateLimited`/`Unauthorized`/`Unreachable`. Hàm map production thay cho `gateway_failure_kind` chỉ có khi test.
- Signal từ traffic vẫn ghi đè kết quả probe.

**Dropdown provider (bước 2).**
- JSON settings của background agent thêm row gateway đang tắt với `"disabled": true`. Catalog resolve, `valid_ref` và routing của `ServerModelGateway` giữ nguyên.
- `BackgroundProviderOption` thêm `disabled?`; lọc theo tag giữ lại option đang chọn kèm `missing_tags`. `ProviderSelect` thêm hậu tố nhãn (i18n en + vi). Trang chi tiết background agent hiện link sang trang sửa Gateway Model. Các màn khác dùng `ProviderSelect` chỉ được nhãn mới.

**Model ngoài preset (bước 3).**
- Khi tạo và model ID không khớp preset: cảnh báo dưới Capability Tags, nút Lưu khoá tới khi người dùng chạm tag hoặc tick xác nhận. Không đoán tag từ tên; chế độ sửa không đổi.

**Thu hẹp interface (bước 5, Q4).**
- `open_chat_on_binding`, `vision(binding, …)`, `CallOptions`, `ensure_bound_vendor`, `http_client`, module `wire` thành `pub(crate)`. Sink chi tiết lỗi thành field riêng của `GatewayCallStream`, có `failure_detail()` và constructor cho stream không qua gateway (Direct route). Xoá `LlmGatewayHub::run`.
- Q4: xoá cả nhóm ghim account — `GatewayLeases::pin`, `run_pinned`, `acquire_account_for_polling` (bản ở `leases` và ở `hub`), field `GatewayCallStream.account_key`, cùng test `run_pinned`. Người dùng duy nhất dự kiến (Job Session của Muse) đã bị gỡ bởi ADR 0170. Sửa ADR 0156 mục 5 (bỏ `pin`, `run_pinned` khỏi danh sách interface) trong cùng commit.

**Luật gộp tham số (bước 6, Q2).**
- Mọi caller dùng `effective_generation`; bỏ `verbatim_overrides` và `verbatim_generation`. Không dùng `enum CallIntent`.
- Sau bước 9, `strict_completion` bỏ khỏi `CallMode` và luôn bật trong gateway (trừ `vision`, không stream). `CallMode` chỉ còn `force_reasoning`.
- Hành vi duy nhất đổi: `max_output_tokens` của agent route bị giới hạn theo `max_tokens`/`context_limit_tokens` của row, như Voice và `/v1` đã bị.
- Trước khi đổi: liệt kê các row agent route đang dùng có `max_tokens` hoặc `context_limit_tokens` đặt thấp có chủ ý; nếu có, nâng trần của row trước.

**Agent route giữ đường riêng (bước 7, Q3: không làm).**
- Agent route không đi qua `LlmRuntime`: không mở rộng trait `LlmProvider`, không đổi `Observers`, giữ `detail_sink` (qua `failure_detail()`). Lý do: tranh quota với `/v1` khi `llm_concurrency = 2`, `Observers` ngắn và vẫn cần cho Direct route, và đi qua runtime làm mất signal (watchdog phía agent, `CallFailure::protocol`) lẫn chi tiết lỗi lưu theo task.
- Nếu sau này cần admission cho agent route: xin permit `Background` trực tiếp trong `GatewayModelRoute`.

**Catalog (bước 8).**
- Chỉ làm khi số đo cho thấy đọc catalog đáng kể; snapshot đặt ở `LlmGatewayHub`/`GatewayLeases`, không ở `GatewayModels`.

## Testing Decisions

- Test hành vi quan sát được ở seam cao nhất có sẵn, không test chi tiết nội bộ:
  - **Wire SSE fixtures** trong `llm-gateway` (stream bị cắt theo từng vendor) — kiểm tra stream strict không phát `Finished`.
  - **`LlmProvider` giả + `run_operation`** trong `workers/llm/tests.rs` — Voice: `None` → `Truncated`, từng `LlmError` → đúng reason, timeout `first_byte`/`idle`/`max_total`, `Activity` không gia hạn. Dùng thời gian tokio giả lập để không chờ thật.
  - **Router `/v1` end-to-end** trong `app/inference_api/tests` — status code, `Retry-After`, frame lỗi rồi `[DONE]`, 429/503 theo quota, watchdog.
  - **`ProductionProber`** trong `production_tests.rs` — hàm map `NoLease` là unit test thuần; nhánh đọc row dùng DB test theo mẫu `services/provider/diagnostic/gateway_tests.rs`.
  - **Settings JSON** của background agent — có row tắt mang `disabled: true`.
  - **Vitest** cho `backgroundAgentUtils`, `ProviderSelect` (đã có `ProviderSelect.test.ts`) và `LlmGatewayModelEditorPage`.
  - Bước 5 không đổi hành vi (trừ phần xoá theo Q4): `scripts/agent-test.sh package llm-gateway` và `check` phải pass trước và sau; chỉ test `run_pinned` bị xoá.
  - Bước 6: `tests/call_options.rs` phủ luật gộp chung, gồm `max_output_tokens` của agent route bị giới hạn theo row.
- Mọi test chạy qua `scripts/agent-test.sh`; targeted trước, rồi `check`. Không chạy `cargo test` trực tiếp.

## Out of Scope

- Loại call mới qua gateway (TTS/ASR trên OAuth account).
- Failover giữa model hoặc giữa pool.
- Quota/rate limit theo Inference API Key.
- `/v1` trả `finish_reason: length`; wire codex gửi `max_output_tokens`.
- Q1: tách `NoLease::Unavailable` thành 503.
- Tăng giá trị mặc định của `llm_concurrency`.
- Agent route đi qua `LlmRuntime` / runtime manager (bước 7, Q3).
- Ghim account cho Job Session (Q4; dựng lại sau rẻ: `pin` chỉ là `select` ở `LeaseMode::Polling`).

## Further Notes

- Tickets gộp theo vùng code và crate để mỗi ticket chỉ cần một vòng build/test của `vela-server` (xem `issues/`). Ticket 01 và 02 nối tiếp vì cùng đụng `inference_api`; ticket 03 làm song song được; ticket 04 sau 01. Ticket 05 (bước 7) là `wontfix` theo Q3.
- Số dòng trong tài liệu thiết kế có thể lệch; tìm theo tên hàm.
- Khi xong ticket 01 và 02, cập nhật mục 2.1 và mục 3 của tài liệu thiết kế cho khớp.
