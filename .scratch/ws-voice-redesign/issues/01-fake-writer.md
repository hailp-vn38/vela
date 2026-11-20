# 01 — FakeWriter thay probe và nhánh writer_events: None

Status: resolved
Type: task
Blocked by: —

## Bối cảnh
Review mục 3.5. `WriterOutcomeProbe`, `writer_outcomes_withheld` và nhánh `writer_events.is_none()` trong `drain_speech_output_at` là adapter writer ẩn trong actor.

## Việc cần làm
- Đo test nào dựa vào nhánh None / probe.
- Cung cấp FakeWriter cho test (dựa trên `PlaybackArbiter` hoặc phản hồi `TurnClosed` tương đương) để test actor không cần nhánh None.
- Xoá nhánh tự giả lập TurnClosed khỏi production; `writer_events` không còn là `Option` nếu khả thi.
- Probe: nếu chỉ test socket dùng, giữ nhưng gom vào writer, không đọc trong `SessionActor::run`.

## Xong khi
Không còn `writer_events.is_none()` trong actor; package test xanh.

## Comments

- Xong: `session/actor/writer_link.rs` gồm hai adapter `WriterLink::Socket` và `WriterLink::Loopback`. `SessionActor` không còn field `writer_probe` hay `writer_events: Option`. Chỉ `WriterLink` đọc probe, ở nhánh drain `Periodic`. `with_writer_events` và `with_writer_outcome_probe_opt` được gộp thành `with_writer(events, probe)`. Probe vẫn còn vì test boundary của `session_profile` cần nó để chạy deterministic. Package test PASS.
