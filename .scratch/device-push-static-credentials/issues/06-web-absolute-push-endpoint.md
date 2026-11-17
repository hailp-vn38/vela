# 06: Floating Chat nhận endpoint WebSocket tuyệt đối

**What to build:** Web Assistant kết nối thẳng tới WebSocket của broker bên ngoài khi API credential trả `wss://…`, và vẫn dùng proxy same-origin khi endpoint là đường dẫn.

**Blocked by:** —

Status: ready-for-agent

Spec: [device-push-static-credentials](../spec.md) (mục "Web Assistant")

- [ ] `apps/admin-web/src/lib/assistant/pushChannel.ts` (khoảng dòng 167–169): endpoint bắt đầu bằng `ws://` hoặc `wss://` thì dùng nguyên văn; còn lại giữ cách ghép với `window.location.origin` và chọn `ws:`/`wss:` theo trang.
- [ ] Không thay đổi cách truyền `username`, `password`, `client_id`, `topic`.
- [ ] Test trong `pushChannel.test.ts`: endpoint same-origin trên trang `http` và `https`; endpoint `ws://` và `wss://` tuyệt đối giữ nguyên.
- [ ] Chạy `npm test` và `npm run typecheck` trong `apps/admin-web`, chỉ báo kết quả tóm tắt.

## Comments
