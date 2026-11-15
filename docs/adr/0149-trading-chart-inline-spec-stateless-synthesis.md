# ADR 0149 — Trading chart mang spec inline và được tổng hợp không trạng thái

## Status

Accepted. Triển khai theo `.scratch/trading-chart-inline-spec/` (ticket 01 đến 03); cho tới khi các ticket đó `resolved`, code còn hành vi cũ.

## Context

Skill `trading-chart` vẽ chart bằng `chart_write`: tool tổng hợp nến OHLCV từ `swings` hoặc `candles`, rồi ghi `<vault>/charts/<slug>.chart.json`. Fence `trading-chart` trong trang chỉ chứa `{"src": ...}` trỏ tới file đó; web tải file qua route admin rồi vẽ.

Hệ quả:

- Dữ liệu chart là một file riêng trong vault, sống độc lập với trang dùng nó.
- Vẽ chart là thao tác ghi, nên agent chỉ đọc không vẽ được, và chart không thể nằm trong nội dung không ghi vault.
- Tổng hợp và lưu trữ nằm chung trong `execute_chart_write`, không gọi riêng phần tổng hợp được.

Bộ tổng hợp trong `charts/synthesize.rs` đã tất định: RNG seed từ `chart_id` và chỉ số leg.

Thiết kế chi tiết: `docs/knowledge/trading-chart-inline-spec-design.md`.

## Decision

1. **Fence `trading-chart` nhận thêm dạng `{"spec": {...}}`.** Spec là đầu vào của bộ tổng hợp (`id`, `synth`, `swings` XOR `candles`, `drawings`, metadata hiển thị), không phải nến đã tổng hợp. Dạng `{"src": ...}` giữ nguyên.

2. **Dữ liệu chart của dạng spec không được lưu ở đâu.** Server tổng hợp `ChartDocument` từ spec mỗi lần được yêu cầu, qua một endpoint không trạng thái. Thứ duy nhất tồn tại là spec, nằm trong văn bản chứa fence.

3. **Tổng hợp là một hàm thuần, dùng chung.** `build_chart_document(spec)` không đụng filesystem. `chart_write`, tool mới `chart_preview` và endpoint render đều gọi hàm này.

4. **`chart_preview` là tool `ReadOnly`.** Nó validate spec, trả `taggedCandles` và fence chứa spec. Skill `trading-chart` chuyển sang tool này.

5. **Spec mang phiên bản bộ tổng hợp (`synth`).** Thay đổi nào làm đổi nến sinh ra từ cùng một spec phải tăng phiên bản và giữ đường chạy của phiên bản cũ. Server từ chối phiên bản không biết.

6. **Nguồn dữ liệu chart ở web là một seam với hai adapter:** tải file theo `src`, và gửi spec lên endpoint render. Validate và engine vẽ dùng chung; chữ ký `renderTradingChartBlocks` không đổi.

## Considered alternatives

- **Inline toàn bộ `ChartDocument` trong fence.** Không cần endpoint và hiển thị được ở client không có server. Bị loại vì chart 150 nến khoảng 9 KB mà model phải chép nguyên văn vào lệnh ghi trang: tốn token và dễ sai.
- **Port bộ tổng hợp sang TypeScript.** Bị loại vì nhân đôi logic tổng hợp ở hai ngôn ngữ mà hai bản phải cho kết quả giống nhau từng nến.
- **Fence `chart` tổng quát (line, bar, pie).** Bị loại vì chưa có nhu cầu thứ hai ngoài trading chart.

## Consequences

- Trang wiki dùng dạng spec tự chứa chart của nó; xoá trang không để lại file mồ côi.
- Mỗi lần hiển thị chart dạng spec là một request tổng hợp. Chưa cache.
- Client chỉ đọc vault, không có server, không vẽ được chart dạng spec. Dạng `src` ở các client đó cũng chưa vẽ được, nên không mất khả năng nào.
- Bộ tổng hợp trở thành hợp đồng có phiên bản: sửa nó mà không tăng `synth` sẽ âm thầm đổi hình mọi chart đã viết.
- `chart_write`, `chart_get` và route `GET /knowledge/charts/{path}` còn nguyên để chart cũ hiển thị. Việc gỡ chúng cần một ADR riêng.
- Mục Task Suite trong `GLOSSARY.md` nhắc `chart_write`, `chart_get` phải được sửa khi ticket 03 hoàn thành.
- Agent chỉ đọc có thể được cấp `chart_preview`. Có cấp cho Hỏi wiki hay không chưa quyết (ticket 04).
