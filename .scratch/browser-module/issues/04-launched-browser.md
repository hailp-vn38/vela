# 04 — `LaunchedBrowser`

Status: wontfix
Type: task
Phase: —
Blocked by: —

## Bối cảnh

Mục 7.3 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md) dự định tự spawn Chromium ở máy dev.

## Lý do không làm

Quyết định 2026-11-25 (mục 14.1): chỉ dùng obscura, bỏ role `Interactive`. Máy dev chạy obscura bằng Docker hoặc binary và server nối qua `ConnectedBrowser`. Seam `Browser` vẫn có hai adapter (`ConnectedBrowser`, fake). Các lỗi 1, 2, 3, 7 của mục 2.2 được giải quyết bằng việc xoá `CdpBrowserEngine` ở ticket 05.

## Comments
