# 06 — `AuthRequired` và `RenderPolicy`

Status: ready-for-agent
Type: task
Phase: B
Blocked by: 02

## Bối cảnh

Invariant C2. Mục 4.1–4.3 của tài liệu thiết kế.

## Việc cần làm

1. `AuthCheck`: sau mỗi lần fetch, nếu status thuộc `status_codes` (mặc định 401, 403) hoặc `final_url` khớp `login_url` → dừng cả lần chạy với `StopReason::AuthRequired { at }`. Trang đó không vào `changed` hay `failed`.
2. `RenderPolicy`:
   - `Never`: chỉ `http`.
   - `Always`: chỉ `rendered`; `rendered = None` → mọi trang vào `failed` với `Unavailable`.
   - `WhenEmpty { min_text_chars }`: fetch bằng `http`; text nhìn thấy được (bỏ `script`, `style`, `noscript`, khoảng trắng) ít hơn ngưỡng và có `rendered` → fetch lại bằng `rendered` và dùng kết quả đó. `rendered` lỗi → giữ kết quả HTTP.
3. `AuthCheck` áp cho kết quả của cả hai fetcher.

## Acceptance

- [ ] Test qua `crawl()`:
  - trang thứ 3 trả 401 → `AuthRequired`, `changed` chứa đúng 2 trang trước, không fetch thêm trang nào (C2);
  - redirect về URL login → `AuthRequired`;
  - `WhenEmpty`: trang rỗng gọi fetcher render, trang đủ text không gọi;
  - `Always` + `rendered = None` → mọi trang `Unavailable`.
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments
