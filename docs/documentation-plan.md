# Kế hoạch tài liệu

Cập nhật: 2026-11-30. Danh sách tài liệu cần có để project hoàn chỉnh, theo mức ưu tiên. Cột Trạng thái: ✅ đã có, 🟡 có nhưng thiếu/cũ, ⬜ chưa có.

## P0: nền tảng

| # | Tài liệu | Trạng thái |
| --- | --- | --- |
| 1 | [docs/README.md](README.md) (mục lục) | ✅ |
| 2 | `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md` | ✅ |
| 3 | [getting-started.md](getting-started.md) | ✅ |
| 4 | [reference/configuration.md](reference/configuration.md) | ✅ |
| 5 | [architecture.md](architecture.md) | ✅ |
| 6 | [reference/websocket-protocol-v1.md](reference/websocket-protocol-v1.md) | ✅ |

## P1: vận hành và triển khai

| # | Tài liệu | Trạng thái |
| --- | --- | --- |
| 7 | [operations/deployment.md](operations/deployment.md) | ✅ |
| 8 | [operations/backup-restore-upgrade.md](operations/backup-restore-upgrade.md) | ✅ |
| 9 | [operations/security-hardening.md](operations/security-hardening.md) | ✅ |
| 10 | [operations/observability.md](operations/observability.md) | ✅ |
| 11 | [operations/troubleshooting.md](operations/troubleshooting.md) | ✅ |
| 12 | [reference/admin-api.md](reference/admin-api.md) | ✅ (đường dẫn/phương thức; schema chi tiết trong mã và Postman) |
| 13 | [reference/database-schema.md](reference/database-schema.md) | ✅ (mức bảng theo miền, chưa liệt kê cột) |

## P2: hướng dẫn theo tính năng

| # | Tài liệu | Trạng thái |
| --- | --- | --- |
| 14 | [guides/device-enrollment-and-admission.md](guides/device-enrollment-and-admission.md) | ✅ |
| 15 | [guides/speaker-recognition.md](guides/speaker-recognition.md) | ✅ |
| 16 | [guides/providers.md](guides/providers.md) | ✅ |
| 17 | [guides/llm-gateway.md](guides/llm-gateway.md) | ✅ |
| 18 | [guides/jobs-and-skills.md](guides/jobs-and-skills.md) | ✅ |
| 19 | [guides/knowledge-wiki.md](guides/knowledge-wiki.md) | ✅ |
| 20 | [guides/memory.md](guides/memory.md) | ✅ |
| 21 | [guides/web-crawl.md](guides/web-crawl.md) | ✅ |
| 22 | [guides/browser-module.md](guides/browser-module.md) | ✅ |
| 23 | [guides/mcp.md](guides/mcp.md) | ✅ |
| 24 | [guides/notifications-reminders-push.md](guides/notifications-reminders-push.md) | ✅ |
| 25 | [api/inference-api.md](api/inference-api.md) | ✅ (đã có) |

## P3: app và thành phần phụ

| # | Tài liệu | Trạng thái |
| --- | --- | --- |
| 26 | README [apps/wiki-desktop](../apps/wiki-desktop/README.md), [apps/wiki-obsidian](../apps/wiki-obsidian/README.md); cập nhật trạng thái trong `docs/wiki-desktop/` | ✅ |
| 27 | README [packages/knowledge-ui](../packages/knowledge-ui/README.md), `crates/{vela-server,web-crawl,wiki-core,wiki-mcp}/README.md` | ✅ |
| 28 | [guides/studio.md](guides/studio.md) | ✅ (bản đồ trang và quy trình; chưa có ảnh chụp) |
| 29 | [development/](development/README.md), [development/extending.md](development/extending.md) | ✅ |
| 30 | [adr/README.md](adr/README.md) (160 ADR theo chủ đề, trạng thái) | ✅ |

## Dọn tài liệu cũ (đã thực hiện 2026-11-30)

- Đã chuyển vào [archive/](archive/README.md): 7 tài liệu Plugin/Job V3 (flow 11, 12, 13-core-tts, 15 và 3 file `core-*-v3-implementation`), 13 tài liệu Knowledge V3 (gồm flow 13-knowledge-v3 và README cũ của `docs/knowledge/`), và `javis-memory-system-implementation-guide.md`. Link trong repo đã được cập nhật.
- Đã sửa `README.md` gốc (bỏ `vendor/`, trỏ tới mục lục docs), `flows/README.md` (đánh số lại), dòng trạng thái cũ của `muse-task-tool-*`, `wiki-chat-graph-implementation`, `web-crawl-design`, `chromium-browser-module-implementation-guide`.
- Link tới các tài liệu đã bị xóa từ trước (`voice_reminders_*`, `memory-core-*`, `agent-job-durability-implementation-guide`, `*-catalog-and-web-management-*`) đã chuyển thành văn bản thường kèm "(tài liệu đã gỡ)".
- Chưa làm: gộp `*-redesign.md` và các file đánh giá thiết kế (`mcp-flow-design-review`, `ws-voice-flow-design-review`) vào ADR; `docs/testing/README.md` còn nhắc `scripts/test-module.sh` không tồn tại.
