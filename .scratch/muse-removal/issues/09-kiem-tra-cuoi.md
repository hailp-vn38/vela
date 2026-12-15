# 09: Kiểm tra cuối

Status: ready-for-agent
Type: task
Blocked by: 01, 02, 03, 04, 05, 06, 07, 08

Spec: [muse-removal](../spec.md)

## Việc cần làm

- `git grep -i muse` trong `AI_Agent_Voice_rust` và trong từng repo con của `libs` (mỗi thư mục con là một git repo riêng): chỉ được còn kết quả nằm trong danh sách được phép của spec.
- Chạy toàn workspace bằng `scripts/agent-test.sh`, chạy build và test admin-web.
- Lấy một bản sao DB thật có dữ liệu Muse, khởi động server, rồi kiểm tra: migration chạy được, admin LLM Gateway không còn vendor Muse, danh sách sub-agent không còn `cloud_worker`, tạo video qua provider khác vẫn chạy. Dùng `agent_settings.json` cũ có `cloud_worker` và `muse_task` để kiểm tra server vẫn khởi động và resolution bỏ qua hai mục này.
- Ghi kết quả vào phần Answer của ticket này.

## Comments
