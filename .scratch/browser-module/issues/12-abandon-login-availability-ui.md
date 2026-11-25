# 12 — Huỷ login bỏ dở, UI theo `availability`

Status: wontfix
Type: task
Phase: —
Blocked by: —

## Bối cảnh

Lỗi 8 ở mục 2.2 và mục 10 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md): login tương tác của Muse để lại tab treo.

## Lý do không làm

Muse đã chỉ đăng nhập bằng import cookie; `login_pages`, `login_unavailable_states` và `poll_pkce_session` không còn trong code (kiểm 2026-11-25). Role `Interactive` bị bỏ theo mục 14.1. Không còn gì để huỷ hay hiển thị theo `availability`.

## Comments
