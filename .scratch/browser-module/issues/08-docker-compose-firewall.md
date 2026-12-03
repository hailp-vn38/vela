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

**2026-11-27 — compose cho browser.** Chưa commit.

- `compose.prod.yaml`: `browser-crawl`, `browser-site-auth`, `browser-muse` (profile `muse-browser`), cùng hardening mục 14.4 (user 1000, `read_only`, tmpfs `/tmp`, `cap_drop: ALL`, `no-new-privileges`, `mem_limit`/`cpus`/`pids_limit` khởi đầu 2g/2/512, muse 1g). Không publish 9222.
- Lệch mục 9.2: mỗi role một network CDP `internal` riêng (`browser-cdp-crawl` 172.30.51.0/24, `-site-auth` .52, `-muse` .53; server `.2`, browser `.10`) thay cho một `browser-cdp` chung, vì CDP không xác thực, dùng chung thì trang trong browser này điều khiển được browser kia. `browser-egress` 172.30.50.0/24 dùng chung. Rule firewall 9.3 phải đổi IP theo các dải này.
- `docker/browser-entrypoint.sh`: thêm `OBSCURA_BIND` (compose đặt IP trên network CDP; trước đây lấy IP đầu của `hostname -i`, có thể rơi vào egress) và `OBSCURA_PORT` (máy dev cần mỗi role một cổng vì obscura kiểm cổng trong `Host`).
- `pull_policy: build`: release CI chưa publish image browser, nên `compose.sh prod pull` bỏ qua và `up` tự build. Chưa pin theo digest (điều kiện 6 còn mở) tới khi CI publish image.
- Dev: `compose.dev-browser.yaml` (standalone), 3 container publish `127.0.0.1:9222/9223/9224` cho crawl/site_auth/trusted.
- Config: `docker/config.prod.example.toml` bật `crawl`, `site_auth`, `trusted` để comment trỏ `browser-muse`; `config.example.toml` trỏ cổng dev; `docker/config.test.toml` không có role nào. Docs: `docs/native-install.md` mục Browser.
- Kiểm: `compose.sh prod config`, `docker compose config` (base, test, dev-browser) hợp lệ. Dựng thử `browser-crawl` với network prod trên Docker Desktop: CDP gọi được từ `172.30.51.2` trên `browser-cdp-crawl`, không gọi được qua egress (`000`); `obscura fetch https://example.com` qua egress OK; container `ReadonlyRootfs=true`, `CapDrop=[ALL]`, user `1000:1000`. Container dev đã hardening tải được trang Muse và `/api/session` trả 401 khi không cookie.
- Còn lại cho homelab: script firewall 9.3 (theo dải mới) và cách lưu qua reboot, số đo tài nguyên, CI publish image + pin digest.
