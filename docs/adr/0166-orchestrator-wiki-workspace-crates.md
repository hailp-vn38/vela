# ADR 0166 — Orchestrator và Wiki là hai crate trong workspace, mỗi crate một store

Status: Chấp nhận, 2026-12-06.
Supersedes (khi chấp nhận): [ADR 0127](0127-orchestrator-flow-task-and-wiki-runtime.md).
Amends (khi chấp nhận): [ADR 0129](0129-admin-managed-subagent-catalog.md), [ADR 0140](0140-server-owned-task-recipes.md), [ADR 0143](0143-required-job-skills-preloaded-into-agent-prompts.md).
Thiết kế: [orchestrator-wiki-crates-redesign.md](../orchestrator-wiki-crates-redesign.md). Spec và ticket: [.scratch/orchestrator-wiki-crates](../../.scratch/orchestrator-wiki-crates/spec.md).

## Context

ADR 0127 đưa Task, Reminder và Wiki Auto-Flow lên ba crate publish trên crates.io: `orchestrator-agent`, `orchestrator-flow`, `llm-wiki-rs`. Server còn hai crate riêng quanh wiki: `wiki-core` (vault, Git sync) và `wiki-mcp` (tool MCP). Sau sáu tuần:

- Ba lib luôn đổi cùng nhau (khoảng 23 bản trong 3 tuần). Mỗi thay đổi đi vòng patch → publish → bỏ patch.
- Task nằm ở `tasks.db`, session agent ở store khác, hai owner lock. Task trỏ `session_id` qua ranh giới DB nên phải reconcile khi khởi động. `TaskManager` phải khởi tạo hai pha (`prepare` → `with_orchestrator` → `start`) chỉ vì Task và Orchestrator nằm ở hai crate và cần nhau.
- `orchestrator-flow` chứa code chỉ server dùng: tool media/web/youtube/pdf, prompt sản phẩm, ledger auto-flow. Cơ chế nhiều Flow không được dùng.
- Có hai bộ tool wiki viết riêng (16 tool cho agent, 15 tool cho MCP), 12 tool trùng tên.
- Phần gọi LLM theo wire format của vendor (crate `llm`) nằm trong lib, trong khi server đã có `providers/llm`.

## Decision

1. **Hai crate `publish = false` trong workspace.** `crates/orchestrator` thay `orchestrator-agent` + `orchestrator-flow`. `crates/wiki` thay `llm-wiki-rs` + `wiki-core` + `wiki-mcp`. Hai crate không phụ thuộc nhau; server ghép chúng. Các repo trong `libs/` đóng băng.
2. **Crate chỉ là logic, nói chuyện với bên ngoài qua port.** Port chỉ có khi có ít nhất hai adapter (server và test):
   - `orchestrator`: `ModelGateway` (gọi LLM; server cài bằng `providers/llm`), `HostTool` (tool của server), `Clock` (giờ thực cho cron; mặc định đồng hồ hệ thống).
   - `wiki`: `EmbeddingProvider`, `VaultRemote` (chạy `git`; server cài bằng process). Điều phối sync và merge Markdown nằm trong `wiki`.
   - Crate không đọc env hay config file, không spawn process, không cấu hình logging, không chứa prompt sản phẩm.
