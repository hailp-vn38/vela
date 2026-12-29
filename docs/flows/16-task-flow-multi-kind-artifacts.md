# Flow 16 — Background Task và Multi-Kind Task Artifacts

Cập nhật: 2026-11-01. Quyết định nền tảng: [ADR 0194](../adr/0194-background-tasks-orchestrator.md). Web timeline: [Flow 09](09-agent-job-web-timeline.md).

## Khởi tạo và thực thi

`crates/vela-server/src/services/task_flow/mod.rs` dựng `Orchestrator` (crate `orchestrator`) với các HostTool và vòng Auto-Flow của Wiki. Orchestrator sở hữu Task, Session, Run và Tool Invocation trong `orchestrator.db`, giữ `owner.lock` để chỉ một process dùng thư mục đó; công việc tiếp tục độc lập với Voice Session hay request Admin đã tạo nó.

- `daily_root` nhận công việc người dùng và điều phối Sub-Agent theo catalog/cấu hình đang có.
- `wiki_root` xử lý Wiki Auto-Flow khi có Markdown mới trong `sources/`.
- Voice tra Wiki ngay trong lượt bằng hai builtin chỉ đọc `server_wiki_search` và `server_wiki_read` (`tools/knowledge_mcp/voice_view.rs`); ghi Wiki vẫn đi qua Task.
- Voice dùng `TaskTools` của Orchestrator qua `services/task_flow/voice.rs`; Admin tạo và quản lý Task qua `app/admin/background/jobs.rs`.
- `/api/admin/jobs*` là API tương thích cho Background Task.

Cấu hình Agent và tool được resolve trong `services/task_flow/agent_settings/`. Danh mục Sub-Agent và skill có thể được Admin thay đổi, nên không dùng danh sách vai trò hoặc số lượng Agent cố định làm contract runtime. Xem [Jobs, Recipes, Skills](../guides/jobs-and-skills.md).

## Xuất bản và đọc artifact

HostTool tạo báo cáo Markdown, hình ảnh, video, âm thanh hoặc dữ liệu cấu trúc qua ArtifactStore của Orchestrator. Artifact gắn với cây Session của Task và mang metadata về Agent/tool tạo ra nó.

1. Tool xuất bản bytes qua `ctx.artifacts().put(...)`; ArtifactStore quản lý staging, checksum, commit và metadata.
2. `tasks().detail(...)` trả `TaskDetail` và artifact thuộc Task.
3. `project_task_to_admin_job` trong `services/task_flow/projections.rs` xuất metadata tương thích: ID, tên, MIME, loại, vai trò, kích thước, SHA-256, producer Session/Agent/tool và `download_url`.
4. `GET /api/admin/jobs/{id}/artifacts/{artifact_id}` gọi `tasks().read_artifact_bytes(...)`. Handler nằm ở `app/admin/background/artifacts.rs`; việc đọc phải qua Orchestrator để kiểm tra quyền sở hữu và dữ liệu lưu trữ.
5. `GET /api/admin/artifacts` cung cấp catalog có lọc theo Task, flow, Agent, loại và vai trò artifact.

Không dùng tên file hiển thị làm storage key. Không tự đọc đường dẫn artifact do model trả về để bỏ qua Orchestrator.

## Recovery, chờ và ngân sách

Trạng thái Task và Agent Run do runtime quyết định. Chính sách hiện hành nằm ở [ADR 0194](../adr/0194-background-tasks-orchestrator.md).

Retry/restart không đặt lại ngân sách của cùng một turn. Tool có tác dụng phụ chưa rõ kết quả không được chạy lại mù; tool Resumable phải đối soát từ journal. Task Follow-up là yêu cầu mới và có ngân sách mới. Run chờ được lưu bền, còn Task hết ngân sách ánh xạ sang `stopped` và giữ kết quả từng phần.
