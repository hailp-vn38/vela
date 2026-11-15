# Trading chart từ spec inline

Thiết kế: [docs/knowledge/trading-chart-inline-spec-design.md](../../docs/knowledge/trading-chart-inline-spec-design.md).
Quyết định nền: [ADR 0149](../../docs/adr/0149-trading-chart-inline-spec-stateless-synthesis.md).

## Kết quả mong muốn

Agent vẽ chart bằng `chart_preview` và chèn fence `trading-chart` dạng `{"spec": ...}`. Web hiển thị chart đó ở trang wiki, bản xem trước báo cáo và câu trả lời Hỏi wiki. Không file nào được ghi dưới `<vault>/charts/`. Fence dạng `{"src": ...}` cũ hiển thị như trước.

## Giai đoạn

| Ticket | Nội dung | Phụ thuộc |
| --- | --- | --- |
| [01](issues/01-build-chart-document.md) | Hàm thuần `build_chart_document`, tool `chart_preview`, endpoint render | |
| [02](issues/02-web-spec-source.md) | Web: nguồn `spec` trong renderer và nối adapter | 01 |
| [03](issues/03-skill-chart-preview.md) | Skill `trading-chart` chuyển sang `chart_preview` | 01 |
| [04](issues/04-wiki-chat-chart-preview.md) | Có cấp `chart_preview` cho agent Hỏi wiki không | 01, 02 |

## Ngoài phạm vi

Chart tổng quát, client không có server, chuyển đổi file chart cũ, gỡ `chart_write` / `chart_get`.
