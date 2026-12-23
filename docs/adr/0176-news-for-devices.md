# ADR 0176 — Thiết bị lấy tin tức qua HTTP, theo Device-Id

Status: Chấp nhận, 2026-12-23. Đã triển khai.
Liên quan: [ADR 0168](0168-news-crate-and-on-demand-article-detail.md), [ADR 0175](0175-news-content-fetched-ahead.md).

## Context

Panel Luckfox cần hiện tin tức cả khi không có phiên thoại. Tin chỉ có ở `/api/admin/news/*`, cần đăng nhập admin. Ảnh gốc có tệp tới 7 MB, loại JPEG, PNG và WebP, quá nặng để panel tự giải mã.

## Decision

1. `GET /voice/news` trả tin đã chọn sẵn: tối đa tám tin mỗi chủ đề, đăng trong hai ngày tính tới tin mới nhất, các nguồn lần lượt. Tóm tắt tối đa 320 ký tự, chỉ có khi đã có bản đúng ngôn ngữ đích.
2. `GET /voice/news/photos/{id}` trả ảnh đã cắt còn 720×316, ba byte một điểm theo thứ tự lam, lục, đỏ. Ảnh gốc hẹp hơn 480 px thì trả `404 no_photo`. Server không lưu ảnh lại.
3. Thiết bị được nhận theo `Device-Id` như `/voice/ota`: phải đã đăng ký và đang bật. Không đòi Bearer token, vì OTA vốn trao token cho chính `Device-Id` đó.
4. Đọc tin dùng `direct_speech` có sẵn, mỗi tin một yêu cầu.

## Consequences

- Panel không cần thư viện giải mã ảnh, mỗi ảnh tốn 682.560 byte trên mạng nhà.
- Ai trong mạng biết `Device-Id` thì đọc được danh sách tin. Tin là dữ liệu công khai nên chấp nhận.
- Mỗi lần xin ảnh là một lần server tải từ trang báo, thường 0,2 đến 1,5 giây.
