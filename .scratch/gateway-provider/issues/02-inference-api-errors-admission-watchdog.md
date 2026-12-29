# 02: Inference API — mã lỗi, permit `Background`, watchdog

Status: resolved
Blocked by: 01
Spec: ../spec.md (user stories 9–16)
Thiết kế: docs/adr/0185-llm-gateway-limits-and-usage.md, bước 4, 12, 10 (phần Inference API)

Gộp ba bước vì cùng đụng `services/inference_api` (`invoke.rs`, `stream.rs`) và cùng bộ test router `/v1`. Chặn bởi 01 vì 01 sửa `respond.rs` và `RequestLimits` của `LlmRuntime`.

## Mục tiêu

`/v1` không vượt quota LLM của server, không bao giờ chiếm chỗ dành cho Voice, có timeout theo row, và trả mã lỗi đúng nghĩa.

## Phạm vi

**Bước 4: mã lỗi.**
- `map_llm_error`: `LlmError::Unauthorized` → `InferenceError::Unavailable` (503).
- `crates/llm-gateway`: `NoLease::CoolingDown` → `CoolingDown { retry_after_secs: Option<u64> }` (cooldown nhỏ nhất trong binding, từ `AccountHealth::cooldown_remaining_secs`). `llm_error.rs` chuyển sang `RateLimited { retry_after_secs }`. Sửa mọi chỗ match `NoLease::CoolingDown` (grep; gồm `llm_error.rs`, `leases/mod.rs`, `hub/lease.rs`, `src/tests/gateway_call.rs`, `vela-server/.../task_flow/model_gateway/tests.rs`). Không nhầm với `GatewayError::AccountCoolingDown`.
- Q1 không làm: `NoLease::Unavailable` giữ 502.

**Bước 12: permit.**
- `LlmRuntime::admit_background()` theo mẫu `admit_diagnostic`, gọi `try_admit(ProviderWorkloadClass::Background)`.
- `InferenceApi::start` xin permit trước `stream`; `InferenceStream` giữ permit cùng `ResourceLease`, trả cả hai khi kết thúc hoặc bị drop.
- Hết permit → `429 rate_limited`. Không có background capacity (`llm_concurrency = 1`) → `503 model_unavailable`.
- Cần biết: `try_admit(Background)` tính `used = voice + diagnostic` trên quota theo model và quota chung của loại LLM. Với `llm_concurrency = 2`, một Voice LLM call đang chạy ở bất kỳ đâu làm `/v1` nhận 429; một stream `/v1` đang mở làm Voice còn 1 chỗ thay vì 2. Đây là hành vi mong muốn (Voice luôn còn chỗ), nhưng phải ghi trong tài liệu.
- `CapacityWarning` lúc khởi động khi `api.inference_api_enabled` và `llm_concurrency < 3` (=1: `/v1` không chạy được; =2: chỉ 1 stream trên cả server).
- Giữ mặc định `llm_concurrency = 2` (giả định của spec).

**Bước 10, phần Inference API: watchdog.**
- `InferenceStream` áp nguyên `config.resolved_limits()` của row; `Activity` tính là hoạt động. Hết giới hạn → stream kết thúc bằng lỗi `Timeout` theo đường lỗi giữa stream.
- Watchdog nằm trên `meter_llm`, nên timeout này không thành health signal của provider; usage vẫn ghi `Failed`. Chấp nhận, không sửa `meter_llm`.

**Tài liệu.**
- `docs/api/inference-api.md`: bảng mã lỗi mới, `Retry-After`, giới hạn đồng thời theo `llm_concurrency`, việc `/v1` nhận 429 khi có Voice LLM call đang chạy (với mặc định 2), và cách tăng.
- `docs/adr/0185-llm-gateway-limits-and-usage.md`: cập nhật mục 2.1 và mục 3.

## Test

- Pool cooldown → `429` có `Retry-After`; `NeedsReauth`/401 sau refresh → `503 model_unavailable`.
- Quota `total = 2`: một stream `/v1` đang mở thì request thứ hai nhận 429, Voice vẫn vào ngay.
- Có Voice đang chờ thì `/v1` bị từ chối.
- Quota `total = 2`, một Voice LLM call đang chạy (không chờ) thì `/v1` nhận 429.
- `llm_concurrency = 1` → `/v1` nhận 503 và có warning lúc khởi động.
- Hai Gateway Model, `llm_concurrency = 2`: stream trên model A đang mở thì request trên model B nhận 429 (quota chung).
- Permit được trả khi client ngắt kết nối giữa stream.
- Watchdog: provider giả treo sau `first_byte` của row → frame lỗi `Timeout`; chỉ phát `Activity` đều thì không bị cắt trước `max_total`.

```bash
scripts/agent-test.sh targeted cooling_down llm-gateway
scripts/agent-test.sh package llm-gateway
scripts/agent-test.sh targeted inference_api vela-server
scripts/agent-test.sh targeted workers::admission vela-server
scripts/agent-test.sh targeted capacity vela-server
scripts/agent-test.sh check
```

## Tiêu chí xong

- [ ] Số LLM call `Background` đồng thời, gồm stream `/v1`, không vượt `llm_concurrency - 1` trên cả server; Voice luôn còn ít nhất một chỗ.
- [ ] Pool cooldown trả `429` + `Retry-After`; account cần đăng nhập lại trả `503 model_unavailable`.
- [ ] Stream `/v1` vượt limits của row kết thúc bằng lỗi `Timeout`.
- [ ] `docs/api/inference-api.md` ghi rõ mã lỗi và giới hạn đồng thời.

## Comments
