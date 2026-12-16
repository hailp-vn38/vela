# Gỡ bỏ Muse khỏi project

Status: ready-for-agent

## Problem Statement

Muse AI là một vendor của LLM Gateway (cookie `hatch_*`, bootstrap qua Browser CDP, transport VM riêng với Noise/x25519). Chỉ Muse cài đặt một số trait, tool và sub-agent:

- Trait `AgentTaskProvider` và `DurableMediaProvider` (`providers/llm/mod.rs`): `GatewayLlmProvider` chỉ trả về chúng khi backend là Muse.
- Host tool `muse_task` và sub-agent `cloud_worker`. Sub-agent này chỉ được cấp `muse_task` + `artifact_read`.
- `BrowserRole::Trusted` của crate `browser`: chỉ `vendors/muse/browser_bootstrap.rs` dùng.
- Vòng đời job session ở `task_flow/mod.rs` (restore, release, idle sweep, `SubagentMuseCloser`).

Project không dùng Muse nữa. Phần code và dữ liệu này phải gỡ cho sạch.

## Quyết định (đã chốt với người dùng, 2026-12-15)

1. **Xoá `cloud_worker`**: xoá spec, prompt, routing guidance và mục trên admin-web.
2. **Xoá các trait chỉ Muse dùng**: `AgentTaskProvider`, `DurableMediaProvider`, `BrowserRole::Trusted` cùng cấu hình `trusted`. Tạo video chỉ còn đường `provider.invoke`. Trait `MediaBackend` của orchestrator vẫn giữ `reconcile_submitting`/`resume_video`; phía vela-server sẽ trả `Unreadable` / `TOOL_OUTCOME_UNKNOWN` như với provider không durable hiện nay.
3. **Dữ liệu**: thêm một migration mới để xoá các dòng của Muse. Giữ nguyên migration cũ 0139/0140/0152. Giữ `'muse'` trong `CHECK (vendor IN …)`, vì sửa CHECK trên SQLite phải dựng lại bảng.
4. **Phạm vi**: repo `AI_Agent_Voice_rust` và repo `libs` (`orchestrator_task_rs`, `orchestrator_agent_rs` cùng hai bản `*-task-recipes-integration`).

## Giả định (chưa hỏi, sửa nếu sai)

- Giữ ADR và `.scratch/` cũ làm lịch sử. Viết ADR 0170 ghi lại việc gỡ Muse; ADR này thay thế 0134 và 0137 ở phần Muse.
- Xoá tài liệu sống chỉ nói về Muse: `docs/muse-task-*.md`, `docs/providers/muse-*.md`. Các tài liệu chung thì chỉ xoá đoạn nhắc Muse.
- Tool operation `muse_task:%` còn dở dang thì không resume. Vòng sweep 5 phút hiện có (`sweep_stale_tool_operations`) sẽ chuyển chúng sang `expired` khi quá `deadline_at`. Không thêm migration vào crate `orchestrator`, vì crate này dùng chung và không nên biết đến `muse_task`.
- Settings của agent nằm trong file `agent_settings.json`, không nằm trong DB. `cloud_worker` và `muse_task` còn trong file này thì resolution bỏ qua (ticket 01). Migration SQL không đụng tới file này.
- Giữ nguyên cột và API của orchestrator chỉ Muse dùng (`remote_session_id`, `remote_deleted_at`, `mark_remote_deleted`). Đợt này không xoá chúng.
- Crate `browser` vẫn giữ lại vì news và `fetch_rendered` còn dùng. Crate `llm-gateway` thì bỏ dependency `browser`.

## Thứ tự và phụ thuộc

Xoá dữ liệu trước, rồi gỡ code từ ngoài vào trong, để mỗi ticket build và test được độc lập:

```
03 migration dữ liệu ──► 01 muse_task + cloud_worker ──► 02 MuseProvider + trait ──► 04 vendor trong llm-gateway ──► 05 BrowserRole::Trusted
                                                                                                                └─► 06 admin-web
07 libs (độc lập)      08 tài liệu (sau 01–06)      09 kiểm tra cuối (sau tất cả)
```

Ticket 03 làm đầu tiên. Migration chỉ xoá dữ liệu, nên chạy được khi code Muse vẫn còn. Nếu làm 02 trước 03, provider `pool:muse` còn trong DB sẽ không còn backend. Sau 04, `GatewayVendor::parse("muse")` trả `None`; nếu DB vẫn còn dòng `muse` thì phần load catalog/tài khoản sẽ gặp vendor lạ.

## Tiêu chí hoàn thành

- `git grep -i muse` trong `AI_Agent_Voice_rust` và trong từng repo con của `libs` (mỗi thư mục con là một git repo riêng) chỉ còn ở: migration cũ (0139/0140/0152), migration xoá dữ liệu mới, ADR, `.scratch/` lịch sử, CHECK constraint và test hồi quy cần dữ liệu Muse cũ (test của migration 0155, bước bỏ dòng legacy `pool:muse`, và settings cũ còn `muse_task`). Bổ sung 2026-12-16 khi kiểm tra cuối.
- `scripts/agent-test.sh` chạy toàn workspace đều pass; build admin-web và test pass.
- Một DB thật có dữ liệu Muse khởi động được sau migration. Không còn tài khoản, model hay provider Muse, và cũng không còn sub-agent `cloud_worker`.
