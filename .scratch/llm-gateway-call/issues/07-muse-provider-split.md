# 07 — Tách `MuseProvider` khỏi `GatewayHttpProvider`

Status: resolved
Type: task
Blocked by: 04, 06

## Bối cảnh

Mục 5 và mục 10.5 của tài liệu thiết kế. Các check `Pool(Muse) || model.starts_with("muse-")` lặp ở `default_tags_for_config`, `agent_task`, `durable_media`, `supports_tools` và `execute_operation`. `supports_tools` trả `true` cho binding `account:<key>` trỏ tới account Muse.

## Quyết định Q1 (spec, chốt 2026-11-19)

Binding `account:<key>` chưa biết vendor lúc build dùng provider late-bound, không trả lỗi build. Lúc boot, provider được build trước khi hub nạp snapshot, và lỗi build provider bắt buộc chặn server khởi động.

## Việc cần làm

1. Thêm `vendor_of(binding)` (tạm trên `LlmGatewayHub`, ticket 09 chuyển sang `GatewayLeases`).
2. `LlmGatewayFactory::build` và `from_openai_config` chọn `MuseProvider` hoặc `GatewayHttpProvider` theo vendor. Vendor chưa biết → `LateBoundGatewayProvider`:
   - mỗi lời gọi và mỗi câu hỏi capability đọc `vendor_of(binding)`; lần đầu biết vendor thì dựng provider thật một lần (`OnceLock`) và uỷ quyền;
   - khi chưa biết: lời gọi trả `LlmError::Rejected`, tag lấy từ config, `agent_task`/`durable_media` là `None`, `supports_tools` là `true`;
   - lease có vendor khác vendor đã bind → `Rejected` kèm log có `account_key`.
3. `MuseProvider` sở hữu `muse_ops.rs`, `muse_task.rs`, nhánh Muse của vision, `AgentTaskProvider` và `DurableMediaProvider`; tag Chat/Vision/Image/Video; `supports_tools = false`; quy tắc "text rỗng thì `Rejected`".
4. `GatewayHttpProvider` không có nhánh Muse nào.
5. Xoá mọi `starts_with("muse-")` trong `providers/llm/gateway/provider/`.

## Acceptance

- [x] Test mới: binding `account:<key>` trỏ tới account Muse có `supports_tools() == false` và `agent_task().is_some()`.
- [x] Test mới Q1-a: build provider `account:a` khi records rỗng không lỗi; gọi trả `Rejected`.
- [x] Test mới Q1-b: sau đó nạp account a (vendor Muse) qua reload; lời gọi kế tiếp chạy qua `MuseProvider`, `supports_tools() == false`.
- [x] Test mới Q1-c: provider đã bind vendor HTTP, account a bị xoá rồi tạo lại với vendor khác → `Rejected`.
- [x] Toàn bộ test gateway và Muse PASS.

## Comments

- 2026-11-19: Q1 chốt theo phương án late-bound (xem spec). Phương án trả `ProviderLoadError` bị loại vì provider build trước khi snapshot được nạp lúc boot, và lỗi build provider bắt buộc chặn server khởi động.
- 2026-11-19: Tách `GatewayHttpProvider`, `MuseProvider` và `LateBoundGatewayProvider`; factory thường, OpenAI factory, provider catalog và orchestrator executor dùng cùng selector. `GatewayHttpProvider` không còn nhánh Muse; không còn `starts_with("muse-")` trong `providers/llm/gateway/provider/`. Late-bound binding kiểm tra vendor lại trước khi uỷ quyền và log `account_key` khi vendor đổi. Test harness truyền Hub tường minh, không đọc `SharedGatewayHub::global()`.
- Test evidence qua `scripts/agent-test.sh`: `targeted 'providers::llm::gateway::tests' vela-server` PASS 16/16; `targeted 'providers::llm::gateway::muse::tests' vela-server` PASS 94, 1 ignored; `targeted 'services::task_flow::agent_settings::gateway_executor' vela-server` PASS 3/3; `targeted 'gateway_factory_selects_muse_for_known_account_binding' vela-server` PASS 1/1. Q1-a, Q1-b (reload rồi gọi fake Muse transport), Q1-c (account binding đổi vendor) nằm trong gateway tests.
- `check vela-server` PASS; fmt check PASS sau khi formatter sửa diff; clippy qua `scripts/agent-test.sh run -- cargo clippy -p vela-server --all-targets -- -D warnings` PASS cuối.
- Các lượt đầu giữ nguyên trong evidence: Gateway selector đầu FAILED compile (4 lỗi chuyển module/fixture/visibility, không test nào chạy), sau sửa PASS; fmt check đầu FAILED vì định dạng, formatter chạy rồi check PASS; clippy đầu FAILED vì `unnecessary_map_or` và `large_enum_variant`, rerun PASS sau khi sửa; clippy cuối phát hiện một import thừa, rerun PASS sau khi dọn.
- Khi ticket riêng kết thúc, `package vela-server` và `full` còn NOT_RUN; cả hai đã PASS trong final integration gate bên dưới.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
