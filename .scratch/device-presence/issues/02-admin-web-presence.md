# 02: Admin web hiển thị Device Presence và tách khỏi admission

**What to build:** Danh sách Device, thẻ Device trong trang Agent và trang chi tiết hiển thị Device Presence cùng "thấy lần cuối"; cờ `enabled` không còn mang nhãn online/offline.

**Blocked by:** 01: Module `DevicePresence` và khối `presence` trên Admin API.

Status: ready-for-human

Spec: [device-presence](../spec.md)

- [x] `AdminDevice` có `presence?: { state: string; last_seen_at: number | null }`.
- [x] Một module `devicePresence` dịch khối `presence` thành nhãn, tông màu và chuỗi "thấy lần cuối". Bốn giá trị có nhãn tiếng Việt và tiếng Anh như bảng trong spec; giá trị lạ hoặc thiếu khối `presence` dùng nhãn "chưa rõ".
- [x] `Device.status` đổi thành `Device.admission` với giá trị `enabled`/`blocked`, ở cả `stores/admin.ts` lẫn `components/devices/presentation.ts`. `DeviceStatus` trong `domain/admin.ts` đổi tương ứng. Tạo và sửa Device giữ hành vi hiện tại.
- [x] Bộ lọc cho phép/chặn ở `DevicesView.vue` dùng `admission`; kết quả lọc không đổi.
- [x] `Device.lastSeen` được điền từ `presence.last_seen_at`; không còn chuỗi rỗng cố định.
- [x] `DeviceCard.vue` và thẻ Device trong trang Agent hiển thị huy hiệu presence và "thấy lần cuối", tách khỏi công tắc admission.
- [x] `DeviceDetailPage.vue` dùng `presence.state` thay cho `ws_online` để hiển thị trạng thái. Nút Direct Speech vẫn chỉ bật khi `state == "in_session"` và `direct_tts_supported`.
- [x] Test module `devicePresence` cho bốn giá trị, giá trị lạ và `last_seen_at` bằng `null`. Cập nhật test của `DeviceCard`, `AgentDeviceCard`, `DeviceDetailPage`, `presentation` và `DevicesView` theo trường mới.
- [ ] Kiểm tra trên trình duyệt với server thật: một Device đang trong phiên và một Device chưa từng kết nối. **NOT_RUN** — checkout Vite hiện có phục vụ integration; hai trạng thái Device trên server đó chưa được xác nhận.

## Comments

- 2026-11-16 — Implementation merged on `feat/device-presence` at `a4455b3b`. Shared bilingual `devicePresence` module, API/domain mapping, admission rename, list/Agent/detail rendering, and Direct Speech state gate are implemented.
- Passed: `scripts/agent-test.sh web` (117 test files, 751 tests), `web typecheck`, and `web build`. Worktree-local `npm ci` dependencies were removed after validation.
- Browser acceptance remains `NOT_RUN`: the live Vite process serves the primary integration checkout, but the required in-session and never-connected Device states were not verified.
