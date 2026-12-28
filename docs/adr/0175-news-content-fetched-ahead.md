# ADR 0175 — Tin tức tải sẵn nội dung và tóm tắt bài ngoại ngữ

Status: Chấp nhận, 2026-12-23. Đã triển khai.
Sửa đổi [ADR 0168](0168-news-crate-and-on-demand-article-detail.md): thay Decision 3 (chỉ lấy nội dung khi mở bài).

## Context

Lần đầu mở một bài phải chờ tải trang và, với bài ngoại ngữ, chờ thêm tới 60 giây dịch. Trang lỗi chỉ ghi log rồi hiện summary RSS, nên không biết bài nào đọc được. Dịch sẵn toàn văn mọi bài vẫn tốn LLM cho bài không ai đọc.

## Decision

1. Sau mỗi lượt thu thập, lúc khởi động và khi đổi settings, crate tải sẵn Markdown gốc của bài thuộc nguồn đang bật `fetch_detail`, phát hiện trong 7 ngày gần nhất, bài mới trước, 2 bài song song. Việc này chạy cạnh vòng lịch, không kéo dài lượt thu thập.
2. Mỗi bài có `detail_status`: `pending`, `ready`, `partial` (không selector nào cho đủ 1 500 ký tự), `failed` kèm `detail_error`; nguồn tắt `fetch_detail` trả `summary_only`. Bài lỗi được thử tối đa 3 lần. Browser không sẵn sàng thì bài giữ `pending`, không tính là một lần thử, và thử lại sau 10 phút.
3. Bài `ready` khác ngôn ngữ đích được LLM tóm tắt sẵn. Tóm tắt phải giữ mọi thông tin của bài: gửi toàn bộ Markdown, không giới hạn số ý, và phải kết thúc bằng `[END]`; thiếu dấu này coi là bị cắt và không lưu. Bài `partial` không được tóm tắt.
4. Dịch toàn văn vẫn chỉ khi mở bài. Admin web hiện tóm tắt và bản gốc trước, rồi thay bằng bản dịch.

## Consequences

- Mở bài đã tải sẵn không còn chờ tải trang.
- Chi phí LLM theo lịch thêm một lần gọi cho mỗi bài ngoại ngữ tải đủ.
- Tóm tắt lưu cùng bài, theo `retention_days`; toàn văn vẫn xóa sau 7 ngày, khi đó bài trở về `pending`.
- Crate không biết LLM bỏ sót ý hay không; dấu `[END]` chỉ phát hiện câu trả lời bị cắt.
