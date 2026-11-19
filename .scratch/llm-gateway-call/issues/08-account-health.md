# 08 — Account Health tách khỏi records

Status: resolved
Type: task
Blocked by: 02

## Bối cảnh

Mục 6 của tài liệu thiết kế; G6, G8, G9. `reload_snapshot` phải tự chép `cooldown_until` sang snapshot mới. `report_outcome(Unauthorized)` chỉ ghi RAM, nên bị reload ghi đè bằng `status` trong DB. Logic phân loại `NoLease` bị chép giữa `health_probe` và `acquire_lease`; đoạn dựng `GatewayLease` lặp 3 lần.

## Việc cần làm

1. Tách `GatewayRecords` (bản ghi DB đã giải mã, `Arc`, thay nguyên khối) và `AccountHealth { cooldown_until, observed_unauthorized: Option<CredentialFingerprint> }`.
2. Hàm thuần `select(records, health, quotas, cursor, now) -> Result<&Record, NoLease>` dùng chung cho `run`, `probe`, `pin`. Thêm `Record::lease()`.
3. Reload giữ health. `observed_unauthorized` chỉ hết khi fingerprint credential khác, refresh thành công, hoặc Admin thao tác (bật lại account, `clear_cooldown`, import lại cookie).
4. Đổi `reload_snapshot`, `health_probe`, `acquire_lease`, `acquire_account_for_polling` dùng các phần trên; giữ nguyên tên công khai cho tới ticket 09.

## Acceptance

- [x] Test mới: account a bị 401 không refresh được → reload → a vẫn không được cấp lease.
- [x] Test mới: như trên, rồi credential của a đổi → reload → a được cấp lease.
- [x] Test mới: cooldown giữ qua reload (thay cho logic chép tay hiện tại).
- [x] Test `provider_health_pool_probe_reads_only_the_snapshot_and_does_not_advance_cursors` PASS.
- [x] Toàn bộ `services/llm_gateway/tests/` PASS.

## Comments

- 2026-11-19: Q2 chốt, giữ G8 như mô tả.
- 2026-11-19: Hành vi có chủ đích theo Q2: đọc quota thành công không xoá quan sát 401; chỉ thay credential, refresh thành công hoặc thao tác Admin mới xoá. Sửa regression Gemini để khoá hành vi này; xác nhận bật lại account và `clear_cooldown` xoá Account Health.
- Evidence: `scripts/agent-test.sh targeted services::llm_gateway::tests vela-server` PASS (31/31); `targeted account_health` PASS (3/3); `targeted gateway_call_c` PASS (12/12); `targeted provider_health_pool_probe_reads_only_the_snapshot_and_does_not_advance_cursors vela-server` PASS (1/1); `check vela-server`, `run -- cargo fmt --all -- --check`, và `run -- cargo clippy -p vela-server --all-targets -- -D warnings` PASS. `targeted llm_gateway vela-server` trả PASS nhưng chọn 0 test, nên không tính evidence. `package vela-server` và `full` ban đầu NOT_RUN ở ticket riêng; cả hai đã PASS trước khi resolve ở final integration gate bên dưới.
- Final integration gates on `feat/llm-gateway-call` at `8b79d3ad`: GatewayCall 13/13, Gateway provider 16/16, Muse 94 passed/1 ignored, endpoint normalization 1/1, persisted DB endpoint 1/1, bootstrap injection 1/1, task-flow executor 3/3, vision integration 1/1; `check`, fmt, clippy, `package vela-server`, and `full` all PASS via `scripts/agent-test.sh`.
