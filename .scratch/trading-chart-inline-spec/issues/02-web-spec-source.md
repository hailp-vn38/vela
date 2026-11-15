# Web: nguồn spec trong trading chart renderer

Type: task
Status: ready-for-agent
Blocked by: 01

## Scope

Mục "Web" trong [thiết kế](../../../docs/knowledge/trading-chart-inline-spec-design.md). Quyết định nền: [ADR 0149](../../../docs/adr/0149-trading-chart-inline-spec-stateless-synthesis.md), điểm 1 và 6.

- `packages/knowledge-ui/src/tradingChartRenderer.ts`: `parseFenceChartSource` trả nguồn `src` hoặc `spec`; `TradingChartRendererDeps` thêm `specRenderer`; trạng thái widget lưu nguồn thay vì chỉ `src`. Chữ ký `renderTradingChartBlocks` không đổi.
- `apps/admin-web/src/pages/knowledge/knowledgeBackend.ts`: thêm `renderChart(spec)` gọi `POST /api/admin/knowledge/charts/render`.
- Provide `specRenderer` cùng chỗ với `KNOWLEDGE_CHART_FETCHER_KEY` trong `KnowledgePage.vue`.
- `KnowledgeNoteView.vue`: gọi renderer khi có một trong hai adapter.
- `ArtifactPreviewDialog.vue`: truyền `specRenderer`.
- `WikiChatPanel.vue`: hydrate `trading-chart` cùng chỗ với `renderMermaidBlocks`.

## Behaviour changes

- Fence `{"spec": ...}` hiển thị thành chart ở trang wiki, bản xem trước báo cáo và câu trả lời Hỏi wiki.
- Fence `{"src": ...}` không đổi hành vi.

## Acceptance

- `tradingChartRenderer.test.ts`: fence `spec` gọi `specRenderer` và không gọi `fetcher`; thiếu adapter thì block lỗi còn block hợp lệ bên cạnh vẫn vẽ; đổi theme không gọi lại adapter.
- Các test hiện có của renderer và `markdown.test.ts` vẫn xanh.
- Kiểm bằng mắt trong admin-web: một trang có fence spec vẽ đúng ở giao diện sáng và tối.
