# 03 — Lượt thu thập, vòng lịch và `refresh()`

Status: resolved
Type: task
Blocked by: 02

Theo mục 5.1–5.2: `feed/` (tải RSS bằng `reqwest` với `user_agent`, parse, chuẩn hóa URL, tiêu đề rỗng lấy description), `collect/` (lần lượt từng nguồn, nguồn lỗi không làm hỏng lượt), `translate/` cho tiêu đề (lô 20, đầu ra JSON, kiểm số phần tử; dịch tiêu đề chưa có bản dịch theo `target_language` hiện tại), `schedule/` (`run_schedule`, tính giờ chạy kế, `refresh()` gộp vào lượt đang chạy, đổi settings thì tính lại), `latest_run()`, đánh dấu `aborted` khi mở lại database, xóa bài quá 90 ngày. Tải RSS và redirect qua kiểm tra địa chỉ (mục 4.1). Giờ chạy tính theo `timezone` trong settings.

Xong khi: test với RSS từ server axum cục bộ, `FakeLlm` (có/không LLM, `translate = auto/off`, nguồn lỗi, `refresh()` lúc đang chạy chỉ tạo một lượt, giờ chạy kế theo `Clock` giả và `timezone`, đổi `target_language` thì tiêu đề được dịch lại, bài quá 90 ngày bị xóa, RSS trỏ tới địa chỉ nội bộ bị từ chối khi `allow_private_hosts = false`).

## Comments

- Triển khai tại `feat/news-ticket-03` (`19199781`); nhánh đã nhập tip `feat/news` `b9e5d1ff`.
- `scripts/agent-test.sh targeted collection news`: 7/7 PASS; `scripts/agent-test.sh run -- cargo fmt -p news`: PASS; `git diff --check`: PASS.
