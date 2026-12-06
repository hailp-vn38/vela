# 22: Server: tool media phần artifact, TTS, ASR, image

Status: ready-for-agent

**What to build:** Bốn tool `artifact_create`, `tts_synthesize`, `asr_transcribe`, `image_create` nằm ở server, gọi thẳng `CatalogMediaBackend`/`providers/*`, không qua trait backend của lib. Server đăng ký bản của mình và bỏ bản của flow. Vẫn cài trait `HostTool` của `orchestrator_agent_rs` (lib cũ); ticket 25 đổi import sang `orchestrator`.

Xem spec: [Thứ tự và nhánh](../spec.md#thứ-tự-và-nhánh). TK §2 (quyết định 3), §6 (`tools/media/`, bỏ trait backend).

**Blocked by:** —

## Nguồn (`libs/orchestrator_task_rs/src/tools/`)

| Tool | File | Test |
|---|---|---|
| `artifact_create` | `media_artifacts.rs` | `media_artifacts_tests.rs`, `tests/integration/media_artifacts.rs` |
| `tts_synthesize` | `media_tts.rs` | `media_tts_tests.rs` |
| `asr_transcribe` | `asr_transcribe.rs`, `asr_audio_io.rs` | `asr_transcribe_tests.rs`, `tests/integration/asr_transcribe.rs` |
| `image_create` | `media_image.rs`, `media_image_codecs.rs` | (test inline nếu có) |
| Kiểu dùng chung | `MediaBackendError`, `MediaCallContext`, `*Request`, `*Payload`, `*ProviderConstraints`, `inspect_wav_bytes`, `DEFAULT_PNG_*` | |

Caller ở server: `services/task_flow/agent_settings/{media_backend.rs, media_asr.rs, media_runtime_bridge.rs}` (cài `ImageGeneratorBackend`, `TtsSynthesizerBackend`, `AsrTranscriberBackend` của flow), `services/task_flow/mod.rs::init_orchestrator_and_task_manager` (dựng `WorkspaceToolKit.with_*_backend`), `muse_task/` (dùng `MediaBackendError`, `MediaCallContext`).

## Chi tiết

- Thư mục mới `services/task_flow/tools/` với `mod.rs` và `media/{mod.rs, artifact.rs, tts.rs, asr/, image/, types.rs, tests/}`. File dưới ~300 dòng.
- `media/types.rs`: chuyển các kiểu request/payload/error/context mà server đang import từ `orchestrator_flow_rs` cho 4 tool này. Sửa import ở `media_backend.rs`, `media_asr.rs`, `muse_task/*` sang kiểu của server.
- Bỏ trait backend: tool giữ `Arc<CatalogMediaBackend>` và gọi method của nó. Các `impl orchestrator_flow_rs::{ImageGeneratorBackend, TtsSynthesizerBackend, AsrTranscriberBackend} for CatalogMediaBackend` chuyển thành method thường. `DefaultTtsSynthesizerBackend`/`DefaultAsrTranscriberBackend`/`DefaultImageGeneratorBackend` của flow: tìm chỗ server dùng; nếu chỉ dùng làm fallback thì thay bằng hành vi tương đương trong server, ghi vào Comments.
- Đăng ký trong `init_orchestrator_and_task_manager`:
  - Thêm 4 tool của server vào `host_tools`.
  - Lọc 4 tên này khỏi `toolkit.all_host_tools(&task_init)` (so `descriptor().name`) để không trùng tên.
  - Không gọi `.with_image_backend`, `.with_tts_backend`, `.with_asr_backend` nữa nếu toolkit cho phép bỏ (video vẫn cần tới ticket 23: giữ `.with_video_backend`).
- Tên tool, schema JSON, thông báo lỗi, mã lỗi (`CODE_ASR_UNSUPPORTED_AUDIO`, …) giữ nguyên chuỗi.
- Nếu tool cũ dùng API nội bộ của flow không có ở server (ví dụ ghi artifact qua `TaskManagerInit`), dùng capability `ToolContext::artifacts()` của orchestrator-agent. Ghi vào Comments mọi chỗ phải đổi cách làm.

## Test

- Chuyển các file test trong bảng sang `services/task_flow/tools/media/tests/`. Test tích hợp của flow chạy qua `TaskManager`: viết lại ở mức tool (gọi `HostTool::execute` với `ToolContext` test của `orchestrator_agent_rs::test_support`).
- `media_asr_tests.rs` hiện có của server vẫn xanh.

## Acceptance

- [ ] `grep -rn "ImageGeneratorBackend\|TtsSynthesizerBackend\|AsrTranscriberBackend" crates/vela-server/src` không còn kết quả.
- [ ] Danh sách tên tool orchestrator nhận khi build không đổi (test: so tập `descriptor().name` trước/sau, hoặc test hiện có về registry).
- [ ] Test chuyển sang đều xanh: `scripts/agent-test.sh targeted tools::media vela-server`.
- [ ] `scripts/agent-test.sh package vela-server` xanh.

## Comments
