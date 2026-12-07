# 25-4: Server: gỡ 3 lib, dọn code chết, sửa test, chạy thử local

Status: done

Tách từ ticket 25 (nhánh `feat/orchestrator-crate-switch`, không merge `main` trước ticket 26).

**Blocked by:** 25-3

## Phạm vi
- Gỡ `orchestrator-agent`, `orchestrator-flow`, `llm-wiki-rs` khỏi `Cargo.toml` gốc và server; log target (`sanitize.rs`); test dùng `orchestrator::test_support`; test auto-flow cũ ghi chuyển ticket 26.

## Acceptance
- Như Acceptance của ticket 25 (grep sạch, `cargo tree` sạch, `agent-test.sh full` xanh, chạy local trên `data/` tạm, ghi Comments).

## Comments

- Gỡ xong 3 lib: `grep -rnE "orchestrator_agent_rs|orchestrator_flow_rs|llm_wiki|TaskManager|WikiAutoFlowBinding|tasks_store_dir" crates/` rỗng; `cargo tree -p vela-server` không còn 3 lib.
- Test port sang `Orchestrator` + `ScriptedGateway` / `mock_gateway` và `wiki::Wiki`. Test mới: `tests_projection*.rs` (projection, catalog, events), `tests_recipe.rs` (recipe HTTP với yt-dlp giả), `tests_task_flow.rs` (Admin tạo Task → detail/history; reminder qua `call_raw` vào `schedules().list`).
- Chuyển ticket 26 (không `#[ignore]`, đã xóa vì code cũ không còn): `explicit_source_ingest_clears_video_deferral_when_path_was_never_recorded` (ledger chỉ xóa theo `source_rel_path`), các test dựng auto-flow prompt trong charts. Bỏ `normalized_wiki_host_tool_preserves_inner_tool_timeout` (wrapper không còn) và pin version `orchestrator-agent` trong `closer_tests`.
- Khác biệt hành vi đã xử lý: resume Task không ở `Waiting` trả 409 `invalid_state` (check ở handler); list job gắn `recipe` cho Task `recipe_*`; `collect.rs` đọc `detail_sink` cho lỗi giữa stream; `wiki_root.md` bỏ tên lib, thêm hash vào `OLD_DEFAULT_PROMPTS`. Usage thiếu giờ là ước lượng; lỗi provider được crate làm sạch.
- `agent-test.sh full`: PASS. `vad_capture::a_reset_disarms...` từng flaky khi chạy song song, pass khi chạy riêng và trong lượt full.
- Chạy local (config mẫu, `data/` tạm, LLM giả): server lên, đổi mật khẩu admin, `POST /jobs` → `succeeded` với kết quả "Local run OK.", `events` 200, list `total` 1, log không panic.
