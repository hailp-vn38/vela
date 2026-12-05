# Database schema

Schema SQLite của control plane (`vela.db`). Nguồn: `crates/vela-server/migrations/` (66 file `0001`–`0147`, forward-only, chạy khi khởi động nếu `database.migrate_on_start = true`). Tài liệu này nhóm bảng theo miền; cột chi tiết xem file migration. Danh sách bảng được suy từ các câu lệnh `CREATE/DROP/RENAME TABLE` và đối chiếu thủ công với mã; migration tạo lại bảng (ví dụ 0101) khiến việc suy tự động không hoàn toàn đáng tin, nên coi `sqlite3 data/vela.db .tables` trên bản chạy thật là nguồn đúng nhất.

## 1. Các kho dữ liệu

| Kho | Sở hữu | Ghi chú |
| --- | --- | --- |
| `vela.db` | `vela-server` (SQLx) | Control plane; một process, filesystem local ([ADR 0073](../adr/0073-required-database-and-device-admission.md), [ADR 0064](../adr/0064-sqlite-contention-without-application-retry.md)) |
| `tasks.db` + `tasks.owner.lock` | `TaskManager` (`orchestrator-flow`) | Tasks/Jobs; không nằm trong migration của server |
| Wiki vault | `WikiEngine` | Markdown + index hybrid dẫn xuất, dựng lại được |
| Memory vault | `MemoryCore` | Markdown + index dẫn xuất; khóa HMAC tombstone trong `_deployment` |

ADR 0120 (ba database riêng) đã bị thay bởi [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md): control-plane giữ Devices, Reminders, Agents, Templates, Providers, Speakers, Transcripts; `TaskManager` giữ `tasks.db`.

## 2. Bảng theo miền (migration tạo bảng)

### Danh tính và cấu hình

| Bảng | Vai trò |
| --- | --- |
| `agents`, `agent_templates`, `agent_template_assignments` | Agent, Template và gán Template cho Agent (0001) |
| `providers`, `template_provider_bindings` | Provider trong database (credential mã hóa ở `credential_json`, từ 0100) và binding VAD/ASR/LLM/TTS/speaker theo Template, nguồn `database` hoặc `config` (0001, tạo lại ở 0101) |
| `devices` | Device (gồm `kind`, Virtual Device `web_assistant` singleton; `memory_mode` từ 0141) |
| `device_enrollments` | Mã enrollment sáu chữ số (0005) |
| `admin_auth` | Hash Admin Password, revision token, cờ buộc đổi (0143) |
| `admin_audit_events` | Audit mutation quản trị (0001) |
| `history_messages` | Transcript lưu trữ (0001) |

Credential dạng ciphertext gắn khóa tự nhiên theo [ADR 0083](../adr/0083-admin-managed-resource-credentials.md). Migration 0006 và 0099–0101 bổ sung cấu hình runtime, credential mã hóa và binding theo Template.

### MCP và quyền tool

| Bảng | Vai trò |
| --- | --- |
| `mcp_servers`, `agent_mcp_bindings` | External MCP và binding vào Agent (0001) |
| `external_tool_observations`, `agent_external_tool_allowlist` | Tool đã quan sát và allow-list theo Agent (0008) |
| `system_mcp_grants`, `system_mcp_token_revocations` | Quyền và thu hồi token System MCP (0103) |

### Speaker

`agent_speaker_policies` (0008), `speakers`, `agent_speaker_candidates`, `speaker_enrollment_drafts`, `speaker_enrollment_samples` (0009), `agent_speaker_template_grants` (0012), `speaker_catalog` (0013), `speaker_calibration_catalog`, `speaker_calibration_evidence` (0014), `speaker_voiceprints`, `speaker_quick_captures` (0017).

### Reminder và thông báo

| Bảng | Vai trò |
| --- | --- |
| `device_reminders`, `reminder_delivery_attempts`, `device_reminder_sync`, `device_reminder_cached_items`, `reminder_mutation_keys` | Reminder bền vững theo Device, lần phát, đồng bộ revision, cache, khóa idempotency (0104) |
| `notification_settings_state`, `notification_channel_configs`, `notifications_inbox`, `notification_outbox` | Notification Hub (0137) |

