# 02 — `SessionToolCatalog` và `ToolRoute`

Status: resolved
Type: task
Blocked by: 01

## Bối cảnh

Tài liệu thiết kế mục 3; ADR-0157 quyết định 1–2; invariant M1–M4, M7.

## Việc cần làm

1. Tạo `tools/catalog/` với `mod.rs` (`SessionToolCatalog`), `builder.rs` (`CatalogBuilder`), `route.rs` (`ToolRoute`), `delivery.rs`.
2. `ToolRoute` thay `ToolTarget`. Ở ticket này nhánh System vẫn mang `SessionSystemMcp`, nhánh External mang `(ResolvedExternalMcp, ResolvedExternalTool)`; ticket 04 và 06 thu gọn sau. Thêm `ToolRoute::Disabled { code }`.
3. `CatalogBuilder` nhận các nguồn đã admit theo thứ tự M3 và áp quy tắc trùng tên M2 trong **một** hàm. Ghi event `session_tool_name_collision` với `name` và hai nguồn (không ghi schema hay mô tả).
4. `SessionActor` giữ một `SessionToolCatalog`. Dựng nó khi actor được tạo; khi Device discovery xong, thay bằng `catalog.with_device_tools(visible)`.
5. Thay `available_llm_tools`, `resolve_tool`, `offers_answer_changing_tools`, `round_result_delivery`, `requires_llm_continuation` bằng lời gọi tới catalog. Xoá các hàm cũ trong `catalog.rs`.
6. Xoá các kiểm tra lại trong adapter đã được `Disabled` thay thế (`memory_disabled`, `wiki_disabled`, `reminders_disabled` ở đầu `execute_*`), nếu adapter không còn có thể nhận call khi nguồn bị tắt.
7. Bỏ `#[ignore]` của K13.

## Lưu ý

- Lookup dùng `HashMap`, không duyệt tuyến tính.
- Catalog phải test được mà không cần `SessionActor`: thêm test đơn vị cho `CatalogBuilder` (thứ tự, trùng tên, `Disabled`).
- Không đổi `ToolDefinition` nào.

## Acceptance

- [x] K1–K13 PASS.
- [x] Test đơn vị của `CatalogBuilder` PASS.
- [x] `targeted session::actor::tools vela-server`, `targeted tool_round_executor vela-server`, `targeted web_assistant vela-server` PASS; sau đó `package vela-server`.

## Comments

- Ticket 02 implementation and acceptance gates passed on `work/mcp-redesign-02`; package gate passed after freeing disk space with the repository prune wrapper (600s).
