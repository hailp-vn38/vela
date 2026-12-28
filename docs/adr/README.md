# Mục lục ADR

Các quyết định kiến trúc (Architecture Decision Record) của project, nhóm theo chủ đề. Mỗi file là một ADR trong thư mục này; số thứ tự không liên tục và một số số có nhiều file (ví dụ 0012, 0099, 0102, 0103, 0114, 0115, 0117, 0126) do được viết song song, nên hãy phân biệt bằng tên file.

## Cách đọc trạng thái

| Trạng thái | Ý nghĩa |
| --- | --- |
| Chấp nhận | Đang có hiệu lực |
| Chấp nhận (một phần bị thay) | Phần lớn còn hiệu lực; một số điều khoản bị ADR khác thay, xem cột ghi chú và đọc ADR đó |
| Chấp nhận, chưa triển khai | Quyết định đã chốt nhưng mã chưa có |
| Đề xuất | Chưa chốt |
| Đã thay thế | Không còn hiệu lực; xem ADR thay thế |

Trạng thái được trích tự động từ dòng "Status" của từng file và chuẩn hóa; khi cần chính xác, đọc dòng đó trong ADR. **Runtime hiện hành của Task, Wiki và Reminder theo [ADR 0127](0127-orchestrator-flow-task-and-wiki-runtime.md)**, thay thế phần lớn các ADR về Job/plugin cũ (0093–0126). [ADR 0166](0166-orchestrator-wiki-workspace-crates.md) và [ADR 0167](0167-autoflow-one-task-per-source.md) đã được chấp nhận để thay runtime này, chưa triển khai (hiệu lực khi mã chuyển xong).

Thêm ADR mới: tạo `NNNN-tên-ngắn.md` với số kế tiếp (hiện cao nhất là 0178), có tiêu đề `# ADR NNNN — …`, dòng `Status:` và phần Decision/Consequences.

## Nền tảng và kiến trúc

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0001](0001-single-binary.md) | Một binary Rust duy nhất | Chấp nhận |  |
| [0003](0003-provider-boundaries.md) | Provider traits ở boundary AI | Chấp nhận |  |
| [0007](0007-compatibility-baseline.md) | Pin reference implementation provenance | Chấp nhận |  |
| [0008](0008-trusted-lan-authentication.md) | Trusted LAN dùng static Bearer token tùy chọn | Chấp nhận |  |
| [0009](0009-bounded-concurrency-overload.md) | Bounded concurrency và fail-fast overload | Chấp nhận |  |
| [0042](0042-worker-runtime-module-boundaries.md) | Worker runtime và module boundary cho local inference | Chấp nhận |  |
| [0043](0043-compile-time-provider-registry.md) | Compile-time provider registry và factory boundary | Chấp nhận |  |
| [0066](0066-single-owner-db-and-bounded-runtime-lifecycle.md) | Single-owner DB và Bounded Runtime Lifecycle | Chấp nhận (một phần bị thay) | 0071 |
| [0067](0067-production-process-startup-handshake-for-qualification.md) | Production-process startup handshake cho qualification | Chấp nhận |  |
| [0068](0068-compile-time-qualification-providers.md) | Qualification Providers là compile-time production-path adapters | Chấp nhận |  |
| [0147](0147-single-provider-adapter-registration.md) | Một Provider Adapter Registration compile-time | Chấp nhận |  |
| [0158](0158-single-startup-sequence-and-side-effect-free-router.md) | Một chuỗi khởi động duy nhất, dựng router không khởi chạy task | Chấp nhận |  |
| [0159](0159-single-provider-benchmark-module.md) | Một module Provider Benchmark cho mọi loại provider | Chấp nhận |  |

