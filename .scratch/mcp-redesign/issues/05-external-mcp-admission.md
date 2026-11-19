# 05 — `ExternalMcpAdmission`

Status: ready-for-agent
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

- [ ] `AppState::resolve_external_mcp` chỉ còn lấy timer và gọi `admit`.
- [ ] Có test cho từng `reason` của `external_mcp_admission_degraded`.
- [ ] `targeted external_mcp_admission vela-server` PASS; sau đó `package vela-server`.

## Comments
