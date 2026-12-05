# Changelog

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/); dự án dùng [Semantic Versioning](https://semver.org/lang/vi/). Phiên bản workspace hiện tại: `0.1.0` (chưa phát hành chính thức).

## [Chưa phát hành]

### Thêm
- Crate `web-crawl` (frontier, robots, politeness, scope, phát hiện thay đổi) và builtin crawl flow `rust-lang-home` ([ADR 0162](docs/adr/0162-web-crawl-engine-boundary.md)).
- Module browser CDP với các role `crawl`, `site_auth`, `trusted`; chạy trình duyệt Obscura trong Docker Compose.
- Inference API ([ADR 0160](docs/adr/0160-inference-api.md)), Device Push Channel qua MQTT ([ADR 0153](docs/adr/0153-device-push-static-broker-credentials.md)), `direct_speech` từ client ([ADR 0161](docs/adr/0161-client-direct-speech-message.md)).
- Provider Runtime Manager tự lấy ngân sách bộ nhớ từ RAM của OS, từ chối admission khi RAM thật không đủ, đo RSS khi build để học estimate theo dấu vân tay (bảng `provider_runtime_memory_estimates`), và evict runtime idle khi RAM thấp. Bảng `[provider_runtime.estimated_peak_bytes]` giờ là tùy chọn ([ADR 0165](docs/adr/0165-adaptive-provider-runtime-memory-admission.md)).
- Tài liệu nền tảng: mục lục, getting started, kiến trúc, tham chiếu cấu hình, đặc tả WebSocket V1, `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`.

### Sửa
- Browser: gửi session cookie không có `expires`; tương thích các điểm lạ của CDP trong Obscura.
- Web crawl: siết chặt sau review.

> Các mục trên suy ra từ lịch sử commit gần đây. Bổ sung đầy đủ khi cắt bản phát hành đầu tiên.