## Voice session và protocol

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0002](0002-session-actor.md) | SessionActor sở hữu mutable session state | Chấp nhận |  |
| [0004](0004-protocol-v1.md) | WebSocket binary protocol v1 trước | Chấp nhận |  |
| [0005](0005-single-writer.md) | Single WebSocket writer | Chấp nhận |  |
| [0006](0006-speech-output-ownership.md) | SpeechOutput sở hữu audio pipeline, actor sở hữu outbound ordering | Chấp nhận |  |
| [0010](0010-no-acoustic-barge-in-v1.md) | Không acoustic barge-in trong V1 | Đã thay thế | 0045 |
| [0012](0012-v1-release-gates.md) | V1 chỉ hoàn thành qua ba release gate độc lập phần cứng | Chấp nhận |  |
| [0013](0013-ws-control-audio-scheduling.md) | WS writer ưu tiên control hơn audio | Chấp nhận |  |
| [0014](0014-dialogue-delivery-commit.md) | Dialogue chỉ commit assistant đã được deliver | Chấp nhận |  |
| [0015](0015-voice-session-lifecycle.md) | Một WebSocket là một Voice Session tạm thời | Chấp nhận |  |
| [0016](0016-ready-listening-phases.md) | Tách Ready khỏi Listening | Chấp nhận |  |
| [0017](0017-active-turn-permit.md) | Tách ASR Stream Lease khỏi Active Turn permit | Chấp nhận |  |
| [0018](0018-tool-round-buffering.md) | Tool-capable LLM round phải buffer trước TTS | Chấp nhận |  |
| [0019](0019-utterance-cap-policy.md) | Max utterance kết thúc auto nhưng loại bỏ manual | Chấp nhận |  |
| [0020](0020-transport-idle-activity.md) | Transport idle đo activity WebSocket hai chiều | Chấp nhận |  |
| [0021](0021-fixed-audio-profile.md) | Canonical Audio Profile cố định cho V1 | Chấp nhận |  |
| [0022](0022-actor-state-matrix.md) | Actor xử lý message bằng state matrix | Chấp nhận |  |
| [0026](0026-tool-failure-continuation.md) | Tool-level failure tiếp tục LLM bằng result đã sanitize | Chấp nhận (một phần bị thay) | 0060 |
| [0028](0028-bounded-graceful-shutdown.md) | Shutdown có cleanup control trước root termination | Chấp nhận |  |
| [0029](0029-sequential-device-tool-batches.md) | Device tool batch chạy tuần tự theo LLM order | Chấp nhận (một phần bị thay) | 0060 |
| [0030](0030-completed-silent-asr.md) | ASR text rỗng là CompletedSilent | Chấp nhận |  |
| [0031](0031-tts-start-means-playable-audio.md) | `tts:start` chỉ báo audio đã phát được | Chấp nhận |  |
| [0032](0032-protocol-fault-boundary.md) | Fail closed handshake, fail soft application message | Chấp nhận |  |
| [0033](0033-bundled-libopus-audio-backend.md) | Bundle libopus sau wrapper opus2 cho V1 | Chấp nhận (không ghi trạng thái) |  |
| [0034](0034-manual-capture-owns-utterance-storage.md) | Manual Capture sở hữu PCM của lượt thu manual | Chấp nhận (không ghi trạng thái) |  |
| [0035](0035-uplink-decoder-lifetime-is-the-voice-session.md) | Uplink decoder sống theo Voice Session, không theo capture | Chấp nhận (không ghi trạng thái) |  |
| [0036](0036-initialize-replacement-session-before-displacing-incumbent.md) | Khởi tạo runtime session mới trước khi thay session đang khỏe | Chấp nhận (không ghi trạng thái) |  |
| [0037](0037-explicit-downlink-opus-voice-profile.md) | Downlink Opus dùng profile thoại explicit trong V1 | Chấp nhận (không ghi trạng thái) |  |
| [0038](0038-websocket-frame-limit-belongs-to-transport.md) | WebSocket frame limit thuộc transport, tách khỏi buffer codec | Chấp nhận (không ghi trạng thái) |  |
| [0045](0045-client-aec-acoustic-barge-in.md) | Acoustic Barge-in client-AEC opt-in và interruption linearization | Chấp nhận |  |
| [0046](0046-long-lived-ws-turn-identity-and-writer-terminal-outcome.md) | Turn identity và writer terminal outcome trên WebSocket sống lâu | Chấp nhận |  |
| [0052](0052-effective-session-profile-is-immutable.md) | Effective Session Profile immutable đến disconnect | Chấp nhận (một phần bị thay) | 0071 |
| [0084](0084-per-turn-structured-system-prompt.md) | Compose one structured System prompt per conversational turn | Chấp nhận |  |
| [0088](0088-shared-session-direct-speech.md) | Direct Speech dùng chung Voice Session và SpeechOutput | Chấp nhận | 0006, 0017 |
| [0161](0161-client-direct-speech-message.md) | Client yêu cầu Direct Speech qua message `direct_speech` | Chấp nhận |  |

