# 01 — PoC obscura trên homelab

Status: ready-for-human
Type: prototype
Phase: 0
Blocked by: —

## Bối cảnh

Phase 0 theo mục 12 và 14 của [tài liệu thiết kế](../../../docs/chromium-browser-module-implementation-guide.md). Obscura là engine duy nhất, không có Chromium dự phòng. Chỉ dùng Dockerfile, compose và script; không sửa Rust. Cần người vì phải chạy trên host Debian, sửa iptables, reboot và dùng cookie Muse thật.

Phần kiểm khả năng CDP cho crawl (A1–A5) nằm ở ticket web-crawl 01; có thể làm chung một buổi, ghi kết quả ở cả hai ticket.

## Việc cần làm

1. Dựng image obscura theo mục 14.4 (binary release pin phiên bản, kiểm SHA-256) và compose với `browser-crawl`, `browser-site-auth`, `browser-muse` theo mục 9.2 và 14.4.
2. Kiểm tra hạ tầng:
   - CDP từ server sang container qua `Host: localhost` (`/json/version` + WebSocket).
   - Cứng hoá container: không root, `read_only`, `cap_drop: [ALL]`, `no-new-privileges`, không có mount nhạy cảm (`docker inspect`).
   - Chặn LAN, chặn browser gọi server (mục 9.3).
   - RAM/CPU với 5 session trang nặng; OOM chỉ chết container browser, voice không ảnh hưởng.
   - Rule và container còn sau reboot.
3. Muse trên obscura: với cookie Muse thật (import), chạy bootstrap tier 3 bằng script CDP thô (mô phỏng `extract_wss_via_chromium`): điều hướng, chờ load, đọc được `__HATCH_GATEWAY_INIT__`/WSS.
4. Giữ script kiểm tra để chạy lại sau mỗi lần nâng obscura hay đổi hạ tầng.

## Acceptance

- [ ] Mỗi kiểm tra ở bước 2 có kết quả và bằng chứng; kiểm tra nào không đạt có hướng xử lý.
- [ ] Kết luận cho bước 3. Không đạt → ghi rõ: `Trusted` để không cấu hình, tier 3 của Muse báo `Unavailable` (mục 14.6).
- [ ] `max_sessions`, `mem_limit`, `cpus`, `pids_limit` chốt bằng số đo, cập nhật mục 14.4/14.7 của tài liệu thiết kế.
- [ ] ADR mới trong `docs/adr/`: obscura là engine duy nhất, chạy container riêng qua CDP, chấp nhận container là lớp cô lập duy nhất (điều kiện ở mục 14.4), bỏ `Interactive`, Muse chỉ import cookie.
- [ ] Ghi kết luận dưới `## Answer`.

## Comments
