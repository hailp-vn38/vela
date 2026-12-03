# 04 — Phát hiện thay đổi và `KnownPages`

Status: resolved
Type: task
Phase: B
Blocked by: 02

## Bối cảnh

Invariant C1, C3. Mục 4.1 và 4.3 của tài liệu thiết kế: không có bước này thì mỗi lần chạy theo lịch Auto-Flow sẽ ingest lại toàn bộ.

## Việc cần làm

1. `change.rs`: `Validators { etag: Option<String>, last_modified: Option<String> }`, `KnownPages` = map URL đã chuẩn hoá → `(Validators, content_hash: [u8; 32], links: Vec<Url>)`, serialize được bằng serde.
2. Khi fetch một URL đã có trong `known`, truyền validators vào `FetchRequest`.
3. `FetchedPage::NotModified` → `unchanged += 1`, giữ entry cũ. Engine không có HTML, nên đi tiếp bằng `links` đã lưu trong `KnownPages`.
4. `Body` → SHA-256 trên text nhìn thấy được (bỏ thẻ, `script`, `style`, `noscript`, chuẩn hoá khoảng trắng) trong vùng `content_selector` (thiếu thì `main` → `article` → `body`), không trên cả HTML (mục 4.1 tài liệu thiết kế); trùng hash cũ → `unchanged`; khác → `changed`. Hàm trích text này dùng chung với ticket 06.
5. `report.known` chứa mọi trang đã thấy trong lần chạy này. Trang có trong `known` cũ mà lần này không thấy thì vẫn giữ lại (không xoá, theo phạm vi thiết kế).

## Acceptance

- [ ] Test qua `crawl()`:
  - chạy hai lần liên tiếp với cùng nội dung → lần hai `changed` rỗng (C3);
  - fake trả `NotModified` → không có trong `changed`, link con vẫn được đi tiếp;
  - đổi nội dung một trang → chỉ trang đó trong `changed`;
  - chỉ đổi phần ngoài vùng nội dung (CSRF token trong `<input hidden>`, `<script>`, `<head>`) → không vào `changed`;
  - `report.known` round-trip qua serde.
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 7246f46a. Gates: targeted crawl 17 tests; package web-crawl 17 tests. Final workspace gate scripts/agent-test.sh full: PASS (688s).