## Provider, runtime, hiệu năng

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0023](0023-zero-provider-retries.md) | Không automatic retry logical provider operation trong V1 | Chấp nhận |  |
| [0027](0027-openai-compatible-provider-contracts.md) | Provider concrete Phase 4: OpenAI LLM qua crate `llm` và ZeroTTS local | Chấp nhận |  |
| [0039](0039-local-streaming-vad-asr-baseline.md) | Phase 3 dùng VAD và ASR streaming local | Chấp nhận |  |
| [0040](0040-asr-worker-pool-stream-pinning.md) | ASR worker pool pin streaming recognition | Chấp nhận |  |
| [0041](0041-vad-auto-cycle-reset-barrier.md) | VAD pin theo Auto cycle và reset có acknowledgement | Chấp nhận |  |
| [0044](0044-pinned-startup-model-preparation.md) | Model Preparation đã pin tại startup | Đã thay thế | 0076 |
| [0047](0047-tts-provider-benchmark-boundaries.md) | TTS Provider Benchmark tách cold, steady và canonical delivery boundary | Đã thay thế | 0159 |
| [0071](0071-versioned-provider-runtime-manager.md) | Versioned Provider Runtime Manager | Chấp nhận | Memory reservation và admission theo bộ nhớ: xem 0165 |
| [0076](0076-provider-owned-model-assets.md) | Provider owns its model assets | Chấp nhận (một phần bị thay) | 0044; nơi gọi tải model: xem 0171 |
| [0086](0086-source-qualified-template-provider-bindings.md) | Source-qualified Template Provider bindings | Chấp nhận |  |
| [0096](0096-background-llm-with-voice-reservation.md) | Two global Background LLM Providers with Voice capacity reservation | Chấp nhận |  |
| [0099](0099-agent-job-responses-provider-routing.md) | Workload-aware OpenAI LLM routing: Voice Chat, Agent Job Responses | Chấp nhận |  |
| [0130](0130-internal-llm-gateway-oauth-account-pools.md) | Internal LLM Gateway with OAuth Account Pools and Out-of-Band Snapshot Renewal | Chấp nhận | 0156; adapter và binding thay bởi 0169 |
| [0132](0132-single-watchdog-three-limit-timeout-model.md) | Single Watchdog with Three-Limit Request Timeout Model | Chấp nhận |  |
| [0151](0151-in-memory-provider-health-and-usage-based-probe-schedule.md) | Provider Health trong RAM và lịch Probe theo mức sử dụng | Chấp nhận |  |
| [0152](0152-llm-usage-ledger-hourly-aggregates.md) | LLM Usage Ledger theo bucket giờ | Chấp nhận |  |
| [0154](0154-shared-slot-core-for-pinned-workers.md) | Lõi slot chung cho worker ASR và VAD có pin | Chấp nhận |  |
| [0155](0155-bounded-admission-wait-for-voice.md) | Admission Wait có hạn cho Voice | Chấp nhận |  |
| [0156](0156-gateway-call-owns-refresh-and-failover.md) | Gateway Call sở hữu refresh và failover | Đề xuất |  |
| [0160](0160-inference-api.md) | Inference API: mở Pool Model cho client ngoài theo wire format OpenAI | Chấp nhận | Đổi Pool Model thành Gateway Model: xem 0169 |
| [0165](0165-adaptive-provider-runtime-memory-admission.md) | Provider Runtime Manager tự học bộ nhớ, không cần bảng estimate trong config | Chấp nhận |  |
| [0169](0169-llm-gateway-crate-and-single-provider.md) | LLM Gateway là một crate và một provider; model ref `<vendor>/<model>` | Chấp nhận | Vendor `mu` và mục 8 về Muse: xem 0170 |
| [0170](0170-remove-muse.md) | Gỡ bỏ Muse khỏi project: `cloud_worker`, trait và role chỉ Muse dùng, migration xoá dữ liệu Muse | Chấp nhận | Thay phần Muse của 0134, 0137 |
| [0171](0171-web-managed-models-and-providers.md) | Model, provider và provider mặc định quản lý trên web; bỏ provider khỏi file config | Chấp nhận, chưa triển khai | Thay một phần 0073, 0076 |
| [0172](0172-background-agents-use-server-default-llm.md) | Agent nền dùng LLM mặc định của server; bỏ `endpoint`, `api_key`, `model` khỏi `[orchestrator]` | Chấp nhận | Bổ sung 0171 |
| [0173](0173-system-settings-on-the-admin-web.md) | Cài đặt hệ thống (tính năng, hội thoại, đăng ký thiết bị, Device Push…) nằm trên Admin web | Chấp nhận | Tiếp nối 0171, 0172 |
| [0174](0174-inference-api-speech.md) | Inference API có speech qua TTS provider của server | Chấp nhận | Mở rộng 0160 |
| [0175](0175-news-content-fetched-ahead.md) | Tin tức tải sẵn nội dung và tóm tắt bài ngoại ngữ | Chấp nhận | Sửa đổi 0168 |
| [0176](0176-news-for-devices.md) | Thiết bị lấy tin tức qua HTTP, theo Device-Id | Chấp nhận | 0168, 0175 |

