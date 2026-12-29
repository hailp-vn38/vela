# Sao lưu, khôi phục và nâng cấp

## 1. Cần sao lưu gì

| Dữ liệu | Nơi lưu | Cách backup |
| --- | --- | --- |
| Control plane: Agents, Templates, Providers, Devices, Speakers, reminders, gateway accounts, transcript, audit | `[database].url` (mặc định cho cài đặt mới `data/server/vela.db`) | Backup tự động (mục 2) hoặc System Backup (mục 3) |
| Tin tức, nguồn RSS, chủ đề và lịch thu thập | `data/news/news.sqlite` với cấu hình mặc định mới | Backup tự động (mục 2) |
| Jobs: lịch sử, lịch chạy, hội thoại của agent nền | `[orchestrator].store_dir` (`orchestrator.db`) | Backup tự động (mục 2) |
| File kết quả của Job | Thư mục artifact trong `[orchestrator].store_dir` | Sao chép thư mục |
| Agent state, prompts, Skills, báo cáo, work files | `store_dir`, `prompts_dir`, `skills_dir`, `reports_dir`, `work_dir` | Sao chép thư mục |
| Wiki | `[wiki].vault_dir` (Markdown + index dẫn xuất) | Sao chép, hoặc dùng git sync (`[wiki.sync]`) |
| Memory | `[memory].vault_dir` | Sao chép, **gồm khóa HMAC tombstone trong `_deployment`** |
| Khóa mã hóa credential | `credential-keys.json` hoặc `VOICE_CREDENTIAL_KEY_*` | Sao chép riêng, lưu **tách** khỏi database và backup của nó |
| Cấu hình | `config.toml`, `secrets.env` | Sao chép |
| Cài đặt hệ thống | Bảng `system_settings` trong database server | Chỉ có khi sao chép file DB; Bundle không chứa bảng này |
| Model | `models/` | Không bắt buộc: tải lại được trên trang Models; backup nếu muốn tránh tải |

System Backup chỉ là backup của control-plane database, không phải bản sao toàn bộ deployment. Index dẫn xuất của Wiki/Memory dựng lại được (`/knowledge/index/rebuild`, `/memory/index/rebuild`) nên không bắt buộc.

Mất khóa credential thì mọi token provider/MCP/gateway đã lưu không giải mã được. Lộ khóa cùng database thì credential bị lộ: đừng lưu chung.

## 2. Backup tự động và khôi phục cả database

Server tự sao chép ba database SQLite (`vela.db`, `orchestrator.db`, `news.sqlite`) cùng `agent_settings.json` và `knowledge_mcp_settings.json` mỗi ngày một lần vào `data/backups/<YYYY-MM-DD>/` bằng `VACUUM INTO`, nên bản sao nhất quán dù server đang chạy, và giữ 7 ngày gần nhất. Lần đầu chạy khoảng một phút sau khi khởi động. Log: `daily_backup_created` hoặc `daily_backup_failed`.

Các bản này nằm **cùng ổ đĩa** với dữ liệu gốc: chúng cứu được khi lỡ xóa hoặc nâng cấp hỏng, không cứu được khi hỏng ổ. Hãy đồng bộ `data/backups/` sang máy khác.

Khôi phục (server phải dừng; lệnh từ chối nếu database còn đang mở):

```bash
docker compose stop server
```

```bash
docker compose run --rm server restore-database data/backups/2026-12-24
```

```bash
docker compose start server
```

Tham số là một thư mục ngày, hoặc một file `.db` toàn bộ dữ liệu tải từ Admin (chỉ thay database server; đặt file dưới `data/` để container thấy được). Lệnh kiểm tra và sao chép xong mọi file rồi mới thay, và in ra phần nào không có trong bản backup; file bị thay được giữ lại cạnh bản mới với đuôi `.before-restore-<thời điểm>`. Khôi phục từ thư mục ngày là đường duy nhất lấy lại cả những bảng mà import online bỏ qua (mục 3). File kết quả của Job, vault Wiki và khóa credential không nằm trong đó.

