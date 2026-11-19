# 10 — Test đặc tả Device Tool Call

Status: resolved
Type: task
Blocked by: 03

## Bối cảnh

Tài liệu thiết kế mục 4; invariant M5, M6, M7. Khoá hành vi Device Tool Call trước khi ticket 11 chuyển nó sang `spawn_tool_call`. Test viết qua đường WebSocket/actor đang dùng trong `tests/device_mcp.rs`, không gọi hàm private.

## Việc cần làm

| Test | Kịch bản | Kết quả |
|---|---|---|
| D1 | Device trả kết quả text | ToolResult `ok:true`, nội dung đã chuẩn hoá NFC và lọc ký tự điều khiển |
| D2 | Device trả `{"action":"RESPONSE","response":"x"}` | Direct response `x` |
| D3 | Device trả JSON có `photo_data` | `photo_data` bị redact khỏi ToolResult |
| D4 | Device không trả lời trong `mcp.call_timeout` | ToolResult lỗi timeout; round đi tiếp |
| D5 | Budget còn lại nhỏ hơn `mcp.call_timeout` | Hết hạn theo budget, không theo `call_timeout` |
| D6 | Turn bị huỷ khi call đang chạy, sau đó Device trả lời | Response bị bỏ; LLM không chạy lại |
| D7 | Gọi tool Device khi discovery chưa xong | ToolResult lỗi unavailable |
| D8 | Device trả `isError: true` | `ok:false`, `device_tool_error` |
| D9 | Hai call Device liên tiếp trong một round | Chạy tuần tự, kết quả đúng chỉ số |

D4 và D7 kiểm tra code bằng một hằng trong test (`DEVICE_TIMEOUT_CODE`, `DEVICE_UNAVAILABLE_CODE`), lúc này đặt bằng `"timeout"` và `"mcp_unavailable"`. Ticket 11 chỉ đổi hai hằng này.

## Acceptance

- [x] D1–D9 PASS trên code hiện tại.
- [x] `targeted device_mcp vela-server` và `targeted protocol_e2e vela-server` PASS.

## Comments

- 2026-11-19: D1–D6, D8–D9 chạy qua WebSocket Peer harness trong `tests/device_mcp.rs`; D7 chạy qua actor test fixture với Device route đã admit nhưng link chưa ready. `targeted device_mcp` PASS (13 tests), actor D7 filter PASS (1 test), `targeted protocol_e2e` PASS (6 tests). Lần chạy `device_mcp` đầu lỗi compile do thiếu `support/admin_auth.rs` trong target mới; thêm module và chạy lại PASS.
