# Skill trading-chart chuyển sang chart_preview

Type: task
Status: ready-for-agent
Blocked by: 01

## Scope

Mục "Skill" trong [thiết kế](../../../docs/knowledge/trading-chart-inline-spec-design.md). Quyết định nền: [ADR 0149](../../../docs/adr/0149-trading-chart-inline-spec-stateless-synthesis.md), điểm 4.

- Viết lại ba bản `SKILL.md`: `skills/trading-chart/`, `crates/vela-server/builtin-skills/trading-chart/`, `crates/vela-server/skills/trading-chart/`. `requires_tools: chart_preview`; bước 2 gọi `chart_preview` một lần với spec đầy đủ; bước 3 chèn `markdownFence` nguyên văn; bỏ `chart_get` và `expected_revision`; thêm quy tắc gọi lại `chart_preview` khi đổi spec.
- Cập nhật danh sách tool của skill trong `services/task_flow/workspace_seed.rs` và phiên bản trong `skills/.builtin-job-skill-versions.json`.
- Sửa mục Task Suite trong `GLOSSARY.md` (dòng nhắc `chart_write`, `chart_get`).

## Behaviour changes

Agent dùng skill này không còn ghi file dưới `<vault>/charts/`.

## Acceptance

- Test seed skill và `settings_skills` của `vela-server` xanh qua `scripts/agent-test.sh`.
- Chạy thật một job dùng skill: trang kết quả chứa fence `{"spec": ...}`, giá trong phần diễn giải khớp `taggedCandles`, không có file chart mới.
