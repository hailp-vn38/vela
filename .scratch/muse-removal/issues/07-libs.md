# 07: Dọn Muse trong repo `libs`

Status: ready-for-agent
Type: task
Blocked by: none

Spec: [muse-removal](../spec.md)

Ở đây Muse chỉ còn trong comment và dữ liệu test, không có code chạy. Đổi sang tên trung tính, ví dụ provider `video_engine` hoặc `fake`, label "Video Gateway (model: video-model)".

## Việc cần làm

`libs` không phải một repo: mỗi thư mục con là một git repo riêng. Sửa và commit trong từng repo. Không cần đụng `llm-wiki-rs` vì không có chỗ nào nhắc Muse.

Làm cho cả bản gốc lẫn bản `*-task-recipes-integration`:

- `orchestrator_task_rs/src/tools/media_artifacts.rs:36` và `media_video.rs:179, 265`: sửa comment.
- `orchestrator_task_rs/src/tools/media_video_tests.rs`: đổi `pool:muse`, `"muse"`, label, `/tmp/muse-batch-0.mp4` và chuỗi "via Muse".
- `orchestrator_agent_rs/tests/m2_tools_skills.rs` (dòng 1321, 1348) và `m5_recovery.rs` (2697, 2765, 3129, 3209): đổi `"muse"`.
- Trong `AI_Agent_Voice_rust` cũng đổi theo cách này ở `crates/orchestrator/tests/m5_recovery/resumable_tools.rs` và `m2_tool_loop/cases.rs`.

## Kiểm tra

- Chạy test của từng crate đã sửa. Trong `AI_Agent_Voice_rust`, chạy qua `scripts/agent-test.sh`.
- `git grep -i muse` trong từng repo con của `libs` không còn kết quả.

## Comments