## Device, enrollment, reminder, push

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0049](0049-database-backed-device-admission.md) | Database-backed Device Admission là explicit | Chấp nhận (một phần bị thay) | 0073 |
| [0072](0072-sqlite-device-enrollment.md) | SQLite Device Enrollment và OTA pending contract | Chấp nhận (một phần bị thay) | 0073 |
| [0073](0073-required-database-and-device-admission.md) | Database và Device admission luôn bật | Chấp nhận (một phần bị thay) | 0049; server defaults: xem 0171 |
| [0074](0074-websocket-enrollment-session.md) | Enrollment Session qua WebSocket | Chấp nhận |  |
| [0087](0087-device-owned-durable-reminders.md) | Device sở hữu Reminder bền vững, scheduler thuộc application | Chấp nhận |  |
| [0089](0089-reminder-snapshot-sync-and-device-wake.md) | Firmware cache lịch có ACK bền vững và một wake timer | Chấp nhận |  |
| [0090](0090-reminder-playback-ack-and-bounded-attempts.md) | Reminder hoàn tất bằng Playback ACK, retry bằng attempt bền vững | Chấp nhận |  |
| [0091](0091-reminder-authorization-and-turn-context.md) | Reminder dùng quyền riêng và target được server xác thực | Chấp nhận | 0032, 0052, 0084 |
| [0145](0145-device-push-channel-mqtt-wake-signal.md) | Device Push Channel qua MQTT chỉ mang Wake Signal | Chấp nhận |  |
| [0150](0150-device-presence-through-device-push-channel.md) | Device Presence qua Presence Beat | Chấp nhận |  |
| [0153](0153-device-push-static-broker-credentials.md) | Device Push dùng thông tin đăng nhập broker tĩnh | Chấp nhận |  |

## Speaker

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0012](0012-quick-speaker-enrollment.md) | Quick Speaker Enrollment uses provisional voiceprints | Chấp nhận |  |
| [0077](0077-speaker-v1-authority-and-calibration.md) | Speaker V1 authority and calibration boundaries | Chấp nhận |  |
| [0079](0079-calibration-catalog-reload.md) | Explicit reload of deployment calibration catalog | Chấp nhận, chưa triển khai | 0077 |
| [0080](0080-bounded-pilot-voice-pipeline.md) | Bound the pilot across the whole voice pipeline | Chấp nhận |  |
| [0081](0081-exact-candidate-set-qualification.md) | Qualification covers exact candidate sets | Chấp nhận, chưa triển khai | 0077 |
| [0082](0082-unified-speaker-enrollment-default.md) | Unified Speaker Enrollment is the default; Quick remains provisional | Chấp nhận |  |

