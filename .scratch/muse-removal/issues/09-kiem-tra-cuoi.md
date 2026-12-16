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

## Answer (kiểm tra lần 2)

**Kết luận: checks 1, 2 và 6 đạt, ticket giữ `Status: resolved`.** Checks 3 và 4 còn finding, nhưng đều nằm ở file mà thay đổi này không chạm vào (pre-existing). Không sửa code trong lần kiểm tra này.

Commit kiểm tra: `4bcddfba` (trùng HEAD của `feat/muse-removal`). Worktree: `.claude/worktrees/muse-t10`, branch `muse-removal/t10`. Log và file tạm nằm trong `/private/tmp/claude-501/s/621992352362/scratchpad`, không nằm trong repo.

### 1. `scripts/agent-test.sh full`
- Lần 1: FAIL, exit 101, 494 s. Không phải test lỗi: binary test `vela_server-657bcdb6e812ead4` biến mất khỏi target dir dùng chung `~/.cache/ai-agent-voice-target` ("No such file or directory"). Nguyên nhân khả dĩ là `scripts/prune-target-artifacts.py`, chạy sau mọi lệnh cargo của mọi worktree, đã xoá generation cũ của `vela_server` đang được test dùng. Không chạy `targeted` vì đây không phải lỗi timing.
- Lần 2 (chạy lại `full` một lần): PASS, exit 0, 791 s.
- Lệnh: `AGENT_TEST_LOG_DIR=<scratch>/logs scripts/agent-test.sh full`

### 2. Web
- Cài dependency trước vì worktree chưa có `node_modules`: `npm ci` ở root (workspace, 308 package).
- `scripts/agent-test.sh web test`: PASS (138 file, 869 test). `web typecheck`: PASS. `web build`: PASS.

### 3. Format
- `scripts/agent-test.sh run -- cargo fmt --all -- --check`: exit 1, 27 file khác format.
- Đối chiếu với `git diff --name-only a6689d75...HEAD`: không file nào trong 27 file nằm trong thay đổi. Đều pre-existing, không sửa.

### 4. Clippy
- Lệnh đúng spec, `-- -D warnings`: FAIL, exit 101, dừng ở `crates/llm-gateway/src/wire/http.rs:21:5` (thiếu `impl Default` cho `ActivityThrottle`). File này không nằm trong thay đổi. Cargo dừng ở llm-gateway nên các crate phụ thuộc chưa được kiểm.
- Chạy bổ sung không `-D` để thấy đủ finding: `scripts/agent-test.sh run -- sh -c "cargo clippy --workspace --all-targets --all-features > <scratch>/check4-clippy-warn.txt 2>&1"`, exit 0, 4 finding trong 3 file, đều không nằm trong thay đổi:
  - `crates/llm-gateway/src/wire/http.rs:21` (Default)
  - `crates/vela-server/src/database/llm_gateway_migration/tests/fixtures.rs:93` và `:117` (empty line after doc comment)
  - `crates/vela-server/src/app/inference_api/tests/chat_tests.rs:705` (map của identity)
- Pre-existing: 4.

### 5. Grep `git grep -i muse`
- Worktree `muse-t10`: 595 hit. Trong danh sách cho phép: 540 (`.scratch/` 460, `docs/adr/` 48, migration 0139/0140/0152 là 11, migration 0155 là 16, CHECK `'muse'` là 2 trong `crates/llm-gateway/src/tests/fixtures.rs`, link tên file ADR 0134 là 3). Ngoài danh sách: 55 (ticket cũ ghi 37).
- Hit mới so với 37 của ticket này:
  - `crates/vela-server/src/database/muse_removal_tests.rs`: 37 (trước 22), tăng 15.
  - `crates/vela-server/src/database/llm_gateway_migration/tests/rows.rs`: 5 (trước 4), thêm dòng 31 (`mu/muse-chat`).
  - `crates/vela-server/src/database/llm_gateway_migration/tests/aliases.rs:26`: mới, tên test.
  - `crates/vela-server/src/services/task_flow/tools/media/types/video.rs:11`: mới, comment.
  - Không đổi: `fixtures.rs` 4, `database/mod.rs` 1, `task_flow/tests.rs` 6.
