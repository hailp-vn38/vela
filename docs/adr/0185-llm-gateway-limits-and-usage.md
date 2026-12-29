# ADR 0185 — LLM Gateway, giới hạn thời gian của lượt gọi và sổ usage

Status: Chấp nhận, đang áp dụng.
Gom từ: 0099-agent-job-responses-provider-routing, 0130, 0132, 0152, 0156, 0169, 0170, 0172.

## Bối cảnh

Server dùng tài khoản OAuth của nhiều vendor. Mỗi tài khoản có token hết hạn và hạn mức riêng. Voice và agent nền cùng gọi qua đó.

## Quyết định

### Gateway

1. Gateway là crate `llm-gateway`, không biết `vela-server`. Nó sở hữu tài khoản, lease, OAuth, wire HTTP, bảng `llm_gateway_models` và facade gọi model. Server có một provider duy nhất cho gateway.
2. Model ref có dạng `<vendor>/<model>[@<account_key>]`. Vendor: `cc` Anthropic, `cx` OpenAI Codex, `gm` Gemini, `gh` GitHub Copilot; tên dài cũng được nhận. Không có `@` là gọi qua pool; có `@` là ghim tài khoản và không failover. Trong server, ref là `gateway:<model ref>`.
3. Model chưa có trong `llm_gateway_models` hoặc đang tắt bị từ chối trước khi gọi upstream.
4. Token lưu mã hóa trong `llm_gateway_accounts`. Tài khoản đang bật được giải mã vào snapshot trong RAM và làm mới ngoài luồng, nên lấy lease không chạy SQL.
5. `GatewayLeases::run` là nơi duy nhất làm mới khi gặp `401`, báo kết quả và failover. Tối đa bốn lần thử cho một pool, mỗi tài khoản làm mới tối đa một lần, và failover luôn sang tài khoản khác.
6. Khi đã phát dữ liệu ra ngoài thì không gửi lại và không failover.
7. Account Health ở RAM và tách khỏi bản ghi tài khoản. Nạp lại bản ghi không xóa nó.

### Giới hạn thời gian

8. Mỗi lượt gọi có ba giới hạn: `first_byte`, `idle`, `max_total`. Voice có trần riêng, model chỉ được siết thêm. HTTP client không đặt timeout tổng, để không cắt luồng đang chạy.
9. Lượt gọi của Task ghi số đo và kết quả vào `llm_attempts` để phân biệt treo với chạm trần.

### Usage

10. Adapter phát tối đa một event usage. Không có event nghĩa là không biết, không phải 0.
11. `MeteredLlm` bọc provider tại một chỗ và ghi vào sổ theo giờ, khóa `(provider, model, nguồn, giờ)`. Nguồn gồm Voice, Job, WikiChat, Memory, Diagnostic, InferenceApi, Other. Hot path chỉ cộng trong RAM; flush mỗi 30 giây; giữ 180 ngày. Chỉ có metadata, không dùng để tính tiền.

### LLM của agent nền

12. Thứ tự chọn: LLM riêng của agent, LLM chung cho nhóm, rồi LLM mặc định của server. Không có cái nào thì lượt chạy báo `MODEL_NOT_CONFIGURED`; server không tự chọn LLM khác.
13. Đổi LLM mặc định áp dụng cho agent đang chạy ngay. Lượt bị gián đoạn trước khi đổi thì không tự chạy tiếp.

## Lựa chọn đã loại

- Refresh và failover nằm ở từng caller: mỗi nơi xử lý một kiểu và có thể gửi lại lượt đã phát.
- Tự dò transport theo tên model: sai khi vendor đổi tên.
- Ghi usage theo từng request: thêm SQL vào hot path.

## Hệ quả

- Usage chưa flush có thể mất khi process bị giết.
- Vendor từng có (Muse) đã gỡ. Tên của nó còn trong ràng buộc `CHECK` của database vì sửa phải dựng lại bảng.
