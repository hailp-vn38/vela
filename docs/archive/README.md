# Lưu trữ tài liệu cũ

Các tài liệu ở đây mô tả runtime hoặc nhánh phát triển **đã bị thay thế**. Chúng được giữ để tra cứu lịch sử quyết định, **không** dùng làm hướng dẫn cho mã hiện tại. Lịch sử đầy đủ vẫn nằm trong git.

## Plugin/Job V3 (`plugin-job-v3/`)

Runtime Job engine và Core Plugin trước [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md) (nay là `TaskManager`/`WorkspaceToolKit` của `orchestrator-flow`).

| Tài liệu | Nội dung |
| --- | --- |
| [core-plugin-policy-v3-implementation](plugin-job-v3/core-plugin-policy-v3-implementation.md) | Chính sách kích hoạt Core Plugin |
| [core-tts-plugin-v3-implementation](plugin-job-v3/core-tts-plugin-v3-implementation.md) | Core TTS Plugin |
| [core-document-anydoc-large-tool-results-v3-implementation](plugin-job-v3/core-document-anydoc-large-tool-results-v3-implementation.md) | Core Document, AnyDoc, kết quả tool lớn |
| [flows/11](plugin-job-v3/flows/11-core-plugin-activation-v3.md), [flows/12](plugin-job-v3/flows/12-plugin-settings-and-manual-operation-v3.md), [flows/13](plugin-job-v3/flows/13-core-tts-v3.md), [flows/15](plugin-job-v3/flows/15-core-asr-v3.md) | Flow kích hoạt plugin, cài đặt/chạy tay, Core TTS, Core ASR |

Thay thế bởi: [Flow 16](../flows/16-task-flow-multi-kind-artifacts.md), [guides/jobs-and-skills.md](../guides/jobs-and-skills.md).

## Knowledge + Memory V3 (`knowledge-v3/`)

Nhánh Knowledge V3 với `knowledge_index.db`/`memory_index.db`, Review Queue và ingest bằng Job. Wiki hiện chạy trên `llm-wiki-rs` ([ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md)), Memory theo [ADR 0135](../adr/0135-memory-core-runtime.md).

Gồm: [README cũ](knowledge-v3/README.md), [implementation-v3](knowledge-v3/implementation-v3.md), [database-layout-v3](knowledge-v3/database-layout-v3.md), [verification-v3](knowledge-v3/verification-v3.md), [web-ui-v3](knowledge-v3/web-ui-v3.md), [physical-folders-implementation-v3](knowledge-v3/physical-folders-implementation-v3.md), [glossary-additions](knowledge-v3/glossary-additions.md), [ponytail-remediation](knowledge-v3/ponytail-remediation.md), bốn tài liệu `ai-ingest-*`, [flows/13-knowledge-v3](knowledge-v3/flows/13-knowledge-v3.md).

Thay thế bởi: [guides/knowledge-wiki.md](../guides/knowledge-wiki.md), [guides/memory.md](../guides/memory.md).

## Wiki Desktop (`wiki-desktop/`)

App macOS (Tauri 2) đọc/ghi vault Wiki, đã gỡ khỏi repository. Các tài liệu thiết kế `core.md`, `mcp.md`, `git-sync.md` mô tả `wiki-core`/`wiki-mcp`; hai crate này đã gộp vào `crates/wiki` (ADR 0166), binary `wiki-mcp` nằm sau feature `mcp`. File khóa vault nay là `.wiki.lock`.

Gồm: [README](wiki-desktop/README.md), [core](wiki-desktop/core.md), [mcp](wiki-desktop/mcp.md), [git-sync](wiki-desktop/git-sync.md), [desktop-shell](wiki-desktop/desktop-shell.md), [ui-reuse](wiki-desktop/ui-reuse.md), [implementation-plan](wiki-desktop/implementation-plan.md), [release-macos](wiki-desktop/release-macos.md).

## Khác

- [javis-memory-system-implementation-guide](javis-memory-system-implementation-guide.md): bản thiết kế tham chiếu của một hệ thống Memory khác (Javis OS). Memory của Vela theo [ADR 0135](../adr/0135-memory-core-runtime.md) và [guides/memory.md](../guides/memory.md).

Phần còn lại của `docs/knowledge/` (Wiki Chat, trading chart, graph view, deploy key, kit cho client agent) vẫn còn hiệu lực.
