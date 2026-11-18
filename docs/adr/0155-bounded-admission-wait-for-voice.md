# ADR 0155 — Admission Wait có hạn cho Voice

Status: Accepted, 2026-11-18.
Amends: [ADR 0009](0009-bounded-concurrency-overload.md), chỉ về việc Voice operation hết Provider Capacity. Giới hạn kết nối, Active Turn Limiter và các queue bounded không đổi.
Keeps: [ADR 0006](0006-speech-output-ownership.md), [ADR 0031](0031-tts-start-means-playable-audio.md), [ADR 0040](0040-asr-worker-pool-stream-pinning.md), [ADR 0071](0071-versioned-provider-runtime-manager.md).
Design: [voice-admission-wait](../voice-admission-wait.md). Spec: [voice-admission-wait](../../.scratch/voice-admission-wait/spec.md).

## Context

ADR-0009 từ chối ngay Voice operation khi hết Provider Capacity, và Conversational Turn kết thúc như khi provider lỗi. Khi pool hẹp, ví dụ TTS theo `host_budget`, một khoảng quá tải vài trăm ms cũng làm mất cả câu trả lời.

Ngoài ra, TTS xin permit Voice cho từng Speech Segment, trong khi worker bị bind vào stream suốt Generation. Giữa hai segment, session khác có thể lấy permit, làm segment tiếp theo của turn đang nói bị từ chối dù worker của nó vẫn chờ sẵn.

## Decision

1. Bắt đầu LLM Operation và lấy TTS stream cho Speech Segment đầu tiên của một Generation có Admission Wait: khi hết Provider Capacity, operation chờ tới `limits.voice_admission_wait_ms`, rồi mới thành Capacity Refusal. Mặc định là `1000` ms, nên deployment nâng cấp có Admission Wait mà không cần sửa config. Giá trị `0` giữ đúng hành vi của ADR-0009.
2. `ProviderRuntimeAdmission` là Module duy nhất sở hữu hàng đợi. Operation được admit khi mọi quota của nó còn chỗ và không có operation nào chờ trước nó trên quota dùng chung. Interface cho Voice không block (`admit_voice` trả `Admitted`, `Waiting(AdmissionWait)` hoặc `Refused`), vì caller chạy trong SessionActor theo mô hình kéo của ADR-0006.
3. Khi một quota có Voice đang chờ, Diagnostic và Background trên quota đó bị từ chối. Chúng vẫn fail-fast và không bao giờ chờ.
4. TTS giữ permit Voice cho cả stream, từ Speech Segment đầu tiên tới khi stream đóng. Các segment sau không xin lại capacity. Thay đổi này đúng cả khi không có Admission Wait, nên được làm và merge trước, độc lập với các quyết định còn lại.
5. Drop `AdmissionWait` khi Generation ID đổi là huỷ không lỗi. Admission đóng thì mọi wait kết thúc là Capacity Refusal.
6. ASR, VAD và Speaker không có Admission Wait. Worker của chúng được pin theo stream hoặc VAD Capture Cycle, nên capacity nhả theo nhịp phiên chứ không trong vài trăm ms, và audio người dùng đang nói không chờ được.

## Considered Options

- **Giữ fail-fast, chỉ mở rộng pool**: không dùng được pool hẹp theo số core, nên mất mục đích tiết kiệm bộ nhớ của `host_budget`.
- **Caller tự thử lại trên `worker_tick`**: đơn giản, nhưng không có thứ tự, operation mới có thể vượt operation đã chờ lâu, và Diagnostic có thể lấy mất capacity vừa nhả.
- **Chờ không giới hạn**: người dùng nghe như hệ thống treo. Kết thúc rõ ràng bằng lỗi tốt hơn sau khoảng một giây.
- **Admission Wait cho cả ASR/VAD**: xem quyết định 6.

## Consequences

- Một Voice operation có thể bắt đầu trễ tối đa `voice_admission_wait_ms`. Độ trễ này không cộng vào `tts.timeout_ms`, và không đổi gì trên wire.
- Provider Diagnostic có thể bị từ chối thường xuyên hơn khi tải Voice cao, kể cả khi vừa có capacity được nhả.
- Lỗi tiềm ẩn về permit TTS theo từng Speech Segment được sửa trước tiên, bằng quyết định 4.
- Đổi ngữ nghĩa của `ProviderRuntimeAdmission`, mục mà [worker-runtime-redesign](../worker-runtime-redesign.md) đã để ngoài phạm vi. Quyết định này là nơi ghi nhận thay đổi đó.
- `waited_ms` và `voice_admission_refused` là bằng chứng để quyết định có đổi mặc định `workers.tts.replicas` sang `host_budget` hay không.
