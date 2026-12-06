# 28: Dọn dẹp: ADR, AGENTS.md, ghi chú ở `libs/`

Status: ready-for-agent

**What to build:** Tài liệu phản ánh kiến trúc mới. Không còn hướng dẫn nào bảo agent sửa lib trên crates.io.

Xem spec: [Mục tiêu](../spec.md#mục-tiêu). TK §7 bước 6.

**Blocked by:** 27

## Chi tiết

- ADR mới `docs/adr/<số tiếp theo>-orchestrator-wiki-workspace-crates.md` (số tiếp theo sau ADR lớn nhất trong `docs/adr/`), trạng thái Chấp nhận, thay phần thư viện của ADR 0127. Nội dung ngắn: bối cảnh (TK §1), quyết định (TK §2 + spec D1–D11, kết quả Q1, Q2; ghi rõ vault đã làm mới ở lần triển khai này, ngược giả định của TK §2), hệ quả. Trỏ tới `docs/orchestrator-wiki-crates-redesign.md`.
  - Sửa ADR 0127: thêm dòng "Phần thư viện được thay bởi ADR <số>" ở đầu, không sửa nội dung khác.
  - Cập nhật `docs/adr/README.md` nếu có danh mục.
- `docs/orchestrator-wiki-crates-redesign.md`: đổi trạng thái thành "Đã triển khai, <ngày>" và trỏ tới ADR mới.
- `AGENTS.md` của repo: thay mục "Library crates" bằng mô tả ngắn: `crates/orchestrator` và `crates/wiki` nằm trong workspace, sửa và test trực tiếp; binary `wiki-mcp` build bằng `cargo build -p wiki --features mcp --bin wiki-mcp`. Bỏ hướng dẫn `[patch.crates-io]` và thứ tự publish.
- `GLOSSARY.md` / `CONTEXT.md`: thay tên cũ (`TaskManager`, `WikiEngine`, `orchestrator-flow`, …) nếu có, theo tên mới (`Orchestrator`, `Wiki`, `ModelGateway`, `VaultRemote`). Dùng skill `domain-modeling` nếu cần.
- Repo ở `~/Desktop/project_rust/libs/` (`orchestrator_agent_rs`, `orchestrator_task_rs`, `llm-wiki-rs`): thêm đoạn đầu README "Đã chuyển vào workspace AI_Agent_Voice_rust (`crates/orchestrator`, `crates/wiki`), ngừng phát triển và publish." Commit trong từng repo đó, **không** push và không publish nếu người dùng chưa yêu cầu.
- Hai worktree `orchestrator_agent_rs-task-recipes-integration`, `orchestrator_task_rs-task-recipes-integration`: kiểm tra `git status` và nhánh chưa merge. Sạch và đã merge thì gỡ bằng `git worktree remove`. Còn thay đổi chưa commit hoặc nhánh chưa merge thì **không** gỡ, ghi vào Comments để người dùng quyết định.
- Ghi chú để làm sau (TK §6): helper HTML ở `services/task_flow/tools/web/` trùng `crates/web-crawl/markup`. Tạo issue mới `.scratch/<slug>/` nếu người dùng muốn.

## Acceptance

- [ ] ADR mới có trong `docs/adr/`, ADR 0127 trỏ tới nó.
- [ ] `grep -n "crates.io\|patch.crates-io\|llm-wiki-rs\|orchestrator-flow" AGENTS.md` không còn hướng dẫn cũ.
- [ ] README ba repo `libs/` có ghi chú đã chuyển (commit local).
- [ ] Trạng thái worktree ghi vào Comments.

## Comments
