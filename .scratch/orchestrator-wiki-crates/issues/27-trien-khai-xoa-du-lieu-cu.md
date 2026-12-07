# 27: Triển khai: xóa dữ liệu cũ, làm mới vault, chạy bản mới

Status: ready-for-human

**What to build:** Đưa bản mới lên máy đang chạy với dữ liệu sạch: xóa agent store, `tasks.db`, và **toàn bộ nội dung vault** (Q2: làm mới từ đầu). Đây là việc của người vận hành vì xóa dữ liệu thật. Agent chuẩn bị script (mục "Agent chuẩn bị") nhưng không chạy bước xóa.

Xem spec: [D11](../spec.md#d11-vault-làm-mới-từ-đầu-khi-triển-khai-q2), Q2. TK §3.1 (danh sách xóa), §7 bước 5 (triển khai), §8 (rủi ro dữ liệu người dùng thấy được).

**Blocked by:** 26

## Agent chuẩn bị (có thể làm trước, merge vào `main`)

- `scripts/export-before-orchestrator-switch.sh`: chỉ đọc, ghi ra `output/orchestrator-switch-export-<ngày>/`:
  - Schedule còn hiệu lực từ `data/tasks-store/tasks.db` (id, kind, cron/due, timezone, title, prompt, status) ra `schedules.json` và `schedules.md` dễ đọc.
  - Dùng `sqlite3` CLI; báo lỗi rõ nếu file không tồn tại.
- `scripts/backup-wiki-vault.sh`: nén `data/wiki-vault/` (gồm `.git`, `.obsidian`) thành `output/wiki-vault-backup-<ngày>.tar.gz`, in kích thước và số file `.md` trong archive. Chỉ đọc vault.
- `scripts/reset-wiki-vault.sh` (người vận hành chạy, không phải agent):
  - Yêu cầu tham số `--yes` và kiểm tra file backup của ngày hôm nay tồn tại; thiếu thì dừng.
  - Từ chối chạy nếu repo vault có thay đổi chưa commit, hoặc khóa vault `.wiki.lock` đang bị giữ. Kiểm khóa bằng cách thử lấy `flock` không chặn trên `.wiki.lock` rồi nhả ngay (macOS không có lệnh `flock`: dùng `python3 -c` với `fcntl.flock(.., LOCK_EX | LOCK_NB)`). Không kiểm theo việc file tồn tại, vì file khóa vẫn còn sau khi server dừng. Không còn `.wiki-desktop.lock` (chỉ còn trong `docs/archive/`).
  - Trong `data/wiki-vault/`: `git pull` (đồng bộ lần cuối), `git rm -r` nội dung `sources/`, `wiki/`, `SCHEMA.md`; commit `reset vault: làm mới từ đầu (<ngày>)`; `git push`. Không force-push, không đổi lịch sử, không xóa `.git`, `.gitignore`, `.gitattributes`, `.obsidian/`.
  - Xóa `.wiki/` (index cũ và index mới nếu có; đã nằm trong `.gitignore`, kiểm tra trước).
  - In commit hash để ghi vào Comments.
- Không viết script nhập lại `deferred_wiki_ingest` hay `collection_items` (D11: trỏ tới source đã xóa).

## Các bước của người vận hành

1. Sao lưu cả thư mục `data/` ra ngoài máy. Bản sao này là nơi duy nhất còn giữ artifact của Task cũ (`data/orchestrator-store/jobs/`: ảnh, video, audio do agent tạo) sau bước 4; kiểm tra bản sao có thư mục `jobs/`. Chạy `scripts/backup-wiki-vault.sh`, kiểm tra archive mở được.
2. Chạy `scripts/export-before-orchestrator-switch.sh`, kiểm tra `schedules.md`.
3. Dừng server. Đóng app desktop hoặc máy khác đang sync cùng vault (nếu có), hoặc chấp nhận chúng nhận commit xóa ở lần sync sau (D11).
4. Xóa dữ liệu orchestrator cũ (TK §3.1):
   - `data/tasks-store/` (gồm `tasks.db`, `tasks.owner.lock`);
   - toàn bộ `data/orchestrator-store/` cũ (gồm `orchestrator.db`, `owner.lock`, `jobs/`, `wiki/`). Artifact trong `jobs/` mất khỏi Admin; chỉ còn trong bản sao ở bước 1;
   - `data/voice_agent.db` (dấu gạch dưới) sau khi kiểm tra không có code nào trỏ tới: `grep -rn "voice_agent.db" crates/ config*.toml compose*.yaml docker/`.
   - **Không** xóa `data/voice-agent.db`, `agent_settings.json` trong store dir (sao ra trước khi xóa `data/orchestrator-store/`, chép lại vào thư mục mới), cấu hình Git sync và deploy key.
5. Làm mới vault: `scripts/reset-wiki-vault.sh --yes`. Ghi commit hash.
6. Triển khai bản mới (sau merge ticket 26), khởi động server. Migration `0150`, `0151` chạy trên `voice-agent.db`; `orchestrator.db` tạo mới; vault trống được khởi tạo bằng template, `.wiki/wiki.sqlite` tạo mới.
7. Kiểm tra (TK §7 bước 5):
   - Vault có `SCHEMA.md` theo template, `sources/`, `wiki/` trống (trừ file template tạo).
   - Git sync (nếu bật): chạy sync tay từ Admin, trạng thái OK, remote không bị kéo lại nội dung cũ.
   - Tạo một Task từ Admin, chờ xong. Danh sách chọn agent không có `wiki_ingestor`, `wiki_curator`.
   - Tạo một reminder qua voice hoặc Admin, kiểm tra có trong danh sách schedule.
   - Chép 2 file vào `sources/`, chờ auto-flow: 2 Task `wiki_ingestor` lần lượt, rồi một Task `wiki_curator`; trang wiki xuất hiện.
   - Knowledge MCP: `list_tools` ra 15 tool.
8. Tạo lại schedule cần giữ theo `schedules.md`.
9. Ghi kết quả từng bước vào Comments.

## Acceptance

- [ ] Ba script đã merge (agent). `reset-wiki-vault.sh` đã thử trên một bản sao vault trong tempdir với một bare remote giả (agent ghi kết quả vào Comments), không chạy trên vault thật.
- [ ] Backup vault tồn tại và mở được (người vận hành).
- [ ] Commit "reset vault" đã push lên remote; lịch sử cũ còn trên remote.
- [ ] Các mục kiểm tra ở bước 7 đạt (người vận hành ghi vào Comments).

## Comments

### Agent, 2026-12-07: ba script đã viết

`scripts/export-before-orchestrator-switch.sh`, `scripts/backup-wiki-vault.sh`, `scripts/reset-wiki-vault.sh`. Chưa commit, chưa chạy trên dữ liệu thật.

Thử trong tempdir (bare remote giả, vault clone, `tasks.db` giả), không đụng `data/` thật:
- reset thiếu backup → dừng; vault có file chưa commit → dừng; `.wiki.lock` bị giữ bằng `flock` → dừng (kiểm bằng python `fcntl`).
- reset đủ điều kiện → pull, `git rm` `sources/ wiki/ SCHEMA.md`, commit `reset vault: làm mới từ đầu (<ngày>)`, push thường lên remote giả (lịch sử `init` còn), `.wiki/` bị xóa, `.git`/`.gitignore`/`.obsidian` còn nguyên, in commit hash.
- export: `schedules.json` + `schedules.md` đúng với prompt nhiều dòng; thiếu `tasks.db` → báo lỗi, exit 1. Schedule còn hiệu lực = `pending|active|paused` (bảng `task_schedules`, prompt lấy từ cột `notes`).
- backup: tar.gz đọc lại được, in kích thước và số file `.md`.

Lưu ý cho người vận hành: cột `notes` là phần nội dung của schedule trong schema cũ (`libs/orchestrator_task_rs/migrations/0001_init.sql`); xem `schedules.md` để chắc đủ trước khi xóa `tasks-store/`. Các bước 1-9 còn lại là của người vận hành, chờ ticket 26.