3. **Một store cho mỗi crate.** `orchestrator.db` chứa cả session, run, Task, followup, schedule, với một owner lock. Tạo Task và submit turn đầu nằm trong một transaction, nên không có reconcile. Wiki giữ vault Markdown và index `wiki.sqlite` build lại được từ vault.
4. **Một runtime, khởi tạo một bước.** `Orchestrator::builder(..).gateway(..).agents(..).host_tools(..).recipes(..).build()`. Tool task/reminder tự đăng ký cho agent được cấp quyền; kênh voice của server gọi cùng catalog qua `call_raw`. Vòng scheduler do crate tự spawn.
5. **Một catalog tool wiki** dùng chung cho agent, Admin Ask và MCP. Khi hai bản cũ khác nhau, giữ bản MCP vì client ngoài đang dựa vào nó. Timeout và giới hạn đồng thời là chính sách của caller. Binary `wiki-mcp` nằm sau feature `mcp` của crate `wiki`.
6. **Server sở hữu phần nghiệp vụ.** Tool media/web/youtube/pdf/report, prompt mặc định của agent (`crates/vela-server/prompts/*.md`), vòng auto-flow ([ADR 0167](0167-autoflow-one-task-per-source.md)), Collection Ledger và lựa chọn deferred (trong `voice-agent.db`).
7. **Prompt truyền bằng chuỗi.** `AgentDefinition::with_instructions(String)` thay đường dẫn file. Server ghép prompt (bản Admin, `<active_subagents>`, Required Job Skill) rồi đưa chuỗi khi build hoặc `agents().reconfigure`. File trong `prompts_dir` chỉ còn để người vận hành xem.
8. **Bỏ dữ liệu cũ khi chuyển.** Agent store, `tasks.db`, index wiki bị xóa trước khi chạy bản mới; code mới không đọc schema cũ. Lần triển khai này làm mới cả vault (xóa nội dung bằng một commit trong repo vault, lịch sử giữ trên remote).

Những gì ADR 0127 quyết định về bề mặt bên ngoài vẫn giữ: Voice Session dùng tool task trong phạm vi `device:<id>`, reminder của Device vẫn qua `vela.db` khi Agent được cấp `reminders_enabled`, `task_delete` chỉ dành cho Admin, route `/api/admin/jobs*` giữ cho Admin Web.

## Considered Options

- **Giữ ba lib trên crates.io, chỉ gom code server ra khỏi `orchestrator-flow`:** vẫn còn vòng publish và hai DB. Lý do tách lib ban đầu (dùng lại ở host khác) chưa xảy ra.
- **Ba crate (`agent`, `task`, `wiki`):** Task và agent cần nhau ở khởi tạo, store và transaction; tách ra chính là nguồn của hai pha và reconcile.
- **Giữ crate `llm` trong orchestrator:** vendor phải nằm ở translator wire format của server; giữ trong crate thì có hai nơi gọi LLM.
- **Đưa toàn bộ Git sync về server:** sync có thứ tự, trạng thái và merge Markdown cần test không cần process; chỉ việc chạy `git` là phụ thuộc ngoài.
- **Server tự lái scheduler (`next_due` / `fire_due`):** chỉ có một cách lái scheduler; tách ra chỉ thêm lớp gián tiếp và một ràng buộc thứ tự cho server.
- **Chuyển đổi dữ liệu cũ:** cần code đọc hai schema cũ chỉ để chạy một lần; dữ liệu mất được liệt kê và xuất trước khi xóa.

## Consequences

- Workspace còn bốn crate: `vela-server`, `orchestrator`, `wiki`, `web-crawl`. Sửa runtime là sửa trực tiếp trong repo, test cùng server.
- Server phải tự cài stream, gom tool call và đếm usage cho provider OpenAI-compatible gọi trực tiếp (trước đây crate `llm` trong lib lo). Usage của đường này giờ đi qua ledger của server.
- Lần triển khai đầu mất: reminder và cron đang chờ, lịch sử session trên Admin, trạng thái ingest, playlist, lựa chọn deferred, và toàn bộ nội dung vault. Schedule được xuất ra để tạo lại bằng tay.
- `Flow` (`daily`/`wiki`) không còn là khái niệm của runtime. Server vẫn dùng nó để nhóm Custom Sub-Agent và tool pool (ADR 0129).
- Recipe (ADR 0140) vẫn là adapter xác định, nhưng ghép với `ModelGateway` bên trong orchestrator thay cho việc trộn `ProviderRuntime` với `ClientGateway`; không còn bước phát hành thư viện.
- Required Job Skill (ADR 0143) được ghép vào chuỗi instructions thay vì file prompt; prompt mặc định thuộc server.
