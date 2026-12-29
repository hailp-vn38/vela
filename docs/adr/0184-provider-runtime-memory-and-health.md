# ADR 0184 — Provider Runtime Manager, bộ nhớ và Provider Health

Status: Chấp nhận, đang áp dụng.
Gom từ: 0050, 0071, 0151, 0165.

## Quyết định

### Runtime theo phiên bản

1. Database giữ cấu hình mong muốn. `ProviderRuntimeManager` giữ runtime đang nạp theo `ProviderVersion` = nguồn, id provider và revision. Sửa provider tạo phiên bản mới cho session mới; session đang chạy giữ lease cũ.
2. `SessionActor` không đọc database, không giải mã secret và không dựng model.
3. Dựng runtime theo singleflight, hàng đợi có giới hạn và `max_parallel_loads`. Caller hết giờ không làm mất sổ của lần nạp native còn chạy. Runtime chỉ Ready khi worker thật xác nhận.
4. Unload và drain giữ sổ bộ nhớ tới khi có xác nhận. Dọn không chắc chắn thì phiên bản đó bị quarantine suốt đời process, còn provider khác vẫn nạp được.
5. Runtime mặc định hỏng sẽ được drain rồi dựng lại ở lần xin kế tiếp.

### Bộ nhớ

6. Ngân sách lấy từ OS: 60% `memory.max` của cgroup, hoặc 60% RAM vật lý. `max_resident_bytes` chỉ là trần phụ.
7. Một runtime được nhận khi vừa còn chỗ trong ngân sách, vừa còn RAM trống thật sau khi trừ floor 512 MiB và các build đang chạy. Không đủ thì trả `MemoryPressure`.
8. Ước lượng lấy theo thứ tự: override trong config, giá trị đã học theo dấu vân tay, mặc định của adapter. Giá trị học không thấp hơn 1/4 mặc định.
9. Manager đo bộ nhớ khi dựng runtime local, nhân 1,3, chỉ tăng không giảm, và lưu ở `provider_runtime_memory_estimates`.
10. Thiếu RAM thì unload runtime local đang rảnh, lâu nhất trước. Dừng nếu unload không làm RAM trống tăng. Task nền kiểm tra mỗi 5 giây.

### Health

11. Provider Health chỉ ở RAM, bắt đầu bằng `Unknown`, và chỉ để quan sát. Nó không chặn admission, không đổi provider và không gây retry.
12. Lỗi xác thực là `Down` ngay. Giới hạn tốc độ là `Degraded`. Lỗi mạng, timeout và upstream là `Degraded`, tới lần liên tiếp thứ hai là `Down`. Lỗi do request không đổi health.
13. Mỗi adapter khai báo probe `Remote`, `LocalRuntime` hoặc `None`. Probe không sinh token và không nạp model. Provider đang dùng được probe theo `used_interval` (5 phút); traffic thật thay cho probe. Provider không dùng chỉ được probe khi có người xem.

## Lựa chọn đã loại

- Bảng ước lượng bộ nhớ bắt buộc trong config: người vận hành phải đo tay cho từng máy và model.
- Tự chuyển provider khi `Down`: đổi giọng hoặc model mà người dùng không biết.

## Hệ quả

- Lần dựng đầu dùng ước lượng thận trọng và có thể bị từ chối trên máy ít RAM; override trong config là lối ra.
- Allocator có thể không trả RAM ngay sau unload, nên số RAM trống không phản ánh hết phần đã giải phóng.
