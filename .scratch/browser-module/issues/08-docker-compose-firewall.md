# 08 — Image obscura, compose, firewall

Status: ready-for-human
Type: task
Phase: 2
Blocked by: 01, 07

## Bối cảnh

Mục 9.2, 9.3, 14.4 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Gộp ticket 14 cũ. Cần người để triển khai và kiểm trên homelab.

## Việc cần làm

1. `docker/browser.Dockerfile` (+ entrypoint nếu cần `socat`) theo mục 14.4: binary obscura release pin phiên bản và SHA-256, không build V8 trong repo, user không root.
2. `compose.prod.yaml`: `browser-crawl`, `browser-site-auth`, `browser-muse` (profile `muse-browser`), network `browser-cdp` (internal) và `browser-egress`, IP tĩnh; đủ sáu điều kiện mục 14.4. Không publish cổng CDP; `web` và plugin runner không gắn vào `browser-cdp`. Pin image theo digest.
3. `compose.yaml` (dev): một service obscura cho máy dev, chỉ publish ra `127.0.0.1`.
4. Script firewall (mục 9.3), cách lưu qua reboot, và script kiểm tra từ ticket 01, đặt theo quy ước `scripts/` hoặc `docker/`.
5. `docker/config.prod.toml`, `docker/config.prod.example.toml` và `config.example.toml` trỏ các role vào service tương ứng. `docker/config.test.toml` không cấu hình role nào (test dùng fake).
6. Cập nhật `docs/native-install.md`: cách chạy obscura ở máy dev, cách nâng phiên bản.

## Acceptance

- [ ] `docker compose -f compose.prod.yaml config` và `docker compose config` hợp lệ.
- [ ] Trên homelab: script kiểm tra của ticket 01 đạt với cấu hình trong repo.
- [ ] Muse fallback tier 3 chạy qua `browser-muse` khi bật profile (nếu ticket 01 kết luận đạt).

## Comments
