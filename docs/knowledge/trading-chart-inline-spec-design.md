# Thiết kế: Trading chart từ spec inline, không lưu dữ liệu chart

Trạng thái: đã chốt thiết kế, chưa triển khai. Cập nhật 2026-11-15.
Quyết định nền: [ADR 0149](../adr/0149-trading-chart-inline-spec-stateless-synthesis.md). Việc cần làm: `.scratch/trading-chart-inline-spec/`.

## Bài toán

Skill `trading-chart` hiện vẽ chart qua ba bước:

1. Agent gọi `chart_write`. Tool tổng hợp nến OHLCV từ `swings` hoặc `candles`, resolve drawing, rồi ghi `<vault>/charts/<slug>.chart.json`.
2. Agent chèn fence ` ```trading-chart {"src":"charts/<slug>.chart.json"} ``` ` vào trang wiki hoặc báo cáo.
3. Web đọc `src`, gọi `GET /api/admin/knowledge/charts/{file}`, validate rồi vẽ bằng engine SVG.

Hai vấn đề:

- Dữ liệu chart bị lưu thành file riêng trong vault. Trang wiki chỉ giữ con trỏ, nên xoá trang để lại file mồ côi, và chart không thể xuất hiện ở nơi không muốn ghi vault (câu trả lời chat, bản xem trước).
- Tool vẽ chart là `Mutating`, nên agent chỉ đọc (Hỏi wiki) không dùng được.

## Mục tiêu

- Vẽ và hiển thị chart mà không ghi dữ liệu chart ra vault hay database.
- Fence tự mô tả chart; model không phải chép hàng trăm nến.
- Chart cũ dạng `src` vẫn hiển thị như trước.

## Ngoài phạm vi

- Chart tổng quát (line, bar, pie). Schema vẫn là nến OHLCV và drawing.
- Vẽ chart ở client chỉ đọc vault, không có server (Obsidian, desktop). Giống hiện tại.
- Chuyển đổi các file `charts/*.chart.json` đã có sang spec inline.
- Xoá `chart_write` và `chart_get`.

## Thiết kế

### Fence

Fence `trading-chart` nhận một trong hai dạng:

```json
{"src": "charts/<slug>.chart.json"}
```

```json
{"spec": {
  "id": "bullish-ob-fvg",
  "synth": 1,
  "title": "Bullish OB + FVG",
  "symbol": "BTCUSDT",
  "timeframe": "1h",
  "swings": [{"tag": "sl1", "price": 100}, {"tag": "bos-peak", "price": 112, "bars": 5, "impulse": true}],
  "drawings": [{"id": "ob", "type": "price-zone", "from": {"tag": "sl1", "price_at": "low"}, "to": {"tag": "bos-peak", "price_at": "high"}, "tone": "demand"}]
}}
```

Quy tắc của dạng `spec`:

- `id` bắt buộc, cùng định dạng với slug hiện tại. Nó là seed của bộ tổng hợp: `synthesize.rs` sinh nến bằng RNG seed từ `chart_id` và chỉ số leg, nên cùng `id` và cùng spec cho cùng nến.
- `synth` là phiên bản bộ tổng hợp, hiện là `1`. Server từ chối phiên bản nó không biết.
- `swings` XOR `candles`, bắt buộc có một. Không có khái niệm "chart đã tồn tại".
- `drawings` là danh sách đầy đủ, cùng hình dạng với `upsert_drawings` hiện tại. Không có `remove_drawing_ids`, `replace_all_drawings`, `expected_revision`.
- `title`, `symbol`, `timeframe`, `display` giữ nghĩa và mặc định như `chart_write`.
- Giới hạn kích thước spec: 16 KB.

Sửa chart inline nghĩa là thay cả fence trong trang.

### Server: một hàm thuần cho tổng hợp

`execute_chart_write` hiện trộn bốn việc: đọc file cũ, kiểm tra revision, tổng hợp, ghi file. Tách phần tổng hợp thành một hàm thuần trong `services/task_flow/charts/`:

```rust
pub fn build_chart_document(spec: ChartSpec) -> Result<ChartDocument, ChartError>
```

Hàm này parse spec, chọn `swings` hoặc `candles`, gọi `synthesize_candles_from_swings` / `build_candles_from_explicit`, resolve drawing, áp các giới hạn hiện có (số nến, `MAX_DRAWINGS_PER_CHART`). Không đụng filesystem. `revision` của document trả về luôn là `0`.

Ba nơi dùng hàm này:

| Nơi gọi | Việc làm thêm ngoài `build_chart_document` |
| --- | --- |
| `chart_write` (giữ nguyên hành vi) | merge với file cũ, revision, ghi atomic |
| `chart_preview` (tool mới) | trả `taggedCandles` và `markdownFence` |
| `POST /api/admin/knowledge/charts/render` (mới) | trả `ChartDocument` |

### Tool `chart_preview`

