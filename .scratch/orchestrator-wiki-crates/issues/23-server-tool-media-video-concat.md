# 23: Server: tool media phần video và concat

Status: ready-for-agent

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

- [ ] `grep -rn "orchestrator_flow_rs::.*Video" crates/vela-server/src` không còn kết quả.
- [ ] Mọi test trong `media_video_tests.rs` có mặt (cùng tên hàm) và xanh.
- [ ] Test muse hiện có (`providers/llm/gateway/muse/tests/`, `services/task_flow/muse_task/tests.rs`) xanh.
- [ ] `scripts/agent-test.sh package vela-server` xanh.

## Comments
