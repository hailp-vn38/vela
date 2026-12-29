# Tài liệu Admin Web

Bộ tài liệu mô tả implementation trong `apps/admin-web` được rà soát ngày **2026-10-09**. Mục tiêu: giúp vận hành UI, đọc code và xác định đúng ranh giới giữa browser, Admin API và runtime backend.

| Tài liệu | Nội dung |
| --- | --- |
| [Architecture](architecture.md) | Entry points, state ownership, view models, cache, UI primitives |
| [API](api.md) | HTTP wrapper, API module map, revisions, pagination, diagnostics, credentials |
| [Workflows](workflows.md) | Hành vi các trang, enrollment, provider lifecycle, tool review, speaker recognition |
| [Development](development.md) | Cài đặt, commands, môi trường, deploy, test và xử lý lỗi |
| [Review](review.md) | Findings có tình huống cụ thể, hướng sửa nhỏ nhất và evidence |

## Cách đọc

Bắt đầu từ [README ứng dụng](../README.md), sau đó chọn workflows nếu dùng UI hoặc architecture/API nếu sửa code. Đọc review trước khi dựa vào cache counts, thao tác Device từ Agent Detail, chỉnh provider bindings qua Template form hoặc duplicate Provider.

Các trang hướng dẫn mô tả luồng UI đã có; các lỗi làm luồng chưa hoạt động đúng được dẫn sang review. Không coi nút xuất hiện trên UI là bằng chứng API hoặc runtime đã hỗ trợ đầy đủ.

## Nguồn chân lý

- [Domain context](../../../CONTEXT.md): thuật ngữ và ownership.
- [ADR 0193](../../../docs/adr/0193-admin-api-auth-and-system-settings.md): Admin authentication, revision/CAS.
- [ADR 0192](../../../docs/adr/0192-database-secrets-privacy-and-backup.md): conditional hard-delete, credentials qua Admin API.
- [ADR 0184](../../../docs/adr/0184-provider-runtime-memory-and-health.md): desired revision và runtime version.
- [ADR 0188](../../../docs/adr/0188-device-admission-and-enrollment.md): Device enrollment.
- [ADR 0191](../../../docs/adr/0191-speaker-recognition.md): chỉ `off`/advisory `observe` và capture một mẫu đã triển khai; enrollment nhiều mẫu/holdout thì chưa.

UI chỉ review External MCP tools; Device tool không cần duyệt ([ADR 0187](../../../docs/adr/0187-tools-and-mcp.md)).

Các tài liệu thiết kế cũ đang được xóa trong working tree không được khôi phục. Bộ tài liệu này không giữ những mô tả cũ về mock data, SecretRef-only authentication, provider side sheet ở catalog hoặc các tính năng chỉ có trong kế hoạch.
