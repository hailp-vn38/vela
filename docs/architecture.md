# Kiến trúc tổng quan

Tài liệu này nối các thành phần lại với nhau và trỏ tới ADR/flow cho từng chi tiết. Thuật ngữ: [CONTEXT.md](../CONTEXT.md), [GLOSSARY.md](../GLOSSARY.md).

## 1. Thành phần

```mermaid
flowchart LR
    subgraph Clients
        D[Device / firmware]
        B[Studio trên trình duyệt]
        MC[Client agent MCP]
    end
    subgraph vela-server
        T[Transport: OTA, WS V1, Admin API, Inference API, MCP endpoints]
        S[SessionActor mỗi Voice Session]
        W[Workers: VAD, ASR, TTS]
        P[Providers: local ONNX / remote]
        TM[orchestrator: Jobs, lịch, Wiki Auto-Flow]
        K[Wiki + Memory vaults]
        DB[(vela.db)]
    end
    D -->|WS V1 + Opus| T
    B -->|Admin API, WS Assistant| T
    MC -->|Streamable HTTP| T
    T --> S --> W --> P
    S --> TM
    TM --> K
    T --> DB
    TM --> TDB[(orchestrator.db)]
```

| Thành phần | Vị trí | Vai trò |
| --- | --- | --- |
| `vela-server` | `crates/vela-server/` | Server chính: transport, session, providers, workers, services, database |
| `web-crawl` | `crates/web-crawl/` | Engine crawl: frontier, robots, politeness, scope, thay đổi nội dung ([ADR 0162](adr/0162-web-crawl-engine-boundary.md)) |
| `orchestrator` | `crates/orchestrator/` | Runtime agent và Task: session, run, sub-agent, lịch, recipe, artifact |
| `wiki` | `crates/wiki/` | Vault Wiki, sync, tool; binary stdio `wiki-mcp` build bằng `--features mcp` |
| `music` | `crates/music/` | Tìm nhạc, tải và giải mã YouTube Music, xuất PCM 48 kHz mono; binary `music-player` cho panel (lệnh JSON qua stdin, PCM ra stdout) |
| Vela Studio | `apps/admin-web/` | Quản trị Vue 3 + Studio Assistant |
| Plugin Obsidian | `apps/wiki-obsidian/` | Tích hợp Obsidian |
| Firmware | `firmware/esp32/` | Client tham chiếu cho thiết bị |
| UI chung | `packages/knowledge-ui/` | Thành phần Knowledge dùng lại |

Các crate còn lại trong workspace: `browser`, `news`, `recurrence`, `llm-gateway`, `llm-types`, `secrets`. Vai trò từng crate: [AGENTS.md](../AGENTS.md).

## 2. Mô-đun trong `vela-server`

| Mô-đun | Nội dung |
| --- | --- |
| `app/` | Router, startup, `AppState`; con: `transport` (WS, vision, CORS), `admin`, `enrollment` (OTA, activation), `assistant`, `inference_api`, `mcp_server`, `wiki_sync`, `knowledge_write_gate` |
| `protocol/` | Kiểu message client/server V1 ([đặc tả](reference/websocket-protocol-v1.md)) |
| `session/` | `SessionActor`, profile hiệu lực, state matrix |
| `workers/` | Pool VAD/ASR/TTS/speaker, admission, supervision, slot |
| `providers/` | Registry biên dịch sẵn, factory, health probe, capacity, runtime manager; adapter ASR/LLM/TTS/VAD/speaker |
| `services/` | `device`, `device_push`, `memory`, `llm_usage`, `notifications`, `notification_hub`, `task_flow`, `crawl`, `inference_api`, `provider`, `system`, `wiki_chat` |
| `tools/` | Builtin tools, Device MCP, External MCP, System MCP, Knowledge MCP, catalog, host, giới hạn |
| `browser/` | Module CDP: session, crawl, connected, policy ([browser guide](chromium-browser-module-implementation-guide.md)) |
| `database/` | Truy cập SQLx theo miền: identity, providers, templates, history, mcp, speakers, security, backup, llm_usage, notifications… |
| `config/` | Nạp và kiểm tra cấu hình ([tham chiếu](reference/configuration.md)) |
| `lifecycle/`, `startup_handshake.rs` | Khởi động một chuỗi, drain khi tắt ([ADR 0158](adr/0158-single-startup-sequence-and-side-effect-free-router.md)) |
| `benchmark/`, `bin/` | Benchmark provider; binary `provider-bench`, `provider-runtime-bench` |

## 3. Luồng voice

