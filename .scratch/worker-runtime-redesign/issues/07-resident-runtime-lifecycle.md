# 07 — `ResidentRuntime` và `RuntimeCatalog::residents()`

Status: resolved
Type: task
Phase: B
Blocked by: 01

## Bối cảnh

Caller vòng đời lặp lại theo từng kind (P4 trong tài liệu thiết kế): `factory/mod.rs` (readiness, health flags), `runtime_catalog.rs::shutdown_acknowledged` (năm vòng lặp), `session/actor/pilot.rs` (bốn runtime, hai chỗ). Thiết kế ở mục 3.6.

## Việc cần làm

1. Thêm `pub(crate) trait ResidentRuntime` trong `workers/mod.rs` gồm `readiness` (mặc định rỗng), `health_flags`, `work_pending`, `shutdown_acknowledged`.
2. Cài cho `AsrWorkerRuntime`, `VadWorkerRuntime`, `TtsWorkerRuntime`, `LlmRuntime`, `SpeakerRuntime`. `work_pending` ánh xạ từ `pilot_work_pending` hoặc `native_pending` hiện có. Với các runtime chưa có `readiness`, dùng mặc định.
3. `RuntimeCatalog::residents(&self) -> impl Iterator<Item = &dyn ResidentRuntime>` duyệt speaker, vad (`LoadedVad.runtime`), asr, llm, tts.
4. `RuntimeCatalog::shutdown_acknowledged` dùng `residents()` nhưng **gọi hết mọi runtime** (dùng `fold`, không dùng `all`), vì mỗi lời gọi còn có tác dụng đóng admission (I8). Thêm test: runtime đầu tiên trả `false` thì runtime sau vẫn bị đóng admission.
5. `factory/mod.rs`: gom `readiness.add(...)` và `health_flags` qua `residents()`. Cẩn thận giữ đúng tập hiện tại: readiness hiện chỉ cộng ASR, VAD, TTS; health flags gồm ASR, VAD, TTS, Speaker. Nếu tập mới khác (ví dụ thêm LLM), ghi rõ lý do trong commit và kiểm tra `system_status`.
6. `session/actor/pilot.rs`: thay hai khối bốn điều kiện bằng một helper, ví dụ `PipelineRuntimes { asr, vad, tts, llm }` với `work_pending()` và `async wait_idle()`. Thứ tự chờ giữ nguyên.
7. `logical_view` **không** đưa vào trait.

## Acceptance

- [ ] Không còn vòng lặp theo từng kind cho shutdown, readiness, health flags trong `runtime_catalog.rs` và `factory/mod.rs`.
- [ ] Test không short-circuit của shutdown PASS.
- [ ] `targeted provider_runtime_manager vela-server`, `targeted provider_worker_unload vela-server`, `targeted session_profile vela-server`, `package vela-server` PASS.
- [ ] `/api/admin/system` vẫn báo đúng số provider đã nạp và accounting (test hiện có hoặc kiểm tra tay, ghi evidence).

## Comments

### Implementation evidence

- Commit `93609e13` (`refactor(workers): unify resident lifecycle operations`), merged into integration as `fa0cb1eb`.
- Added `ResidentRuntime` adapters for ASR/VAD/TTS/LLM/Speaker, `RuntimeCatalog::residents()`, non-short-circuit shutdown folding, and `PipelineRuntimes` while preserving readiness/health membership and wait order.
- `targeted provider_runtime_manager` (28/28), `provider_worker_unload` (4/4), `session_profile` (27/27), shutdown non-short-circuit (1/1), `/api/admin/system/live` health snapshot (1/1), `check vela-server`, scoped rustfmt, `git diff --check`, and final `package vela-server` (651s): PASS.
- First package attempt had a one-off `admin_password_login::expired_token_is_rejected` 401/200 mismatch; isolated rerun passed 1/1 and package rerun passed. Clippy `-D warnings` still reports four existing diagnostics in unrelated files; no changed file was listed.
- Final `scripts/agent-test.sh full`: PASS (612s).
