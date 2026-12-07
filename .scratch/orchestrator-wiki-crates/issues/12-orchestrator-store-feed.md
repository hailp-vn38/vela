# 12: `orchestrator`: module `store` (một DB, một owner lock) và `feed`

Status: resolved

**What to build:** Store SQLite duy nhất `orchestrator.db` với một migration `0001` cho phần agent, owner lock duy nhất, và feed sự kiện commit (`subscribe`, `snapshot`). Bảng Task thêm vào chính `0001` ở ticket 16/17.

Xem spec: [D1](../spec.md#d1-migration-0001-sửa-được-cho-tới-ticket-27). TK §3.1 (dòng `orchestrator.db`), §3.3 (SQLite local-substitutable), §4.1 (`store`, `feed`), §4.2 (một DB).

**Blocked by:** 11

## Nguồn

| Phần | Lấy từ `libs/orchestrator_agent_rs/` |
|---|---|
| Schema | `migrations/0001..0008` gộp thành một `0001` |
| Store | `src/store/*` (`recovery.rs` 984 dòng, `run.rs` 718 dòng, `admission.rs` 506 dòng: phải tách) |
| Owner lock | `src/owner_lock.rs` |
| Feed | `src/feed/*` |

## Chi tiết

- Dependency: `sqlx` (sqlite, runtime-tokio, migrate, macros nếu bản cũ dùng). Dùng version từ `[workspace.dependencies]` nhưng tự liệt kê feature nếu workspace bật thứ không cần.
- `crates/orchestrator/migrations/0001_init.sql`: schema cuối cùng sau `0001..0008` của orchestrator-agent, viết lại gọn (không chép từng `ALTER`). Bảng: `sessions`, `runs`, `messages`, `tool_invocations`, `tool_operations`, `llm_attempts`, `artifacts` và các bảng phụ bản cũ có (permissions, checkpoint, …). Liệt kê bảng cuối cùng vào Comments.
- Đường dẫn: `<store_dir>/orchestrator.db`, khóa `<store_dir>/owner.lock`. `OrchestratorConfig::new(store_dir)` là đầu vào duy nhất. Tạo thư mục nếu thiếu.
- Owner lock: process thứ hai mở cùng `store_dir` → lỗi `OwnerLocked` ngay khi build, không chờ.
- Không có code phát hiện hay chuyển đổi schema cũ (TK §2 quyết định 2). DB có `_sqlx_migrations` lạ → lỗi migrate bình thường của sqlx là đủ.
- `feed`: `ExecutionEvent`, `FeedItem`, `Subscription` (broadcast có giới hạn, `ResyncRequired` khi tụt), redaction, progress throttling. Sự kiện chỉ phát **sau** commit. Ticket 16 sẽ thêm biến thể sự kiện Task vào cùng feed (thay `event_bus` của flow), nên để enum mở rộng được.
- Mọi hàm store là `pub(crate)`.

## Test

- Chuyển `src/store/tests.rs`, `src/feed/tests.rs` và các test owner lock, migrate của orchestrator-agent sang `crates/orchestrator/src/store/tests/`, `feed/tests.rs`.
- Test đụng supervisor/run để lại cho ticket 13/14.

## Acceptance

- [x] `second_owner_is_rejected`: mở hai store cùng thư mục → cái sau lỗi `OwnerLocked`.
- [x] `fresh_store_applies_single_migration`: DB mới có đúng một dòng trong `_sqlx_migrations`.
- [x] `events_publish_after_commit`: transaction rollback thì không có sự kiện.
- [x] Không file nào trong `crates/orchestrator/src/store/` quá 400 dòng.
- [x] `scripts/agent-test.sh package orchestrator` xanh.

## Comments

- Dependency thêm: `sqlx 0.8` (`default-features = false`, features `runtime-tokio-rustls`, `sqlite`, `macros`, `migrate`; không dùng bản workspace vì nó bật thứ không cần), `tokio` khai trực tiếp (`sync`, `time`, `rt`, `macros`, `fs`, `io-util`), `uuid` (`v4`); dev: `tempfile` và chính `orchestrator` với feature `test-support` (để `scripts/agent-test.sh package orchestrator` chạy cả `tests/store_contract.rs`).
- Bảng cuối của `0001_init.sql`: `agent_runs`, `artifacts`, `llm_attempts`, `messages`, `sessions`, `tool_invocations`, `tool_operations` (cộng `_sqlx_migrations` do sqlx). Permissions là cột `sessions.permissions_json`, không có bảng riêng. Bảng Task thêm ở ticket 16/17.
- Lỗi owner lock là `ErrorCode::StoreAlreadyOwned` (tên cũ, giữ nguyên) tương ứng `OwnerLocked` trong ticket.
- Test acceptance nằm ở `crates/orchestrator/tests/store_contract.rs` (qua `test_support::{StoreProbe, EmitterProbe, FeedProbe}`) vì store là `pub(crate)`. `events_publish_after_commit`: rollback thì `Emitter` không phát, commit thì có `FeedItem::Event`.
- Store: file lớn nhất `store/recovery/mod.rs` 396 dòng; mọi hàm store `pub(crate)`; không có `mod tests {}` inline.
- Test cũ bị bỏ: test supervisor/run/recovery theo luồng chạy (để ticket 13/14); test migrate từng bước `0001..0008` vì chỉ còn một migration, thay bằng `fresh_store_applies_single_migration` và `migration_runs_from_empty_db_and_is_rerunnable`; không có test chuyển đổi schema cũ (TK §2 quyết định 2).

