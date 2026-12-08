# 08 — Page Tin tức và Settings trong admin web

Status: ready-for-human
Type: task
Blocked by: 07

Theo mục 9 của thiết kế: danh sách tin có lọc/tìm, xem chi tiết hiển thị Markdown kèm link gốc và trạng thái đang tải, thanh trạng thái lượt gần nhất với nút Làm mới ngay, page Settings quản lý nguồn (kể cả `content_selector`, `fetch_detail`), chủ đề, giờ làm mới, múi giờ, ngôn ngữ đích, bật/tắt LLM.

Xong khi: build admin-web không lỗi; chạy thử với vela thật: xem danh sách, mở một bài (thấy trạng thái đang tải rồi Markdown), bấm Làm mới ngay, sửa một nguồn trong Settings.

## Comments

- UI được tích hợp từ commit `3149241a`. Nút Làm mới theo dõi `run_id`, chờ lượt kết thúc rồi tải lại danh sách; sau 10 phút sẽ mở lại nút để có thể theo dõi tiếp. `scripts/agent-test.sh web test` PASS (134 files / 843 tests), `web typecheck` PASS, `web build` PASS; Postman JSON và `git diff --check` cũng PASS.
- Smoke test với Vela thật **chưa chạy**: Admin Web đang nghe ở `5173`, nhưng không có `vela-server` tại `127.0.0.1:8000`. Cần kiểm tra danh sách, trạng thái tải + Markdown chi tiết, Làm mới ngay và sửa nguồn trong Settings sau khi server chạy.
