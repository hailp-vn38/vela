# Sao lưu, khôi phục và nâng cấp

## 1. Cần sao lưu gì

| Dữ liệu | Nơi lưu | Cách backup |
| --- | --- | --- |
| Control plane: Agents, Templates, Providers, Devices, Speakers, reminders, gateway accounts, transcript, audit | `[database].url` (mặc định cho cài đặt mới `data/server/vela.db`) | System Backup (mục 2) hoặc sao chép file khi server dừng |
| Tin tức, nguồn RSS, chủ đề và lịch thu thập | `data/news/news.sqlite` với cấu hình mặc định mới | Dừng server rồi sao chép file |
| Task store | `[orchestrator].tasks_store_dir` (`tasks.db`, `tasks.owner.lock`) | Dừng server rồi sao chép thư mục |
| Agent state, prompts, Skills, báo cáo, work files | `store_dir`, `prompts_dir`, `skills_dir`, `reports_dir`, `work_dir` | Sao chép thư mục |
| Wiki | `[wiki].vault_dir` (Markdown + index dẫn xuất) | Sao chép, hoặc dùng git sync (`[wiki.sync]`) |
| Memory | `[memory].vault_dir` | Sao chép, **gồm khóa HMAC tombstone trong `_deployment`** |
| Khóa mã hóa credential | `credential-keys.json` hoặc `VOICE_CREDENTIAL_KEY_*` | Sao chép riêng, lưu **tách** khỏi database và backup của nó |
| Cấu hình | `config.toml`, `secrets.env` | Sao chép |
| Cài đặt hệ thống | Bảng `system_settings` trong database server | Chỉ có khi sao chép file DB; Bundle không chứa bảng này |
| Model | `models/` | Không cần: provider tải lại; chỉ backup nếu muốn tránh tải |

System Backup chỉ là backup của control-plane database, không phải bản sao toàn bộ deployment. Index dẫn xuất của Wiki/Memory dựng lại được (`/knowledge/index/rebuild`, `/memory/index/rebuild`) nên không bắt buộc.

Mất khóa credential thì mọi token provider/MCP/gateway đã lưu không giải mã được. Lộ khóa cùng database thì credential bị lộ: đừng lưu chung.

## 2. System Backup (online)

Endpoint Admin, cần Admin Web Token ([admin-api.md](../reference/admin-api.md)):

| Endpoint | Tác dụng |
| --- | --- |
| `GET /api/admin/system/backup/export` | Xuất **Database Backup Bundle** (`.json`, theo business key, mang được giữa các deployment) hoặc **Database Snapshot** (`.db`, dùng `VACUUM INTO`, nhất quán) |
| `POST /api/admin/system/backup/inspect` | Xem nội dung bundle/snapshot, chỉ đọc, không thay đổi gì |
| `POST /api/admin/system/backup/import` | Nhập online trong một transaction `BEGIN IMMEDIATE`, ghi một audit event, nạp lại cache khi commit |

Hành vi quan trọng ([ADR 0131](../adr/0131-database-backup-export-and-transactional-import.md)):

- Import không thay file đang mở. Snapshot `.db` được mở chỉ đọc ở file tạm rồi chiếu thành bundle theo business key, nên không cần restart và không làm hỏng WAL.
- Credential giữ nguyên dạng đã mã hóa, gắn với khóa tự nhiên (`provider:<key>`, `mcp:<key>`, `gateway_account:<account_key>`, `notification_channel:<kind>`), nên vẫn đọc được sau khi row ID bị ánh xạ lại **nếu dùng cùng khóa**. Khi nhập sang deployment khác khóa, đặt `clear_unreadable_credentials` để xóa riêng các credential không đọc được (gateway account chuyển sang `reauth_required`); phần cấu hình vẫn nhập được.
- Virtual Device `web_assistant` là singleton, được khớp theo `kind`.
- Import có thể ánh xạ lại Device row ID. **Không ghép `tasks.db` cũ với control-plane vừa import sang deployment mới**: task cũ có thể trỏ nhầm Device.

