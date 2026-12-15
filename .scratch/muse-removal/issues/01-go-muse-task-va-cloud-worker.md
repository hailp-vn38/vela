# 01: Gỡ tool `muse_task` và sub-agent `cloud_worker`

Status: ready-for-agent
Type: task
Blocked by: 03

Spec: [muse-removal](../spec.md)

## Việc cần làm

- Xoá `crates/vela-server/src/services/task_flow/muse_task/` (gồm tool, args, output, failures, closer và test).
- `task_flow/mod.rs`: bỏ `mod muse_task`, bỏ đăng ký `MuseTaskTool`, bỏ `SubagentMuseCloser::spawn_with_context` và lời gọi `muse::pool::restore_job_sessions_from_operations`. Xoá nguyên hai khối chỉ phục vụ Muse:
  - Khối spawn nghe `TaskTerminal` để gọi `release_terminal_job_sessions_with_context`, cùng vòng thử lại `TERMINAL_RELEASE_ATTEMPTS` và các hằng/hàm chỉ khối này dùng.
  - Vòng sweep 5 phút: chỉ giữ `orch_sweep.operations().sweep_stale()`. Bỏ phần tính `protected`, `sweep_idle_job_sessions_with_context`, `release_recorded_job_session_with_context` và nhánh lọc `MUSE_TASK_KEY_PREFIX`.
- `agent_settings/specs.rs`: xoá spec `cloud_worker` (tags, cặp `("muse_task", "agent_task")`, mô tả, tool mặc định).
- `agent_settings/resolution.rs`: xoá `ensure_muse_output_readable` và test của nó.
- `agent_settings/media_backend.rs`: xoá hàm chọn provider `muse_task`/`agent_task`. Bỏ `"agent_task"` khỏi danh sách tag media ở khoảng dòng 250.
- `provider_catalog/resolved.rs`: bỏ xử lý tag `agent_task` ở khoảng dòng 187 và 317–319.
- Xoá `prompts/cloud_worker.md` và `default_prompts::CLOUD_WORKER`.
- Xoá các đoạn hướng dẫn giao việc cho `cloud_worker` trong `agent_settings/persistence.rs` (cả `cloud_guard` khoảng dòng 404, "Long-running cloud research…", lẫn `cloud_worker_rules` khoảng dòng 409) và `workspace_seed.rs` (`DAILY_ROOT_TASK_ROUTING_GUIDANCE`).
- Settings đã lưu nằm trong file `agent_settings.json`, không nằm trong DB: khi `allowed_tools` có `muse_task` hoặc khi danh sách sub-agent có `cloud_worker`, resolution phải bỏ qua cho êm, không trả lỗi. Thêm test cho trường hợp này.
- Test: sửa `task_flow/tests.rs`, `tests_providers.rs`, `tests/background_http/settings_skills.rs`.

## Kiểm tra

- Chạy test có chọn lọc cho `task_flow` và `background_http` bằng `scripts/agent-test.sh`.

## Comments