- `ToolEffect::ReadOnly`, không cần `vault_dir`.
- Tham số: chính là `spec` ở trên.
- Kết quả: `taggedCandles` (như `chart_write`) và `markdownFence` chứa spec đã chuẩn hoá. Agent chép `markdownFence` nguyên văn và dùng `taggedCandles` để viết phần diễn giải khớp giá.
- Mã lỗi dùng lại của `ChartError`; thêm `unsupported_synth_version` và `spec_too_large`.

### Endpoint render

`POST /api/admin/knowledge/charts/render`, body `{"spec": {...}}`, trả `ChartDocument` JSON. Cùng lớp xác thực với các route `/knowledge/*` khác. Giới hạn body 16 KB. Lỗi validate trả `400` kèm `code` của `ChartError`. Endpoint không ghi gì và không log nội dung spec.

### Web

`renderTradingChartBlocks(root, dark, deps)` giữ nguyên chữ ký. Thay đổi bên trong `packages/knowledge-ui/src/tradingChartRenderer.ts`:

- `parseFenceChartSrc` thành `parseFenceChartSource`, trả `{kind: 'src', src}` hoặc `{kind: 'spec', spec}`.
- `TradingChartRendererDeps` thêm `specRenderer?: (spec: unknown) => Promise<unknown>` bên cạnh `fetcher`. Thiếu adapter tương ứng thì block báo lỗi như hiện tại.
- Document trả về từ cả hai adapter đi qua cùng `validateAndNormalizeChartModel` và cùng engine SVG.
- Trạng thái widget lưu nguồn (src hoặc spec) thay vì chỉ `src`, để đổi theme không phải gọi lại server.

Nơi nối adapter:

- `knowledgeBackend.ts` (admin) thêm `renderChart(spec)` gọi endpoint mới; `KnowledgePage.vue` provide nó cùng chỗ với `KNOWLEDGE_CHART_FETCHER_KEY`.
- `KnowledgeNoteView.vue` hiện chỉ gọi renderer khi có `chartFetcher`; đổi thành gọi khi có một trong hai adapter.
- `ArtifactPreviewDialog.vue` hiện gọi renderer không kèm adapter nào, nên fence luôn lỗi. Truyền `specRenderer` để báo cáo Markdown hiển thị được chart inline.
- `WikiChatPanel.vue` hiện chỉ hydrate Mermaid. Thêm hydrate `trading-chart` sau khi câu trả lời render xong, cùng chỗ với `renderMermaidBlocks`.

### Skill

`skills/trading-chart/SKILL.md` và hai bản trong `crates/vela-server/` (`builtin-skills/`, `skills/`) đổi sang `chart_preview`:

- `requires_tools: chart_preview`.
- Bước 2 gọi `chart_preview` một lần với spec đầy đủ.
- Bước 3 chèn `markdownFence` nguyên văn; không còn nhắc `chart_get` hay `expected_revision`.

Cập nhật kèm: danh sách tool của skill trong `workspace_seed.rs`, `skills/.builtin-job-skill-versions.json`, và mục Task Suite trong `GLOSSARY.md` (dòng nhắc `chart_write`, `chart_get`).

## Điều dữ liệu nào được lưu

| Dữ liệu | Trước | Sau |
| --- | --- | --- |
| Nến đã tổng hợp, drawing đã resolve | `charts/*.chart.json` trong vault | không lưu; tính lại mỗi lần hiển thị |
| Spec (swings, drawing dạng tag) | `sourceSpec` trong file chart | trong fence, tức trong văn bản trang hoặc câu trả lời chứa nó |

Fence nằm trong câu trả lời chat thì theo vòng đời của hội thoại đó; không có gì vào vault.

## Rủi ro

- **Sửa bộ tổng hợp làm đổi hình chart cũ.** Mọi thay đổi làm đổi nến sinh ra phải tăng `synth` và giữ đường chạy của phiên bản cũ. Test khoá: một spec cố định cho ra đúng dãy nến đã ghi lại.
- **Mỗi lần mở trang là một request tổng hợp.** Chi phí là thuần CPU, tối đa 500 nến. Chưa cache; thêm cache theo hash spec nếu đo thấy cần.
- **Model sửa tay spec trong fence** làm lệch với phần diễn giải. Skill yêu cầu gọi lại `chart_preview` khi đổi spec.

## Câu hỏi còn mở

- Agent Hỏi wiki (`app/admin/knowledge/ask.rs`) có nên được cấp `chart_preview` và skill này không. Thiết kế cho phép vì tool chỉ đọc; chưa quyết về prompt và chi phí. Xem ticket 04.

## Kiểm thử

Chạy qua `scripts/agent-test.sh`, test đích trước:

- `charts`: `build_chart_document` cho cùng kết quả với phần tổng hợp của `chart_write` trên cùng input; test khoá `synth: 1`; từ chối spec thiếu `id`, có cả `swings` lẫn `candles`, sai `synth`, quá 16 KB.
- Route admin: `render` trả document, không tạo file nào dưới `<vault>/charts/`.
- `tradingChartRenderer.test.ts`: fence `spec` gọi `specRenderer` chứ không gọi `fetcher`; fence `src` không đổi hành vi; thiếu adapter thì block lỗi, block hợp lệ bên cạnh vẫn vẽ.
