# Memory

Memory là các **Fact** ngắn mà trợ lý nhớ riêng cho từng Device (sở thích, thông tin người dùng chủ động nhờ nhớ). Nó tách hẳn khỏi Wiki. Thiết kế: [ADR 0135](../adr/0135-memory-core-runtime.md), [ADR 0119](../adr/0119-memory-wiki-separated-ownership.md).

## 1. Nguyên tắc

- **Mặc định tắt hoàn toàn:** *Memory* ở **Hệ thống → Cài đặt hệ thống** tắt và `memory_mode = off` cho mọi Device. Memory chỉ hoạt động khi bật **cả hai**.
- **Một đường ghi duy nhất:** mọi đọc/ghi qua `MemoryCore`; không có tính năng tự học hay ghi nhớ suy diễn ngầm. Suy luận không âm thầm thành Memory.
- **Vault Markdown riêng theo Device** (`[memory].vault_dir`), tách khỏi Wiki. `MEMORY.md` là bản dẫn xuất.
- **Fact đã lưu có thể vào prompt của LLM** và do đó được gửi tới provider LLM. Đó là ngoại lệ chủ ý của [ADR 0024](../adr/0024-privacy-by-default.md), chỉ áp dụng cho Fact đã lưu có chủ đích, không áp dụng cho transcript, audio hay nội dung suy ra.
- **Phân vùng theo Device không phải bảo mật.** Server chỉ có token toàn cục, nên client trên LAN biết `device_id` có thể truy cập Memory của Device đó. Chấp nhận trên trusted LAN; cần xem lại nếu mở ra Internet.

## 2. Bật

Bật *Memory* ở **Hệ thống → Cài đặt hệ thống**, rồi khởi động lại server. Đường dẫn và giới hạn ở lại file:

```toml
[memory]
vault_dir = "data/memory-vault"
voice_summary_max_bytes   = 4000
max_facts_per_scope       = 500
max_fact_body_chars       = 2000
```

Rồi chọn `memory_mode` cho từng Device trong Studio (hoặc `PATCH /devices/{device_id}`):

| `memory_mode` | Hành vi |
| --- | --- |
| `off` | Không dùng Memory |
| `read` | Chỉ đọc: Fact và tóm tắt có thể vào prompt |
| `read_write` | Đọc và ghi: model có thể Nhớ, Sửa, Quên theo yêu cầu của người dùng |

Mọi Device hiện có giữ nguyên hành vi cho tới khi bạn bật từng cái.

## 3. Cách hoạt động

- **Đọc:** Voice Session có `memory_mode` ≥ `read` lấy tóm tắt (giới hạn `voice_summary_max_bytes`) và tra cứu Fact liên quan; Background Task có hai tool đọc (trả `memory_disabled` khi Memory tắt).
- **Ghi (`read_write`):** model quyết định Nhớ/Sửa/Quên khi người dùng nói rõ. Ranh giới còn lại: `memory_mode`, cổng chặn bí mật (guard) và giới hạn kích thước (`max_fact_body_chars`, `max_facts_per_scope`).
- **Quên:** "Quên" tạo **Forget Tombstone** (HMAC bằng khóa trong `_deployment`) để Fact không tự quay lại. Chỉ quên dữ liệu trong Memory Vault; **không** xóa Dialogue History, transcript, lịch sử Task hay dữ liệu phía provider. Phiên bản lịch sử và backup không bị xóa vật lý.
- **Tìm kiếm:** index FTS5 riêng, gấp dấu tiếng Việt (ví dụ `dat` khớp `đặt`); dựng lại được.
- **Nhất quán:** sau điểm commit, `apply` luôn thành công; dọn dẹp lỗi được đánh dấu `cleanup_pending` và `reconcile` hoàn tất. File sửa tay ngoài luồng được `reconcile` phát hiện qua `content_hash`.

## 4. Quản trị (Studio → Memory)

| Việc | API |
| --- | --- |
| Liệt kê, tạo Fact | `GET/POST /memory/facts` |
| Xem, sửa Fact | `GET/PUT /memory/facts/{id}` |
| Quên, bỏ, ghim | `POST /memory/facts/{id}/{forget,discard,pin}` |
| Hồ sơ deployment | `GET/POST /memory/profile` |
| Tóm tắt, tình trạng index | `GET /memory/summary`, `/memory/index` |
| Dựng lại index | `POST /memory/index/rebuild` |

`id` có dạng `fact_<uuid>`. Màn Admin xem được cả trạng thái `needs_review` và `forgotten`.

## 5. Sao lưu và xóa

- Memory Vault **không** nằm trong System Backup (bundle chỉ giữ `memory_mode`). Sao chép riêng `vault_dir`, **gồm file khóa HMAC trong `_deployment`** (quyền `0600`, 32 byte). Mất khóa thì mọi Forget Tombstone cũ hết tác dụng. Xem [backup](../operations/backup-restore-upgrade.md).
- Import backup cố ý không xóa vault để lần import sai vẫn khôi phục được.
- Vault của Device bị xóa chỉ sau khi `DELETE /devices/{id}` thành công; Device còn lịch sử bị từ chối (`device_in_use`).
- Thư mục theo Device dùng hash thay cho Device ID nguyên bản.

## 6. Riêng tư

- Log và sự kiện chỉ chứa metadata; không có tham số tool, nội dung Fact hay tombstone title/body.
- Dữ liệu nhạy cảm không nên nhờ trợ lý nhớ; guard chặn mẫu bí mật nhưng không thay thế sự cẩn trọng.
- Thông báo cho người dùng khi bật `read_write`, vì Fact có thể rời máy tới provider LLM.

## 7. Sự cố

| Triệu chứng | Xử lý |
| --- | --- |
| Không nhớ gì | Cần bật cả *Memory* ở Cài đặt hệ thống và `memory_mode` của Device; Memory tắt thì tool đọc trả `memory_disabled` |
| Fact quên rồi vẫn quay lại | Mất khóa tombstone, hoặc nhập lại từ file/backup cũ |
| Tìm không ra | `POST /memory/index/rebuild` |
| Kẹt `cleanup_pending` | Khởi động lại hoặc chạy reconcile; kiểm tra quyền ghi `vault_dir` |
