# 05 — `ExternalMcpAdmission`

Status: resolved
Type: task
Blocked by: 04

## Bối cảnh

Tài liệu thiết kế mục 7; invariant M9. `AppState::resolve_external_mcp` (`app/state.rs`) đang chứa quy tắc nghiệp vụ: exclusion nào thì block observation, review catalog, gắn guard. Mỗi lỗi database trả catalog rỗng mà không log.

## Việc cần làm

1. Tạo `tools/external_mcp/admission.rs` với `ExternalMcpAdmission { database, manager, secrets }` và `admit(agent_id) -> SessionExternalMcp`.
2. Chuyển nguyên logic của `resolve_external_mcp` vào `admit`, giữ ngữ nghĩa M9.
3. Mỗi nhánh trả catalog rỗng vì lỗi ghi event `external_mcp_admission_degraded` với `reason` thuộc tập cố định: `bindings_unavailable`, `observation_block_failed`, `catalog_review_failed`. Không ghi server URL hay credential.
4. `AppState` giữ `Option<ExternalMcpAdmission>` và chỉ gọi `admit`. Timer `RuntimePhase::WsExternalMcp` giữ ở `AppState`.
5. Chuyển test trong `tests/external_mcp_admission/` sang dựng `ExternalMcpAdmission` trực tiếp ở những chỗ không cần WebSocket.

## Acceptance

- [x] `AppState::resolve_external_mcp` chỉ còn lấy timer và gọi `admit`.
- [x] Có test cho từng `reason` của `external_mcp_admission_degraded`.
- [x] `targeted external_mcp_admission vela-server` PASS; sau đó `package vela-server`.

## Comments

- Implemented `ExternalMcpAdmission`, moved the fail-soft database admission path out of `AppState`, and migrated catalog-only tests to the direct service seam. Added coverage for all three bounded degradation reasons.
- Verification passed: targeted `external_mcp_admission` (25 passed); package `vela-server` passed with serial, stripped test/dev profiles and `RUST_TEST_THREADS=1`.
- Disk pressure caused initial wrapper attempts to fail before compilation and during linking; stale worktree targets were cleaned through `scripts/agent-test.sh run -- cargo clean` before the passing package retry.
