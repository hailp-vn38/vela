# 07 — step(now) và next_deadline thay tick 1 ms

Status: resolved
Type: task
Blocked by: 06

## Bối cảnh
Review mục 3.4. Bất biến V5. Đo trước: CPU của phiên idle.

## Việc cần làm
- Đặt tên thứ tự drain thành `step(now)`.
- Tính `next_deadline()`; `run` chờ receiver + sleep_until thay interval 1 ms.

## Xong khi
Không còn interval 1 ms; package test xanh.

## Comments

- Đo trên debug build, 50 phiên `SessionActor::run` idle trong 5 s:
  - trước: user 2.44 s + sys 0.37 s, khoảng 56% một core;
  - sau: user 0.36 s + sys 0.08 s, giảm 84%.
  - Probe là test tạm `tests/zz_idle_cpu_probe.rs`, đã xoá sau khi đo.
- Đã làm:
  - Thứ tự drain được đặt tên là `step(now)`.
  - Phiên ở trạng thái `is_quiescent()` thì step mỗi 20 ms; còn bất kỳ việc gì đang chạy thì vẫn giữ 1 ms. Ingress vẫn đánh thức vòng lặp ngay.
  - `next_step` là deadline cố định, nên khi ingress đến liên tục thì step vẫn chạy đúng nhịp.
- Không chuyển hẳn sang event-driven (select trên từng receiver cộng deadline của pacing). Cách đó đổi thứ tự xử lý event (V5) trong đường audio thời gian thực, mà SpeechOutput chưa expose deadline pacing. Đó là bước tiếp theo nếu cần giảm thêm.
