# 08: Tài liệu và ADR

Status: resolved
Type: task
Blocked by: 01, 02, 03, 04, 05, 06

Spec: [muse-removal](../spec.md)

## Việc cần làm

- Viết ADR mới `docs/adr/0185-llm-gateway-limits-and-usage.md` (đánh số kế tiếp): ghi lý do gỡ và 4 quyết định trong spec. Ghi rằng ADR này thay thế 0134 và 0137 ở phần Muse. Sửa `docs/adr/README.md`. Thêm dòng "Superseded by 0170" vào 0134 và 0137.
- Xoá tài liệu chỉ về Muse: `docs/muse-task-tool-design.md`, `docs/muse-task-tool-implementation.md`, `docs/muse-task-settings-upgrade.md`, `docs/providers/muse-durability-spike.md`, `docs/providers/muse-task-runbook.md`, `docs/providers/muse-task-validation-2026-11-02.md`.
- Bỏ các đoạn nhắc Muse/`cloud_worker`/`muse_task` trong: `GLOSSARY.md`, `README.md`, `CONTEXT.md` (dòng 847, 849), `docs/README.md`, `docs/README.md`, `docs/flows/16-task-flow-multi-kind-artifacts.md`, `docs/guides/studio.md`, `docs/adr/0194-background-tasks-orchestrator.md`, `docs/adr/0183-provider-adapters-models-and-benchmark.md`, `.scratch/wiki-chat-graph/live-eval-2026-11-02.md`, `docs/guides/llm-gateway.md`, `docs/guides/jobs-and-skills.md`, `docs/guides/browser-module.md` (role Trusted), `docs/guides/browser-module.md`, `docs/adr/0194-background-tasks-orchestrator.md`, `docs/adr/0185-llm-gateway-limits-and-usage.md`, `docs/guides/web-crawl.md`, `docs/adr/0184-provider-runtime-memory-and-health.md`, `docs/flows/14-wiki-graph-and-chat.md`, `.scratch/llm-gateway-crate/build-split-assessment.md`, `docs/adr/0194-background-tasks-orchestrator.md`.
- `.scratch/` cũ: giữ nguyên làm lịch sử.

## Kiểm tra

- Sau khi sửa, `git grep -i muse -- docs GLOSSARY.md README.md CONTEXT.md` chỉ còn kết quả trong ADR.

## Answer

- ADR mới `docs/adr/0185-llm-gateway-limits-and-usage.md` (Accepted): lý do gỡ, 4 quyết định của spec, consequences (gồm `[browser.trusted]` làm server không khởi động, phải xoá trước khi nâng cấp). ADR ghi thay thế phần Muse của 0134 và 0137.
- `docs/adr/README.md`: thêm dòng 0170, đổi "cao nhất" thành 0170; 0134 ghi "Chấp nhận (một phần bị thay)", 0137 ghi "Đã thay thế", cùng liên quan 0170; 0169 ghi chú vendor `mu` và mục 8 xem 0170.
- 0134, 0137: thêm dòng `Superseded by 0170 (phần Muse)`. Không đổi gì khác trong hai ADR này.
- Xoá 6 tài liệu chỉ về Muse (`git rm`).
- Bỏ đoạn Muse/`cloud_worker`/Trusted trong các tài liệu liệt kê ở "Việc cần làm", cộng thêm `docs/reference/configuration.md` và `docs/operations/deployment.md` (`[browser.trusted]`). Trong `docs/guides/browser-module.md`, "Ba role" đổi thành "Hai role". Trong `docs/guides/jobs-and-skills.md`, mục 7 "Sub-Agent và Muse Task" đổi thành "Sub-Agent" (bỏ đoạn Muse).
- `docs/guides/browser-module.md`: bỏ `Trusted` ở code và config, sơ đồ và hàng bảng Muse, mục 9.4, nội dung mục 10 (giữ tiêu đề và một dòng "đã gỡ" để không đổi số mục), đổi tên mục 14 thành "chỉ dùng obscura" (và link đến nó). Bảng "Vấn đề" đánh số lại 1–6; các chỗ tham chiếu "lỗi N" ở mục 7.3 và 12 đã cập nhật theo số mới.
- `docs/adr/0185-llm-gateway-limits-and-usage.md`: bỏ các nhánh, bullet, bảng và hàng Muse; mục 5 đổi tiêu đề thành "Factory dựng provider theo vendor"; mục 10 còn 2 điều.

Kiểm tra (`git grep`, chạy sau khi sửa):
- `git grep -i muse -- docs GLOSSARY.md README.md CONTEXT.md`: còn hit trong `docs/adr/` (ADR cũ giữ làm lịch sử, ADR 0170, index). Ngoài ADR còn 3 hit là link tới tên file ADR 0134 (`0194-background-tasks-orchestrator.md`) ở `README.md`, `docs/flows/16-task-flow-multi-kind-artifacts.md`, `docs/guides/jobs-and-skills.md`. Vì không đổi tên hay viết lại ADR cũ, kết quả không thể chỉ còn trong ADR 0170 theo nghĩa chặt.
- `browser.trusted`, `cloud_worker`, `muse_task`, `BrowserRole::Trusted`: chỉ còn trong `docs/adr/` (0137 và index 0170).
- Thuật ngữ không chứa "muse" (`hatch`, `cookie_paste`, `AgentTaskProvider`, `DurableMediaProvider`, `SharedMusePool`, link tới các file đã xoá): không còn. Chỉ có false positive "escape hatch" ở `CONTEXT.md:539`.

Chưa làm / chưa kiểm chứng:
- `docs/reference/admin-api.md:73` còn route `POST /llm-gateway/accounts/cookie-import` (đã gỡ ở ticket 04). Không phải Muse và ngoài scope ticket, nên chưa sửa.
- `docs/adr/0195-agents-and-job-skills.md` dòng 26 còn link tới `../providers/muse-task-validation-2026-11-02.md` đã xoá; link này gãy. ADR cũ không được viết lại theo quy tắc của spec.
- ADR 0169 (mục 2, 3, 8) vẫn nói về `mu` và Muse, nhưng ticket không yêu cầu đánh dấu 0169. ADR 0170 chỉ ghi trong phần Extends.
- Không chạy test hay build (ticket chỉ có docs). Chỉ kiểm tra bằng grep và `git diff --check` (không có lỗi).
- Không kiểm tra link nội bộ bằng công cụ ngoài grep; anchor `#14-…` và `#141-quyết-định` đã đối chiếu tay.
- `.scratch/llm-gateway-crate/build-split-assessment.md`: chỉ sửa bản committed trong worktree này, không đụng bản đang sửa dở ở main checkout.

## Comments
