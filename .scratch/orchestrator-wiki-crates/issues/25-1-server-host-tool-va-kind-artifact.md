# 25-1: Server: tool về orchestrator::HostTool, dựng lại kind artifact

Status: ready-for-agent

Tách từ ticket 25 (nhánh `feat/orchestrator-crate-switch`, không merge `main` trước ticket 26).

**Blocked by:** 20, 25a

## Phạm vi
- Hợp nhất `tools/host_new.rs` vào `tools/host.rs`; đổi mọi tool (media, web, report, charts, fetch_rendered, memory_tools, muse_task/tool) sang `orchestrator::*`.
- `slugify` → `wiki::slugify`; `get_attr` dùng bản trong `tools/web/parser`.
- Dựng `TaskArtifactKind` (report/image/video/audio/document/data/other, `parse`, `as_str`, `from_mime_and_name`) trong server (projection), vì `ArtifactRef` chỉ có mime + role.
- Chuyển `normalize_media_markdown_links` sang server (dùng ở projection, bỏ khỏi `report/create.rs`).

## Acceptance
- [ ] Tool server không còn import lib cũ; test mức tool xanh.

## Comments

- Thêm `task_flow/artifact_kind.rs` (`TaskArtifactKind`) và `task_flow/media_links.rs` (`normalize_media_markdown_links`, chép từ `llm-wiki-rs-0.2.3`). Tool đã đổi sang `orchestrator`/`wiki`; không còn lỗi resolve trong `tools/`, `charts/`, `fetch_rendered`, `memory_tools`.
- Chưa chạy được test mức tool: runtime cũ còn đăng ký tool bằng trait cũ nên crate chưa build tới khi xong 25-2. Thay đổi 25-1 nằm chung working tree với đổi import toàn server và gỡ 3 lib khỏi `Cargo.toml` (chưa commit).
