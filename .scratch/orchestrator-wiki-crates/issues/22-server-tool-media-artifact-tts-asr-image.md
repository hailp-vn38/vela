# 22: Server: tool media phần artifact, TTS, ASR, image

Status: resolved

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

- [x] `grep -rn "ImageGeneratorBackend\|TtsSynthesizerBackend\|AsrTranscriberBackend" crates/vela-server/src` không còn kết quả.
- [x] Danh sách tên tool orchestrator nhận khi build không đổi (test: so tập `descriptor().name` trước/sau, hoặc test hiện có về registry).
- [x] Test chuyển sang đều xanh: `scripts/agent-test.sh targeted tools::media vela-server`.
- [x] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- Nguồn chép từ `orchestrator-flow-0.6.1` (registry), không phải repo `libs/`. Tool nằm ở `crates/vela-server/src/services/task_flow/tools/media/{artifact.rs, tts.rs, types.rs, asr/, image/, tests/}`; `host_tool_err`/`host_tool_outcome` (pub(crate) trong flow) chép nhỏ sang `tools/mod.rs`.
- Bỏ trait backend: `impl ImageGeneratorBackend/TtsSynthesizerBackend/AsrTranscriberBackend for CatalogMediaBackend` thành method thường `generate_image`, `tts_constraints`, `synthesize_tts`, `transcribe_asr`. Tool giữ `Arc<CatalogMediaBackend>`. Đã bỏ các alias `CatalogImageGeneratorBackend`, `CatalogTtsSynthesizerBackend`, `CatalogAsrTranscriberBackend` (khớp acceptance grep); `CatalogVideoGeneratorBackend` giữ cho ticket 23.
- `DefaultImage/Tts/AsrBackend` của flow chỉ được `CatalogMediaBackend` dùng làm fallback khi không có provider (và SVG của image). Thay bằng hàm `default_generate`, `default_synthesize`, `default_transcribe` trong server, hành vi giữ nguyên (provider `builtin_png_renderer`/`builtin_svg_renderer`/`builtin_wav_synthesizer`/`builtin_wav_inspector`). `DefaultVideoGeneratorBackend` giữ nguyên cho ticket 23.
- `MediaCallContext`/`MediaBackendError` KHÔNG chuyển: chỉ dùng cho video (trait `VideoGeneratorBackend` của flow vẫn trả/nhận hai kiểu này), nên để ticket 23. `generate_image` nhận `&CancelSignal` thay `&MediaCallContext` (image không dùng `operation`/`journal`). `muse_task/` không dùng hai kiểu này. `TtsProviderConstraints` (kèm `resolved.rs`) và các kiểu request/payload image/tts/asr chuyển sang `tools/media/types.rs`.
- `.with_image_backend/.with_tts_backend/.with_asr_backend` đã bỏ khỏi `WorkspaceToolKit`; `.with_video_backend` giữ. Toolkit vẫn đăng ký bản mặc định của 4 tool, nên `init_orchestrator_and_task_manager` lọc 4 tên (`SERVER_MEDIA_TOOL_NAMES`) khỏi `all_host_tools` rồi thêm bản server (`server_media_host_tools`, thư mục mirror `reports_dir/{images,tts,files}` như flow). Bản server không bọc `NormalizedWikiHostTool` (chỉ tác động tool wiki/add_to_sources).
- `asr/audio_io.rs` dùng `orchestrator_flow_rs::inspect_mp4_duration_secs` (public) và chép `find_iso_bmff_box` (pub(crate) trong flow) vì video/concat thuộc ticket 23; `jobs.rs` đổi `inspect_wav_bytes`/`inspect_mp4_bytes` sang bản server. `resolve_first_frame_from_args` (chỉ video) không chép. `crate::tools::web::get_attr` thay bằng `orchestrator_flow_rs::get_attr`. `image/codecs.rs` tách `render.rs` để file dưới 300 dòng. Hàm `encode_base64` chỉ-test không còn dùng nên bỏ.
- Test: `orchestrator_agent_rs::test_support` không có constructor `ToolContext` công khai (`ToolContext::new` là pub(crate)); test mức tool chạy trong `Orchestrator` thật với `ScriptedGateway` (cùng mẫu `fetch_rendered/tests.rs`), helper ở `tools/media/tests/mod.rs`. Đã chuyển: giá trị mặc định/tuỳ chỉnh PNG/SVG (media_artifacts_tests), tts constraints/descriptor (media_tts_tests, bỏ mock backend vì không còn trait), inspect WAV/MP4/SRT (asr_transcribe_tests). Viết lại ở mức tool thay cho `tests/integration/{media_artifacts,asr_transcribe}.rs` (các test đó đi qua `TaskManager` + video, 727 dòng): artifact_create text/hex/lỗi, image_create png/svg/giới hạn ảnh tham chiếu, tts_synthesize, asr_transcribe (wav + `ASR_UNSUPPORTED_AUDIO`), timeout 600s, tập tên tool. Bỏ không chuyển: phần video/`video_concat`/`first_frame` trong `media_artifacts_tests` (ticket 23), test mock `MockDynamicTtsBackend` (trait đã bỏ), test integration có `TaskManager` + subagent `media_creator` (hành vi phủ bởi test mức tool; luồng task do ticket 25 kiểm). `media_asr_tests.rs`, `tests_media.rs` vẫn xanh (chỉ đổi import/chữ ký).
- Kiểm tên tool: `server_registers_exactly_the_four_media_tool_names` so tên tool server với `SERVER_MEDIA_TOOL_NAMES`; bộ lọc ở `init_orchestrator_and_task_manager` cùng hằng số nên tập tên orchestrator nhận không đổi.
