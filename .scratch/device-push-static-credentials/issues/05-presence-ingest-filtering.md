# 05: Server lọc Presence Beat thay cho ACL của broker

**What to build:** Server chỉ nhận Presence Beat của Device vật lý đã đăng ký, vì broker không còn chặn Device ghi lên topic presence của Device khác.

**Blocked by:** 04: OTA và API web trả credential từ cấu hình; bỏ `/mqtt/auth/*`.

Status: resolved

Spec: [device-push-static-credentials](../spec.md) (mục "Presence Beat khi broker không còn ACL theo Device")

- [ ] Chỉ mục Device Key trong `services/device_push/presence.rs` chỉ chứa Device vật lý đã đăng ký. Hiện `device_presence_identities` lấy mọi hàng của `devices` (`database/identity/devices.rs`); thêm truy vấn hoặc bộ lọc theo `kind` và trạng thái admission.
- [ ] Chặn, bỏ chặn, hoặc đổi loại Device làm chỉ mục cập nhật ở lần làm mới kế tiếp. Ghi rõ độ trễ tối đa (hiện `UNKNOWN_KEY_REFRESH_INTERVAL` = 30 giây cho key lạ) vào Comments; nếu Device bị chặn vẫn ở trong chỉ mục cũ thì phải có cách loại ra, không chỉ chờ key lạ.
- [ ] Beat bị bỏ qua ghi log mức debug với giới hạn tần suất, không ghi Device ID dạng rõ.
- [ ] Test trong `app/device_presence_ingest_tests.rs`: beat của Device vật lý đã đăng ký được nhận; beat của Device bị chặn, chưa đăng ký, Web Assistant, Device Key lạ bị bỏ qua; chặn rồi làm mới chỉ mục thì beat sau bị bỏ qua.
- [ ] Chạy qua `scripts/agent-test.sh`, test mục tiêu trước.

## Comments

- The in-memory index contains only enabled physical Devices. A valid Presence Beat triggers a full refresh on the first packet and then no more often than every 30 seconds; a cached Device may remain eligible until the next refresh. A successful refresh removes blocked and non-physical Devices without restarting the server.


- 2026-11-17 — Hoàn tất trong integration branch `feat/device-push-static-credentials`; commit b56af4f8, 28af5167. Beat chỉ nhận từ Device vật lý đang enabled; chỉ mục refresh tối đa mỗi 30 giây khi có beat; log bỏ qua được giới hạn tần suất và không ghi Device ID. Targeted Presence ingest đạt 1/1; scoped rustfmt/diff-check đạt.
