# vela-server

Server chính: điều phối ASR → LLM → TTS qua WebSocket Voice Protocol V1, control plane (Admin API), tác vụ nền, Wiki/Memory, MCP, và các dịch vụ vận hành. Tổng quan sản phẩm: [README gốc](../../README.md); kiến trúc: [docs/architecture.md](../../docs/architecture.md); phát triển: [docs/development/](../../docs/development/README.md).

## Bố cục

| Đường dẫn | Nội dung |
| --- | --- |
| `src/app/` | Router, startup, `AppState`, `transport` (WS), `admin`, `enrollment`, `assistant`, `inference_api`, `mcp_server`, `wiki_sync` |
| `src/protocol/` | Kiểu message V1 ([đặc tả](../../docs/reference/websocket-protocol-v1.md)) |
| `src/session/` | `SessionActor` và state phiên |
| `src/workers/` | Pool VAD/ASR/TTS/speaker |
| `src/providers/` | Adapter provider, registry, health, runtime manager |
| `src/services/` | `task_flow`, `crawl`, `memory`, `llm_gateway`, `notification_hub`, `device_push`... |
| `src/tools/` | Builtin, Device/External/System/Knowledge MCP |
| `src/browser/` | Module CDP |
| `src/database/` | Truy cập SQLx theo miền |
| `src/config/` | Nạp và kiểm tra cấu hình |
| `migrations/` | Migration SQLite (forward-only) |
| `builtin-skills/`, `builtin-crawl-flows/` | Skill và Crawl Flow nhúng vào binary |
| `models/`, `skills/` | Dữ liệu chạy (thường bị `.gitignore`) |
| `tests/` | Bài test tích hợp |

## Binary

`vela-server` (chính), `provider-bench`, `provider-runtime-bench` (benchmark provider thật), `zerotts-core-check`.

## Chạy và kiểm thử

```bash
VELA_CONFIG=config.toml cargo run --locked -p vela-server --bin vela-server
scripts/agent-test.sh targeted <bộ-lọc> vela-server
scripts/agent-test.sh check vela-server
```

Không gọi `cargo test` trực tiếp. Thư viện `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow` build từ crates.io; quy trình sửa chúng: [AGENTS.md](../../AGENTS.md) và [CONTRIBUTING.md](../../CONTRIBUTING.md).
