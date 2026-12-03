# 06 — `AuthRequired` và `RenderPolicy`

Status: resolved
Type: task
Phase: B
Blocked by: 02

## Bối cảnh

Invariant C2. Mục 4.1–4.3 của tài liệu thiết kế.

## Việc cần làm

1. `AuthCheck`: sau mỗi lần fetch trang (không áp cho robots.txt), nếu kết quả là `FetchError::Http(code)` với `code` thuộc `status_codes` (mặc định 401, 403), hoặc `final_url` khớp một mục của `login_urls` → dừng cả lần chạy với `StopReason::AuthRequired { at }`. Trang đó không vào `changed` hay `failed`.
2. `RenderPolicy`:
   - `Never`: chỉ `http`.
   - `Always`: chỉ `rendered`; `rendered = None` → mọi trang vào `failed` với `Unavailable`.
   - `WhenEmpty { min_text_chars }`: fetch bằng `http`; `NotModified` thì không render; text nhìn thấy được trong vùng `content_selector` (cùng hàm trích của ticket 04) ít hơn ngưỡng và có `rendered` → fetch lại bằng `rendered` và dùng kết quả đó. `rendered` lỗi → giữ kết quả HTTP.
3. `AuthCheck` áp cho kết quả của cả hai fetcher.

## Acceptance

- [ ] Test qua `crawl()`:
  - trang thứ 3 trả 401 → `AuthRequired`, `changed` chứa đúng 2 trang trước, không fetch thêm trang nào (C2);
  - redirect về URL login → `AuthRequired`;
  - `WhenEmpty`: trang rỗng gọi fetcher render, trang đủ text và trang `NotModified` không gọi;
  - `Always` + `rendered = None` → mọi trang `Unavailable`.
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 296bfcbf. Gates: targeted auth 4 tests, when_empty 2 tests, crawl 25 tests; package web-crawl. Final workspace gate scripts/agent-test.sh full: PASS (688s).
