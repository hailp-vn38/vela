# 28: Dọn dẹp: ADR, AGENTS.md, ghi chú ở `libs/`

Status: ready-for-agent

**What to build:** Tài liệu phản ánh kiến trúc mới. Không còn hướng dẫn nào bảo agent sửa lib trên crates.io.

Xem spec: [Mục tiêu](../spec.md#mục-tiêu). TK §7 bước 6.

**Blocked by:** 27

## Chi tiết

- ADR 0166 và 0167 đã viết (trạng thái Đề xuất; người dùng chuyển sang Chấp nhận trước ticket 01). Ticket này làm cho ADR khớp với code đã triển khai:
  - 0166, 0167: dòng `Status:` thành "Chấp nhận, <ngày chấp nhận>; triển khai <ngày>". Bỏ "(khi chấp nhận)" ở dòng Supersedes/Amends. Nếu triển khai lệch quyết định (ví dụ tên hằng, số tool) thì sửa ADR theo code.
  - 0127: `Status:` thành "Đã thay thế bởi ADR 0166"; bỏ dòng "Đề xuất thay thế". Không sửa nội dung khác.
  - 0136: `Status:` thành "Chấp nhận (một phần bị thay bởi ADR 0167)"; thay dòng "Đề xuất thay một phần" bằng danh sách điều khoản bị thay (chặng 10 nguồn, cách ly theo chặng, chờ Task thu thập tối đa 2 giờ cùng hệ quả "mọi Task không phải Voice làm Auto-Flow chờ", ledger trong `tasks.db`) và điều khoản còn hiệu lực (định danh nguồn, step cap → `stopped`, định nghĩa ingest dở).
  - 0129, 0140, 0143: thay dòng "Đề xuất sửa đổi" bằng "Sửa đổi bởi ADR 0166/0167", rồi sửa các câu lỗi thời: 0129 (prompt materialize ra file và `<active_subagents>` trong file → chuỗi instructions; `Orchestrator::reconfigure` → `agents().reconfigure`; Custom Sub-Agent wiki không chạy trong auto-flow), 0140 (`ProviderRuntime` trộn `ClientGateway`, thứ tự phát hành thư viện → recipe trong `orchestrator` ghép `ModelGateway`), 0143 (ghép vào file prompt, prompt mặc định thuộc llm-wiki-rs → ghép vào chuỗi, prompt ở `crates/vela-server/prompts/`).
  - `docs/adr/README.md`: đổi trạng thái các dòng 0127, 0129, 0136, 0140, 0143, 0166, 0167 theo trên; câu "Runtime hiện hành … theo ADR 0127" ở đầu file trỏ sang 0166.
- `docs/adr/0194-background-tasks-orchestrator.md`: đổi trạng thái thành "Đã triển khai, <ngày>" và trỏ tới ADR 0166, 0167.
- `AGENTS.md` của repo: thay mục "Library crates" bằng mô tả ngắn: `crates/orchestrator` và `crates/wiki` nằm trong workspace, sửa và test trực tiếp; binary `wiki-mcp` build bằng `cargo build -p wiki --features mcp --bin wiki-mcp`. Bỏ hướng dẫn `[patch.crates-io]` và thứ tự publish.
- `GLOSSARY.md`: dùng skill `domain-modeling`. Sửa các mục còn mô tả cách cũ: Collection Ledger ("trong tasks.db"), Wiki Auto-Flow ("điều phối wiki_root", chặng), Vault ("crate wiki-core"), câu giới thiệu đầu file nhắc ba lib. Glossary chỉ định nghĩa thuật ngữ: bỏ tên crate, bảng, file thay vì đổi sang tên mới.
- Repo ở `~/Desktop/project_rust/libs/` (`orchestrator_agent_rs`, `orchestrator_task_rs`, `llm-wiki-rs`): thêm đoạn đầu README "Đã chuyển vào workspace AI_Agent_Voice_rust (`crates/orchestrator`, `crates/wiki`), ngừng phát triển và publish." Commit trong từng repo đó, **không** push và không publish nếu người dùng chưa yêu cầu.
- Hai worktree `orchestrator_agent_rs-task-recipes-integration`, `orchestrator_task_rs-task-recipes-integration`: kiểm tra `git status` và nhánh chưa merge. Sạch và đã merge thì gỡ bằng `git worktree remove`. Còn thay đổi chưa commit hoặc nhánh chưa merge thì **không** gỡ, ghi vào Comments để người dùng quyết định.
- Ghi chú để làm sau (TK §6): helper HTML ở `services/task_flow/tools/web/` trùng `crates/web-crawl/markup`. Tạo issue mới `.scratch/<slug>/` nếu người dùng muốn.

## Acceptance

- [ ] 0166, 0167 ở trạng thái Chấp nhận; 0127 "Đã thay thế"; 0136 "một phần bị thay"; 0129, 0140, 0143 không còn câu mô tả cách cũ; README khớp.
- [ ] `grep -n "tasks.db\|wiki-core\|llm-wiki-rs\|orchestrator-flow" GLOSSARY.md` không có kết quả.
- [ ] `grep -n "crates.io\|patch.crates-io\|llm-wiki-rs\|orchestrator-flow" AGENTS.md` không còn hướng dẫn cũ.
- [ ] README ba repo `libs/` có ghi chú đã chuyển (commit local).
- [ ] Trạng thái worktree ghi vào Comments.

## Comments