Tên tham số chính xác của từng endpoint: xem `app/admin/system/backup.rs`.

## 3. Backup file (offline) theo lịch

Với SQLite đang chạy, đừng `cp` file `.db` khi có ghi. Hai cách an toàn:

1. Dùng System Backup export dạng snapshot (online, nhất quán).
2. Dừng server (`docker compose stop server` trong thư mục cài), sao chép `data/` (gồm `vela.db`, `-wal`, `-shm`) cùng `tasks_store_dir` và vault, rồi chạy lại.

Gợi ý lịch: snapshot hằng ngày, vault Wiki bằng git sync, khóa credential sao chép một lần và mỗi lần xoay khóa. Thử khôi phục định kỳ trên một deployment tách biệt.

## 4. Khôi phục

**Cùng deployment, mất một phần dữ liệu:** `inspect` bundle rồi `import` (chế độ merge/replace theo tham số của endpoint). Kiểm tra audit log (`GET /api/admin/system/audit-logs`).

**Dựng lại máy mới:**

1. Cài cùng hoặc mới hơn phiên bản đã backup (migration chỉ đi tiến).
2. Đặt lại `config.toml`, `secrets.env` và **cùng** file khóa credential.
3. Khôi phục `data/` (hoặc dùng `import` trên database trống), `tasks_store_dir` cũ **chỉ khi** database control-plane cũng là bản gốc cùng thời điểm.
4. Khôi phục vault Wiki/Memory và các thư mục Orchestrator.
5. Khởi động; kiểm `/ready`, rồi dựng lại index nếu cần.

## 5. Nâng cấp

Migration database chỉ đi tiến ([ADR 0063](../adr/0063-forward-only-schema-migrations.md)) và chạy khi khởi động nếu `database.migrate_on_start = true`. **Không có rollback schema**: quay về bản cũ cần backup trước khi nâng cấp.

Trước mỗi lần nâng cấp: export snapshot, sao chép `tasks_store_dir` và vault, ghi lại phiên bản hiện tại.

### Docker

```bash
curl -fsSL https://github.com/hailp-vn38/vela/releases/latest/download/install.sh | bash -s -- --dir <thư mục cài>
```

Thêm `--version <tag>` để ghim phiên bản. Script thay file Compose và tag image trong `.env`, giữ config, secrets và data. Đọc [CHANGELOG](../../CHANGELOG.md) trước khi nâng cấp.

### Các nâng cấp đặc biệt

- **Đổi vị trí database.** Dừng server, chuyển database server vào `data/server/` và `news.sqlite` vào `data/news/`, kèm các file SQLite `-wal` và `-shm` nếu có. Đặt `[database].url` theo tên file server đã chuyển.
- **Từ `voice-agent`.** `VOICE_AGENT_*` vẫn được đọc dưới tên `VELA_*`. Dừng stack `voice-agent-prod` trước khi `up` `vela-prod`.
- **Admin password login:** xem [admin-password-login-upgrade.md](../admin-password-login-upgrade.md).
- **Job DB cũ:** script chuyển dữ liệu nền cũ đã bị gỡ; nâng cấp từ schema 105–108 không còn được hỗ trợ (xem ADR 0127).
- **Xoay khóa credential:** thêm khóa mới vào file khóa với `current_version` mới, giữ khóa cũ cho đến khi mọi bản ghi được ghi lại.

## 6. Checklist

- [ ] Có snapshot database và khóa credential từ cùng thời điểm
- [ ] Đã sao chép `tasks_store_dir`, vault Wiki/Memory (gồm `_deployment`)
- [ ] `/ready` trả 200 sau nâng cấp, Studio đăng nhập được
- [ ] Đã thử khôi phục trên máy tách biệt trong 90 ngày qua
