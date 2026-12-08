# 07 — Nối `News` vào vela và REST `/api/news/*`

Status: ready-for-agent
Type: task
Blocked by: 03, 04, 05, 06

Mở `News` khi khởi động (đường dẫn `news.sqlite` cạnh các database khác), tạo task chạy `run_schedule` theo ADR 0158, hủy khi tắt. Các route ở mục 8 của thiết kế; `POST /api/news/refresh` gọi `refresh()`. Test qua API admin.
