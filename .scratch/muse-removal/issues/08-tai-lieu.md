# 08: Tài liệu và ADR

Status: ready-for-agent
Type: task
Blocked by: 01, 02, 03, 04, 05, 06

Spec: [muse-removal](../spec.md)

## Việc cần làm

- Viết ADR mới `docs/adr/0170-remove-muse.md` (đánh số kế tiếp): ghi lý do gỡ và 4 quyết định trong spec. Ghi rằng ADR này thay thế 0134 và 0137 ở phần Muse. Sửa `docs/adr/README.md`. Thêm dòng "Superseded by 0170" vào 0134 và 0137.
- Xoá tài liệu chỉ về Muse: `docs/muse-task-tool-design.md`, `docs/muse-task-tool-implementation.md`, `docs/muse-task-settings-upgrade.md`, `docs/providers/muse-durability-spike.md`, `docs/providers/muse-task-runbook.md`, `docs/providers/muse-task-validation-2026-11-02.md`.
- Bỏ các đoạn nhắc Muse/`cloud_worker`/`muse_task` trong: `GLOSSARY.md`, `README.md`, `CONTEXT.md` (dòng 847, 849), `docs/README.md`, `docs/documentation-plan.md`, `docs/flows/16-task-flow-multi-kind-artifacts.md`, `docs/guides/studio.md`, `docs/orchestrator-wiki-crates-redesign.md`, `docs/provider-tts-llm-improvements.md`, `docs/knowledge/wiki-chat-live-eval-2026-11-02.md`, `docs/guides/llm-gateway.md`, `docs/guides/jobs-and-skills.md`, `docs/guides/browser-module.md` (role Trusted), `docs/chromium-browser-module-implementation-guide.md`, `docs/agent-job-durability-redesign.md`, `docs/llm-gateway-call-redesign.md`, `docs/web-crawl-design.md`, `docs/provider-health-and-llm-usage-design.md`, `docs/knowledge/wiki-chat-graph-implementation.md`, `docs/vela-server-build-split-assessment.md`, `docs/providers/agent-job-durability-validation-2026-10-31.md`.
- `.scratch/` cũ: giữ nguyên làm lịch sử.

## Kiểm tra

- Sau khi sửa, `git grep -i muse -- docs GLOSSARY.md README.md CONTEXT.md` chỉ còn kết quả trong ADR.

## Comments