## MCP và tool

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0011](0011-device-mcp-default-deny.md) | Device MCP default-deny trước khi LLM thấy tool | Đã thay thế |  |
| [0053](0053-external-mcp-is-fail-soft-in-v1.md) | External MCP fail-soft trong V1 | Đã thay thế |  |
| [0056](0056-external-mcp-outbound-network-policy.md) | External MCP outbound network policy | Chấp nhận |  |
| [0059](0059-external-mcp-schema-subset.md) | External MCP tool schema dùng bounded supported subset | Chấp nhận |  |
| [0060](0060-sequential-shared-tool-round-executor.md) | Shared Tool-round Executor chạy tuần tự và bounded | Chấp nhận | 0148 |
| [0069](0069-rmcp-external-mcp-protocol-engine.md) | RMCP là protocol engine cho External MCP | Chấp nhận |  |
| [0078](0078-agent-tool-allowlist.md) | Agent tool allowlist independent of speaker identity | Đã thay thế |  |
| [0148](0148-uniform-tool-result-and-bounded-async-tool-calls.md) | Một hình dạng ToolResult và mọi Tool Call bất đồng bộ đều bị chặn bởi Tool Execution Budget | Chấp nhận | 0060 |
| [0157](0157-session-tool-catalog-routes-every-tool-call.md) | Session Tool Catalog route mọi Tool Call, Device MCP dùng chung seam bất đồng bộ | Chấp nhận |  |

## Jobs, agent, plugin, skill

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0092](0092-durable-job-ownership-outside-voice-session.md) | Durable Jobs and server-owned Voice Job submission | Chấp nhận |  |
| [0093](0093-executable-python-plugin-runtime.md) | Executable Python packages, not MCP-bound plugins | Chấp nhận (một phần bị thay) |  |
| [0094](0094-rust-owned-job-dag-orchestration.md) | Rust-owned bounded DAG with frozen Plugin Choices | Đề xuất |  |
| [0095](0095-single-process-durable-job-recovery.md) | Single-process durable Job recovery, cancel, and manual new-Job retry | Chấp nhận |  |
| [0097](0097-persisted-plugin-health-manual-recovery.md) | Persisted fail-stop Plugin status with Admin-only recovery | Đề xuất |  |
| [0098](0098-typed-agent-job-plan-proposal.md) | Typed Plan Proposal before Rust-owned Executable Plan | Chấp nhận |  |
| [0099](0099-rust-executable-plugin-runtime.md) | Rust executable plugins share the existing isolated worker | Đã thay thế | 0102 |
| [0100](0100-job-change-signals-and-authoritative-reads.md) | Ephemeral Job Change Signals and Authoritative Reads | Chấp nhận |  |
| [0101](0101-direct-plugin-worker-network.md) | Direct networking for executable plugin workers | Chấp nhận (một phần bị thay) |  |
| [0102](0102-job-llm-activity-database-sql.md) | Durable Job LLM Activity and Database-Owned SQL | Chấp nhận |  |
| [0102](0102-shared-plugin-runtime.md) | Shared plugin image with separate installer and runner | Chấp nhận |  |
| [0103](0103-hierarchical-agent-job-v2.md) | Bounded hierarchical Agent Job loops | Đã thay thế | 0127 |
| [0103](0103-unified-job-detail-read-only-timeline.md) | Unified Job Detail Timeline Is a Read-Only Projection | Chấp nhận |  |
| [0113](0113-hybrid-agent-job-native-tool-calling.md) | Strict Root decisions and native Child function calls | Chấp nhận |  |
| [0114](0114-core-operations-in-process.md) | Built-in Core Operations share the Agent Job execution seam | Chấp nhận |  |
| [0114](0114-opencode-agent-session-tool-delegation.md) | OpenCode-style durable Agent Sessions and Tool Delegation | Đã thay thế | 0127 |
| [0115](0115-core-plugin-activation-policy.md) | Durable activation policy for built-in Core Plugins | Chấp nhận (một phần bị thay) | 0114 |
| [0115](0115-job-owned-local-artifacts-v3.md) | Immutable Job-owned local artifacts for V3 | Chấp nhận |  |
| [0116](0116-plugin-value-settings-and-manual-jobs.md) | Versioned Plugin Value Settings and no-LLM manual execution | Chấp nhận | 0115 |
| [0117](0117-core-tts-provider-pinning.md) | Core TTS reuses an exact-version provider and Job Artifact publishing | Chấp nhận | 0114 |
| [0117](0117-knowledge-core-plugin-adapter.md) | Knowledge Core owns durable Wiki publication | Đã thay thế | 0127 |
| [0126](0126-core-document-anydoc-and-large-tool-results.md) | Native document conversion and durable large Tool Results | Chấp nhận |  |
| [0126](0126-yt-dlp-cli-provisioned-core-runtime.md) | yt-dlp CLI as a provisioned Core runtime | Chấp nhận |  |
| [0127](0127-orchestrator-flow-task-and-wiki-runtime.md) | Unified Task, Reminder, and Wiki Auto-Flow Runtime via `orchestrator-flow` | Chấp nhận | Sẽ bị thay bởi 0166 khi triển khai |
| [0128](0128-admin-managed-job-skill-catalog.md) | Admin-Managed Job Skill Catalog with Built-in Defaults and Single-Owner Agent Grants | Chấp nhận |  |
| [0129](0129-admin-managed-subagent-catalog.md) | Admin-Managed Sub-Agent Catalog with Built-in Specs and Custom Sub-Agents per Flow | Chấp nhận | Sẽ được sửa bởi 0166, 0167 khi triển khai |
| [0133](0133-durable-waiting-retry-and-job-budgets.md) | Durable Waiting Retry, Error Classification, and Job Budgets for Background Tasks | Chấp nhận |  |
| [0134](0134-resumable-tool-operations-and-job-muse-sessions.md) | Resumable Tool Operations and Per-Job Muse Sessions | Chấp nhận (một phần bị thay) | 0170 |
| [0136](0136-collection-ledger-and-bounded-autoflow-batches.md) | Collection Ledger and Bounded Auto-Flow Batches | Chấp nhận | Sẽ bị thay một phần bởi 0167 khi triển khai |
| [0137](0137-subagent-owned-muse-task-sessions.md) | Sub-Agent sở hữu phiên Muse Task | Đã thay thế | 0170 |
| [0140](0140-server-owned-task-recipes.md) | Server-Owned Task Recipes | Chấp nhận | Sẽ được sửa bởi 0166 khi triển khai |
| [0142](0142-single-skill-discovery-and-builtin-skill-upgrades.md) | Một cách quét Skill Catalog và nâng cấp Built-in Job Skill theo Skill Base Version | Chấp nhận |  |
| [0143](0143-required-job-skills-preloaded-into-agent-prompts.md) | Required Job Skill được nạp sẵn vào system prompt của Built-in Sub-Agent | Chấp nhận | Sẽ được sửa bởi 0166 khi triển khai |
| [0144](0144-job-skill-tool-requirements.md) | Job Skill khai báo tool nó cần, server cảnh báo khi Sub-Agent thiếu | Chấp nhận |  |
| [0166](0166-orchestrator-wiki-workspace-crates.md) | Orchestrator và Wiki là hai crate trong workspace, mỗi crate một store | Chấp nhận, chưa triển khai | Thay 0127; sửa 0129, 0140, 0143 |
| [0178](0178-review-ingested-wiki-sources.md) | Review trang Wiki với nguồn sau khi ingest, tự sửa một lần | Chấp nhận | Bổ sung 0167 |
| [0167](0167-autoflow-one-task-per-source.md) | Wiki Auto-Flow: mỗi nguồn một Task, chạy thẳng `wiki_ingestor` | Chấp nhận, chưa triển khai | Thay một phần 0136 |

