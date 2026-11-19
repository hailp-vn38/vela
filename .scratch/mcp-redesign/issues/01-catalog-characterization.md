# 01 — Test đặc tả Session Tool Catalog

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Tài liệu thiết kế mục 3; invariant M1–M4 và M7. Ticket này khoá hành vi **hiện tại** của `available_llm_tools`, `resolve_tool`, `round_result_delivery` và `requires_llm_continuation` trong `session/actor/tools/catalog.rs`. Mục đích là để ticket 02 đổi cấu trúc mà không đổi hành vi.

## Việc cần làm

Thêm test vào `session/actor/tools/tests.rs` (hoặc file mới `catalog_tests.rs` cùng thư mục), dựng `SessionActor` bằng helper test có sẵn.

| Test | Kịch bản | Kết quả mong đợi (hành vi hiện tại) |
|---|---|---|
| K1 | Phiên đủ mọi nguồn (job, reminder, memory, wiki, switch, device, external, system) | Thứ tự tên: exit, Task Suite, Reminder, Memory, Wiki, switch, Device, External, System |
| K2 | Device quảng bá tool trùng tên builtin (ví dụ `server_wiki_search`) | Tên đó không xuất hiện hai lần; resolve tới builtin |
| K3 | Không có `session_memory`, gọi `server_memory_recall` | Không được liệt kê; call trả `memory_disabled` |
| K4 | Không có `session_wiki`, gọi `server_wiki_search` | Không liệt kê; trả `wiki_disabled` |
| K5 | Không có `reminder_tools`, gọi `server_create_reminder` | Không liệt kê; trả `reminders_disabled` |
| K6 | Không có `job_submit`, gọi tên Task Suite | Không liệt kê; trả `unknown_tool` |
| K7 | Tên không tồn tại | `unknown_tool` |
| K8 | Round gồm System + Device (`DirectTts`) | Delivery `LlmThenTts` |
| K9 | Round chỉ Device `Silent` | Delivery `Silent` |
| K10 | Round có exit (direct response) + Wiki | Wiki ép continuation; không đọc thẳng goodbye |
| K11 | Device discovery xong sau admission | Tool Device xuất hiện ở vị trí sau switch, trước External |
| K12 | Device discovery lỗi | Không có tool Device; gọi tên Device trả `unknown_tool` |

Thêm một test **ignored** cho M2, ghi hành vi đích:

- K13 `#[ignore = "ticket 02"]`: Device và System cùng có tool `system_get_status` → không tên nào được liệt kê, resolve trả `None`, có event `session_tool_name_collision`.

## Acceptance

- [x] K1–K12 PASS trên code hiện tại, đặt tên theo mã kịch bản.
- [x] K13 có mặt và đang `#[ignore]`.
- [x] `scripts/agent-test.sh targeted session::actor::tools vela-server` PASS.

## Comments

- 2026-11-19: Added K1–K13 characterization coverage in `catalog_characterization_tests.rs`; K13 remains ignored until ticket 02. Targeted wrapper gate PASS: 86 passed, 0 failed, 2 ignored (lib); the `tool_round_executor` filter matched 0 tests.
