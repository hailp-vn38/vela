# 07 — Nối `News` vào vela và REST `/api/admin/news/*`

Status: resolved
Type: task
Blocked by: 03, 04, 05, 06

Mở `News` khi khởi động (đường dẫn `news.sqlite` cạnh các database khác), tạo task chạy `run_schedule` theo ADR 0158, hủy khi tắt. Các route ở mục 8 của thiết kế, dưới `/api/admin/news/` và qua xác thực admin; `POST /api/admin/news/refresh` gọi `refresh()`. Route chi tiết bài không bị timeout chung cắt trước 90 giây.

Xong khi: test API admin (`News` với `FakePages`/`FakeLlm`): chưa đăng nhập → 401, liệt kê và lọc bài, chi tiết bài và 404, refresh, CRUD nguồn/chủ đề/settings; task `run_schedule` dừng khi tắt server.

## Comments

- Tích hợp ở `98f17416`. HTTP route test PASS 1/1 (auth, lọc/danh sách, chi tiết/404, thử feed, CRUD nguồn/chủ đề/settings, refresh và hủy scheduler); rustfmt scoped và `git diff --check` đều PASS. `cargo fmt --all -- --check` còn báo format ở các file ngoài ticket 07.
- Bổ sung tài liệu `/api/admin/news/*` và toàn bộ request trong Postman collection. Ngoại lệ last-write-wins/no central audit của `news.sqlite` được ghi rõ tại ADR 0168; route test co-located vì `AppState` giữ News service trong slot riêng tư. Manual refresh trả `run_id` để UI poll đúng lượt và `503 news_scheduler_unavailable` nếu scheduler chưa chạy/đang dừng.
