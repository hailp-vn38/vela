# 05 — `HttpFetcher`

Status: resolved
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
5. Đọc body theo stream, vượt `max_html_bytes` → `TooLarge`. `FetchKind::Page` chỉ nhận `text/html` và `application/xhtml+xml`; `FetchKind::Robots` nhận `text/plain`; loại khác → `Blocked`. Status cuối 2xx → `Body`; 304 → `NotModified`; status khác → `FetchError::Http(code)`.
6. `Debug` của `HttpAuth` và `HttpFetcherConfig` không in giá trị header; `HeaderValue::set_sensitive(true)`.
7. Cho phép test tắt chặn IP private bằng builder rõ tên chỉ có sau cargo feature `test-util` của `web-crawl`, không lộ ra config production. Không dùng `#[cfg(test)]`: test của `vela-server` (ticket 08, 10) cũng cần gọi server `127.0.0.1` mà `cfg(test)` của crate khác không hiện ra.

## Acceptance

- [ ] Test với HTTP server cục bộ (tokio/axum trong test):
  - redirect từ host được phép sang host khác → header auth không được gửi ở bước sau (S1);
  - 304 → `NotModified`; 401 → `Http(401)`; body quá giới hạn → `TooLarge`;
  - `Robots` nhận `text/plain`, `Page` với `text/plain` → `Blocked`;
  - với chặn IP bật, URL tới `127.0.0.1`, `10.x`, `169.254.x`, `[::1]` → `Blocked`, kể cả khi tới qua redirect (S8);
  - `format!("{:?}", config)` không chứa giá trị cookie (S4).
- [ ] `targeted <filter> web-crawl`, `package web-crawl` PASS.

## Comments

**2026-11-26 — implement-spec results.** Commit 513941a1. Gates: local HTTP fetcher tests 4/4; targeted crawl 17 tests; package web-crawl. Final workspace gate scripts/agent-test.sh full: PASS (688s).
