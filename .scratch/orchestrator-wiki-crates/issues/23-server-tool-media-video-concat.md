# 23: Server: tool media phần video và concat

Status: resolved

**What to build:** Tool `video_create` và `video_concat` nằm ở server, như ticket 22 (gọi thẳng backend, bỏ trait, vẫn trên `HostTool` của lib cũ).

Xem spec: [Thứ tự và nhánh](../spec.md#thứ-tự-và-nhánh). TK §6 (`tools/media/`).

**Blocked by:** 22 (dùng chung `services/task_flow/tools/media/` và kiểu ở `media/types.rs`)

## Nguồn (`libs/orchestrator_task_rs/src/tools/`)

| Tool | File | Test |
|---|---|---|
| `video_create` | `media_video.rs` (1004 dòng, phải tách) | `media_video_tests.rs` (2015 dòng, phải tách theo kịch bản) |
| `video_concat` | `media_video_concat.rs` (547 dòng) | (trong `media_video_tests.rs` hoặc inline) |
| Kiểu | `VideoGenerationRequest`, `GeneratedVideoPayload`, `GeneratedVideoClip`, `VideoProviderConstraints`, `VideoOperationJournal`, `VideoConcatRequest`, `VideoConcatInputClip`, `ConcatenatedVideoPayload`, `inspect_mp4_bytes`, `inspect_mp4_duration_secs`, `extract_wav_from_mp4_bytes`, `normalize_video_stem`, `DEFAULT_VIDEO_*` | |

Caller ở server: `agent_settings/media_backend.rs` (`impl VideoGeneratorBackend for CatalogMediaBackend`, `CatalogJournalBridge`), `muse_task/*`, `muse` gateway (`VideoProviderConstraints`, `GeneratedVideoPayload`, `inspect_mp4`).

## Chi tiết

- `services/task_flow/tools/media/video/{mod.rs, create.rs, operation.rs, journal.rs, concat.rs, mp4.rs, tests/}`.
- `video_concat` có thể chạy `ffmpeg` hoặc xử lý MP4 trong process: giữ nguyên cách làm của flow. Nếu spawn process thì đó là việc của server, được phép.
- `VideoOperationJournal` và `CatalogJournalBridge`: giữ cơ chế journal operation dài hạn (operation của orchestrator-agent), chỉ đổi chỗ đặt code.
- Bỏ `impl VideoGeneratorBackend`/`VideoConcatBackend`; `DefaultVideoGeneratorBackend`/`DefaultVideoConcatBackend` xử lý như ticket 22.
- Đăng ký 2 tool của server, lọc 2 tên khỏi toolkit của flow, bỏ `.with_video_backend`.
- Sửa import ở `muse` gateway và `muse_task` sang kiểu của server.
- `media_video_tests.rs` 2015 dòng: tách theo kịch bản (`create_tests.rs`, `operation_tests.rs`, `concat_tests.rs`, `mp4_tests.rs`, …), mỗi file dưới ~300–400 dòng.

## Acceptance

- [x] `grep -rn "orchestrator_flow_rs::.*Video" crates/vela-server/src` không còn kết quả.
- [x] Mọi test trong `media_video_tests.rs` có mặt (cùng tên hàm) và xanh.
- [x] Test muse hiện có (`providers/llm/gateway/muse/tests/`, `services/task_flow/muse_task/tests.rs`) xanh.
- [x] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- Nguồn chép từ `orchestrator-flow-0.6.1` (registry). Tool nằm ở `services/task_flow/tools/media/video/{mod,create,operation,output,journal,backend,concat,concat_backend,mp4}.rs` + `tests/`. `VideoCreateTool` tách ba: `create.rs` (đối số, descriptor), `operation.rs` (quyết định submit/resume/download theo journal, chạy backend, ghi lỗi/huỷ), `output.rs` (lưu clip, ghép, tóm tắt, commit operation).
- Kiểu `MediaBackendError`, `MediaCallContext`, `SubmittingReconciliation`, `VideoGenerationRequest`, `VideoProviderConstraints`, `GeneratedVideoClip/Payload` chuyển vào `tools/media/types.rs`; `VideoOperationJournal` (kèm impl cho `ToolContext`) ở `video/journal.rs`. `find_iso_bmff_box` dùng chung (bỏ bản chép ở `asr/audio_io.rs`); `inspect_mp4_bytes`/`extract_wav_from_mp4_bytes` giữ ở `asr/audio_io.rs` từ ticket 22.
- Thay đổi cách làm: GIỮ hai seam trait, nhưng do server sở hữu (không còn của flow): `VideoGeneratorBackend` (impl duy nhất ở production là `CatalogMediaBackend`) và `VideoConcatBackend` (`DefaultVideoConcatBackend`). Lý do: acceptance đòi mọi test của `media_video_tests.rs` còn nguyên tên, mà các test đó cắm backend giả (`MultiClipTestVideoBackend`, `DurablePhase4Backend`, `FailingConcatBackend`...) để kiểm journal/resume/concat-fail. Bỏ trait thì phải bỏ các test đó (như `MockDynamicTtsBackend` ở ticket 22). Tool vẫn giữ `Arc<dyn VideoGeneratorBackend>` tạo từ `Arc<CatalogMediaBackend>`. `DefaultVideoGeneratorBackend`/`DefaultVideoConcatBackend` chép sang server (hành vi giữ nguyên, provider `builtin_mp4_renderer`).
- Bỏ alias `CatalogVideoGeneratorBackend` và `.with_video_backend`; `video_create`/`video_concat` vào `SERVER_MEDIA_TOOL_NAMES` (6 tên) nên `is_server_owned` lọc chúng khỏi toolkit của flow; thư mục mirror `reports_dir/videos` như flow. `resolve_first_frame_from_args` chép vào `image/codecs.rs`. `CatalogMediaBackend` bỏ impl trait của flow, impl `VideoGeneratorBackend` của server.
- Test: 20 test của `media_video_tests.rs` giữ nguyên tên, tách thành `tests/{create,cancel_and_errors,concat,operation_kill,operation_recovery}.rs` + `support.rs` (backend giả, seed journal sqlite) + `mod.rs`; mỗi file dưới ~370 dòng. Import muse gateway (`inspect_mp4_duration_secs`), `tests_media.rs`, `tests_providers.rs` sang kiểu của server.
