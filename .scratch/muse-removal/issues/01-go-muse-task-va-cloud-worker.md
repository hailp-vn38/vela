# 01: Gỡ tool `muse_task` và sub-agent `cloud_worker`

Status: resolved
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

## Answer

- Xoá `task_flow/muse_task/` và `prompts/cloud_worker.md`. `task_flow/mod.rs`: bỏ `mod muse_task`, đăng ký `MuseTaskTool`, `SubagentMuseCloser`, lời gọi restore, khối release theo `TaskTerminal` (cùng `TERMINAL_RELEASE_*` và `release_terminal_job_sessions_with_context`). Vòng sweep 5 phút chỉ còn `sweep_stale()`; hàm `spawn_job_session_reaper` giữ tên, bỏ tham số `provider_build_context`.
- `specs.rs`: xoá spec `cloud_worker`, tag và cặp `muse_task`; xoá `cloud_worker` khỏi `default_subagents` của `daily_root`.
- `resolution.rs`: xoá `ensure_muse_output_readable` và test của nó. Prompt `daily_root` không còn nối routing guidance.
- `media_backend.rs`: xoá `agent_task_provider`, bỏ `agent_task` khỏi danh sách tag. `provider_catalog/resolved.rs`: bỏ nhánh `agent_task` trong `supports_tag` và `to_json_summary`.
- `persistence.rs`: xoá `cloud_guard` và `cloud_worker_rules`, bỏ `daily_root_prompt_with_routing_guidance`. Thêm `RETIRED_AGENT_IDS = ["cloud_worker"]`: `load_persisted_settings` bỏ override của agent đã gỡ, nên resolution, projection và khối `<active_subagents>` không thấy nó. Chọn load thay vì resolution vì vòng custom-subagent và khối prompt đều đọc `settings.agents`. `muse_task` trong `allowed_tools` đã bị lọc theo `available_tools` ở load và resolution.
- `workspace_seed.rs`: xoá `DAILY_ROOT_TASK_ROUTING_GUIDANCE` và hàm nối guidance. `default_prompts.rs`: xoá `CLOUD_WORKER`.
- Test: thêm `stored_muse_settings_are_dropped_on_load_without_error` (`task_flow/tests.rs`). Sửa `task_flow/tests.rs`: viết lại test routing, xoá 3 test prompt cloud/Muse, đếm projection 13→12, bỏ `cloud_worker` khỏi danh sách `default_subagents`. Sửa `tests/background_http/settings_skills.rs`: bỏ bước `cloud_worker` và model `mu/muse`, đếm agent 11→10. `tests_providers.rs` không có tham chiếu cloud/`muse_task` nên không sửa.
- Ngoài danh sách ticket, cần để test xanh: `tests/background_http/subagents_jobs.rs` (đếm agent 11→10, 12→11, 11→10); `provider_catalog/gateway_models_tests.rs` (bỏ 2 assertion `agent_task`); `providers/llm/muse/tests/closer.rs` (xoá, import `muse_task`) và `tests/mod.rs` (bỏ `mod closer`); `providers/llm/muse/tests/durability.rs` (xoá test `terminal_release_waits_for_the_active_run...` cùng `RenderGate`/`RenderTool`).

Test đã chạy (qua `scripts/agent-test.sh`):
- `targeted stored_muse_settings_are_dropped_on_load_without_error vela-server`: đỏ trước khi thêm guard/gỡ spec (assert `!loaded.agents.contains_key("cloud_worker")`), xanh sau: PASS.
- `targeted task_flow vela-server`: PASS. Lib filter: 178 passed, 0 failed.
- `targeted background_http vela-server`: PASS, 16 passed.
- `run -- cargo check --tests -p vela-server`: PASS, 0 lỗi biên dịch (mọi test target).
- rustfmt: các file đã sửa không thêm diff so với HEAD.

Chưa làm / chưa kiểm chứng:
- Cảnh báo dead code trong `providers/llm/muse/` (re-export ở `pool/mod.rs`, `sweep_idle_job_sessions_with_context`, `forget_job_session`, `delete_attempts`/`gate_delete`/`set_delete_failure_status`): do ticket 02 xoá module.
- `OLD_DEFAULT_PROMPTS` còn 4 mục hash `cloud_worker` (lịch sử, không đụng tới).
- Chưa kiểm chứng prompt `daily_root` đã lưu trong `agent_settings.json` mà còn khối "Long-running task routing": khối đó vẫn nằm nguyên trong prompt đã lưu.
- File vượt 400 dòng từ trước, chưa tách vì ngoài scope: `settings_skills.rs`, `media_backend.rs` (691), `tests.rs` (700), `persistence.rs` (609), `resolution.rs` (548). `task_flow/mod.rs` còn 358 dòng.
- Không chạy `scripts/agent-test.sh full` hay `package`, không chạy clippy, không kiểm tra admin-web (ticket 06).
- Fix round 2 (mục H): thêm `a85f740242db11f18f61a215d1e04b53744c3c11b8f4a08b9c9c185e291499af` vào `OLD_DEFAULT_PROMPTS` (`daily_root` mặc định cộng khối routing `cloud_worker`). Hash đầy đủ được tính lại từ `prompts/daily_root.md` ở commit `0b9d03b7^` cộng khối routing cũ, khớp tiền tố `a85f7402` của bản đã lưu. Test: `daily_root_with_the_retired_routing_block_is_an_old_default` (`task_flow/tests/default_prompts.rs`). Không thêm hash nào khác.

## Comments
