# 09: Kiểm tra cuối

Status: resolved
Type: task
Blocked by: 01, 02, 03, 04, 05, 06, 07, 08

Spec: [muse-removal](../spec.md)

## Việc cần làm

- `git grep -i muse` trong `AI_Agent_Voice_rust` và trong từng repo con của `libs` (mỗi thư mục con là một git repo riêng): chỉ được còn kết quả nằm trong danh sách được phép của spec.
- Chạy toàn workspace bằng `scripts/agent-test.sh`, chạy build và test admin-web.
- Lấy một bản sao DB thật có dữ liệu Muse, khởi động server, rồi kiểm tra: migration chạy được, admin LLM Gateway không còn vendor Muse, danh sách sub-agent không còn `cloud_worker`, tạo video qua provider khác vẫn chạy. Dùng `agent_settings.json` cũ có `cloud_worker` và `muse_task` để kiểm tra server vẫn khởi động và resolution bỏ qua hai mục này.
- Ghi kết quả vào phần Answer của ticket này.

## Answer

**Kết luận: chưa đạt tiêu chí hoàn thành.** Ticket được đánh dấu `resolved` theo chỉ dẫn vì việc kiểm tra đã chạy xong và kết quả đã ghi đầy đủ. Ba chặn sau vẫn còn mở và cần người quyết định:

1. Migration `0155` lỗi trên DB thật (`no such column: provider_id`), nên server không khởi động được.
2. `config.toml` thật còn `[browser.trusted]`, nên server từ chối khởi động.
3. Grep còn 37 hit không nằm trong danh sách được phép (phần lớn là test cố ý giữ tên Muse).

### 1. Grep `git grep -i muse`

- Worktree `muse-t09`: 551 hit.
  - Được phép, 514 hit: `.scratch/` 433, `docs/adr/` 48, migration 0139/0140/0152 là 11, migration 0155 là 17, CHECK `'muse'` trong `crates/llm-gateway/src/tests/fixtures.rs` là 2, và 3 link tới tên file ADR 0134 (`README.md:242`, `docs/flows/16-task-flow-multi-kind-artifacts.md:31`, `docs/guides/jobs-and-skills.md:62`).
  - Không được phép, 37 hit (đều trong `crates/vela-server/src`):
    - `database/llm_gateway_migration/tests/fixtures.rs` dòng 19, 21, 122, 123 (provider legacy `pool:muse`).
    - `database/llm_gateway_migration/tests/rows.rs` dòng 9, 11, 15, 23.
    - `database/mod.rs` dòng 34 (`mod muse_removal_tests;`).
    - `database/muse_removal_tests.rs`, 22 dòng (test của migration 0155): 1, 2, 15, 16, 18, 22, 26, 30, 31, 32, 37, 38, 39, 46, 51, 52, 59, 63, 109, 111, 115, 146.
    - `services/task_flow/tests.rs` dòng 653, 654, 661, 667, 668, 701 (test agent_settings cũ có `muse_task`/`cloud_worker`).
  - Các hit test này cố ý giữ tên Muse. Danh sách cho phép của spec không nêu test, nên tôi báo cáo mà không đổi tên.
- Libs: 0 hit ở cả 4 repo (`orchestrator_task_rs`, `orchestrator_task_rs-task-recipes-integration`, `orchestrator_agent_rs`, `orchestrator_agent_rs-task-recipes-integration`), và 0 hit ở `llm-wiki-rs`.

### 2. Test và build

- `scripts/agent-test.sh full`, lần 1: FAIL (exit 101, 892 s). Test lỗi: `speechoutput_tracer::delivery::public_abort_with_bounded_lanes_sends_one_stop_then_writer_stays_quiet`, panic `Elapsed(())` tại `delivery.rs:278` (timeout 2 s). Cargo dừng ở binary này nên các binary sau chưa chạy. Chạy riêng `targeted speechoutput_tracer vela-server`: PASS (19/19). Test này không có tham chiếu Muse. Lần 1 chạy song song với `npm ci` và web checks, nên khả năng cao là flake do tải.
- `scripts/agent-test.sh full`, lần 2: PASS (exit 0, 563 s).
- `web test`: PASS (137 file, 867 test). `web typecheck`: PASS. `web build`: PASS. Worktree chưa có `node_modules` nên chạy `npm ci` từ `package-lock.json` gốc trước.

### 3. Warning (`run -- cargo check --workspace --all-targets`)

Exit 0. Có 3 warning do removal tạo ra (đều có trên base `a6689d75` được dùng bởi code Muse đã xoá):

