# 06: Provider `gateway:` duy nhất ở vela-server

Status: ready-for-agent

**What to build:** Provider ref `gateway:<model ref>` resolve được ở mọi nơi chọn LLM. Tất cả đi qua một `GatewayLlmProvider`: `mu/*` chuyển sang Muse, các vendor khác gọi `Gateway`. Agent chọn được các model gateway trong catalog.

Xem spec: [Provider ref ở vela-server](../spec.md#provider-ref-ở-vela-server), [`GatewayLlmProvider`](../spec.md#gatewayllmprovider-ở-vela-server), [`task_flow`](../spec.md#task_flow). Invariant G1, G5, G6.

**Blocked by:** 04, 05

## Chi tiết

- `providers/config_catalog.rs`: `ProviderRef::parse` nhận origin `gateway:` và kiểm phần sau bằng `ModelRef::parse`.
- `GatewayLlmProvider` implement `LlmProvider`. Muse dựng `MuseProvider` từ `options_json`. `agent_task()` và `durable_media()` chuyển tiếp sang `MuseProvider` khi vendor là Muse, vendor khác trả `None`.
- `providers/database_loader.rs` và `providers/loader.rs` resolve ref `gateway:*`. Metering dùng ref đó và `provider_id = None`.
- `task_flow/agent_settings/provider_catalog`: `ResolvedLlmProvider.gateway_model`, liệt kê các model đang bật. `is_muse_provider` chỉ dựa vào vendor; bỏ các heuristic `pool:muse`, `adapter == "muse"`, tiền tố `muse` của model và `muse_options`.
- `task_flow/model_gateway/route.rs`: `Route::Gateway` gọi `Gateway::open_chat` theo model ref.
- Trong giai đoạn này adapter `llm_gateway` cũ vẫn chạy song song, cho tới issue 08–09. G6: mỗi ref chỉ có một nguồn, nên ref `gateway:*` chỉ đọc `llm_gateway_models`, còn ref cũ vẫn đọc bảng `providers` và file config.

## Acceptance

- [x] Agent dùng `gateway:cx/<model>` stream được qua wire giả (`FakeOAuthVendorDriver`), request giống hệt khi dùng dòng provider cũ cùng model (G1).
- [x] `gateway:mu/<model>` đi vào Muse với `account_concurrency` lấy từ `options_json`, và `agent_task()`, `durable_media()` trả về Muse (luồng ảnh và video chạy được).
- [x] Ref trỏ tới model không có thì agent báo provider không khả dụng, không gọi upstream (G5).
- [ ] `scripts/agent-test.sh targeted task_flow vela-server` và `package vela-server` pass.

## Comments

- Facade: `open_chat(&ModelRef, request, mode: CallMode)` thay vì nhận `opts` như spec. `CallMode { strict_completion, force_reasoning }`. `strict_completion` là cờ mà ticket yêu cầu. `force_reasoning` cần thiết để giữ hành vi cũ của `LlmOperation::Chat { reasoning: true }` ở đường `GatewayHttpProvider`. Facade tự dựng `CallOptions` từ dòng catalog và request, đúng như ticket 05 đã ghi.
- `effective_generation` và `REASONING_EFFORTS` chuyển vào `llm-types`, vì facade không được phụ thuộc vela-server (G3). vela-server re-export nguyên tên.
- Luật merge override: facade dùng `effective_generation` (luật của `GatewayHttpProvider.stream`), không dùng luật `or` không kẹp của `route.rs`. Hai luật chỉ khác khi request vượt giá trị dòng (effective kẹp theo `max_tokens` và `context_limit_tokens` của dòng) hoặc effort không hợp lệ. Agent luôn gửi `max_output_tokens` bằng `resolved.max_tokens` (`resolution.rs:424`), nên G1 của đường agent không đổi. Lệch duy nhất: dòng có `context_limit_tokens` nhỏ hơn `max_tokens` thì route cũ gửi nguyên `max_tokens`, còn bản mới kẹp theo context. Cấu hình như vậy là sai, nên chấp nhận và ghi lại ở đây.
- Timeout profile: không đưa `first_byte`, `idle`, `max_total` vào facade. Mỗi `GatewayLlmProvider` giữ một `Gateway` riêng, read timeout tính từ giới hạn của dòng (`gateway_read_timeout`), giống `GatewayHttpProvider` cũ. Giới hạn đến agent qua `ModelRequest.limits` như trước, nên route không cần thêm gì.
- Vision: thêm `Gateway::vision_model(&ModelRef, ...)`. Hàm này kiểm dòng catalog (G5) rồi gọi `vision(binding, ...)` bên dưới, và facade `vision` giữ chữ ký theo binding. Route không gọi vision, nên không cần thêm vào route.
- Endpoint: `Gateway::with_endpoint(Option<Url>)`. Production luôn `None`, vì `llm_gateway_models` không có `base_url`, và entry gateway để `base_url` rỗng. Test G1 đặt `base_url` trỏ upstream giả qua entry. Không có seam riêng trong production. Issue 08 không được coi `base_url` của entry là dữ liệu cần chuyển.
- `ResolvedLlmProvider.gateway_binding` vẫn còn, không bỏ như spec. Các dòng `llm_gateway` và `openai` có binding vẫn chạy qua `GatewayRoute` và `GatewayHttpProvider` đến ticket 08–09 (G6). Entry gateway có `gateway_binding = None` và `gateway_model = Some(ModelRef)`.
- Route: biến thể mới tên `Route::GatewayModel`, không phải `Route::Gateway` như ticket viết, để `Route::Gateway` giữ đường binding cũ. Refusal trước khi lease (G5: model thiếu, tắt, hoặc tài khoản khác vendor) được map thành `GatewayError::NotConfigured`, không gọi upstream. `model_call_error` nhận diện bằng hình dạng lỗi `Attempt(Rejected)` không có `account_key` và `detail`, vì facade không có mã lỗi riêng cho refusal.
- `is_muse_provider`: còn `gateway_model.vendor == Muse` hoặc `gateway_binding == Pool(Muse)`. Giữ check binding vì nó không nằm trong danh sách bỏ của ticket, và các dòng `llm_gateway` `pool:muse` cũ phải giữ nguyên. Đã bỏ: so chuỗi `pool:muse`, `adapter == "muse"`, tiền tố `muse` của model, `muse_options.is_some()`. Hệ quả: dòng cũ không có binding Muse nhưng model bắt đầu bằng `muse` không còn được coi là Muse. Issue 08 chuyển `pool:muse` sang `gateway:mu/...`.
- `llm_config_tags` (`providers/llm/mod.rs`) vẫn có heuristic `pool:muse` và tiền tố `muse-` để chọn tags mặc định cho dòng DB cũ. Đây không nằm trong danh sách bỏ của `is_muse_provider`, nên để nguyên. Nên xử lý ở issue 09, khi bỏ adapter cũ.
- Loader: `materialize_gateway_entries` trong `providers/database_loader.rs` dựng runtime cho từng entry `gateway:*` và meter với `provider_id = None`. `app/startup.rs` gọi nó với entry từ `gateway_model_entries` (đọc `llm_gateway_models`). Lệch khỏi ticket: `providers/loader.rs` (đường chỉ cấu hình, không có DB) không đổi, vì model gateway không đến từ cấu hình.
- Hệ quả đã biết: `ProviderCatalog` và runtime của background và knowledge chỉ dựng lúc khởi động. Model gateway thêm hoặc sửa khi đang chạy chỉ có hiệu lực ở agent (`ServerModelGateway` dựng lại từ catalog khi reload). Cần reload cho `ProviderCatalog` ở issue 07.
- Template: migration `0153_template_gateway_bindings.sql` (tách riêng) dựng lại `template_provider_bindings` với nguồn `gateway`, theo đúng mẫu 0101. Dòng gateway có `provider_id = NULL`, `provider_type = 'llm'`, và lưu model ref đã chuẩn hóa trong `config_provider_key`. Lệch khỏi ticket: ticket không nêu việc này, nhưng nếu không có nó thì không thể bind template với `gateway:*` (bản đầu của ticket đã từ chối). Bind kiểm dòng `llm_gateway_models` tồn tại, đang bật, và có tag `chat`. Khóa hiển thị và admission là `gateway:<ref>`. Admission không cần snapshot cho dòng này (giống config). `relationships` luôn báo enabled = 1 thay vì join với trạng thái model; agent route vẫn từ chối model tắt (G5). Backup export và import giữ nguyên nguồn không phải `database`, nên không cần đổi.
- Health và diagnostic: ref gateway không có dòng `providers`, nên probe trả `Unsupported` và diagnostic trả `NotFound`.
- `ProviderRef::parse` canonical hóa model ref (G2): `gateway:openai_codex/x` có key `cx/x` và public key `gateway:cx/x`. Ref có `@account` giữ nguyên `@account`.
- Test mới: `llm-gateway` `tests/call_options.rs` (7 test). vela-server: `model_gateway/tests/gateway_models.rs` (G1 ở đường agent so với dòng `llm_gateway` cũ, cùng request upstream; G5 không gọi upstream), `provider/gateway_llm_tests.rs` (2: Muse với `account_concurrency`, và facade), `provider_catalog/gateway_models_tests.rs` (3), `config_catalog/tests.rs` (2 gateway), `database_loader_gateway_tests.rs` (2).
- Lệnh `targeted task_flow vela-server` báo PASS nhưng chỉ chạy hai integration target với 0 test. Test unit của task_flow nằm trong lib, nên `package vela-server` là lần chạy bao phủ đầy đủ.
- AGENTS.md: `providers/database_loader.rs` đã dài hơn 400 dòng từ trước (915 dòng). Thêm `materialize_gateway_entries` (~35 dòng) vào đó. Nên tách thành submodule ở follow-up.
- Cảnh báo có sẵn, không sửa: `private_interfaces` ở `llm-gateway` (`vendors/mod.rs`, `leases/mod.rs`); drift rustfmt ở `providers/llm/gateway/mod.rs` (thứ tự `mod tests`, `mod facade_tests`) và `providers/llm/openai/responses.rs`.
- Filter acceptance: script chỉ in hai dòng `test result` cuối khi PASS (`tail -n 2`), nên dòng của lib bị ẩn. `RESULT` vẫn phản ánh exit code của mọi target được chọn. Vì vậy `targeted task_flow vela-server` chạy cả test lib có `task_flow` lẫn hai integration target `background_http` và `provider_registry`. Trên cây cuối, lần chạy đầu FAIL do `muse_task::tests::muse_task_absolute_deadline_stops_a_pending_provider_without_resending` (`left 0, right 1`). Chạy lại filter đó riêng thì PASS, và chạy lại `task_flow` thì PASS. Test này dùng deadline một giây theo đồng hồ thật và sleep 10–20 ms, nên bị race theo thời gian. Code này không do ticket 06 đổi; flake có trước.
- Filter đã kiểm chứng để đọc kết quả rõ ràng: `targeted model_gateway vela-server` (14 pass, gồm G1, G5 và test route), `targeted gateway_models vela-server` (5 pass), `targeted gateway_llm vela-server` (2 pass), `targeted gateway_binding_tests vela-server` (2 pass).
- Package: `package vela-server` PASS trên cây cuối (commit e3d0f24a, 621s). Lần chạy trước trong $TMPDIR đã cũ, không dùng làm bằng chứng.
