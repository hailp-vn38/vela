# Mục lục tài liệu

Điểm vào cho mọi tài liệu của project. Kế hoạch tài liệu và trạng thái từng mục: [documentation-plan.md](documentation-plan.md).

## Bắt đầu

| Tài liệu | Nội dung |
| --- | --- |
| [README gốc](../README.md) | Tổng quan, Docker, benchmark |
| [Getting started](getting-started.md) | Từ repo trống đến Voice Session đầu tiên |
| [Kiến trúc](architecture.md) | Thành phần, luồng voice, dữ liệu, bảo mật |
| [CONTEXT](../CONTEXT.md), [GLOSSARY](../GLOSSARY.md) | Domain model và thuật ngữ |

## Tham chiếu

| Tài liệu | Nội dung |
| --- | --- |
| [Cấu hình](reference/configuration.md) | Mọi khóa `config.toml` và biến môi trường |
| [WebSocket Voice Protocol V1](reference/websocket-protocol-v1.md) | Wire contract cho client |
| [Admin API](reference/admin-api.md) | Danh mục endpoint quản trị |
| [Database schema](reference/database-schema.md) | Bảng theo miền, migration |
| [API](api/) | Studio Assistant, System MCP, Inference API, provider bindings, live testing, tool allowlist, Postman collection |
| [Flow](flows/README.md) | WebSocket, VAD, ASR, LLM, TTS, interrupt, Device MCP, Task Flow |
| [Mục lục ADR](adr/README.md) | 160 quyết định kiến trúc theo chủ đề, kèm trạng thái |

## Hướng dẫn theo tính năng

| Hướng dẫn | Nội dung |
| --- | --- |
| [Device: admission và enrollment](guides/device-enrollment-and-admission.md) | Thêm Device, mã sáu chữ số, OTA |
| [Nhận dạng người nói](guides/speaker-recognition.md) | `off`/`observe`, đăng ký, giới hạn |
| [Providers](guides/providers.md) | Adapter, nguồn config/database, binding, test |
| [LLM Gateway](guides/llm-gateway.md) | Pool tài khoản OAuth |
| [Jobs, Recipes, Skills](guides/jobs-and-skills.md) | Tác vụ nền, Task Recipe, viết skill |
| [Knowledge Wiki](guides/knowledge-wiki.md) | Vault, Auto-Flow, Wiki Chat, git sync |
| [Memory](guides/memory.md) | Memory Vault theo Device |
| [Web crawl](guides/web-crawl.md) | Crawl Flow, đăng nhập, lịch |
| [Module browser](guides/browser-module.md) | CDP, role, triển khai |
| [MCP](guides/mcp.md) | Device, External, System, Knowledge |
| [Thông báo, nhắc nhở, push](guides/notifications-reminders-push.md) | Reminder, Notification Hub, MQTT |
| [Dùng Vela Studio](guides/studio.md) | Bản đồ trang và quy trình thường dùng |

## Tài liệu chi tiết theo chủ đề

| Chủ đề | Tài liệu |
| --- | --- |
| Tác vụ nền, Skills | [Flow 16](flows/16-task-flow-multi-kind-artifacts.md), [Task recipes](task-recipes-baseline.md), [ADR 0127](adr/0127-orchestrator-flow-task-and-wiki-runtime.md) |
| Knowledge Wiki | [docs/knowledge/](archive/knowledge-v3/README.md), [LLM Wiki](llm-wiki.md), [Wiki chat API](api/knowledge-wiki-chat.md), [Git sync](api/knowledge-git-sync.md) |
| Obsidian | [docs/obsidian-plugin/](obsidian-plugin/README.md) |
| Memory | [Memory implementation guide](archive/javis-memory-system-implementation-guide.md), [ADR 0135](adr/0135-memory-core-runtime.md) |
| LLM Gateway | [LLM gateway redesign](llm-gateway-call-redesign.md), [ADR 0130](adr/0130-internal-llm-gateway-oauth-account-pools.md), [Provider gateway: luồng và triển khai](gateway-provider-implementation.md), [Inference API](api/inference-api.md), [Speech trên Inference API](inference-api-speech-design.md) |
| MCP | [Device MCP](flows/07-device-mcp.md), [MCP redesign](mcp-redesign.md), [System MCP](api/system-mcp.md) |
| Web crawl, browser | [Web crawl design](web-crawl-design.md), [Browser module](chromium-browser-module-implementation-guide.md) |
| Push, nhắc nhở | [Device push MQTT](device-push-mqtt-setup.md), [Device presence](api/device-presence.md) |
| Provider | [Provider config bindings](api/provider-config-bindings.md), [Provider health & usage](provider-health-and-llm-usage-design.md), [providers/](providers/) |
| Studio (admin web) | [apps/admin-web/docs/](../apps/admin-web/docs/README.md) |
| Firmware | [firmware/esp32](../firmware/esp32/README.md) |
| Firmware Luckfox 86 Panel | [firmware/luckfox-86-panel](../firmware/luckfox-86-panel/README.md) |
| Cập nhật firmware | [Thiết kế cập nhật firmware](firmware-update-design.md) |

## Vận hành

| Tài liệu | Nội dung |
| --- | --- |
| [Triển khai](operations/deployment.md) | Gói native, Docker Compose, browser, MQTT, HTTPS |
| [Sao lưu, khôi phục, nâng cấp](operations/backup-restore-upgrade.md) | System Backup, lịch backup, nâng cấp |
| [Bảo mật và hardening](operations/security-hardening.md) | Xác thực, bí mật, mạng, checklist |
| [Quan sát](operations/observability.md) | Health, log, metrics, cảnh báo |
| [Xử lý sự cố](operations/troubleshooting.md) | Triệu chứng và cách xử lý |
| [Admin password upgrade](admin-password-login-upgrade.md) | Nâng cấp đăng nhập Admin |
| [SECURITY](../SECURITY.md) | Mô hình bảo mật, báo lỗ hổng |
| Docker | Mục "Docker" trong [README gốc](../README.md) |

## Kiểm thử

[Chiến lược test](testing/00-test-strategy.md) · [Mục lục testing](testing/README.md)

## Đóng góp

[Phát triển](development/README.md) · [Mở rộng hệ thống](development/extending.md) · [CONTRIBUTING](../CONTRIBUTING.md) · [CHANGELOG](../CHANGELOG.md) · [AGENTS.md](../AGENTS.md) · [Issue tracker](agents/issue-tracker.md)

## Tài liệu cũ

Tài liệu của runtime Plugin/Job V3 và nhánh Knowledge V3 (đã bị thay bởi [ADR 0127](adr/0127-orchestrator-flow-task-and-wiki-runtime.md)) nằm ở [archive/](archive/README.md), chỉ để tra cứu lịch sử. Các tài liệu thiết kế gốc còn ở thư mục chính (ví dụ `*-redesign.md`, `*-design.md`) có dòng trạng thái ở đầu; hành vi hiện tại theo ADR và hướng dẫn tương ứng.
