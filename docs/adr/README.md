# Quyết định kiến trúc (ADR)

Mỗi file là một chủ đề và mô tả quyết định **đang áp dụng trong code**. Ngày 2026-12-29, 174 ADR rời được gom thành 21 file này sau khi đối chiếu với code.

## Mục lục

| ADR | Chủ đề | Phần chưa xong |
| --- | --- | --- |
| [0179](0179-process-startup-shutdown-and-crates.md) | Một tiến trình, một chuỗi khởi động, ranh giới crate |  |
| [0180](0180-voice-protocol-and-session.md) | Giao thức thoại v1 và Voice Session |  |
| [0181](0181-turns-speech-output-and-barge-in.md) | Lượt hội thoại, đầu ra giọng nói, ngắt lời và prompt |  |
| [0182](0182-workers-capacity-and-admission.md) | Worker, giới hạn đồng thời và thứ tự ưu tiên của Voice |  |
| [0183](0183-provider-adapters-models-and-benchmark.md) | Provider adapter, model local, provider mặc định và benchmark |  |
| [0184](0184-provider-runtime-memory-and-health.md) | Provider Runtime Manager, bộ nhớ và Provider Health |  |
| [0185](0185-llm-gateway-limits-and-usage.md) | LLM Gateway, giới hạn thời gian của lượt gọi và sổ usage |  |
| [0186](0186-inference-api.md) | Inference API: `/v1` cho client ngoài | `mp3` cho speech |
| [0187](0187-tools-and-mcp.md) | Tool trong hội thoại và MCP |  |
| [0188](0188-device-admission-and-enrollment.md) | Nhận thiết bị và đăng ký bằng mã |  |
| [0189](0189-reminders.md) | Reminder thuộc thiết bị, bền vững và cần xác nhận đã phát | Firmware cache lịch và đánh thức từ Deep Sleep |
| [0190](0190-device-push-presence-and-firmware.md) | Gọi thiết bị dậy, trạng thái hiện diện và cập nhật firmware | Thử cập nhật firmware trên bo thật |
| [0191](0191-speaker-recognition.md) | Nhận dạng người nói chỉ để gợi ý | Chính sách `required`, đăng ký nhiều mẫu, hiệu chỉnh |
| [0192](0192-database-secrets-privacy-and-backup.md) | Database, credential, riêng tư và sao lưu |  |
| [0193](0193-admin-api-auth-and-system-settings.md) | Admin API, đăng nhập, stream và cài đặt hệ thống |  |
| [0194](0194-background-tasks-orchestrator.md) | Task nền chạy trên orchestrator |  |
| [0195](0195-agents-and-job-skills.md) | Agent nền và Job Skill do Admin quản lý |  |
| [0196](0196-wiki-storage-search-and-chat.md) | Wiki: vault Markdown, tìm kiếm, graph và hỏi đáp | Chart nhúng spec |
| [0197](0197-wiki-autoflow-ingest-and-review.md) | Wiki Auto-Flow: ingest, tự review và tổng hợp | Chạy review với model thật |
| [0198](0198-memory-core.md) | Memory Core: dữ kiện cá nhân theo thiết bị |  |
| [0199](0199-news-and-web-collection.md) | Tin tức và thu thập web |  |

## Thêm hoặc sửa ADR

- **Đổi quyết định trong một chủ đề đã có:** sửa thẳng file đó trong cùng commit với code. File luôn nói về hiện trạng; Git giữ lịch sử.
- **Chủ đề mới:** tạo `NNNN-tên-ngắn.md` với số kế tiếp (hiện cao nhất là 0199), rồi thêm vào mục lục. Cấu trúc: `Status`, Bối cảnh khi cần, Quyết định, Lựa chọn đã loại, Hệ quả.
- **Chưa làm:** ghi trong mục "Chưa có trong code", không viết như thể đã chạy.
- Không dùng lại số từ 0001 đến 0178.

## Tra số cũ

