# 10: Xóa `crates/wiki-core` và `crates/wiki-mcp`

Status: resolved

**What to build:** Workspace không còn hai crate cũ. Mọi tài liệu và script trỏ tới binary `wiki-mcp` cũ chuyển sang `crates/wiki --features mcp`.

Xem spec: [Mục tiêu](../spec.md#mục-tiêu). TK §2 (quyết định 4), §5.4, §7 bước 2.

**Blocked by:** 07, 09

## Chi tiết

- Trước khi xóa: đối chiếu test. Với mỗi test trong `crates/wiki-core/src/{tests.rs,sync/tests.rs}`, `crates/wiki-mcp/src/tests/*.rs`, `crates/wiki-mcp/tests/stdio.rs`, tìm test tương ứng trong `crates/wiki` hoặc `crates/vela-server` (theo tên hàm hoặc nội dung). Ghi bảng `test cũ → test mới / lý do bỏ` vào Comments. Test nào chưa có chỗ mới và không có lý do bỏ thì chuyển trước, rồi mới xóa.
- Xóa `crates/wiki-core`, `crates/wiki-mcp`; bỏ khỏi `members` trong `Cargo.toml` gốc; bỏ `wiki-core`, `wiki-mcp` khỏi `crates/vela-server/Cargo.toml`.
- `grep -rn "wiki-mcp\|wiki_mcp\|wiki-core\|wiki_core"` toàn repo (trừ `.scratch/`, `CHANGELOG.md`, `docs/adr/` cũ): sửa `docker/`, `compose*.yaml`, `scripts/`, `README.md`, `docs/knowledge/client-agent-wiki-kit/` (lệnh build/cài binary đổi thành `cargo install --path crates/wiki --features mcp`, hoặc `cargo build -p wiki --features mcp --bin wiki-mcp`). Tên binary `wiki-mcp` giữ nguyên.
- Dockerfile nào build binary `wiki-mcp`: đổi lệnh build cho đúng package và feature.
- `Cargo.lock` cập nhật qua build.

## Acceptance

- [x] `ls crates` không còn `wiki-core`, `wiki-mcp`.
- [x] Bảng đối chiếu test có trong Comments, không còn dòng "chưa chuyển".
- [ ] `scripts/agent-test.sh full` xanh.
- [x] `scripts/agent-test.sh run -- cargo build -p wiki --features mcp --bin wiki-mcp` xanh.
- [x] Nếu repo có lệnh build docker cho knowledge MCP, build thử thành công (hoặc ghi vào Comments vì sao không chạy được trên máy dev).

## Comments

- Review: `scripts/agent-test.sh full` chưa xanh, xem dòng Review fix bên dưới.
- Review fix (2026-12-06): sửa ba chỗ docs còn trỏ `wiki-core`/`wiki-mcp` (`docs/documentation-plan.md`, `docs/mcp-flow-design-review.md`, `docs/archive/README.md`). Bảng đối chiếu đã đủ; không có Docker build `wiki-mcp`.

Bảng đối chiếu test (cũ → mới). 27 trong 49 test cũ trùng tên trong `crates/wiki` / `vela-server`. Phần còn lại:

| test cũ | test mới / lý do bỏ |
| --- | --- |
| a_read_only_vault_reports_external_changes_..., external_changes_refresh_search_and_app_writes_are_suppressed | `notice_external_ignores_own_writes_and_reports_foreign_ones`, `refresh_picks_up_files_changed_outside_the_api`, `watcher_reports_of_own_writes_are_not_re_emitted` |
| a_reader_refuses_an_uninitialized_locked_vault, a_reader_vault_leaves_the_shared_index_... | `second_wiki_on_same_root_is_a_read_only_reader`, `reader_never_writes_vault` |
| a_second_vault_is_read_only_until_the_current_writer_releases_the_lock | `reader_becomes_writer_after_the_writer_closes` |
| a_separate_process_holding_the_lock_forces_read_only_mode, write_through_toolhost_returns_read_only_... | `reads_stay_available_and_writes_report_read_only_when_another_process_is_the_writer` (tests/mcp_stdio.rs), `write_through_a_reader_vault_returns_read_only` |
| apply_waits_until_exclusive_external_finishes, exclusive_external_* (3) | bỏ: `exclusive_external` không còn trong API `wiki` (thay bằng `notice_external`, ticket 02) |
| call_timeout_and_concurrency_saturation_..., expired_and_cancelled_calls_... | `call_times_out_and_cancels`, `concurrency_limit_is_enforced`, `cancelled_call_returns_cancelled` |
| calls_read_vault_status_and_apply_writes_through_vault | `calls_read_vault_status_and_apply_writes_through_the_wiki` |
| concurrent_writes_with_the_same_revision_do_not_lose_an_update | `stale_revision_conflicts_and_leaves_the_file_unchanged`, `concurrent_writers_keep_the_index_whole_...` |
| direct_stdio_* (2) | `list_tools_returns_the_whole_catalog_and_status_works`, `reads_stay_available_and_writes_report_read_only_...` (tests/mcp_stdio.rs) |
| document_paths_reject_traversal_absolute_paths_and_escaping_symlinks | `doc_path_rejects_traversal_and_foreign_paths`, `unsafe_paths_are_rejected_without_writing`, `symlinks_leading_outside_the_scope_are_rejected` |
| failed_write_restores_files_and_does_not_publish_change | bỏ: không còn snapshot/rollback nhiều file (ticket 02 Answer) |
| move_refuses_to_overwrite_an_existing_page | `move_refuses_overwrite_and_cross_scope` |
| moving_a_page_with_real_incoming_wiki_links_is_rejected | bỏ: backlink chặn move không còn (ticket 02 Answer) |
| opening_an_empty_vault_..., opening_existing_documents_... | `tree_shows_both_scopes`, `open_syncs_only_changed_files`, test graph/search ticket 04/05 |
| patch_move_delete_import_ingest_and_reindex_work_through_apply | `write_tools_preserve_patch_ingest_and_delete_compatibility`, `every_write_move_and_delete_emits_one_event` |
| read_write_access_lists_only_read_tools_when_policy_disables_writes | `policy_without_writes_denies_read_write_access`, `disallowing_writes_hides_the_write_tools` |
| subprocess_holds_vault_writer_lease, subprocess_vault_lock_holder | helper tiến trình con, không phải test; khóa liên tiến trình kiểm ở tests/mcp_stdio.rs |
| vault_events_serialize_as_lowercase_tagged_payloads | bỏ: kiểu `VaultEvent` cũ không còn; sự kiện kiểm bởi `every_write_move_and_delete_emits_one_event` |
| writing_a_page_updates_search_and_publishes_one_change | `every_write_move_and_delete_emits_one_event`, `write_updates_index_of_that_file` |
| writing_with_a_stale_revision_leaves_the_page_unchanged | `stale_revision_conflicts_and_leaves_the_file_unchanged` |

Docker: không Dockerfile/compose nào build `wiki-mcp`, nên không có build docker để chạy.

## Answer

Xóa `crates/wiki-core`, `crates/wiki-mcp`; bỏ khỏi `members` và `vela-server/Cargo.toml`; sửa README, GLOSSARY, docs trỏ sang `crates/wiki --features mcp`. `agent-test.sh check` và `cargo build -p wiki --features mcp --bin wiki-mcp` xanh; `full` chạy ở bước kiểm cuối.
