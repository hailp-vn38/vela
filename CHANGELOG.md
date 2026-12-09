# Changelog

Định dạng theo [Keep a Changelog](https://keepachangelog.com/vi/1.1.0/); dự án dùng [Semantic Versioning](https://semver.org/lang/vi/). Các bản phát hành được gắn tag git `vX.Y.Z`.

## [Chưa phát hành]

### Thêm
- Tin tức: crate `news` thu thập RSS theo lịch (`news.sqlite` riêng), dịch tiêu đề qua LLM, xem chi tiết bài dạng Markdown qua browser role `News` (cache 7 ngày). REST `/api/admin/news/*` và page Tin tức trong admin web (danh sách, chi tiết, nguồn, chủ đề, settings, nút Làm mới ngay). Xem [Flow 18](docs/flows/18-news.md).
- Tin tức: Settings chọn được LLM dùng để dịch trong các LLM chat ở config và database (`llm_provider`, mặc định là LLM mặc định của server).

## [0.2.4] - 2026-12-08

### Sửa
- Orchestrator: lệnh hủy không còn bị mất khi run vừa chuyển sang trạng thái chờ (`waiting_retry`/`waiting_user`).
- Kokoro VI: chạy G2P trong tiến trình bằng `sea-g2p-rs`.
- Docker: cache dependency của server bằng cargo-chef.
- CI: bỏ các điều kiện phụ thuộc thời gian khiến test chập chờn (watcher, shutdown, hủy parent/child), format lại code.

## [0.2.3] - 2026-12-07

### Sửa
- Release: image ghcr.io gắn nhãn nguồn nên hiện trong mục Packages của repo.

## [0.2.2] - 2026-12-07

### Thêm
- Trình cài đặt Docker một dòng (`install.sh`) đính kèm GitHub Release; image `vela-server` và `vela-web` đa kiến trúc (amd64, arm64) trên GitHub Packages (ghcr.io).

### Sửa
- Release: image server build được trong Docker (đưa `benchmarks/performance_tester/workloads` vào build context), sửa tải ONNX Runtime, bỏ các job build native lỗi, sửa các workflow CI.
- Server: chỉ mở wiki vault khi có thành phần cần dùng.

## [0.2.0] - 2026-12-07

### Thêm
- Crate `orchestrator` (agent và Task runtime: engine, subagent, compaction, schedules, recipe, artifact) và crate `wiki` (vault, index, tìm kiếm, sync, đồ thị, bộ công cụ wiki, binary `wiki-mcp`); server chạy trực tiếp trên hai crate này.
- Auto-flow loop: một Task `wiki_ingestor` cho mỗi nguồn.
- Công cụ video (`video_create`, `video_concat`), web/HTML và báo cáo markdown nay thuộc `vela-server`; prompt agent mặc định chuyển sang `crates/vela-server/prompts`.
- Adapter TTS và ASR ChillAudio cho Task.
- Crate `web-crawl` (frontier, robots, politeness, scope, phát hiện thay đổi) và builtin crawl flow `rust-lang-home` ([ADR 0162](docs/adr/0162-web-crawl-engine-boundary.md)).
- Module browser CDP với các role `crawl`, `site_auth`, `trusted`; chạy trình duyệt Obscura trong Docker Compose.
- Inference API ([ADR 0160](docs/adr/0160-inference-api.md)), Device Push Channel qua MQTT ([ADR 0153](docs/adr/0153-device-push-static-broker-credentials.md)), `direct_speech` từ client ([ADR 0161](docs/adr/0161-client-direct-speech-message.md)).
- Provider Runtime Manager tự lấy ngân sách bộ nhớ từ RAM của OS, từ chối admission khi RAM thật không đủ, đo RSS khi build để học estimate theo dấu vân tay (bảng `provider_runtime_memory_estimates`), và evict runtime idle khi RAM thấp. Bảng `[provider_runtime.estimated_peak_bytes]` giờ là tùy chọn ([ADR 0165](docs/adr/0165-adaptive-provider-runtime-memory-admission.md)).
- Tài liệu nền tảng: mục lục, getting started, kiến trúc, tham chiếu cấu hình, đặc tả WebSocket V1, `LICENSE`, `SECURITY.md`, `CONTRIBUTING.md`.

### Sửa
- Browser: gửi session cookie không có `expires`; tương thích các điểm lạ của CDP trong Obscura.
- Web crawl: siết chặt sau review.