Comment trong migration, `CHANGELOG.md` và `.scratch/` còn nhắc số cũ. Đọc nguyên văn một ADR cũ bằng:

```bash
git show 5474f83f:docs/adr/<tên file cũ>.md
```

| Số cũ | ADR hiện tại |
| --- | --- |
| 0001 | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0002 | [0180](0180-voice-protocol-and-session.md) |
| 0003 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0004–0005 | [0180](0180-voice-protocol-and-session.md) |
| 0006 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0007 | [0180](0180-voice-protocol-and-session.md) |
| 0008 | [0188](0188-device-admission-and-enrollment.md) |
| 0009 | [0182](0182-workers-capacity-and-admission.md) |
| 0010 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0011 | [0187](0187-tools-and-mcp.md) |
| 0012 (`quick-speaker-enrollment`) | [0191](0191-speaker-recognition.md) |
| 0012 (`v1-release-gates`) | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0013 | [0180](0180-voice-protocol-and-session.md) |
| 0014 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0015–0016 | [0180](0180-voice-protocol-and-session.md) |
| 0017 | [0182](0182-workers-capacity-and-admission.md) |
| 0018 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0019–0022 | [0180](0180-voice-protocol-and-session.md) |
| 0023 | [0182](0182-workers-capacity-and-admission.md) |
| 0024 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0025 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0026 | [0187](0187-tools-and-mcp.md) |
| 0027 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0028 | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0029 | [0187](0187-tools-and-mcp.md) |
| 0030–0031 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0032–0038 | [0180](0180-voice-protocol-and-session.md) |
| 0039 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0040–0042 | [0182](0182-workers-capacity-and-admission.md) |
| 0043–0044 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0045–0046 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0047 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0048 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0049 | [0188](0188-device-admission-and-enrollment.md) |
| 0050 | [0184](0184-provider-runtime-memory-and-health.md) |
| 0051 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0052 | [0180](0180-voice-protocol-and-session.md) |
| 0053 | [0187](0187-tools-and-mcp.md) |
| 0054 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0055 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0056 | [0187](0187-tools-and-mcp.md) |
| 0057 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0058 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0059–0060 | [0187](0187-tools-and-mcp.md) |
| 0061 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0062 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0063–0064 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0065 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0066–0067 | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0068 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0069 | [0187](0187-tools-and-mcp.md) |
| 0070 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0071 | [0184](0184-provider-runtime-memory-and-health.md) |
| 0072–0074 | [0188](0188-device-admission-and-enrollment.md) |
| 0075 | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0076 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0077 | [0191](0191-speaker-recognition.md) |
| 0078 | [0187](0187-tools-and-mcp.md) |
| 0079–0082 | [0191](0191-speaker-recognition.md) |
| 0083 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0084 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0086 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0087 | [0189](0189-reminders.md) |
| 0088 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0089–0091 | [0189](0189-reminders.md) |
| 0092–0095 | [0194](0194-background-tasks-orchestrator.md) |
| 0096 | [0182](0182-workers-capacity-and-admission.md) |
| 0097–0098 | [0194](0194-background-tasks-orchestrator.md) |
| 0099 (`agent-job-responses-provider-routing`) | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0099 (`rust-executable-plugin-runtime`) | [0194](0194-background-tasks-orchestrator.md) |
| 0100 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0101 | [0194](0194-background-tasks-orchestrator.md) |
| 0102 (`job-llm-activity-database-sql`) | [0194](0194-background-tasks-orchestrator.md) |
| 0102 (`shared-plugin-runtime`) | [0194](0194-background-tasks-orchestrator.md) |
| 0103 (`hierarchical-agent-job-v2`) | [0194](0194-background-tasks-orchestrator.md) |
| 0103 (`unified-job-detail-read-only-timeline`) | [0194](0194-background-tasks-orchestrator.md) |
| 0113 | [0194](0194-background-tasks-orchestrator.md) |
| 0114 (`core-operations-in-process`) | [0194](0194-background-tasks-orchestrator.md) |
| 0114 (`opencode-agent-session-tool-delegation`) | [0194](0194-background-tasks-orchestrator.md) |
| 0115 (`core-plugin-activation-policy`) | [0194](0194-background-tasks-orchestrator.md) |
| 0115 (`job-owned-local-artifacts-v3`) | [0194](0194-background-tasks-orchestrator.md) |
| 0116 | [0194](0194-background-tasks-orchestrator.md) |
| 0117 (`core-tts-provider-pinning`) | [0194](0194-background-tasks-orchestrator.md) |
| 0117 (`knowledge-core-plugin-adapter`) | [0196](0196-wiki-storage-search-and-chat.md) |
| 0118 | [0196](0196-wiki-storage-search-and-chat.md) |
| 0119 | [0198](0198-memory-core.md) |
| 0120–0122 | [0196](0196-wiki-storage-search-and-chat.md) |
| 0123 | [0197](0197-wiki-autoflow-ingest-and-review.md) |
| 0124 | [0196](0196-wiki-storage-search-and-chat.md) |
| 0125 | [0197](0197-wiki-autoflow-ingest-and-review.md) |
| 0126 (`core-document-anydoc-and-large-tool-results`) | [0194](0194-background-tasks-orchestrator.md) |
| 0126 (`yt-dlp-cli-provisioned-core-runtime`) | [0194](0194-background-tasks-orchestrator.md) |
| 0127 | [0194](0194-background-tasks-orchestrator.md) |
| 0128–0129 | [0195](0195-agents-and-job-skills.md) |
| 0130 | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0131 | [0192](0192-database-secrets-privacy-and-backup.md) |
| 0132 | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0133–0134 | [0194](0194-background-tasks-orchestrator.md) |
| 0135 | [0198](0198-memory-core.md) |
| 0136 | [0197](0197-wiki-autoflow-ingest-and-review.md) |
| 0137 | [0195](0195-agents-and-job-skills.md) |
| 0138–0139 | [0196](0196-wiki-storage-search-and-chat.md) |
| 0140 | [0194](0194-background-tasks-orchestrator.md) |
| 0141 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0142–0144 | [0195](0195-agents-and-job-skills.md) |
| 0145 | [0190](0190-device-push-presence-and-firmware.md) |
| 0146 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0147 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0148 | [0187](0187-tools-and-mcp.md) |
| 0149 | [0196](0196-wiki-storage-search-and-chat.md) |
| 0150 | [0190](0190-device-push-presence-and-firmware.md) |
| 0151 | [0184](0184-provider-runtime-memory-and-health.md) |
| 0152 | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0153 | [0190](0190-device-push-presence-and-firmware.md) |
| 0154–0155 | [0182](0182-workers-capacity-and-admission.md) |
| 0156 | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0157 | [0187](0187-tools-and-mcp.md) |
| 0158 | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0159 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0160 | [0186](0186-inference-api.md) |
| 0161 | [0181](0181-turns-speech-output-and-barge-in.md) |
| 0162 | [0199](0199-news-and-web-collection.md) |
| 0165 | [0184](0184-provider-runtime-memory-and-health.md) |
| 0166 | [0179](0179-process-startup-shutdown-and-crates.md) |
| 0167 | [0197](0197-wiki-autoflow-ingest-and-review.md) |
| 0168 | [0199](0199-news-and-web-collection.md) |
| 0169–0170 | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0171 | [0183](0183-provider-adapters-models-and-benchmark.md) |
| 0172 | [0185](0185-llm-gateway-limits-and-usage.md) |
| 0173 | [0193](0193-admin-api-auth-and-system-settings.md) |
| 0174 | [0186](0186-inference-api.md) |
| 0175–0176 | [0199](0199-news-and-web-collection.md) |
| 0177 | [0190](0190-device-push-presence-and-firmware.md) |
| 0178 | [0197](0197-wiki-autoflow-ingest-and-review.md) |
