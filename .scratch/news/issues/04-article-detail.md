# 04 — Chi tiết bài theo yêu cầu

Status: ready-for-agent
Type: task
Blocked by: 02

`News::article(id)` theo mục 5.3 và 6: mở trang một lần qua `PageSource`, chuỗi selector (`content_selector` → `article` → `main` → cả trang, bỏ kết quả dưới 1 500 ký tự), `fetch_detail = false` thì không mở trang, cache 7 ngày, chống xử lý trùng theo `article_id`, dịch Markdown qua `Llm`. Trang lỗi thì trả summary RSS kèm link; dịch lỗi thì trả bản gốc.

Xong khi: test với `FakePages`/`FakeLlm`, gồm hai lời gọi đồng thời chỉ mở trang một lần và cache hết hạn theo `Clock` giả.
