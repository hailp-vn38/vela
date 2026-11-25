# 05 — `HttpFetcher`

Status: ready-for-agent
Type: task
Phase: B
Blocked by: 02, 04

## Bối cảnh

Mục 4.4 của tài liệu thiết kế. Invariant S1, S4, S8.

## Việc cần làm

1. `http.rs`: `HttpFetcherConfig`, `HttpAuth`, `HttpFetcher` implement `PageFetcher` bằng `reqwest` (feature giống workspace, tắt redirect tự động).
2. Chỉ `http`/`https`, từ chối userinfo. Trước mỗi kết nối, kể cả mỗi bước redirect: phân giải DNS và từ chối IP private, loopback, link-local, unspecified (IPv4 và IPv6). Kết nối đúng IP đã kiểm (dùng `resolve` của reqwest) để tránh DNS rebinding giữa kiểm và kết nối.
3. Tự đi redirect tới `max_redirects`. Header trong `HttpAuth` chỉ gắn khi host của bước hiện tại thuộc `auth.hosts`.
4. Gửi `If-None-Match`/`If-Modified-Since` từ validators; 304 → `NotModified`.
5. Đọc body theo stream, vượt `max_html_bytes` → `TooLarge`. Chỉ nhận `text/html` và `application/xhtml+xml`; loại khác → `Blocked`.
6. `Debug` của `HttpAuth` và `HttpFetcherConfig` không in giá trị header; `HeaderValue::set_sensitive(true)`.
7. Cho phép test tắt chặn IP private bằng một cờ chỉ có trong constructor dành cho test (`#[cfg(test)]` hoặc builder rõ tên), không lộ ra config production.

## Acceptance

- [ ] Test với HTTP server cục bộ (tokio/axum trong test):
  - redirect từ host được phép sang host khác → header auth không được gửi ở bước sau (S1);
  - 304 → `NotModified`; body quá giới hạn → `TooLarge`;
  - với chặn IP bật, URL tới `127.0.0.1`, `10.x`, `169.254.x`, `[::1]` → `Blocked`, kể cả khi tới qua redirect (S8);
  - `format!("{:?}", config)` không chứa giá trị cookie (S4).
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments
