# 08 — Account Health tách khỏi records

Status: ready-for-agent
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

- [ ] Test mới: account a bị 401 không refresh được → reload → a vẫn không được cấp lease.
- [ ] Test mới: như trên, rồi credential của a đổi → reload → a được cấp lease.
- [ ] Test mới: cooldown giữ qua reload (thay cho logic chép tay hiện tại).
- [ ] Test `provider_health_pool_probe_reads_only_the_snapshot_and_does_not_advance_cursors` PASS.
- [ ] Toàn bộ `services/llm_gateway/tests/` PASS.

## Comments

- 2026-11-19: Q2 chốt, giữ G8 như mô tả.
