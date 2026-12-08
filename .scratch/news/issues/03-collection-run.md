# 03 — Lượt thu thập, vòng lịch và `refresh()`

Status: ready-for-agent
Type: task
Blocked by: 02

Theo mục 5.1–5.2: `feed/` (tải RSS bằng `reqwest` với `user_agent`, parse, chuẩn hóa URL, tiêu đề rỗng lấy description), `collect/` (lần lượt từng nguồn, nguồn lỗi không làm hỏng lượt), `translate/` cho tiêu đề (lô 20, đầu ra JSON, kiểm số phần tử), `schedule/` (`run_schedule`, tính giờ chạy kế, `refresh()` gộp vào lượt đang chạy, đổi settings thì tính lại), `latest_run()`, đánh dấu `aborted` khi mở lại database.

Xong khi: test với RSS từ server axum cục bộ, `FakeLlm` (có/không LLM, `translate = auto/off`, nguồn lỗi, `refresh()` lúc đang chạy chỉ tạo một lượt, giờ chạy kế theo `Clock` giả).
