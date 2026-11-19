# 07 — Tách `KnowledgeMcpAdmin`

Status: resolved
Type: task
Blocked by: —

## Bối cảnh

Tài liệu thiết kế mục 6. `KnowledgeMcp` (`tools/knowledge_mcp/mod.rs`) có khoảng 12 hàm public, trộn call path (`verify_token`, `try_acquire_permit`, `list_tools`, `call_tool`, `effective_write_allowed`) với quản trị (`admin_snapshot`, `update_settings`, `create_token`, `delete_token`, `reload_from_disk`).

## Việc cần làm

1. Tạo `tools/knowledge_mcp/admin.rs` với `KnowledgeMcpAdmin`. Các hàm quản trị chuyển sang đây. Hai kiểu dùng chung state bên trong (`Arc<…>`), không nhân đôi settings.
2. `AppState` giữ cả hai handle. Route admin (`app/admin/knowledge/*`) chỉ dùng `KnowledgeMcpAdmin`. `/mcp/knowledge` và Voice Session chỉ dùng `KnowledgeMcp`.
3. Không đổi hành vi, file settings, định dạng token hay JSON của Admin API.

## Acceptance

- [x] `KnowledgeMcp` không còn hàm quản trị nào.
- [x] `targeted knowledge_mcp vela-server`, `targeted admin_api vela-server`, `targeted mcp_server vela-server` PASS.
- [x] `package vela-server` PASS.

## Comments

- 2026-11-19: Đã chuyển các thao tác quản trị sang `KnowledgeMcpAdmin`; mọi targeted gate và package gate đều PASS.