- Đã sửa: `create_test_hub` (`providers/test_hub.rs`), chỉ có test của Muse provider dùng. Commit `76f53e85`. Chạy lại `targeted gateway_llm vela-server`: PASS (6 test).
- Chưa sửa, cần quyết định: `RemoteUserTurns` (`services/task_flow/tools/media/types/video.rs:13`). Trên base được dựng ở `media_backend.rs:487` (đường Muse). Giờ chỉ test dựng. Xoá nó phải bỏ hai nhánh match ở `operation.rs:127,139`, ba test (`operation_kill.rs`, `operation_recovery.rs`) và kéo theo baseline `user_turns_before` của orchestrator. Vượt phạm vi ticket nên không sửa.
- Chưa sửa, cần quyết định: `VideoOperationJournal::advance` (`video/journal.rs:10`). Trên base được dùng qua `CatalogJournalBridge` (đường Muse). Giờ không ai gọi. Xoá cần bỏ trait, field `journal` của `MediaCallContext`, và sửa test ở `operation_recovery.rs:179`.

### 4. DB thật (best effort)

- Bản sao được đặt trong scratch, ngoài repo: `voice-agent.db` (kèm `-wal`/`-shm`), `orchestrator-store/`. Đã kiểm tra mtime và kích thước: file thật không đổi. Config thật trỏ `data/server/voice-agent.db`.
- Bản sao đang ở migration 154 và có dữ liệu Muse: 1 dòng `llm_gateway_accounts` vendor `muse`, 1 dòng `llm_gateway_models` vendor `muse`. `agent_settings.json` còn `cloud_worker` (1 lần) và `muse_task` (2 lần).
- Chạy binary build từ `76f53e85` với config bản sao: device_push tắt, endpoint trỏ port chết, proxy trỏ port chết để không ra mạng, không dùng MQTT thật. Kết quả:
  - Chặn 1: `config.toml` có `[browser.trusted]`, parser báo `invalid TOML` vì crate `browser` từ chối role đã xoá (có test `browser_config_rejects_removed_trusted_role`). Người dùng cần xoá section này khỏi `config.toml` thật. Trên bản sao, bỏ section thì qua được bước parse.
  - Chặn 2: migration `0155` lỗi trên DB thật ở câu `DELETE FROM inference_api_aliases WHERE provider_id IN (...)` (dòng 27). Lỗi `no such column: provider_id`, server báo `database_migration_failed`. Nguyên nhân: `database/llm_gateway_migration/retire.rs:54-71` dựng lại bảng `inference_api_aliases` không còn `provider_id` (chỉ còn `alias, model_ref, created_at`). Test `muse_removal_tests.rs` vẫn pass vì fixture chạy đến 154 mà không qua bước retire, nên không bắt được lỗi này. Phần còn lại của 0155 chưa kiểm chứng.
- Chưa xác minh (ghi rõ, không suy diễn):
  - Migration `0155` áp thành công: không, bị chặn 2.
  - Admin LLM Gateway không còn vendor Muse khi server chạy: chưa xác minh. Bằng chứng ở mức code: test trong `tests/background_http/settings_skills.rs` và `GatewayVendor` đều pass trong full lần 2.
  - Danh sách sub-agent không còn `cloud_worker` khi server chạy: chưa xác minh trực tiếp. Bằng chứng ở mức test: `settings_skills.rs:265` và `services/task_flow/tests.rs` pass trong full lần 2.
  - Server khởi động với `agent_settings.json` cũ có `cloud_worker`/`muse_task`: chưa xác minh, vì server không khởi động được. Bằng chứng ở mức test: `task_flow/tests.rs` (`stored_muse_settings_are_dropped_on_load_without_error`) pass.
  - Tạo video qua provider khác: chưa xác minh. `config.toml` không có provider video nào.

### 5. Việc cần làm trước khi coi spec đạt

1. Sửa `0155` (ticket 03) để không tham chiếu `inference_api_aliases.provider_id`, hoặc để nó chạy sau bước retire. Thêm test với schema sau retire.
2. Người dùng xoá `[browser.trusted]` khỏi `config.toml` thật. Tôi không sửa file này.
3. Quyết định hai warning `RemoteUserTurns` và `VideoOperationJournal::advance`.
4. Quyết định 37 hit test ngoài danh sách cho phép: giữ, hoặc đổi tên.

Ghi chú: `muse-removal/t09` chứa commit `76f53e85` và commit ticket. Chúng chưa vào `feat/muse-removal`. Ticket 07 vẫn ghi `Status: ready-for-agent` trên integration branch, dù libs đã sạch.

## Comments