## Knowledge, Wiki, Memory

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0118](0118-knowledge-storage-revisions-provenance.md) | Canonical Markdown and immutable source revisions | Chấp nhận (một phần bị thay) |  |
| [0119](0119-memory-wiki-separated-ownership.md) | Memory and Knowledge have separate ownership | Chấp nhận |  |
| [0121](0121-qmd-inspired-markdown-passages.md) | QMD-inspired Markdown passages inside the Rust Knowledge index | Chấp nhận |  |
| [0122](0122-knowledge-physical-folders.md) | Physical Knowledge folders with immutable Source snapshots | Chấp nhận |  |
| [0123](0123-knowledge-ingest-job-execution-and-review-policy.md) | Knowledge Processing owns publication policy | Chấp nhận, chưa triển khai |  |
| [0124](0124-wiki-wikilinks-graph-projection.md) | Wiki links are canonical Markdown; Graph View is a derived Knowledge index | Chấp nhận |  |
| [0125](0125-knowledge-job-tools-skills-and-publication.md) | Knowledge Job uses native tools, shared Job Skills and automatic publication | Chấp nhận |  |
| [0135](0135-memory-core-runtime.md) | Memory Core runtime: vault riêng theo Device, một đường ghi duy nhất | Chấp nhận |  |
| [0138](0138-admin-read-only-wiki-chat-and-answer-graph.md) | Admin Read-only Wiki Chat and Answer Graph | Chấp nhận | 0124 |
| [0139](0139-durable-wiki-conversations.md) | Durable Wiki Conversations | Chấp nhận | 0138 |
| [0149](0149-trading-chart-inline-spec-stateless-synthesis.md) | Trading chart mang spec inline và được tổng hợp không trạng thái | Chấp nhận |  |
| [0162](0162-web-crawl-engine-boundary.md) | Tách engine thu thập web thành crate thuần | Chấp nhận |  |
| [0168](0168-news-crate-and-on-demand-article-detail.md) | Crate `news` thuần, chi tiết bài lấy khi xem qua Lightpanda | Chấp nhận, chưa triển khai |  |