### LLM Gateway, usage, Inference API

| Bảng | Vai trò |
| --- | --- |
| `llm_gateway_accounts` | Tài khoản OAuth/cookie của gateway, credential mã hóa (0138–0140) |
| `llm_usage_hourly` | Lượng dùng LLM tổng hợp theo giờ (0145) |
| `inference_api_keys`, `inference_api_aliases`, `inference_api_usage_hourly` | API key, alias model, usage Inference API (0146) |

### Knowledge và hội thoại Wiki

`wiki_conversations`, `wiki_conversation_messages` (0142). Các bảng Knowledge thế hệ trước (`knowledge_processing_settings`, `knowledge_proposals`, `knowledge_draft_resolutions`, `job_step_knowledge`) được tạo ở 0123–0131; xem mục 3.

### Web crawl

`crawl_flows`, `crawl_sessions`, `crawl_pages`, `crawl_runs` (0147; [web-crawl-design](../web-crawl-design.md)).

### Provider runtime

`provider_runtime_memory_estimates` (0149): bộ nhớ resident đã học theo dấu vân tay của runtime local. Mỗi dòng giữ `peak_bytes` lớn nhất từng đo và số lần đo (`samples`). Manager đọc bảng một lần khi khởi động. Xóa một dòng rồi khởi động lại để bỏ giá trị đã học bị sai ([ADR 0165](../adr/0165-adaptive-provider-runtime-memory-admission.md)).

## 3. Bảng kế thừa (runtime Job cũ)

Migration 0105–0135 tạo các bảng của engine Job/plugin cũ: `background_settings`, `jobs`, `job_steps`, `job_events`, `job_artifacts`, `job_agent_runs`, `job_agent_sessions`, `job_agent_messages`, `job_instruction_snapshots`, `job_*_provider_pins`, `plugin_installations`, `plugin_configs`, `plugin_config_versions`, `job_plugin_config_pins`, `core_plugin_settings`, `knowledge_*`. [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md) thay runtime này bằng `TaskManager`. Khi rà soát mã, nhiều bảng không còn được tham chiếu trong `src/` (chỉ `jobs` và `background_settings` còn xuất hiện). Chúng còn trong schema vì migration chỉ đi tiến. Dữ liệu cũ có thể chuyển bằng `scripts/convert-legacy-background-db.py`. Đừng xóa bảng thủ công; việc dọn cần một migration mới.

## 4. Quy ước và ràng buộc

- **Khóa tự nhiên:** tài nguyên có `key` ổn định (`[a-z0-9_]`, tối đa 64 byte); row ID là cục bộ theo deployment và có thể bị ánh xạ lại khi import backup.
- **Credential:** lưu ciphertext AES-256-GCM, AAD gắn khóa tự nhiên (`provider:<key>`, `mcp:<key>`, `gateway_account:<account_key>`, `notification_channel:<kind>`).
- **Singleton:** Virtual Device `kind = 'web_assistant'` duy nhất (`ux_devices_single_web_assistant`).
- **Idempotency:** `reminder_mutation_keys`, `notifications_inbox.dedup_key`.
- **Bundle/snapshot backup** chiếu bảng theo business key: [backup-restore-upgrade](../operations/backup-restore-upgrade.md).

## 5. Migration

- Forward-only, không có down migration ([ADR 0063](../adr/0063-forward-only-schema-migrations.md)); số thứ tự có khoảng trống (0018–0098 không tồn tại).
- Thêm migration: tạo `NNNN_tên.sql` với số kế tiếp trong `crates/vela-server/migrations/`, kiểm tra bằng test database của crate, và dùng `python3 scripts/check-sqlx-placement.py` để bảo đảm truy vấn SQLx đặt đúng chỗ.
- Backup trước khi nâng cấp: không thể hạ cấp schema.

## 6. Xem schema trên bản chạy

```bash
sqlite3 data/vela.db ".tables"
sqlite3 data/vela.db ".schema devices"
```

Chỉ đọc khi server đang chạy (mở `-readonly`), và không ghi trực tiếp vào database.
