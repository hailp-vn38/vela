# Quan sát và giám sát

## 1. Health và readiness

| Endpoint | Ý nghĩa |
| --- | --- |
| `GET /health` | Liveness: process còn chạy |
| `GET /ready` | `200 ready` khi server nhận được Voice connection mới (gồm SQLite và runtime bắt buộc). Khi suy giảm trả `503` kèm lý do ngắn trong body và log cảnh báo `readiness_degraded` |

Docker healthcheck dùng `/ready` với `start_period` 30 phút: trong thời gian đó, lần kiểm tra lỗi chưa làm container thành `unhealthy`. Bình thường server sẵn sàng sau vài giây. Đặt cảnh báo trên `/ready`, không phải `/health`. `/ready` 200 không chứng minh mọi Template đã nóng (prewarm chỉ là gợi ý).

## 2. Log

Server dùng `tracing`. Cấu hình bằng biến môi trường:

| Biến | Giá trị |
| --- | --- |
| `RUST_LOG` | Bộ lọc `EnvFilter`, mặc định `info` |
| `VELA_LOG_FORMAT` | `json`, `pretty` hoặc `compact` (đọc cả `VOICE_AGENT_LOG_FORMAT`) |

Log có cấu trúc, mỗi sự kiện có trường `event` (ví dụ `ws_auth`, `ws_connected`, `readiness_degraded`). Access log HTTP cố ý **không** ghi query string vì query có thể mang token.

Log trong Studio:

| Endpoint | Tác dụng |
| --- | --- |
| `GET /api/admin/system/logs` | Truy vấn log trong bộ nhớ, phân trang theo `after_seq`; lọc `min_level`, `subsystem`, `session_id`, `turn_id`, `request_id`, `agent_key`, `task_id`, `outcome`, `q`, `limit` |
| `GET /api/admin/system/logs/stream` | Luồng SSE |
| `GET /api/admin/system/audit-logs` | Audit mutation quản trị (SQLite) |

Log trong Studio nằm trong RAM, mất khi restart; dùng log file/stdout của service (`docker compose logs` trong thư mục cài) cho lưu trữ dài hạn. `ws_auth` chứa `reason_code`, `bearer_auth_result`, `device_admission_result`: dùng để tìm lý do kết nối bị từ chối mà không lộ token.

Mọi request Admin có `request_id` trong lỗi (`{"error":{"code","request_id"}}`) để đối chiếu log.

## 3. Trạng thái hệ thống

| Endpoint | Nội dung |
| --- | --- |
| `GET /api/admin/system` | Tóm tắt trạng thái server (cần database) |
| `GET /api/admin/system/resources` | CPU/RAM/disk mới nhất (`no-store`; 503 khi chưa có số liệu) |
| `GET /api/admin/system/live` | Luồng SSE snapshot trạng thái trực tiếp ([ADR 0193](../adr/0193-admin-api-auth-and-system-settings.md)) |

Số liệu thời gian theo giai đoạn của kết nối WebSocket nằm dưới `provider_runtime.metrics.duration_ms.phases` trong trạng thái hệ thống:

| Phase | Đo |
| --- | --- |
| `ws_routing` | Routing Device/enrollment |
| `ws_runtime` | Chuẩn bị profile và acquire runtime |
| `ws_external_mcp` | Discovery External MCP |
| `ws_speaker` | Speaker Observe snapshot |
| `ws_pre_upgrade` | Từ handler đến response upgrade/từ chối |
| `ws_hello_wait`, `ws_hello_init`, `ws_hello_send` | Các bước của hello |
| `ws_connect` | Từ handler đến gửi `ServerHello` thành công |

Các phase chồng nhau (runtime và MCP chạy song song) nên đừng cộng lại. `ws_connect` không gồm DNS/TCP/TLS và không chứng minh client đã nhận hello; SLO end-to-end phải đo ở client.

## 4. Provider health và chi phí LLM

