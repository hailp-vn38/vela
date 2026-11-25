# 04 — Phát hiện thay đổi và `KnownPages`

Status: ready-for-agent
Type: task
Phase: B
Blocked by: 02

## Bối cảnh

Invariant C1, C3. Mục 4.1 và 4.3 của tài liệu thiết kế: không có bước này thì mỗi lần chạy theo lịch Auto-Flow sẽ ingest lại toàn bộ.

## Việc cần làm

1. `change.rs`: `Validators { etag: Option<String>, last_modified: Option<String> }`, `KnownPages` = map URL đã chuẩn hoá → `(Validators, content_hash: [u8; 32])`, serialize được bằng serde.
2. Khi fetch một URL đã có trong `known`, truyền validators vào `FetchRequest`.
3. `FetchedPage::NotModified` → `unchanged += 1`, giữ entry cũ. Trang không đổi nhưng vẫn cần trích link để đi tiếp: với `NotModified`, engine không có HTML, nên lưu thêm danh sách link đã thấy vào `KnownPages` để BFS tiếp được.
4. `Body` → tính SHA-256 trên HTML đã chuẩn hoá khoảng trắng; trùng hash cũ → `unchanged`; khác → `changed`.
5. `report.known` chứa mọi trang đã thấy trong lần chạy này. Trang có trong `known` cũ mà lần này không thấy thì vẫn giữ lại (không xoá, theo phạm vi thiết kế).

## Acceptance

- [ ] Test qua `crawl()`:
  - chạy hai lần liên tiếp với cùng nội dung → lần hai `changed` rỗng (C3);
  - fake trả `NotModified` → không có trong `changed`, link con vẫn được đi tiếp;
  - đổi nội dung một trang → chỉ trang đó trong `changed`;
  - `report.known` round-trip qua serde.
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments
