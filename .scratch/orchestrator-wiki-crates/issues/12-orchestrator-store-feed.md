# 12: `orchestrator`: module `store` (một DB, một owner lock) và `feed`

Status: ready-for-agent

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

- [ ] `second_owner_is_rejected`: mở hai store cùng thư mục → cái sau lỗi `OwnerLocked`.
- [ ] `fresh_store_applies_single_migration`: DB mới có đúng một dòng trong `_sqlx_migrations`.
- [ ] `events_publish_after_commit`: transaction rollback thì không có sự kiện.
- [ ] Không file nào trong `crates/orchestrator/src/store/` quá 400 dòng.
- [ ] `scripts/agent-test.sh package orchestrator` xanh.

## Comments
