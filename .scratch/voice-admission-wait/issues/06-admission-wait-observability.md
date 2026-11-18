# 06 — Log và histogram `waited_ms`

Status: ready-for-agent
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
3. Cập nhật `docs/voice-admission-wait.md` mục 4.8 nếu tên metric khác đề xuất.

## Acceptance

- [ ] Test kiểm tra ba event được phát đúng lúc với đúng trường (dùng cơ chế bắt log mà test hiện có đang dùng).
- [ ] Histogram có mẫu sau một kịch bản S1 và một kịch bản S2.
- [ ] `package vela-server` PASS.

## Comments