## 3. System Backup (online)

Endpoint Admin, cần Admin Web Token ([admin-api.md](../reference/admin-api.md)):

| Endpoint | Tác dụng |
| --- | --- |
| `GET /api/admin/system/backup/export` | Xuất **Database Backup Bundle** (`.json`, theo business key, mang được giữa các deployment) hoặc **Database Snapshot** (`.db`, dùng `VACUUM INTO`, nhất quán) |
| `POST /api/admin/system/backup/inspect` | Xem nội dung bundle/snapshot, chỉ đọc, không thay đổi gì |
| `POST /api/admin/system/backup/import` | Nhập online trong một transaction `BEGIN IMMEDIATE`, ghi một audit event, nạp lại cache khi commit |

Hành vi quan trọng ([ADR 0192](../adr/0192-database-secrets-privacy-and-backup.md)):

- Import không thay file đang mở. Snapshot `.db` được mở chỉ đọc ở file tạm rồi chiếu thành bundle theo business key, nên không cần restart và không làm hỏng WAL.
- Credential giữ nguyên dạng đã mã hóa, gắn với khóa tự nhiên (`provider:<key>`, `mcp:<key>`, `gateway_account:<account_key>`, `notification_channel:<kind>`), nên vẫn đọc được sau khi row ID bị ánh xạ lại **nếu dùng cùng khóa**. Khi nhập sang deployment khác khóa, đặt `clear_unreadable_credentials` để xóa riêng các credential không đọc được (gateway account chuyển sang `reauth_required`); phần cấu hình vẫn nhập được.
- **Import không mang theo:** mật khẩu Admin, cài đặt hệ thống, provider mặc định của server, khóa và alias Inference API, audit event, trang và lần chạy crawl, hội thoại Wiki, sổ thu thập nguồn, thống kê usage, Jobs, tin tức. `inspect` cảnh báo điều này; cần đủ thì dùng `restore-database` (mục 2).
- Virtual Device `web_assistant` là singleton, được khớp theo `kind`.
- Import có thể ánh xạ lại Device row ID. **Không ghép `orchestrator.db` cũ với control-plane vừa import sang deployment mới**: task cũ có thể trỏ nhầm Device.

Tên tham số chính xác của từng endpoint: xem `app/admin/system/backup.rs`.

## 4. Backup sang máy khác

Với SQLite đang chạy, đừng `cp` file `.db` khi có ghi. Hai cách an toàn:

1. Sao chép `data/backups/` (mục 2), hoặc export snapshot từ Admin.
2. Dừng server (`docker compose stop server` trong thư mục cài), sao chép `data/` (gồm các file `-wal`, `-shm`), `store_dir` và vault, rồi chạy lại.

Gợi ý lịch: đồng bộ `data/backups/` hằng ngày, vault Wiki bằng git sync, khóa credential sao chép một lần và mỗi lần xoay khóa. Thử khôi phục định kỳ trên một deployment tách biệt.

## 5. Khôi phục

**Cùng deployment, mất một phần dữ liệu:** `inspect` bundle rồi `import` (chế độ merge/replace theo tham số của endpoint). Kiểm tra audit log (`GET /api/admin/system/audit-logs`).

**Dựng lại máy mới:**

1. Cài cùng hoặc mới hơn phiên bản đã backup (migration chỉ đi tiến).
2. Đặt lại `config.toml`, `secrets.env` và **cùng** file khóa credential.
3. Khôi phục `data/` (hoặc chạy `restore-database` với một bản backup), `store_dir` cũ **chỉ khi** database control-plane cũng là bản gốc cùng thời điểm.
4. Khôi phục vault Wiki/Memory và các thư mục Orchestrator.
5. Khởi động; kiểm `/ready`, rồi dựng lại index nếu cần.

## 6. Nâng cấp

Migration database chỉ đi tiến ([ADR 0192](../adr/0192-database-secrets-privacy-and-backup.md)) và chạy khi khởi động nếu `database.migrate_on_start = true`. **Không có rollback schema**: quay về bản cũ cần backup trước khi nâng cấp.