- Libs, 4 worktree (`orchestrator_task_rs`, `orchestrator_task_rs-task-recipes-integration`, `orchestrator_agent_rs`, `orchestrator_agent_rs-task-recipes-integration`): 0 hit.

### 6. DB thật, trên bản sao
- Bản sao ở `<scratch>/check6/run/`: `data/server/voice-agent.db` cùng `-wal`/`-shm`, `data/orchestrator-store/` (có `agent_settings.json` cũ còn `cloud_worker` và `muse_task`), các thư mục dữ liệu khác. `models/` là symlink chỉ đọc. Bản sao `config.toml` đã: bỏ `[browser.trusted]`; `[device_push] enabled = false`; trỏ các endpoint browser, orchestrator và LLM tới `127.0.0.1` ở các port chết 9, 19, 29. Lần thử đầu lỗi `browser.crawl and browser.site_auth must use different endpoints` do tôi đặt cùng một port; đã sửa trên bản sao.
- Build: `scripts/agent-test.sh run -- cargo build -p vela-server --bin vela-server`. Binary được copy sang `<scratch>/check6/bin/vela-server`.
- Chạy: `cd <run> && VELA_CONFIG=<run>/config.toml <scratch>/check6/bin/vela-server`.
- Kết quả trên bản sao:
  - `_sqlx_migrations`: `155|1|remove muse` (success).
  - `llm_gateway_accounts` vendor `muse`: 0. `llm_gateway_models` vendor `muse`: 0. Provider Muse: 0.
  - Alias `mu/`: 0. Lưu ý: bản sao không có alias `mu/` ngay từ đầu, nên mục này không được kiểm thực sự.
  - Server chạy được hơn 2 phút, lắng nghe `127.0.0.1:8000`, log không có panic hay ERROR. Dừng bằng SIGTERM. `PRAGMA integrity_check`: ok.
  - File thật (`voice-agent.db`, `-wal`, `-shm`, `agent_settings.json`, `orchestrator.db`, `config.toml`): stat không đổi trước và sau khi chạy.
- Sub-agent `cloud_worker`: chưa thấy trên API. Không đăng nhập admin API vì cần Admin Password, và tôi không nhập mật khẩu. Bản sao `agent_settings.json` vẫn có `cloud_worker` (1) và `muse_task` (2), đúng thiết kế vì resolution bỏ qua. Việc bỏ qua được kiểm bằng test `stored_muse_settings_are_dropped_on_load_without_error`, pass trong full lần 2.
- Log có WARN `llm gateway migration left agent settings refs that name no migrated provider refs=3`. Không chặn startup, nhưng `agent_settings.json` còn tham chiếu Muse, cần ghi nhận.
- Chưa kiểm: tạo video qua provider khác (không nằm trong check 6).

### Trạng thái
- Checks 1, 2, 6 đạt, nên `Status: resolved`. Check 3 và 4 chỉ là pre-existing, không chặn.
- Điều còn mở, không chặn: danh sách sub-agent không được đọc trực tiếp từ server đang chạy.

## Answer (kiểm tra lần 3, 2026-12-16)

**Kết luận: spec đạt tiêu chí hoàn thành.**

- Grep: ngoài migration, ADR, `.scratch/` và CHECK, `git grep -i muse` chỉ còn ở test hồi quy cần dữ liệu Muse cũ. Spec đã bổ sung ngoại lệ này. Ba link tới tên file ADR 0134 đã đổi thành chữ thường. `cloud_worker` không còn trong code (commit a03b4656).
- `scripts/agent-test.sh full`: PASS (906 s). Web test pass ở commit a03b4656.
- Dữ liệu thật: `config.toml` không còn `[browser.trusted]`. `agent_settings.json` không còn `cloud_worker`. Prompt đã lưu của `media_creator` có câu "on Muse" đã được bỏ; bản sao lưu là `agent_settings.json.bak-muse-removal`. Cần khởi động lại server đang chạy để nạp file này.

## Comments