## Dữ liệu, backup, bảo mật, Admin

| ADR | Quyết định | Trạng thái | Liên quan |
| --- | --- | --- | --- |
| [0024](0024-privacy-by-default.md) | Telemetry privacy-by-default | Chấp nhận |  |
| [0025](0025-atomic-history-eviction.md) | History eviction theo Exchange Atom cũ nhất | Chấp nhận |  |
| [0048](0048-opt-in-transcript-persistence-and-retention.md) | Persistent Transcript là opt-in, có retention | Chấp nhận |  |
| [0050](0050-database-desired-configuration-and-loaded-runtime.md) | Database Desired Configuration tách khỏi Loaded Runtime | Chấp nhận (một phần bị thay) | 0071 |
| [0051](0051-separate-authenticated-admin-api.md) | Admin API dùng credential riêng và optional surface | Chấp nhận (một phần bị thay) | 0141 |
| [0054](0054-admin-api-optimistic-concurrency.md) | Admin API dùng optimistic concurrency theo revision | Chấp nhận |  |
| [0055](0055-history-purge-is-explicit-and-scoped.md) | History Purge là destructive operation explicit có scope | Chấp nhận |  |
| [0057](0057-database-enabled-startup-dependency.md) | Database enabled là startup dependency fail-fast | Chấp nhận (một phần bị thay) | 0073 |
| [0058](0058-minimal-admin-mutation-audit.md) | Admin mutation audit tối thiểu, không chứa dữ liệu nhạy cảm | Chấp nhận |  |
| [0061](0061-deployment-owned-secret-resolution.md) | Deployment-owned Secret Resolution | Đã thay thế | 0083 |
| [0062](0062-credential-free-typed-provider-config.md) | Credential-free Typed Provider Config | Chấp nhận |  |
| [0063](0063-forward-only-schema-migrations.md) | Forward-only Schema Migrations | Chấp nhận (một phần bị thay) |  |
| [0064](0064-sqlite-contention-without-application-retry.md) | SQLite Contention không có Application Retry | Chấp nhận |  |
| [0065](0065-admin-json-transport-boundary.md) | Admin JSON Transport Boundary | Chấp nhận |  |
| [0070](0070-conditional-admin-hard-delete.md) | Admin hard-delete có điều kiện và explicit unlink | Chấp nhận (một phần bị thay) | 0055 |
| [0075](0075-startup-artifacts-and-database-directories.md) | Chuẩn bị artifact và thư mục database trước runtime | Chấp nhận |  |
| [0083](0083-admin-managed-resource-credentials.md) | Admin-managed Resource Credentials | Chấp nhận | 0130 |
| [0120](0120-three-sqlite-database-lifecycles.md) | Keep application DB and two independent search indexes | Đã thay thế | 0127 |
| [0131](0131-database-backup-export-and-transactional-import.md) | Online Database Backup Export and Key-Mapped Transactional Import | Chấp nhận |  |
| [0141](0141-admin-password-login-and-signed-web-tokens.md) | Admin Password Login và Admin Web Token ký bằng secret trong config | Chấp nhận |  |
| [0146](0146-system-live-snapshot-stream.md) | System Live Snapshot đẩy qua SSE, và stream Admin kết thúc theo phiên | Chấp nhận |  |
