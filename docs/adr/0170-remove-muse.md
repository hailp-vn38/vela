# ADR 0170 — Gỡ bỏ Muse khỏi project

Status: Accepted, 2026-12-15.
Extends: [ADR 0169](0169-llm-gateway-crate-and-single-provider.md): vendor `mu` và mục 8 về Muse không còn hiệu lực.
Supersedes: phần Muse của [ADR 0134](0134-resumable-tool-operations-and-job-muse-sessions.md) và [ADR 0137](0137-subagent-owned-muse-task-sessions.md). Phần không liên quan Muse của hai ADR này vẫn có hiệu lực.

## Context

Muse AI là một vendor của LLM Gateway. Vendor này đăng nhập bằng cookie phiên `hatch_*` (dán tay, bootstrap qua Browser CDP) và dùng transport VM riêng với Noise/x25519. Chỉ Muse dùng các phần sau:

- Trait `AgentTaskProvider` và `DurableMediaProvider` trong `providers/llm/mod.rs`.
- Host tool `muse_task`, sub-agent `cloud_worker` và vòng đời phiên Muse trong `task_flow` (restore, release, idle sweep, `SubagentMuseCloser`).
- `BrowserRole::Trusted` của crate `browser`, chỉ `vendors/muse/browser_bootstrap.rs` dùng.
- Luồng đăng nhập bằng cookie (`OAuthLoginMode::CookiePaste`) và route `cookie-import`.

Project không còn dùng Muse. Code và dữ liệu của Muse phải gỡ cho sạch, để không còn `[browser.trusted]`, `cloud_worker` hay vendor `muse` trong cấu hình và DB.

## Decision

1. **Xoá `cloud_worker`**: spec, prompt, routing guidance của `daily_root` và mục trên Admin.
2. **Xoá các trait và cấu hình chỉ Muse dùng**: `AgentTaskProvider`, `DurableMediaProvider`, `BrowserRole::Trusted` và cấu hình `[browser.trusted]`. Tạo video chỉ còn đường `provider.invoke`. Trait `MediaBackend` của orchestrator giữ `reconcile_submitting` và `resume_video`; phía vela-server trả `Unreadable` và `TOOL_OUTCOME_UNKNOWN`, như provider không durable hiện nay.
3. **Dữ liệu**: migration mới `0155_remove_muse.sql` xoá provider, binding, alias, model và account của Muse. Giữ nguyên migration 0139, 0140, 0152. Giữ `'muse'` trong `CHECK (vendor IN …)`, vì sửa CHECK trên SQLite phải dựng lại bảng.
4. **Phạm vi**: repo `AI_Agent_Voice_rust` và repo `libs` (`orchestrator_task_rs`, `orchestrator_agent_rs` và hai bản `*-task-recipes-integration`). Crate `browser` giữ lại vì news và `fetch_rendered` còn dùng; crate `llm-gateway` bỏ dependency `browser`.

## Consequences

- `[browser.trusted]` trong `config.toml` làm server không khởi động được (`deny_unknown_fields`). Phải xoá mục này trước khi nâng cấp.
- `cloud_worker` và `muse_task` còn trong `agent_settings.json` bị bỏ qua khi đọc. Migration SQL không đụng file này.
- Tool operation `muse_task:%` đang dở không được resume. Vòng quét 5 phút hiện có chuyển chúng sang `expired` khi quá `deadline_at`. Không thêm migration vào crate `orchestrator`, vì crate này dùng chung và không biết `muse_task`.
- Migration 0155 không xoá lịch sử usage: `llm_usage_hourly` và `inference_api_usage_hourly` còn dòng có model `mu/…`.
- Cột và API của orchestrator chỉ Muse dùng (`remote_session_id`, `remote_deleted_at`, `mark_remote_deleted`) được giữ lại; đợt này chưa xoá.
- Vendor `muse` không còn: `GatewayVendor::parse("muse")` trả `None`, route `cookie-import` đã gỡ, và project không còn chỗ nào đăng nhập bằng cookie.
- ADR cũ và `.scratch/` giữ nguyên làm lịch sử, nên `git grep -i muse` vẫn có kết quả trong đó.
