# 04 — Chi tiết bài theo yêu cầu

Status: resolved
Type: task
Blocked by: 02

`News::article(id)` theo mục 5.3 và 6: kiểm URL (mục 4.1), mở trang một lần qua `PageSource` (timeout 20 giây), chuỗi selector (`content_selector` → `article` → `main`; dùng kết quả đầu tiên từ 1 500 ký tự, không có thì kết quả dài nhất đã khớp, không selector nào khớp mới lấy cả trang), `fetch_detail = false` thì không mở trang, cache 7 ngày, chống xử lý trùng theo `article_id`. Dịch Markdown qua `Llm`: chia đoạn khoảng 6 000 ký tự, chỉ dịch bài tối đa 40 000 ký tự, tổng tối đa 60 giây; bản dịch lưu kèm `markdown_translated_lang`, khác ngôn ngữ đích thì dịch lại mà không tải lại trang. `PageError` (status khác 2xx, chặn bot, địa chỉ nội bộ) thì trả summary RSS kèm link, không cache; dịch lỗi hoặc quá giờ thì trả bản gốc, không lưu bản dịch. Không có bài thì `NewsError::NotFound`.

Xong khi: test với `FakePages`/`FakeLlm`, gồm hai lời gọi đồng thời chỉ mở trang một lần cache hết hạn theo `Clock` giả, `PageError` không vào cache, bài quá 40 000 ký tự không được dịch, bài dài được dịch theo nhiều phần, đổi ngôn ngữ đích thì dịch lại mà không mở trang, id không tồn tại trả `NotFound`.

## Comments

- Hoàn tất trên `feat/news-ticket-04` (`0a19baae`), đã nhập vào `feat/news`. `scripts/agent-test.sh targeted article_detail news`: 15/15 PASS; rustfmt và `git diff --check` PASS.
- `LoadedPage` dùng `Send + Sync` để future của `markdown(&self, ...)` vẫn `Send` cho tác vụ đồng thời và handler Axum; interface và lý do đã cập nhật trong `docs/flows/18-news.md`.
