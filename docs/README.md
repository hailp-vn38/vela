# Mục lục tài liệu

Tài liệu ở đây mô tả hệ thống **hiện tại**. Lý do thiết kế nằm trong [ADR](adr/README.md); spec và ticket của việc đang làm nằm trong `.scratch/`.

## Bắt đầu

| Tài liệu | Nội dung |
| --- | --- |
| [README gốc](../README.md) | Tổng quan, Docker, benchmark |
| [Getting started](getting-started.md) | Từ repo trống đến Voice Session đầu tiên |
| [Kiến trúc](architecture.md) | Thành phần, luồng, ranh giới |
| [CONTEXT](../CONTEXT.md), [GLOSSARY](../GLOSSARY.md) | Thuật ngữ |

## Hướng dẫn theo tính năng (`guides/`)

| Nhóm | Hướng dẫn |
| --- | --- |
| Quản trị | [Vela Studio](guides/studio.md) |
| Thiết bị | [Admission và enrollment](guides/device-enrollment-and-admission.md), [cập nhật firmware](guides/firmware-update.md), [thông báo, nhắc nhở, push](guides/notifications-reminders-push.md), [nhận dạng người nói](guides/speaker-recognition.md) |
| Model | [Providers](guides/providers.md), [LLM Gateway](guides/llm-gateway.md), [OpenCode Free](guides/opencode-free.md) |
| Công cụ | [MCP](guides/mcp.md), [module browser](guides/browser-module.md), [web crawl](guides/web-crawl.md) |
| Tác vụ nền | [Jobs, Recipes, Skills](guides/jobs-and-skills.md) |
| Tri thức | [Knowledge Wiki](guides/knowledge-wiki.md), [Memory](guides/memory.md), [plugin Obsidian](guides/obsidian-plugin.md), [kit cho agent ngoài](client-agent-wiki-kit/README.md) |

## Tham chiếu

| Tài liệu | Nội dung |
| --- | --- |
| [Cấu hình](reference/configuration.md) | Mọi khóa `config.toml` và biến môi trường |
| [WebSocket Voice Protocol V1](reference/websocket-protocol-v1.md) | Wire contract cho client |
| [Admin API](reference/admin-api.md) | Danh mục endpoint quản trị |
| [Database schema](reference/database-schema.md) | Bảng theo miền, migration |
| [Hiệu năng TTS Bambu](reference/bambu-tts-performance.md) | Số đo và cách chọn số luồng |
| [Flow](flows/README.md) | Trình tự, invariant và test của từng luồng |

Chi tiết từng API (`api/`): [Inference API](api/inference-api.md) · [Studio Assistant](api/studio-assistant.md) · [System](api/system.md) · [System MCP](api/system-mcp.md) · [Provider bindings](api/provider-config-bindings.md) · [Tool allowlist](api/tool-allowlist.md) · [Wiki Chat](api/knowledge-wiki-chat.md) · [Wiki git sync](api/knowledge-git-sync.md) · [Device presence](api/device-presence.md) · [Live testing](api/live-testing.md) · [Postman](api/00-all-apis.postman_collection.json)

## Vận hành (`operations/`)

| Tài liệu | Nội dung |
| --- | --- |
| [Triển khai](operations/deployment.md) | Docker Compose, browser, HTTPS |
| [Device Push (MQTT)](operations/device-push-mqtt.md) | HiveMQ Cloud, Mosquitto, ACL |
| [Deploy key cho Wiki git sync](operations/wiki-git-sync-deploy-key.md) | Kết nối repo GitHub |
| [Sao lưu, khôi phục, nâng cấp](operations/backup-restore-upgrade.md) | Lịch backup, khôi phục, nâng cấp |
| [Bảo mật và hardening](operations/security-hardening.md) | Xác thực, bí mật, mạng, checklist |
| [Quan sát](operations/observability.md) | Health, log, metrics, cảnh báo |
| [Xử lý sự cố](operations/troubleshooting.md) | Triệu chứng và cách xử lý |

## Phát triển

[Môi trường và quy trình](development/README.md) · [Mở rộng hệ thống](development/extending.md) · [Kiểm thử](testing/README.md) · [CONTRIBUTING](../CONTRIBUTING.md) · [CHANGELOG](../CHANGELOG.md) · [AGENTS.md](../AGENTS.md) · [Issue tracker](agents/issue-tracker.md)

Tài liệu của từng phần: [Studio](../apps/admin-web/docs/README.md) · [firmware ESP32](../firmware/esp32/README.md) · [Luckfox 86 Panel](../firmware/luckfox-86-panel/README.md)

## Quy tắc

- Mỗi chủ đề một file. Có file rồi thì sửa file đó, không tạo bản `-v2` hay `-redesign`.
- Bản thiết kế, đánh giá và kế hoạch để ở `.scratch/<tính năng>/`. Làm xong thì chuyển phần còn đúng vào guide, flow hoặc ADR.
- Không giữ tài liệu cũ trong `docs/`; Git giữ lịch sử.
