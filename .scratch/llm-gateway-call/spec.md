# LLM Gateway Call

Status: open.

Thiết kế: [docs/llm-gateway-call-redesign.md](../../docs/llm-gateway-call-redesign.md). ADR: [ADR-0156](../../docs/adr/0156-gateway-call-owns-refresh-and-failover.md) (Proposed, sửa một phần ADR-0130). Thuật ngữ: `GLOSSARY.md` (Gateway Lease, Gateway Call, Gateway Attempt, Committed Attempt, Account Health).

## Mục tiêu

Chính sách lease, refresh khi 401, báo kết quả và failover trong pool chỉ nằm ở một Module: `GatewayLeases::run`. Mỗi vendor HTTP là một `WireAdapter`. Muse là provider riêng. Provider nhận gateway qua lúc build, không qua global.

## Không thuộc mục tiêu

- Đổi wire format, model preset hay quota của bất kỳ vendor nào.
- Đổi OAuth login, cookie import hay proactive refresh, ngoài việc chuyển chỗ code.
- Đổi `MAX_POOL_FAILOVER_ATTEMPTS`, khoảng cooldown hay thuật toán round-robin.
- Đổi Admin HTTP API `/api/admin/llm-gateway/*`.
- Đổi nội bộ Muse workflow (`muse/workflow`, `muse/client`, `muse/cdp`, `muse/noise`).

## Invariant phải giữ

- **G1** Một Gateway Call có tối đa `MAX_POOL_FAILOVER_ATTEMPTS` Gateway Attempt với binding `pool:<vendor>`, và 1 với `account:<key>`. Lần gọi lại sau refresh không tính là Gateway Attempt mới.
- **G2** Mỗi account được refresh tối đa một lần trong một Gateway Call, single-flight theo account, và chỉ khi token bị từ chối vẫn là token hiện tại.
- **G3** Committed Attempt không bao giờ được refresh-rồi-gọi-lại hay failover (ADR-0023).
- **G4** Failover chỉ chuyển sang một account khác account vừa thử. Không có account khác thì Gateway Call dừng.
- **G5** Khi dừng, Gateway Call trả lỗi đã phân loại của Gateway Attempt cuối; không có lease thì trả `NoLease` đã phân loại.
- **G6** Lấy lease không chạy SQL và không giải mã.
- **G7** Chi tiết lỗi của một Gateway Call chỉ tới đúng caller của nó.
- **G8** Reload records không xoá Account Health. Trạng thái đã thấy 401 chỉ hết khi credential đổi, refresh thành công, hoặc Admin thao tác.
- **G9** `probe` không di chuyển cursor round-robin.

## Quyết định đã chốt

- **Q1 — Binding `account:<key>` chưa biết vendor lúc build** (chốt 2026-11-19). Không trả lỗi build. Lý do: lúc boot, provider được build trước khi hub nạp snapshot; lỗi build provider bắt buộc chặn server khởi động (`required_provider_unavailable`); thêm hoặc import account chỉ reload snapshot, không build lại provider. Factory dựng một provider late-bound:
  - Mỗi lần gọi hoặc hỏi capability, nó đọc `vendor_of(binding)` (chỉ đọc RAM). Lần đầu biết vendor, nó dựng `GatewayHttpProvider` hoặc `MuseProvider` một lần (`OnceLock`) rồi uỷ quyền.
  - Khi chưa biết vendor: lời gọi trả `NoLease(Unavailable)` → `LlmError::Rejected` (giống `AccountNotFound` hiện nay); tag lấy từ config; `agent_task`/`durable_media` là `None`; `supports_tools` là `true`.
  - Lease có vendor khác vendor đã bind (account bị xoá rồi tạo lại cùng key với vendor khác) → `Rejected` kèm log, cho tới khi provider được reload.
  - Binding `pool:<vendor>` và account đã biết vendor lúc build thì dựng provider thật ngay, không qua late-bound.
- **Q2 — Account Health qua reload** (chốt 2026-11-19). Giữ G8: account bị 401 không tự trở lại `Active` khi reload; chỉ hết khi credential đổi, refresh thành công, hoặc Admin bật lại account, `clear_cooldown`, import lại cookie.

## Tickets

| # | Ticket | Phụ thuộc | Status |
|---|---|---|---|
| 01 | [Test đặc tả Gateway Call](issues/01-gateway-call-characterization.md) | — | ready-for-agent |
| 02 | [`GatewayLeases::run` và chuyển chat sang dùng](issues/02-gateway-call-run.md) | 01 | ready-for-agent |
| 03 | [Vision dùng Gateway Call](issues/03-vision-gateway-call.md) | 02 | ready-for-agent |
| 04 | [Các luồng Muse dùng Gateway Call](issues/04-muse-gateway-call.md) | 02 | ready-for-agent |
| 05 | [Chi tiết lỗi theo từng Gateway Call](issues/05-call-error-detail.md) | 03, 04 | ready-for-agent |
| 06 | [`WireAdapter` cho 4 vendor HTTP](issues/06-wire-adapter.md) | 05 | ready-for-agent |
| 07 | [Tách `MuseProvider` khỏi `GatewayHttpProvider`](issues/07-muse-provider-split.md) | 04, 06 | ready-for-agent |
| 08 | [Account Health tách khỏi records](issues/08-account-health.md) | 02 | ready-for-agent |
| 09 | [Tách data plane `GatewayLeases` khỏi hub](issues/09-leases-data-plane.md) | 05, 08 | ready-for-agent |
| 10 | [Inject gateway lúc build, bỏ `SharedGatewayHub`](issues/10-inject-gateway.md) | 07, 09 | ready-for-agent |
| 11 | [Chuẩn hoá endpoint lúc load config](issues/11-endpoint-normalization.md) | 06 | ready-for-agent |

Thứ tự: 01 → 02. Sau 02, ba nhánh chạy song song được: 03, 04 và 08. Ticket 03 và 04 sửa các file khác nhau (`provider/vision.rs` so với `provider/muse_ops.rs` và `provider/muse_task.rs`). Sau khi 03 và 04 xong: 05 → 06 → 11. Ticket 06 đợi 05 vì cả hai cùng sửa cách wire Gemini và Codex trả chi tiết lỗi.

## Gate chung cho mọi ticket code

- Test chạy qua `scripts/agent-test.sh`: test hẹp trước (`targeted llm_gateway vela-server`, `targeted providers::llm::gateway vela-server`), sau đó `package vela-server`, cuối cùng `full` trước khi resolve.
- `scripts/agent-test.sh check vela-server` sạch; `cargo fmt --all -- --check` (qua `scripts/agent-test.sh run -- ...`) sạch.
- `cargo clippy -p vela-server --all-targets -- -D warnings` (qua `scripts/agent-test.sh run -- ...`) sạch.
- Test liên quan cooldown dùng `Instant` do test truyền vào, không `sleep` thật.
- Test hiện có trong `providers/llm/gateway/tests.rs`, `providers/llm/gateway/muse/tests/` và `services/llm_gateway/tests/` phải PASS. Test chỉ được sửa khi nó khoá đúng một thay đổi hành vi có chủ đích ở mục 10 của tài liệu thiết kế; ghi lý do trong Comments.
- Evidence ghi trong `## Comments` của ticket. Bước không chạy được ghi NOT_RUN, không ghi PASS.
- Mỗi ticket là một commit có phạm vi riêng.
