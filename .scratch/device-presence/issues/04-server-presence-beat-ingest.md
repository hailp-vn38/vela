# 04: Server nhận Presence Beat và trả `reachable` / `offline`

**What to build:** Client broker của server subscribe topic presence và chuyển từng bản tin thành tín hiệu cho `DevicePresence`, để Admin API trả `reachable` và `offline` cho Device rảnh.

**Blocked by:** 01: Module `DevicePresence` và khối `presence` trên Admin API; 03: Topic presence, phân quyền broker và khối `presence` trong OTA.

Status: resolved

Spec: [device-presence](../spec.md)

- [x] Seam publish của `device_push` mở rộng thành seam client broker: gửi Wake Signal như hiện nay, và giao bản tin đến cùng sự kiện nối/mất kết nối broker. Adapter test ghi nhận bản tin gửi đi và cho phép bơm bản tin đến.
- [x] Client MQTT thật subscribe `vela/v1/devices/+/presence` sau mỗi `ConnAck`, vì phiên là clean session. Hành vi publish Wake Signal và xác nhận PUBACK không đổi.
- [x] `device_push` giải mã payload (`v`, `type`) và ánh xạ Device Key về Device bằng chỉ mục trong bộ nhớ dựng từ bảng `devices`. Gặp Device Key lạ thì dựng lại chỉ mục, tối đa một lần mỗi 30 giây.
- [x] Bản tin sai phiên bản, sai loại, sai JSON hoặc từ Device Key không khớp Device nào bị bỏ qua và ghi log mức debug.
- [x] Bản tin `beat` và `paused` thành tín hiệu tương ứng của `DevicePresence`. Mất kết nối broker và nối lại thành tín hiệu mất và có lại nguồn nhịp.
- [x] Cửa sổ sống lấy từ `presence_interval_seconds` nhân 2,5. Khi chu kỳ bằng 0 hoặc Device Push tắt, server không subscribe và nguồn nhịp coi là không hoạt động.
- [x] Beat đầu tiên ghi bền `last_beat_at` kể cả khi OTA vừa ghi `last_seen_at`; các beat sau theo giới hạn 5 phút của ticket 01.
- [x] Test qua adapter test và Admin API: Device gửi nhịp thành `reachable`; im quá cửa sổ thành `offline`; `paused` rồi mở phiên thành `in_session`, đóng phiên rồi gửi nhịp lại thì không qua `offline`; mất broker thành `unknown`; nối lại broker không trả `offline` trước khi hết một cửa sổ.
- [x] Đo trên broker thật (compose test) số lần gọi `/mqtt/auth/acl` với 1 Device ở chu kỳ mặc định trong 5 phút; ghi kết quả vào Comments.
- [x] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments

- 2026-11-16 — Resolved on `feat/device-presence` (`03be87ea`, integrated at `96ca773e`). Added the inbound broker event seam, wildcard subscription after ConnAck, strict payload/topic handling, Device Key index refresh, and DevicePresence signal wiring.
- Passed through `scripts/agent-test.sh`: `targeted device_presence vela-server` (2 library tests + 1 Admin API test), `targeted device_push vela-server` (22 tests), targeted rustfmt, `git show --check`, and branch diff check.
- Package gate: `scripts/agent-test.sh package vela-server` **failed** after 463s in the unchanged `transcript_archive::drop_policy::a_full_archive_queue_drops_one_record_and_never_the_turn` harness (`the session closed before answering`). The exact test also failed on a targeted wrapper rerun with the same panic. This remains recorded; no transcript code was changed. Existing warning: `tests/provider_registry.rs:1160` unused `mut`.
- Live broker measurement: isolated compose test, default interval 60s, 300.543s elapsed, 5 beats, 11 `/mqtt/auth/acl` calls total: `vela-server acc=4` wildcard subscribe: 1; Device `acc=2` publish authorization: 5; `vela-server acc=1` delivery/read authorization: 5. The measurement project was removed; the primary development Mosquitto container was left running.
- Code review fix integrated at `338a2d17`: persist the first Presence Beat even when a recent OTA has just persisted `last_seen_at`, track the last persisted beat separately, and retry after a store failure. Deterministic restart/offline/throttle/retry tests pass. Tests were moved to separate module test files, topic/key validation was shared without changing ACL uppercase or Presence lowercase behavior, and the Admin Web README was corrected.
- Follow-up review commit `868ff4aa` keeps write counters, failure injection, and seeding available only in test builds; production check passes. The spec now explicitly records the first-Beat durability exception while keeping subsequent beats throttled.
