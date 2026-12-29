# 06 — Log và histogram `waited_ms`

Status: resolved
Type: task
Blocked by: 05

## Bối cảnh

Mục 4.8 của tài liệu thiết kế. `waited_ms` và `voice_admission_refused` là bằng chứng để quyết định có đổi mặc định `workers.tts.replicas` sang `host_budget` hay không.

## Việc cần làm

1. Log có cấu trúc, trường cố định, không chứa nội dung hội thoại:

   | Event | Trường | Khi nào |
   |---|---|---|
   | `voice_admission_waiting` | `subsystem`, `workload` (`llm`/`tts`), `turn_id`, `generation` | Bắt đầu chờ |
   | `voice_admission_granted` | như trên, `waited_ms` | Được admit sau khi đã chờ |
   | `voice_admission_refused` | như trên, `waited_ms` | Capacity Refusal |

   Không log khi admit ngay mà không chờ. Không log khi wait bị huỷ.
2. Histogram `waited_ms` theo `workload` và `outcome` (`granted`/`refused`) qua hệ metric hiện có của Provider Runtime Manager (`RuntimePhase` / metrics) hoặc nơi ghi metric Voice hiện có; chọn chỗ đang được export, không tạo hệ metric mới.
3. Cập nhật `docs/adr/0182-workers-capacity-and-admission.md` mục 4.8 nếu tên metric khác đề xuất.

## Acceptance

- [x] Test kiểm tra ba event được phát đúng lúc với đúng trường (dùng cơ chế bắt log mà test hiện có đang dùng).
- [x] Histogram có mẫu sau một kịch bản S1 và một kịch bản S2.
- [x] `package vela-server` PASS.

## Comments

2026-11-18 — implementation evidence:

- Added structured `voice_admission_waiting`, `voice_admission_granted`, and `voice_admission_refused` events at the SessionActor admission seams. Events carry fixed subsystem/workload/turn/generation context; outcomes carry `waited_ms`. Immediate grants and cancelled waits do not emit admission outcomes, and events contain no conversation text.
- Extended the exported Provider Runtime Manager `RuntimeMetrics` snapshot with `voice_admission_wait_ms`, fixed to workload (`llm`/`tts`) and outcome (`granted`/`refused`) summaries.
- Added tracing-capture coverage for LLM/TTS grant-after-wait and TTS refusal, plus snapshot bucket assertions. The tests assert fields, correlation ids, waited durations and the LLM/TTS granted/refused histogram summaries.
- `targeted voice_admission vela-server`: PASS (6 passed). `targeted tts_wait_grant vela-server`: PASS (1 passed).
- First `package vela-server` attempt exposed that the TTS grant test had dropped its control receiver; retaining it fixed the test, and the targeted retry passed. A package retry then hit disk exhaustion during lifecycle tests. The repository wrapper pruned stale target artifacts; package passed on the ticket commit (591s) and again after final integration fixes (589s).
- Initial `cargo fmt --all -- --check` identified formatting differences in this ticket and previously integrated files; `cargo fmt --all` fixed them. Final fmt-check: PASS.
- Initial clippy exposed oversized wait-result enums, test-only helper dead-code warnings and a test module placed before production items. Wait states are now boxed, the integration-test seams are documented, and the test module is after production items. Final `check vela-server`: PASS (36s); clippy: PASS (48s); workspace `full`: PASS (628s).
- Final code review found one stale method comment on `with_voice_admission_wait`; it was corrected. The spec review had no findings.

2026-11-19 — review follow-up:

- `voice_admission_refused` and the `refused` histogram now count only Capacity Refusals; `Failed` starts are not reported. `only_capacity_refusals_are_reported_as_admission_refused` covers both cases at the SpeechOutput seam.
- Workload/outcome labels live on `VoiceAdmissionWorkload`/`VoiceAdmissionOutcome`; both seams report through `VoiceAdmissionEvent`, and duration buckets share `DurationSummary::record`.
