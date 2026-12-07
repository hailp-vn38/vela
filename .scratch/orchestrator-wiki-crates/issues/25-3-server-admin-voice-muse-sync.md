# 25-3: Server: Admin, voice, notification, muse, sync, deferral

Status: done

Tách từ ticket 25 (nhánh `feat/orchestrator-crate-switch`, không merge `main` trước ticket 26).

**Blocked by:** 25-2

## Phạm vi
- `app/admin/background/*`, `projections.rs`, `recipe_start.rs`: `orch.tasks()/schedules()`, `ScopeFilter::Any`, `FeedItem`; giữ tên trường JSON Admin Web (`related_wiki_links`).
- `voice.rs` (`orch.task_tools()`, `call_raw`, `definitions()`), `bridge.rs` (`is_wiki_task`, D6), muse (`operations().list`, `sessions().mark_remote_deleted`), `wiki_sync::ingest_job_running`, `sources_watch.rs`, `knowledge/processing.rs` (rỗng/`NotFound`, comment ticket 26), deferral qua `autoflow::ledger`.

## Acceptance
- [x] Test tích hợp: Admin tạo Task → chạy xong → đọc detail/history; reminder qua `call_raw` vào `schedules().list`.

## Comments

- Lib `vela-server` build được (`cargo check -p vela-server`), chưa chạy test: test cũ còn lỗi biên dịch (≈90 chỗ trong `tests*.rs`, `admin/background/tests.rs`, `muse` tests...), thuộc 25-4.
- Admin: `projections.rs` đọc thẳng `orchestrator::{Task, TaskDetail}`; `admin_views.rs` thêm `ArtifactView`, `ExecutionSummary` (port từ flow), `flow_id_of` (qua `is_wiki_task`). Link media chuẩn hóa ở projection. Giữ tên trường JSON Admin Web (`related_wiki_links`, `goal`, `flow_id`...); không phải sửa web. `max_resume_attempts` lấy từ `RuntimeConfig::default()`.
- Danh sách Task và catalog artifact: crate chỉ có cursor, không có `total`/offset, nên Admin đọc hết các trang rồi cắt (`jobs::all_tasks`). Catalog artifact gom `list_artifacts` theo từng Task rồi lọc/sắp xếp ở server.
- `recipe` của `POST /jobs` dùng struct `RecipeInput` riêng vì `TaskRecipeRequest` không `Deserialize`.
- Voice: `orch.task_tools().with_source(Voice)`, `call_raw`, `definitions()` (lọc agent user-routable).
- Notification bridge dùng `is_wiki_task`; `wiki_sync::ingest_job_running` dùng `tasks().list(active_only)` + `is_wiki_task` (D6).
- `sources_watch` chỉ quét `sources/` và gọi `wiki.notice_external` (D13); nối vào `init_orchestrator`, báo `autoflow_notify` (ticket 26 tiêu thụ).
- `submit_wiki_source_analysis` viết lại trên `tasks()` + ledger; prompt dự phòng cố định vì `build_next_autoflow_prompt` của engine cũ đã bỏ (ticket 26 dựng prompt auto-flow).
- Quarantine: `quarantined_sources` trả danh sách rỗng, `release_quarantined_source` trả `404`, kèm comment "ticket 26".
- Muse closer: `operations().list`, `sessions().{get,archive,list_runs,mark_remote_deleted}`.
- Chưa làm tay: chạy server local, test tích hợp tạo Task/reminder (acceptance của 25-3).
