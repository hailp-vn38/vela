# Database schema

Schema SQLite của control plane (`vela.db`). Nguồn: `crates/vela-server/migrations/` (forward-only, chạy khi khởi động nếu `database.migrate_on_start = true`). Tài liệu này nhóm bảng theo miền; cột chi tiết xem file migration. Các migration cũ đã gộp vào `0001_initial.sql`; bảng thêm sau có ghi số migration.

## 1. Các kho dữ liệu

| Kho | Sở hữu | Ghi chú |
| --- | --- | --- |
| `vela.db` | `vela-server` (SQLx) | Control plane; một process, filesystem local ([ADR 0073](../adr/0073-required-database-and-device-admission.md), [ADR 0064](../adr/0064-sqlite-contention-without-application-retry.md)) |
| `orchestrator.db` + `owner.lock` | Crate `orchestrator` | Tasks/Jobs, session của agent nền; không nằm trong migration của server |
| Wiki vault | `WikiEngine` | Markdown + index hybrid dẫn xuất, dựng lại được |
| Memory vault | `MemoryCore` | Markdown + index dẫn xuất; khóa HMAC tombstone trong `_deployment` |

ADR 0120 (ba database riêng) đã bị thay bởi [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md): control-plane giữ Devices, Reminders, Agents, Templates, Providers, Speakers, Transcripts; crate `orchestrator` giữ `orchestrator.db`.

## 2. Bảng theo miền

### Danh tính và cấu hình

| Bảng | Vai trò |
| --- | --- |
| `agents`, `agent_templates`, `agent_template_assignments` | Agent, Template và gán Template cho Agent |
| `providers`, `template_provider_bindings` | Provider trong database (credential mã hóa ở `credential_json`) và binding VAD/ASR/LLM/TTS/speaker theo Template, nguồn `database` hoặc `gateway` |
| `server_provider_defaults` | Provider mặc định của server cho từng loại VAD/ASR/LLM/TTS |
| `system_settings` | Cài đặt hệ thống trên Admin web, một dòng, kèm hai mật khẩu Device Push đã mã hóa (0002) |
| `devices` | Device (gồm `kind`, Virtual Device `web_assistant` singleton; `memory_mode`) |
| `device_enrollments` | Mã enrollment sáu chữ số |
| `device_firmware` | Bản firmware Device đang chạy và lần cập nhật đang chờ (0006) |
| `admin_auth` | Hash Admin Password, revision token, cờ buộc đổi |
| `admin_audit_events` | Audit mutation quản trị |
| `history_messages` | Transcript lưu trữ |

Credential dạng ciphertext gắn khóa tự nhiên theo [ADR 0083](../adr/0083-admin-managed-resource-credentials.md).

### MCP và quyền tool

| Bảng | Vai trò |
| --- | --- |
| `mcp_servers`, `agent_mcp_bindings` | External MCP và binding vào Agent |
| `external_tool_observations`, `agent_external_tool_allowlist` | Tool đã quan sát và allow-list theo Agent |
| `system_mcp_grants`, `system_mcp_token_revocations` | Quyền và thu hồi token System MCP |

### Speaker

`agent_speaker_policies`, `speakers`, `agent_speaker_candidates`, `speaker_enrollment_drafts`, `speaker_enrollment_samples`, `agent_speaker_template_grants`, `speaker_catalog`, `speaker_calibration_catalog`, `speaker_calibration_evidence`, `speaker_voiceprints`, `speaker_quick_captures`.

### Reminder và thông báo

| Bảng | Vai trò |
| --- | --- |
| `device_reminders`, `reminder_delivery_attempts`, `device_reminder_sync`, `device_reminder_cached_items`, `reminder_mutation_keys` | Reminder bền vững theo Device, lần phát, đồng bộ revision, cache, khóa idempotency |
| `notification_settings_state`, `notification_channel_configs`, `notifications_inbox`, `notification_outbox` | Notification Hub |

### LLM Gateway, usage, Inference API

| Bảng | Vai trò |
| --- | --- |
| `llm_gateway_accounts` | Tài khoản OAuth/cookie của gateway, credential mã hóa |
| `llm_gateway_models` | Model của LLM Gateway |
| `llm_usage_hourly` | Lượng dùng LLM tổng hợp theo giờ |
| `inference_api_keys`, `inference_api_aliases`, `inference_api_usage_hourly` | API key, alias model, usage Inference API |

### Knowledge và hội thoại Wiki

`wiki_conversations`, `wiki_conversation_messages`. Wiki Auto-Flow và thu thập nguồn: `autoflow_released_sources`, `collection_items`, `deferred_wiki_ingest`, `wiki_reviews` (0007). Bảng Knowledge thế hệ trước: xem mục 3.

### Web crawl

`crawl_flows`, `crawl_sessions`, `crawl_pages`, `crawl_runs` ([web-crawl-design](../web-crawl-design.md)).

### Provider runtime

`provider_runtime_memory_estimates`: bộ nhớ resident đã học theo dấu vân tay của runtime local. Mỗi dòng giữ `peak_bytes` lớn nhất từng đo và số lần đo (`samples`). Manager đọc bảng một lần khi khởi động. Xóa một dòng rồi khởi động lại để bỏ giá trị đã học bị sai ([ADR 0165](../adr/0165-adaptive-provider-runtime-memory-admission.md)).

## 3. Bảng kế thừa (runtime Job cũ)

Migration `0005_drop_legacy_job_tables` xóa 17 bảng của engine Job/plugin/Knowledge cũ (`job_*`, `plugin_*`, `core_plugin_settings`, `knowledge_proposals`, `knowledge_draft_resolutions`) mà [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md) đã thay bằng orchestrator. Bảng `jobs` còn trong schema nhưng không còn được dùng; `background_settings` và `knowledge_processing_settings` vẫn được đọc.

## 4. Quy ước và ràng buộc

- **Khóa tự nhiên:** tài nguyên có `key` ổn định (`[a-z0-9_]`, tối đa 64 byte); row ID là cục bộ theo deployment và có thể bị ánh xạ lại khi import backup.
- **Credential:** lưu ciphertext AES-256-GCM, AAD gắn khóa tự nhiên (`provider:<key>`, `mcp:<key>`, `gateway_account:<account_key>`, `notification_channel:<kind>`).
- **Singleton:** Virtual Device `kind = 'web_assistant'` duy nhất (`ux_devices_single_web_assistant`).
- **Idempotency:** `reminder_mutation_keys`, `notifications_inbox.dedup_key`.
- **Bundle/snapshot backup** chiếu bảng theo business key: [backup-restore-upgrade](../operations/backup-restore-upgrade.md).

## 5. Migration

- Forward-only, không có down migration ([ADR 0063](../adr/0063-forward-only-schema-migrations.md)).
- Thêm migration: tạo `NNNN_tên.sql` với số kế tiếp trong `crates/vela-server/migrations/`, kiểm tra bằng test database của crate, và giữ truy vấn SQLx trong `database/`.
- Backup trước khi nâng cấp: không thể hạ cấp schema.

## 6. Xem schema trên bản chạy

```bash
sqlite3 data/server/vela.db ".tables"
sqlite3 data/server/vela.db ".schema devices"
```

Chỉ đọc khi server đang chạy (mở `-readonly`), và không ghi trực tiếp vào database.
