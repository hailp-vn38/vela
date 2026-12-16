# 07: Dọn Muse trong repo `libs`

Status: resolved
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

## Answer

Đã làm, mỗi repo một nhánh mới, không đổi nhánh đang checkout của bạn:

- `AI_Agent_Voice_rust` (trên `feat/muse-removal`): commit `ce486189`, sửa `crates/orchestrator/tests/m5_recovery/resumable_tools.rs` và `m2_tool_loop/cases.rs`. Đã merge vào integration branch.
- `libs/orchestrator_task_rs`, nhánh `feat/muse-removal` từ `main`: `8ce8793`.
- `libs/orchestrator_task_rs-task-recipes-integration`, nhánh `feat/muse-removal-task-recipes` từ `feat/task-recipes`: `5c01102`.
- `libs/orchestrator_agent_rs`, nhánh `feat/muse-removal` từ `main`: `46d7a93`.
- `libs/orchestrator_agent_rs-task-recipes-integration`, nhánh `feat/muse-removal-task-recipes` từ `feat/task-recipes`: `4de7fb0`.

Kết quả: `git grep -i muse` trong 4 nhánh libs không còn hit. Test của từng crate đã sửa đều pass (theo báo cáo của subagent thực hiện). Số dòng trong bản integration khác ticket (ví dụ `m2_tools_skills.rs` ở 1158/1185), nên các sửa được áp theo nội dung.

Chưa làm: các nhánh libs này chưa được merge vào `main` và `feat/task-recipes`. Checkout hiện tại của bạn trong `libs` vẫn còn chữ Muse, cho đến khi bạn quyết định merge.

## Comments
