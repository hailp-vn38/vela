# 01 — Test đặc tả Gateway Call

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Mục 3 của tài liệu thiết kế; invariant G1–G5 của spec. Ticket này viết test trước cho Interface ở ticket 02, qua `GatewayLeases::run` (trong ticket 02 vẫn là method trên `LlmGatewayHub`), với closure giả thay cho HTTP.

## Việc cần làm

Tạo `src/services/llm_gateway/tests/gateway_call.rs`, dựng hub không DB, nạp account qua helper test có sẵn (xem `services/llm_gateway/tests.rs`) và `FakeOAuthVendorDriver`. Interface đích:

```rust
pub async fn run<T, F, Fut>(&self, binding: &GatewayBinding, attempt: F)
    -> Result<GatewayCallOk<T>, GatewayCallError>
where F: FnMut(GatewayLease) -> Fut,
      Fut: Future<Output = Result<T, AttemptFailure>>;
```

| Test | Kịch bản | Kết quả |
|---|---|---|
| C1 | `account:a`, attempt thành công | `Ok`, `account_key = a`, health của a không có cooldown |
| C2 | `account:a`, lần 1 `Unauthorized` chưa commit, driver refresh được | đúng 1 lần refresh; lần 2 nhận token mới; `Ok` |
| C3 | như C2 nhưng lần 2 cũng `Unauthorized` | `Err(Attempt(Unauthorized))`; a cần xác thực lại; không refresh lần thứ hai |
| C4 | `account:a`, `Unauthorized` với `committed = true` | không refresh; `Err(Attempt(Unauthorized))` |
| C5 | `pool:v` có a, b; a trả `RateLimited{30}` | b được thử; `Ok` với `account_key = b`; a cooldown 30 s |
| C6 | `pool:v` chỉ có a sẵn sàng; a trả `Transient` | dừng sau 1 lượt; `Err(Attempt(Transient))`, không phải `Rejected` |
| C7 | `pool:v` có 5 account đều `Transient` | đúng 4 Gateway Attempt; lỗi `Transient` |
| C8 | `pool:v`, a trả `Transient` với `committed = true` | không failover |
| C9 | `pool:v`, a trả `Fatal` | không failover; `Err(Attempt(Fatal))` |
| C10 | không account nào; có account đang cooldown | `Err(NoLease(CoolingDown))`, attempt không được gọi |
| C11 | hai Gateway Call song song cùng nhận `Unauthorized` trên a | driver refresh đúng 1 lần (single-flight) |
| C12 | `AttemptFailure.detail = "x"` ở lượt cuối | `GatewayCallError.detail == Some("x")`, `account_key` là account cuối |

## Lưu ý

- Test được phép chưa biên dịch cho tới khi ticket 02 thêm API; nếu commit riêng, đánh dấu `#[ignore = "ticket 02"]` thay vì xoá assertion.
- Cooldown kiểm tra qua `probe`/`health` với `Instant` do test truyền vào nếu API cho phép; nếu chưa có, ghi rõ trong Comments để ticket 08 bổ sung.

## Acceptance

- [x] Mọi test trong bảng có mặt, đặt tên theo mã kịch bản.
- [x] Sau ticket 02: `targeted llm_gateway vela-server` PASS.

## Comments
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
