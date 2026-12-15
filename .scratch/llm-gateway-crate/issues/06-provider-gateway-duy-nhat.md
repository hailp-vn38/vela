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

- [ ] Agent dùng `gateway:cx/<model>` stream được qua wire giả (`FakeOAuthVendorDriver`), request giống hệt khi dùng dòng provider cũ cùng model (G1).
- [ ] `gateway:mu/<model>` đi vào Muse với `account_concurrency` lấy từ `options_json`, và `agent_task()`, `durable_media()` trả về Muse (luồng ảnh và video chạy được).
- [ ] Ref trỏ tới model không có thì agent báo provider không khả dụng, không gọi upstream (G5).
- [ ] `scripts/agent-test.sh targeted task_flow vela-server` và `package vela-server` pass.

## Comments