```mermaid
sequenceDiagram
    participant C as Client
    participant A as SessionActor
    participant V as VAD
    participant R as ASR
    participant L as LLM
    participant T as TTS
    C->>A: Opus 16 kHz
    A->>V: PCM
    V-->>A: điểm kết thúc câu
    A->>R: câu nói
    R-->>A: văn bản
    A->>L: lượt hội thoại (tools: Device/External MCP, builtin)
    L-->>A: stream câu trả lời
    A->>T: các đoạn có thể đọc
    T-->>A: PCM
    A-->>C: Opus 24 kHz
```

Điểm bất biến:
- Mỗi kết nối có đúng một `SessionActor` giữ state, và một writer duy nhất gửi frame qua ba hàng đợi có chặn (urgent > control > audio). Worker provider không sở hữu socket.
- Admission diễn ra trước HTTP 101: kiểm Device, chọn profile Agent/Template, giữ lease provider và discovery External MCP. Provider bắt buộc lỗi trả 503; MCP lỗi chỉ loại bỏ tool.
- Mỗi turn kết thúc bằng một terminal outcome; abort và barge-in hủy theo generation gate.

Chi tiết: [Flow 01–07](flows/README.md).

## 4. Tác vụ nền

Crate `orchestrator` sở hữu `orchestrator.db`, chạy hai flow: `daily_root` (nghiên cứu, staging, reminders) và `wiki_root` (thu thập, nạp, biên tập Wiki), và kích hoạt Wiki Auto-Flow khi có nguồn Markdown mới ([ADR 0127](adr/0127-orchestrator-flow-task-and-wiki-runtime.md), [Flow 16](flows/16-task-flow-multi-kind-artifacts.md)). Voice Session có các builtin `task_create/followup/list/detail/cancel`; Reminder của Device chạy qua `ReminderCoordinator` trong `vela.db`. Agent runtime (tool execution, recovery) là `orchestrator-agent`; Skills nằm ở `skills/` và `crates/vela-server/builtin-skills/`.

## 5. Dữ liệu

| Kho | Nội dung | Ghi chú |
| --- | --- | --- |
| `vela.db` (SQLite, `database.url`) | Devices, Agents, Templates, Providers, Speakers, Transcripts, Reminders, credential mã hóa, LLM usage | Một process, filesystem local; migration forward-only ([ADR 0063](adr/0063-forward-only-schema-migrations.md)) |
| `orchestrator.db` (`orchestrator.store_dir`) | Tasks/Jobs, session của agent nền | Có `owner.lock` |
| Wiki vault (`wiki.vault_dir`) | Markdown + index hybrid dẫn xuất | Đồng bộ git tùy chọn |
| Memory vault (`memory.vault_dir`) | Memory riêng theo Device | Tách khỏi Wiki ([ADR 0119](adr/0119-memory-wiki-separated-ownership.md)) |
| `models/` | Model provider local | Tải trên trang Models của Studio ([ADR 0171](adr/0171-web-managed-models-and-providers.md)) |

Khóa mã hóa credential (AES-256-GCM) nằm ngoài SQLite. Xem [ADR 0083](adr/0083-admin-managed-resource-credentials.md).

## 6. Mặt phẳng điều khiển và bảo mật

- Admin API (`/api/admin/*`) chỉ mount khi `api.enabled`; đăng nhập bằng Admin Password, nhận Admin Web Token ký bằng `api.jwt_secret` ([ADR 0051](adr/0051-separate-authenticated-admin-api.md)).
- Voice bearer (`auth.token`), Admin JWT và khóa JWT của System MCP là ba bí mật độc lập.
- Device phải được admit từ database; Virtual Device của Studio Assistant dùng ticket một lần và Origin tin cậy.
- External MCP chạy ở phía server, có allow-list host, giới hạn catalog và duyệt tool ([ADR 0056](adr/0056-external-mcp-outbound-network-policy.md)).
- Speaker recognition chỉ để cá nhân hóa, không phải xác thực.
- Thay đổi quản trị có audit tối thiểu ([ADR 0058](adr/0058-minimal-admin-mutation-audit.md)).

## 7. Mở rộng

- **Provider mới:** thêm adapter vào registry biên dịch sẵn ([ADR 0043](adr/0043-compile-time-provider-registry.md), [ADR 0068](adr/0068-compile-time-qualification-providers.md)), tạo provider trên Studio, đo bằng benchmark ([ADR 0159](adr/0159-single-provider-benchmark-module.md)).
- **Tool mới:** builtin trong `tools/builtin.rs` hoặc qua MCP (Device/External); quy định allow-list trong [tool-allowlist](api/tool-allowlist.md).
- **Skill mới:** thư mục Markdown trong `skills/` ([ADR 0142](adr/0142-single-skill-discovery-and-builtin-skill-upgrades.md)).

## 8. Đọc tiếp

[Mục lục tài liệu](README.md) · [Getting started](getting-started.md) · [Kiểm thử](testing/README.md) · [ADR](adr/)
