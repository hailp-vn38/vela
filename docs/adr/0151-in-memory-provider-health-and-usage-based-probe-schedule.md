# ADR 0151 — Provider Health trong RAM và lịch Probe theo mức sử dụng

Status: Accepted, 2026-11-17.
Related: [ADR 0023](0023-zero-provider-retries.md) (không retry operation), [ADR 0071](0071-versioned-provider-runtime-manager.md) (quản lý runtime local), [ADR 0097](0097-persisted-plugin-health-manual-recovery.md) (không quy lỗi upstream tạm thời cho component khác), [ADR 0146](0146-system-live-snapshot-stream.md) (snapshot qua `watch` và SSE), [ADR 0147](0147-single-provider-adapter-registration.md) (đăng ký adapter compile-time).
Spec: [provider-health-llm-usage](../../.scratch/provider-health-llm-usage/spec.md).

## Bối cảnh

Provider Diagnostic cho biết kết quả của một lần kiểm tra thủ công, còn `RuntimeState` chỉ mô tả runtime local. Admin không có một quan sát gần nhất thống nhất cho lỗi upstream như credential không hợp lệ, rate limit hay endpoint không tới được. Việc probe mọi provider theo cùng lịch cũng có thể tạo request vô ích cho cấu hình không được sử dụng.

Provider Health là quan sát vận hành tạm thời. Nó không phải trạng thái bền, không xác nhận rằng request tiếp theo chắc chắn thành công, và không cấp quyền admission cho Voice Session hay Job.

## Quyết định

- Provider Health giữ `HealthEntry` trong RAM theo `Provider Reference`. Trạng thái ban đầu sau khi khởi động là `Unknown`; snapshot mới nhất được phát bằng `tokio::sync::watch`. Server gộp phần health vào System Live Snapshot hiện có và giữ nguyên `v: 1`.
- `Unauthorized` chuyển ngay sang `Down`; `RateLimited` chuyển sang `Degraded`; `Unreachable`, `Timeout` và `UpstreamError` chuyển sang `Degraded` ở lần đầu và `Down` từ lần thất bại liên tiếp thứ hai. Thành công chuyển sang `Up` và đặt lại bộ đếm. Lỗi request như `Rejected`, `UnsupportedCapability`, `ToolOutcomeUnknown` và huỷ operation không làm đổi health.
- Provider Health chỉ quan sát. Server không từ chối admission, không định tuyến dự phòng và không tự retry Voice Session hoặc Job vì trạng thái `Down`.
- Mỗi Provider Adapter Registration khai báo `Health Probe`: remote request rẻ, `LocalRuntime`, probe pool nội bộ hoặc `None`. Probe remote không tạo token; probe local chỉ đọc trạng thái runtime, không nạp model. Adapter không có probe trả `Unknown(ProbeUnsupported)` cho tới khi có traffic hoặc một tín hiệu khác.
- Provider enabled được xem là đang dùng nếu được bind bởi Template, Agent, Subagent hoặc cấu hình Background, hoặc có traffic trong `usage_window`. Provider đang dùng được probe theo `used_interval`; provider `Down` dùng backoff 1/2/4/5 phút. Provider không dùng chỉ được probe khi có System Live subscriber và entry đã cũ hơn `stale_after`. Provider disabled không probe.
- Traffic thật trong chu kỳ hiện tại thay lần probe nền. Probe có jitter ±20%, tối đa bốn tác vụ đồng thời, timeout 5 giây và không retry theo ADR 0023. Nút Ping gọi `check_now` có timeout 10 giây và single-flight theo provider.
- Lịch probe dùng config `[provider_health]` với mặc định `enabled = true`, `used_interval = 5m`, `stale_after = 15m` và `usage_window = 24h`.

## Lựa chọn bị loại

- Probe bằng chat completion một token: bị loại vì tiêu token, có thể chạm rate limit và làm nhiễu usage.
- Lưu health vào SQLite: bị loại vì đây là quan sát theo process; sau restart trạng thái cũ không còn đáng tin.
- SSE riêng cho health: bị loại vì System Live đã cung cấp snapshot latest-value và một kết nối SSE dùng chung.
- Failover hoặc admission theo health: ngoài phạm vi; cần quyết định riêng về chính sách routing và an toàn operation.

## Hệ quả

- UI có thể hiển thị `Unknown` sau khi khởi động hoặc khi adapter không có probe. `Up` là quan sát thành công gần nhất, không phải cam kết readiness.
- Provider không dùng không sinh probe nền; lazy probe chỉ chạy khi có người xem. Provider đang dùng có thể nhận request health định kỳ nhưng các probe remote hiện tại không phát sinh token.
- Status phụ thuộc vào adapter probe và traffic thật; không có probe cho mọi kiểu adapter. Health không thay thế Provider Diagnostic hay RuntimeState.
- Các test giả clock/prober kiểm tra chuyển trạng thái, lịch, giới hạn đồng thời, mapping HTTP, local runtime và pool gateway. Live upstream acceptance chưa được chạy trong gate cục bộ.
