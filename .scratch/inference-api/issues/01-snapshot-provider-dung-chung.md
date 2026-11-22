# 01: Snapshot provider dùng chung

Status: ready-for-agent

**What to build:** Tách phần dựng `DesiredProvider` từ một provider key ra khỏi diagnostics thành hàm dùng chung `services::provider::desired_provider_by_key`, để Inference API và diagnostics cùng gọi một chỗ. Hành vi diagnostics không đổi.

Xem spec: [Refactor hỗ trợ](../spec.md#refactor-hỗ-trợ).

**Blocked by:** —

## Chi tiết

- Nguồn: `request_snapshot` trong `crates/vela-server/src/services/provider/diagnostic/mod.rs:101-166`. Phần cần tách:
  - đọc row (`Database::diagnostic_provider_row`, `database/providers/mod.rs:423`);
  - kiểm `enabled` và kiểu provider;
  - dựng `secret_ref` qua `credentials::reference(&format!("provider:{key}"), credential, secrets::provider_secret_env_for_config(..))`;
  - trả `DesiredProvider` (`database/providers/mod.rs:322`).
- Chữ ký đề xuất: `pub(crate) async fn desired_provider_by_key(db: &Database, key: &str, expected_kind: Option<&str>) -> Result<DesiredProvider, SnapshotError>`. `SnapshotError` có `NotFound`, `Disabled`, `WrongKind`, `Database`; diagnostics map các biến thể này về đúng lỗi nó đang trả.
- Nếu `diagnostic_provider_row` có tên gắn với diagnostics thì đổi tên trung tính (ví dụ `provider_row_by_key`) và cập nhật caller.
- Không đổi limiter, deadline hay `managed_llm_provider`.

## Acceptance

- [ ] `desired_provider_by_key` nằm trong `services::provider`, diagnostics chỉ gọi hàm này.
- [ ] Test diagnostics hiện có pass không sửa assertion.
- [ ] Thêm test cho hàm mới: key không có, provider tắt, sai kiểu, provider có credential → `secret_ref` đúng dạng.
- [ ] `scripts/agent-test.sh targeted provider::diagnostic vela-server` và `targeted services::provider vela-server` pass.

## Comments
