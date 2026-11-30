# web-crawl

Engine thu thập web **thuần**: có giới hạn, biết scope, lịch sự với host. Không phụ thuộc `vela-server`, SQLite hay Wiki; server sở hữu lịch, đăng nhập, lưu trữ và ghi nguồn Wiki ([ADR 0162](../../docs/adr/0162-web-crawl-engine-boundary.md)). Hướng dẫn dùng: [docs/guides/web-crawl.md](../../docs/guides/web-crawl.md); thiết kế: [docs/web-crawl-design.md](../../docs/web-crawl-design.md).

## Interface

```rust
pub async fn crawl(
    spec: &CrawlSpec,                  // seeds, scope, max_pages, max_depth, min_host_delay, render, auth_check, obey_robots
    known: &KnownPages,                // trạng thái lần trước (ETag, Last-Modified, content_hash, liên kết)
    http: &dyn PageFetcher,
    rendered: Option<&dyn PageFetcher>,// fetcher render JS (tùy chọn)
    cancel: CancellationToken,
) -> CrawlReport;                      // stop, changed, unchanged, failed, known, seen
```

`StopReason`: `Completed`, `MaxPages`, `Cancelled`, `AuthRequired { at }`. `CrawledPage` mang `url`, `html`, `content_hash` (SHA-256).

- **`PageFetcher`** là seam: `HttpFetcher` có sẵn (reqwest, cookie/header auth qua `HttpAuth`/`HttpCookie`); server cắm thêm fetcher render qua module browser. Test dùng fake `PageFetcher`, không cần mạng.
- **Scope:** `Scope`, `ScopeRoot`, `UrlPattern`, `normalize_url`.
- Tự xử lý frontier BFS, robots.txt (`robotxt`), politeness theo host, trích liên kết, chọn nội dung HTML, phát hiện thay đổi.

## Bảo đảm

- Chỉ gửi GET; chặn IP private/loopback/link-local ở mọi bước redirect.
- Cookie/header auth chỉ gửi tới host trong phạm vi; secret dùng `zeroize`.
- Tôn trọng `max_pages`, `max_depth`, `min_host_delay`.

## Test

```bash
scripts/agent-test.sh targeted crawl web-crawl
```

Có bài test tích hợp `tests/crawl.rs` và `tests/http_fetcher.rs` (máy chủ axum cục bộ). Feature `test-util` cho helper của caller.