Trước mỗi lần nâng cấp: export snapshot, sao chép `store_dir` và vault, ghi lại phiên bản hiện tại.

### Docker

```bash
curl -fsSL https://github.com/hailp-vn38/vela/releases/latest/download/install.sh | bash -s -- --dir <thư mục cài>
```

Thêm `--version <tag>` để ghim phiên bản. Script thay file Compose và tag image trong `.env`, giữ config, secrets và data. Đọc [CHANGELOG](../../CHANGELOG.md) trước khi nâng cấp.

### Các nâng cấp đặc biệt

- **Đổi vị trí database.** Dừng server, chuyển database server vào `data/server/` và `news.sqlite` vào `data/news/`, kèm các file SQLite `-wal` và `-shm` nếu có. Đặt `[database].url` theo tên file server đã chuyển.
- **Từ `voice-agent`.** `VOICE_AGENT_*` vẫn được đọc dưới tên `VELA_*`. Dừng stack `voice-agent-prod` trước khi `up` `vela-prod`.
- **Từ bản còn `admin_token`:** làm theo mục [Chuyển sang Admin Password](#chuyển-sang-admin-password) trước khi khởi động bản mới.
- **Job DB cũ:** script chuyển dữ liệu nền cũ đã bị gỡ; nâng cấp từ schema 105–108 không còn được hỗ trợ (xem ADR 0194).
- **Xoay khóa credential:** thêm khóa mới vào file khóa với `current_version` mới, giữ khóa cũ cho đến khi mọi bản ghi được ghi lại.

### Chuyển sang Admin Password

Admin API không còn nhận `admin_token` ([ADR 0193](../adr/0193-admin-api-auth-and-system-settings.md)). Làm theo thứ tự trước khi khởi động bản mới:

1. **Thêm `jwt_secret`** vào `[api]`: chuỗi ngẫu nhiên tối thiểu 32 ký tự (ví dụ `python3 -c 'import secrets; print(secrets.token_urlsafe(32))'`), khác `[auth].token` và khoá `VOICE_SYSTEM_MCP_JWT_KEY`. Có thể đặt qua `VOICE_ADMIN_JWT_SECRET` thay cho `VOICE_ADMIN_TOKEN` cũ. Khi `api.enabled = true` mà thiếu hoặc ngắn hơn 32 ký tự, server không khởi động.
2. **Xoá `admin_token`** khỏi `[api]` và bỏ biến môi trường `VOICE_ADMIN_TOKEN`. Config còn khoá này làm server từ chối khởi động; giá trị cũ không được tự chuyển sang `jwt_secret`. Giá trị cũ gửi làm Bearer bị `401`.
3. **Script và CLI phải đăng nhập**: `POST /api/admin/auth/login` với `{"password": "..."}`, lấy `token` trong response, rồi gửi `Authorization: Bearer <token>`. Token có hạn (`api.token_ttl_secs`); đăng nhập lại khi hết hạn.
4. **Admin sẽ gặp mật khẩu mặc định**: database chưa có Admin Password dùng mật khẩu `admin` và cờ buộc đổi mật khẩu. Token đăng nhập bằng mật khẩu mặc định chỉ gọi được `POST /api/admin/auth/password` (các route khác trả `403 password_change_required`). Đổi mật khẩu ngay sau khi nâng cấp, nhất là trên máy mở ra mạng.

Đổi `jwt_secret` làm mọi Admin Web Token đang dùng mất hiệu lực. Postman collection mới có thư mục `00 - Admin login` tự lưu token vào biến `admin_web_token`. `scripts/install.sh` sinh `jwt_secret` ngẫu nhiên cho `docker/config.prod.toml` mới.

## 7. Checklist

- [ ] Có snapshot database và khóa credential từ cùng thời điểm
- [ ] Đã sao chép `store_dir`, vault Wiki/Memory (gồm `_deployment`)
- [ ] `/ready` trả 200 sau nâng cấp, Studio đăng nhập được
- [ ] Đã thử khôi phục trên máy tách biệt trong 90 ngày qua
