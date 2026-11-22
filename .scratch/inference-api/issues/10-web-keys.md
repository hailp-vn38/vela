# 10: Admin Web: trang Keys và SecretRevealModal

Status: ready-for-agent

**What to build:** Admin tạo Inference API Key, thấy secret đúng một lần trong một modal an toàn, đổi tên, bật/tắt và thu hồi key. Danh sách cho biết key nào đang được dùng.

Xem spec: [Admin Web, trang Keys](../spec.md#admin-web), invariant C7.

**Blocked by:** 09

## Chi tiết

**`components/admin/SecretRevealModal.vue`** (dùng lại được cho secret khác)
- Props: `open`, `title`, `secret`, `description?`. Emit `close`.
- Nội dung:
  - callout amber, icon `ShieldAlert`: "Key chỉ hiện một lần. Lưu ngay vào trình quản lý mật khẩu hoặc biến môi trường.";
  - ô secret mono chỉ đọc, chữ lớn hơn body một bậc, `select-all`, click thì chọn toàn bộ;
  - nút "Copy" lớn ngay dưới, đổi thành "Đã copy ✓" trong 2 giây. Kiểm `navigator.clipboard?.writeText` như `pages/providers/ProviderCreatePage.vue:1118`; không có clipboard API thì chọn sẵn text và hiện gợi ý "Nhấn ⌘C / Ctrl+C";
  - ghi chú phụ: ví dụ `export INFERENCE_API_KEY=…` (mono, không chứa secret thật);
  - checkbox "Tôi đã lưu key này".
- Đóng modal:
  - nút "Xong" chỉ bật khi đã tick;
  - `BaseModal` `closeDisabled` cho tới khi tick, nên Esc, click nền và nút ✕ đều bị chặn.
- Khi đóng, emit `close`; trang cha xoá secret khỏi state ngay. Secret không ghi vào store, URL, `localStorage` hay console.

**`pages/inference-api/InferenceApiKeysPage.vue`**
- Hero (tone `inference`, tiêu đề "Keys", stats: đang hoạt động, đã tắt, dùng trong 24h) và `InferenceApiTabs`.
- Thanh công cụ:
  - ô tìm theo tên (icon `Search`, debounce 150ms);
  - toggle "Hiện key đã thu hồi";
  - nút primary "Tạo key".
- Bảng, theo mẫu `pages/gateway/LlmGatewayAccountsPage.vue`, gồm các cột:
  - tên (đậm);
  - prefix `vela-sk-AbCd…` (mono, màu muted);
  - trạng thái: badge mint "Hoạt động", badge xám "Đã tắt", badge đỏ nhạt gạch ngang "Đã thu hồi";
  - lần dùng cuối: thời gian tương đối theo locale ("3 phút trước"), tooltip giờ đầy đủ, "Chưa dùng" màu muted khi null;
  - ngày tạo;
  - `ActionMenu`: Đổi tên, Tắt/Bật, Thu hồi (đỏ, có separator).
  - Key đã thu hồi chỉ còn mục "Xem usage" trong menu, dẫn sang trang Usage với `?key_id=`.
- Tạo key:
  - `BaseModal` có ô "Tên key", autofocus, placeholder "vd: cursor-laptop", đếm `n/64`, validate 1–64 ký tự;
  - nút "Tạo" có trạng thái loading;
  - thành công thì đóng modal, mở `SecretRevealModal`, toast "Đã tạo key", chèn dòng mới lên đầu bảng có highlight nhạt 2 giây.
  - Vào trang với `?create=1` (từ ticket 09) thì tự mở modal tạo, rồi xoá query.
- Đổi tên: modal nhỏ tương tự, gửi `If-Match`. 409 thì toast "Key đã bị thay đổi ở nơi khác" và tải lại.
- Tắt/Bật: thao tác ngay, cập nhật lạc quan, lỗi thì hoàn tác và toast. Tắt có toast phụ "Client dùng key này sẽ bị từ chối".
- Thu hồi: `ConfirmDialog` destructive, tiêu đề "Thu hồi key “{name}”?", nội dung "Mọi client đang dùng key `vela-sk-AbCd…` sẽ bị từ chối ngay. Không thể hoàn tác."
- Dưới `md`: danh sách thẻ, trạng thái và menu ở dòng đầu, prefix và lần dùng cuối ở dòng hai.
- Empty state:
  - chưa có key nào: icon `KeyRound`, "Chưa có Inference API Key", "Tạo key để kết nối OpenAI SDK, Cursor hoặc script", nút "Tạo key";
  - tìm không ra: "Không có key khớp “{q}”".

## Acceptance

- [ ] Tạo key → `SecretRevealModal` hiện secret; không đóng được bằng Esc, nền hay ✕ trước khi tick; tick rồi "Xong" thì đóng và secret biến mất khỏi DOM.
- [ ] Copy hoạt động; có fallback khi không có clipboard API.
- [ ] Đổi tên gửi `If-Match`; 409 tải lại danh sách.
- [ ] Tắt/Bật cập nhật lạc quan và hoàn tác khi lỗi.
- [ ] Thu hồi chỉ gửi request sau khi xác nhận; key chuyển sang "Đã thu hồi" và ẩn khi tắt toggle.
- [ ] Tìm kiếm, toggle thu hồi, empty state, bố cục mobile có test.
- [ ] Vitest cho `SecretRevealModal` và trang Keys; `scripts/agent-test.sh web test`, `web typecheck`, `web build` pass.

## Comments