Probe sức khỏe chỉ chạy cho provider đang bind hoặc có traffic LLM gần đây (`[provider_health]`: `used_interval` 5 phút, `stale_after` 15 phút, `usage_window` 24 giờ).

| Endpoint | Nội dung |
| --- | --- |
| `GET /api/admin/providers/health` | Sức khỏe mọi provider |
| `POST /api/admin/providers/{key}/health/check` | Kiểm tra ngay |
| `GET /api/admin/llm-usage`, `/providers/{key}/usage` | Lượng dùng LLM (tổng hợp theo giờ, bảng `llm_usage_hourly`) |
| `GET /api/admin/inference-api/usage` | Lượng dùng của Inference API |
| `GET /api/admin/llm-gateway/quotas` | Quota tài khoản gateway |

Cách đọc trạng thái:

| Trạng thái | Khi nào |
| --- | --- |
| `up` | Lần kiểm hoặc lượt gọi thật gần nhất thành công |
| `degraded` | Bị giới hạn tốc độ, hoặc lỗi kết nối, timeout, 5xx lần đầu |
| `down` | Sai credential, hoặc lỗi hai lần liên tiếp |
| `unknown` | Mới khởi động, chưa kiểm, hoặc runtime local chưa nạp |

- Probe không sinh token: gọi endpoint liệt kê model hoặc `/health`, hoặc đọc trạng thái runtime local và pool tài khoản. Provider đang `down` được thử lại sau 1, 2, 4 rồi 5 phút.
- Sức khỏe chỉ nằm trong RAM và chỉ để quan sát: Voice Session và Job không bị từ chối vì `down`.
- Usage thiếu số liệu token nghĩa là **không biết**, không phải 0. Server gom trong RAM và ghi mỗi 30 giây, nên crash có thể mất phần chưa ghi. Số liệu giữ 180 ngày; không dùng để tính tiền.

Quyết định: [ADR 0184](../adr/0184-provider-runtime-memory-and-health.md), [ADR 0185](../adr/0185-llm-gateway-limits-and-usage.md).

## 5. Metrics External MCP

Bộ đếm có nhãn bị chặn, không bao giờ chứa đích, header, credential hay nội dung tool: `mcp_resolve_success_total`, `mcp_resolve_failure_total`, `mcp_resolve_duration_ms`, `external_mcp_tool_calls_total`, `external_mcp_tool_call_duration_ms`, `external_mcp_call_limiter_rejected_total`, `external_mcp_session_tool_cap_exceeded_total`, `external_tool_call_cancelled_total`, `external_tool_late_response_discarded_total`. Kết quả cuộc gọi thuộc các lớp `success`, `timeout`, `unavailable`, `auth_failed`, `invalid_response`, `protocol_error`. Hiện chưa có endpoint xuất Prometheus công khai; kiểm tra `telemetry.rs` khi cần gắn backend.

## 6. Tín hiệu nên cảnh báo

| Tín hiệu | Ngưỡng gợi ý | Nguồn |
| --- | --- | --- |
| `/ready` ≠ 200 | liên tục > 1 phút | HTTP probe |
| Số kết nối WS bị từ chối (`ws_auth`) | tăng đột biến | log |
| Provider unhealthy | bất kỳ provider đang bind | `providers/health` |
| `limits.voice_admission_wait_ms` bị chạm | lặp lại | log/metrics phase |
| Disk của `data/` | > 80% | `system/resources` |
| Quota gateway sắp hết, `reauth_required` | bất kỳ | `llm-gateway/quotas` |
| Task nền lỗi liên tiếp | nhiều lần | `/jobs` |

Ngưỡng là gợi ý khởi đầu; hiệu chỉnh theo tải thực tế.

## 7. Benchmark

`provider-bench` và `provider-runtime-bench` (`crates/vela-server/src/bin/`) đo provider thật; xem mục "Provider benchmarks" trong [README](../../README.md) và [ADR 0183](../adr/0183-provider-adapters-models-and-benchmark.md).
