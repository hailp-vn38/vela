# 01 — PoC obscura qua CDP

Status: ready-for-human
Type: prototype
Phase: A
Blocked by: —

## Bối cảnh

Obscura là engine duy nhất của module `browser` (mục 14 tài liệu module browser), không có Chromium dự phòng. Mọi khả năng của obscura hiện chỉ lấy từ README. Mục 11 của [tài liệu thiết kế](../../../docs/web-crawl-design.md#11-giả-định-cần-kiểm-chứng) liệt kê giả định A1–A5 và phương án dự phòng nếu chúng sai.

Cần người chạy vì phải tải binary obscura và thử trên các site thật mà bạn định crawl. Có thể làm chung buổi với browser-module 01.

## Việc cần làm

1. Chạy `obscura serve` bằng binary release hoặc Docker image, không build vào repo này.
2. Viết script thử nghiệm ngoài workspace (ví dụ trong `.scratch/web-crawl/poc/`, không commit binary) dùng CDP thô hoặc Playwright `connectOverCDP`.
3. Kiểm từng giả định:
   - **A1** Tạo hai `Target.createBrowserContext`, đặt cookie khác nhau, xác nhận context này không thấy cookie của context kia.
   - **A2** `Page.navigate` + `Page.loadEventFired` / `Page.lifecycleEvent`; `Network.responseReceived` có status của document.
   - **A3** `Network.setCookies` rồi điều hướng, server đích nhận đúng cookie; `Network.getCookies` (hoặc `Storage.getCookies`) đọc lại được.
   - **A4** `Fetch.enable` với pattern, `Fetch.failRequest` cho host ngoài danh sách; xác nhận request bị chặn kể cả từ `fetch()` trong JS.
   - **A5** Trên 3–5 trang của site đích, so nội dung sau `content_selector` giữa bản render của obscura và những gì thấy trên trình duyệt thường; ghi trang nào thiếu nội dung.
4. Ghi lại phiên bản obscura, cách chạy, lệnh, kết quả từng giả định.

## Acceptance

- [ ] Mỗi giả định A1–A5 có kết luận đúng/sai kèm bằng chứng (log rút gọn, ảnh hoặc diff).
- [ ] Nếu A1, A3 hoặc A5 sai: xác nhận phương án thu hẹp ở mục 11 của tài liệu thiết kế và cập nhật ticket bị ảnh hưởng (10, 11, 12).
- [ ] Nếu A4 sai: cập nhật S1 trong tài liệu thiết kế về giới hạn của chặn ở mức điều hướng.
- [ ] Ghi kết luận dưới `## Answer`.

## Comments
