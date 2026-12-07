# 26: Server: vòng auto-flow ingest Wiki

Status: ready-for-agent

**What to build:** Vòng auto-flow chạy ở server: phát hiện source mới trong vault (kể cả nhiều file thêm cùng lúc), tạo **mỗi source một Task** chạy thẳng `wiki_ingestor`, tuần tự, bằng `dedupe_key`, chờ Task kết thúc, đếm lần thử từ Task, cách ly source lỗi, chạy giai đoạn tổng hợp/lint. Admin knowledge xem và thả source bị cách ly. Không có bước đối chiếu ledger ↔ Task khi khởi động.

Làm trên nhánh `feat/orchestrator-crate-switch`, sau ticket 25. Merge cả nhánh vào `main` khi ticket này xong.

Xem spec: [D9](../spec.md#d9-auto-flow-mỗi-source-một-task-tuần-tự-gọi-thẳng-agent-làm-việc-đã-chốt-q1), [D6](../spec.md#d6-kiểm-tra-task-ingest-đang-chạy-trước-khi-sync), [D12](../spec.md#d12-agent-all-không-hiện-trong-danh-sách-chọn-agent). TK §3.2 (dòng auto-flow ingest, ràng buộc 1), §4.2 (`dedupe_key`), §6 (`autoflow/`).

**Blocked by:** 25

## Nguồn

| Phần | File |
|---|---|
| Vòng auto-flow | `libs/orchestrator_task_rs/src/runtime/autoflow.rs` (547 dòng): chữ ký vault, `settle_ingest_batch`, `active_quarantine`, `is_provider_fault`, `deferred_source_paths`, vòng chính |
| Kế hoạch và prompt | `llm-wiki-rs/src/lib.rs::plan_next_autoflow`, `build_next_autoflow_prompt`; `src/prompts/ingest.rs` (phần dựng prompt auto-flow); prompt `WIKI_ROOT_PROMPT` mục "Case 1" (những gì root truyền cho `wiki_ingestor`) |
| Quét `sources/` | `crates/vela-server/src/services/task_flow/sources_watch.rs` |
| Test | `libs/orchestrator_task_rs/tests/integration/{autoflow_and_toolkit,collection_batch,sources_guardrails}.rs` (phần auto-flow), `llm-wiki-rs/tests/autoflow_planning.rs` (phần prompt) |
| Admin | `app/admin/knowledge/processing.rs` (`quarantined_sources`, `release_quarantined_source`, tạm tắt ở ticket 25) |

## Chi tiết

- `services/task_flow/autoflow/`:
  ```text
  mod.rs        // AutoFlow::spawn(orch, wiki, ledger, notify, cfg) -> AutoFlowHandle (shutdown + join)
  loop.rs       // vòng chính: chờ notify hoặc poll, chạy từng bước
  plan.rs       // từ wiki.maintain().ingest_state() + loại deferred/cách ly → bước tiếp theo
  prompt.rs     // dựng prompt Task ingest / tổng hợp (prompt sản phẩm: thuộc server)
  attempts.rs   // đếm lần thử, cách ly, thả
  signature.rs  // chữ ký vault chống lặp
  ledger.rs     // đã có từ ticket 25a
  tests/
  ```
- Agent (D9 mục 2): trong `agent_settings/specs.rs`, `wiki_ingestor` và `wiki_curator` đổi sang `AgentMode::All` (giữ `parent_id: Some("wiki_root")` để vẫn là subagent của `wiki_root`). Kiểm tra tool và skill bắt buộc của hai agent (`wiki-ingest`, `wiki-taxonomy`, `wiki-page-format`; `wiki-lint`, `wiki-query`) vẫn được nạp khi chúng là agent gốc của Task. `wiki_root` giữ nguyên cho các việc khác. Hai agent không hiện trong enum `task_create` hay danh sách chọn agent của Admin (D12, crate đã lo; thêm test ở server).
- Mỗi bước của vòng:
  1. **Chờ ổn định**, cả hai điều kiện:
     - **Task wiki (D9 mục 3):** `orch.tasks().list(&TaskFilter { active_only: true, .. })`, còn Task mà `is_wiki_task` đúng (D6: nguồn `Autoflow`, hoặc agent gốc trong `WIKI_WRITER_AGENTS`) → chờ nó kết thúc, **không giới hạn thời gian** (như `has_active_autoflow_task` của flow). Task auto-flow còn dở sau restart rơi vào đây.
     - Không chờ Task thu thập (ADR 0167 mục 6, spec D9 mục 5): **không** chuyển `has_active_source_writer`, `autoflow_collection_wait_max` và `cycle_started` của flow; ghi vào Comments.
     - **Chép xong:** snapshot `sources/` không đổi qua một chu kỳ quét (`SOURCES_SETTLE = 30s`). Thêm 50 file cùng lúc thì đợi chép xong mới bắt đầu.
  2. `wiki.maintain().ingest_state()` (ticket 04) cho danh sách source pending, kèm ghi chú ingest dở (trang còn thiếu).
  3. Loại source deferred (`ledger.deferred_paths()` + source có `video_id` trong `ledger.deferred_video_ids()`, qua `wiki.maintain().sources_by_frontmatter("video_id")`) và source đang cách ly.
  4. Còn source → lấy source đầu tiên theo thứ tự đường dẫn, tạo Task:
     ```rust
     orch.tasks().create(CreateTask {
         title: format!("Auto-Flow: ingest {path}"),
         instructions: prompt::ingest(&path, partial_note, &recent_same_topic),
         root_agent: Some("wiki_ingestor".into()),
         source: TaskSource::Autoflow,
         dedupe_key: Some(format!("ingest:{path}")),
         references: vec![path.clone()],
         ..CreateTask::new(..)
     })
     ```
     `recent_same_topic`: lấy từ `ingest_state().ingested_sources` (ticket 04), lọc cùng topic folder với `path`, xếp `modified_ms` giảm dần, tối đa `RECENT_INGESTED_CONTEXT = 10`. Không đọc từ Task (D9 mục 4).
  5. Không còn source pending và có topic chưa tổng hợp / lint chưa sạch, và chữ ký vault khác lần trước → Task `root_agent: Some("wiki_curator")`, `dedupe_key: Some("autoflow:synthesis")`, prompt `prompt::synthesis(..)` (danh sách `unsynthesized_topics`, broken link, orphan). Quy tắc chữ ký theo D9 mục 9, ở `signature.rs`:
     - ghi chữ ký **trước** khi tạo Task;
     - Task kết thúc `Failed`/`Cancelled` không phải lỗi provider → giữ chữ ký, không thử lại cho tới khi vault đổi; không đếm lần thử, không cách ly;
     - lỗi provider → xóa chữ ký sau `PROVIDER_RETRY_DELAY`;
     - danh sách cách ly hoặc deferred đổi → xóa chữ ký.
  6. Chờ Task kết thúc qua `orch.subscribe()` (sự kiện `TaskEvent` terminal của đúng `task_id`), có poll dự phòng bằng `tasks().get`. Hủy khi shutdown.
  7. Sau Task: `wiki.maintain().refresh()`, rồi với Task ingest kiểm tra `maintain().lint().is_source_pending(path)` (D9 mục 6).
- Chỉ một Task auto-flow chạy tại một thời điểm. Khởi động lại khi đang có Task auto-flow chưa kết thúc: tìm bằng `tasks().list(TaskFilter { source: Some(Autoflow), active_only: true, .. })` rồi chờ nó; `create` với cùng `dedupe_key` cũng trả lại Task đó. Không đối chiếu gì thêm.
- **Đếm lần thử và cách ly** (D9 mục 7, 8), ở `attempts.rs`:
  - `since = max(mtime của file source, released_at nếu có)`.
  - `attempts(path)` = số Task có `dedupe_key = "ingest:<path>"`, kết thúc sau `since`, và:
    - `Failed` với `error_code` không bắt đầu bằng `PROVIDER_`, `MODEL_` và khác `RECOVERY_ATTEMPTS_EXHAUSTED`; hoặc
    - `Completed` trong khi source **hiện** vẫn pending theo lint.
  - Lỗi provider → không tính, chờ `PROVIDER_RETRY_DELAY` (giữ giá trị của flow) rồi thử lại.
  - `attempts >= MAX_SOURCE_ATTEMPTS (3)` → cách ly.
  - `quarantined_sources()` cho Admin: tính lại theo quy tắc trên. `release(path)`: không xóa Task. Ghi `(path, released_at_ms)` vào bảng `autoflow_released_sources`, tạo bằng migration mới `0151_autoflow_released_sources.sql` (`0150` đã lên `main` ở ticket 25a nên không sửa).
- Quét `sources/`: gộp `sources_watch.rs` (đã bỏ phần quét `wiki/` ở ticket 25) vào `autoflow/watch.rs`, đổi sang `wiki`. Khi snapshot đổi: `wiki.notice_external(paths)`, ghi thời điểm đổi (cho bước chờ ổn định), rồi `notify` vòng auto-flow. Không gọi `sync_index()` toàn vault.
- Tool `add_to_sources`, `anydoc_save_to_sources`, `yt_fetch_transcript` gọi `notify` sau khi ghi source: nối callback `on_source_saved` của ticket 25a vào vòng auto-flow. Source ghi qua tool (không phải chép tay) không cần chờ ổn định: tool truyền đường dẫn vào vòng, vòng bỏ qua `SOURCES_SETTLE` cho đường dẫn đó.
- Admin knowledge `processing.rs`: nối lại `quarantined_sources`/`release_quarantined_source` với `autoflow`.
- Prompt (prompt sản phẩm, thuộc server): file `crates/vela-server/prompts/autoflow_ingest.md` và `autoflow_synthesis.md`, nhúng `include_str!`, `autoflow/prompt.rs` điền chỗ trống. Nội dung lấy từ những gì `WIKI_ROOT_PROMPT` (Case 1, Case 2) yêu cầu root truyền cho ingestor/curator, cộng phần dữ liệu của `plan_next_autoflow`. Viết cho người nhận là chính `wiki_ingestor`/`wiki_curator`, không phải dispatcher. Grep marker `[AUTO-FLOW: NEW SOURCES DETECTED]`, `[AUTO-FLOW: WIKI LINT]`: nếu không còn nơi nào đọc thì bỏ; prompt `wiki_root` bỏ Case 1/Case 2 (thêm hash bản cũ vào danh sách bản mặc định cũ, theo ticket 21).
- `prompt_tool_contract` (ticket 21) quét cả hai file prompt mới.
- Hằng của server, không thêm config: `SOURCES_POLL_INTERVAL = 30s`, `SOURCES_SETTLE = 30s`, `MAX_SOURCE_ATTEMPTS = 3`, `RECENT_INGESTED_CONTEXT = 10`.

## Test

- Dùng `orchestrator::test_support::{ScriptedGateway, FakeClock}` + `wiki` trên tempdir + ledger trên SQLite tạm, `tokio::time::pause`.
- Chuyển kịch bản auto-flow từ các file test flow trong bảng. Test kiểm tra chạy theo lô (`autoflow_batch_size`, đổ lỗi cho source đầu lô) không còn nghĩa: ghi tên vào Comments.
- Thêm:
  - `new_source_creates_one_ingest_task_with_dedupe_key` (agent gốc là `wiki_ingestor`, `source = Autoflow`).
  - `many_sources_run_one_task_at_a_time_in_path_order` (thêm 5 file cùng lúc → 5 Task tuần tự, không bao giờ có hai Task auto-flow cùng chạy).
  - `copy_in_progress_waits_for_settle` (snapshot còn đổi → chưa tạo Task).
  - `tool_saved_source_skips_settle`.
  - `running_non_wiki_task_does_not_block_ingest` (Task tay `daily_root` nguồn `Api` đang chạy, có source mới đã ổn định → tạo Task ingest ngay).
  - `voice_and_autoflow_tasks_do_not_block_ingest`.
  - `manual_wiki_task_blocks_ingest_without_cap` (Task tay agent gốc `wiki_root`, nguồn `Api`, đang chạy; `tokio::time::advance` qua vài giờ → vẫn chưa tạo Task ingest; Task tay xong → tạo).
  - `all_mode_wiki_agents_hidden_from_task_create_enum`.
  - `ingest_prompt_lists_recent_same_topic_sources`.
  - `completed_but_still_pending_counts_attempt`.
  - `synthesis_runs_only_when_queue_empty` (Task `wiki_curator` chỉ sau khi hết source pending).
  - `restart_resumes_waiting_on_existing_task` (dựng lại `AutoFlow` khi Task đang chạy → không tạo Task thứ hai).
  - `provider_failure_does_not_count_attempt`.
  - `three_failures_quarantine_source`.
  - `editing_source_releases_quarantine` (đổi mtime sau lần lỗi cuối).
  - `admin_release_clears_quarantine`.
  - `deferred_video_is_skipped`.
  - `unchanged_vault_signature_skips_synthesis`.
  - `failed_synthesis_waits_for_vault_change` (Task `wiki_curator` lỗi không phải provider → không tạo lại; ghi một trang → tạo lại).
  - `synthesis_provider_failure_retries_after_delay`.
  - `shutdown_stops_loop`.

## Acceptance

- [ ] Test trên xanh: `scripts/agent-test.sh targeted autoflow vela-server`.
- [ ] Không có bảng hay cột nào lưu `task_id` trong ledger của server.
- [ ] `scripts/agent-test.sh full` xanh trên nhánh tích hợp.
- [ ] Kiểm tra cuối của spec ([Kiểm tra cuối](../spec.md#kiểm-tra-cuối-sau-ticket-26)) đều đạt.
- [ ] Chạy server local trên thư mục `data/` tạm: chép 3 file `.md` cùng lúc vào `sources/` → sau khoảng 30s có 3 Task `wiki_ingestor` lần lượt (`dedupe_key = ingest:sources/...`), trang wiki được tạo, sau đó một Task `wiki_curator`. Ghi kết quả vào Comments.
- [ ] Merge `feat/orchestrator-crate-switch` vào `main` (theo quy trình PR của repo).

## Comments

- `services/task_flow/autoflow/`: `mod.rs` (`AutoFlow::spawn` → `AutoFlowHandle`; `Shared` giữ `notify`, thời điểm `sources/` đổi và các đường dẫn tool vừa lưu), `cycle.rs` (vòng chính; `loop` là từ khóa Rust nên không đặt `loop.rs`), `plan.rs`, `attempts.rs`, `signature.rs`, `prompt.rs`, `watch.rs` (gộp từ `sources_watch.rs`). Prompt ở `prompts/autoflow_ingest.md`, `autoflow_synthesis.md`. Migration `0151_autoflow_released_sources.sql`: bảng chỉ có `(source_rel_path, released_at_ms)`, không có `task_id`.
- Không chờ Task thu thập: không chuyển `has_active_source_writer`, `autoflow_collection_wait_max`, `cycle_started` của flow (ADR 0167 mục 6, D9 mục 5). Chỉ `is_wiki_task` (nguồn `Autoflow` hoặc agent gốc trong `WIKI_WRITER_AGENTS`, nay `wiki_agents.rs` đã thêm vế nguồn) làm vòng chờ, không giới hạn thời gian.
- Test của flow không chuyển vì hết nghĩa: chạy theo lô (`autoflow_batch_size`) và đổ lỗi cho source đầu lô (`collection_batch.rs`, phần lô của `autoflow_and_toolkit.rs`), `source_ingest_attempts` (ledger lần thử), chữ ký so sánh qua nhiều chặng của một lô, `plan_next_autoflow` cắt `max_sources`.
- Khác ticket, có chủ đích:
  - Đếm lần thử tính mọi Task kết thúc không phải `Completed` và không phải lỗi provider (`Failed`, `Cancelled`, `Interrupted`, `Stopped`), không chỉ `Failed`. Nếu không, hủy Task từ Admin làm vòng tạo lại Task mãi.
  - Tối đa 16 Task tổng hợp liên tiếp trong một lượt (giữ `MAX_AUTOFLOW_STAGES_PER_CYCLE` của flow) để curator không hội tụ không chạy vô hạn.
  - Lỗi provider giữ cả vòng (ingest lẫn tổng hợp) tới hết `PROVIDER_RETRY_DELAY = 30 phút`, không chỉ source đó; hết hạn thì xóa chữ ký.
  - Chữ ký gồm cả danh sách cách ly và deferred, nên "danh sách đổi → xóa chữ ký" là kết quả của so sánh chữ ký, không cần mã riêng.
  - `submit_wiki_source_analysis` (Admin "ingest ngay") tạo đúng Task của vòng (`ingest_request`, `wiki_ingestor`, `dedupe_key = ingest:<path>`), vẫn trả Task wiki đang chạy nếu có (nay theo `is_wiki_task`).
  - `voice_and_autoflow_tasks_do_not_block_ingest` đổi tên thành `voice_and_collector_tasks_do_not_block_ingest`: Task nguồn `Autoflow` là Task wiki nên vòng phải chờ nó (D6); phần không chặn là Task Voice và Task `source_collector`.
- Test: `scripts/agent-test.sh targeted autoflow vela-server` xanh 30 ca (ngoài ledger/watch có sẵn). Test có đồng hồ dừng (`Fx::paused`) mở DB và orchestrator **trước** `tokio::time::pause()` vì pool sqlx hết hạn khi đồng hồ nhảy lúc kết nối; chờ bằng `spin` (giữ runtime bận) và tiến thời gian bằng `elapse` từng bước 30s. Ngân sách chạy của Task `Api` là 2h (+10 phút dự phòng), nên "chờ vài giờ" kiểm tra ở mốc 2h02, vượt mức 2h cũ của flow.
- Tác động khác: `wiki_ingestor`/`wiki_curator` sang `AgentMode::All` (`required_job_skills` nạp cho mọi agent không phải `Primary`); `wiki_root.md` bỏ Case 1/Case 2 và thêm hash bản mới vào `OLD_DEFAULT_PROMPTS`; marker `[AUTO-FLOW: …]` không còn nơi nào đọc hay ghi.
- Sau review (2026-12-07): spec D9.6, D9.7, D9.9 và ADR 0167 mục 7 sửa theo các điểm "Khác ticket" ở trên. Bỏ lần `lint()` sau Task trong `cycle.rs` (kết quả chỉ ghi log; lần thử đã tính ở bước lập kế hoạch kế tiếp). `quarantined_sources` loại source deferred như `plan.rs`. `Shared::retain_saved` bỏ đường dẫn tool đã lưu khi source không còn pending.
- Chạy local (2026-12-07, `config.toml` bản sao: vault tạm `data/wiki-vault-test`, `wiki.sync` tắt; `data/orchestrator-store`, `tasks-store`, `voice_agent.db` cũ đã xóa, có backup): server khởi động, migration `orchestrator.db` mới tạo. Chép 3 file vào `sources/ai/` lúc 13:12:44 → 13:13:03 (~20s) vòng tạo Task `wiki_ingestor` `ingest:sources/ai/test-1.md`. **Chưa đạt acceptance**: gateway LLM `localhost:20128` không chạy nên Task lỗi `PROVIDER_RATE_LIMITED` (đúng thiết kế: không tính lần thử, chờ retry); chưa thấy 3 Task tuần tự, trang wiki, hay Task `wiki_curator`. Task 1 và 2 bị `cancelled` ngay khi Task kế được tạo; nguyên nhân chưa rõ (server không gọi cancel nào), một file `sources/01-a-z-guide-intro--….md` xuất hiện lúc 13:13:33 không do thao tác của tôi. Cần chạy lại khi LLM sẵn sàng. `config.toml` còn `tasks_store_dir` (ticket 25 đã bỏ) gây lỗi parse.
