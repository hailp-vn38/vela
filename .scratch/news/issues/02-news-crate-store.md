# 02 — Crate `news`: khung, port và database riêng

Status: resolved
Type: task
Blocked by: —

Tạo `crates/news` theo mục 3.3 của thiết kế, mẫu `crates/wiki`. Gồm `News::open`, `NewsConfig`, `Ports`, các port `PageSource`/`LoadedPage`/`Llm`, `error.rs`, `store/` (rusqlite, file `news.sqlite` riêng, các bảng ở mục 4), `Clock` nội bộ, và `test_support` với `FakePages`, `FakeLlm`. Nạp 4 chủ đề và 14 nguồn mặc định (mục 7) khi tạo database lần đầu. Có `sources()`, `topics()`, `settings()`/`update_settings()` (gồm `timezone`, mặc định `Asia/Ho_Chi_Minh`), `articles(query)` (`q` tìm cả tiêu đề gốc và bản dịch, chỉ dùng bản dịch khi `title_translated_lang` bằng `target_language`). `NewsConfig.allow_private_hosts` và `address.rs` (mục 4.1). Thêm `crates/news` vào mục "Library crates" của `AGENTS.md`.

Xong khi: test ở `crates/news/tests/` qua interface công khai (CRUD nguồn/chủ đề/settings, nguồn mặc định chỉ nạp một lần, lọc bài, bản dịch khác ngôn ngữ đích không được hiển thị, URL nội bộ bị từ chối khi thêm nguồn) chạy qua `scripts/agent-test.sh`.

## Comments

- Hoàn tất trên `feat/news` qua commit `0d971045`; `scripts/agent-test.sh package news` (5/5), `check news`, kiểm tra format và Clippy `-D warnings` đều PASS.
