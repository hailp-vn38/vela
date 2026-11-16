# 05: Firmware gửi Presence Beat qua Device Push Channel

**What to build:** ESP32 đọc khối con `presence` từ OTA, gửi `beat` định kỳ khi đang giữ Device Push Channel, và gửi `paused` trước khi ngắt kênh để mở Voice Session.

**Blocked by:** 03: Topic presence, phân quyền broker và khối `presence` trong OTA.

Status: ready-for-human

Spec: [device-presence](../spec.md) · ticket firmware trước đó: [device-push-wake 05](../../device-push-wake/issues/05-firmware-push-channel.md)

- [x] Đọc `firmware/esp32/AGENTS.md` trước; làm trong cây firmware thật, build thật.
- [x] Parse khối con `push.presence` (`topic`, `interval`) vào namespace NVS `push`. Khối con vắng mặt thì xoá giá trị cũ và firmware không gửi gì, như với server cũ.
- [x] Sau khi subscribe topic `signal` thành công, gửi ngay một `beat` (`{"v":1,"type":"beat"}`, QoS 0) lên topic presence.
- [x] Trong lúc kênh đang nối, gửi `beat` sau mỗi `interval` giây. Vòng chờ hiện tại của `TaskMain` đổi từ chờ vô hạn sang chờ có hạn; dừng kênh và mất kết nối vẫn được xử lý ngay.
- [x] `Publish` trả lỗi thì ghi log và để đường mất kết nối hiện có xử lý; không tự ngắt kênh vì một nhịp lỗi.
- [x] Khi kênh bị dừng để mở Voice Session, gửi `paused` (`{"v":1,"type":"paused"}`, QoS 1) trước khi ngắt, với thời gian chờ tối đa 500 ms. Hết giờ hoặc lỗi thì vẫn ngắt. Dừng kênh vì lý do khác (tắt máy, mất cấp phép OTA) không gửi `paused`.
- [ ] Việc gửi `paused` không làm chậm đường mở phiên do wake word: đo thời gian từ wake word tới lúc bắt đầu mở WebSocket trước và sau thay đổi, ghi vào Comments. **NOT_RUN** — cần thiết bị thật.
- [x] Quyết định "gửi gì, khi nào" nằm trong một header thuần cạnh `wake_signal.h`, có test host theo mẫu `scripts.tests.test_push_wake_signal`.
- [x] Không dùng Last Will và không sửa `managed_components`: lớp `Mqtt` không có will và không có cờ retained.
- [x] Build thật cho `bread-compact-wifi`; ghi phần RAM và flash còn trống vào Comments.
- [x] Ghi rõ trong Comments những gì chưa kiểm trên phần cứng; các ô đó để trống cho ticket 06.

## Comments

- 2026-11-16 — Implementation merged on `feat/device-presence` at `85123944`. Added nested OTA presence parsing with stale-key clearing, worker-owned immediate/periodic QoS 0 beats, session-only QoS 1 paused, and a pure decision header with host tests.
- Passed: Presence Beat host tests 3/3; existing wake-signal host tests 3/3; scoped `clang-format --dry-run -Werror`; `git diff --check`; real `bread-compact-wifi` build using ESP-IDF v6.1-rc1.
- Build capacity: app flash has `0x1667e0` bytes free (36%); DIRAM has 203,037 bytes free; RTC FAST has 8,152 bytes free; RTC SLOW has 8,156 bytes free.
- NOT_RUN on hardware: wake-word-to-WebSocket timing and audio behavior. These remain for ticket 06; no hardware results are claimed here.
