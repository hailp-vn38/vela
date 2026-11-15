# build_chart_document, chart_preview và endpoint render

Type: task
Status: ready-for-agent
Blocked by:

## Scope

Mục "Server", "Tool `chart_preview`" và "Endpoint render" trong [thiết kế](../../../docs/knowledge/trading-chart-inline-spec-design.md). Quyết định nền: [ADR 0149](../../../docs/adr/0149-trading-chart-inline-spec-stateless-synthesis.md), điểm 2 đến 5.

- Trong `crates/vela-server/src/services/task_flow/charts/`: thêm `ChartSpec` và `build_chart_document(spec) -> Result<ChartDocument, ChartError>`. Hàm không đụng filesystem; `revision` trả về là `0`.
- `execute_chart_write` gọi `build_chart_document` cho phần tổng hợp và resolve drawing khi tạo nến mới. Phần merge với file cũ, revision và ghi atomic ở lại.
- Thêm `ChartPreviewTool` (`chart_preview`, `ToolEffect::ReadOnly`, không có `vault_dir`), trả `taggedCandles` và `markdownFence` dạng `{"spec": ...}`. Đăng ký trong `chart_host_tools`.
- Thêm `POST /knowledge/charts/render` trong `app/admin/router.rs`, handler cạnh `knowledge_chart_read` ở `app/admin/knowledge/sources.rs`.
- Mã lỗi mới: `unsupported_synth_version`, `spec_too_large` (giới hạn 16 KB).

## Behaviour changes

Không có với `chart_write`, `chart_get` và route `GET /knowledge/charts/{path}`: kết quả phải giữ nguyên.

## Acceptance

- Test khoá: một spec `synth: 1` cố định cho ra đúng dãy nến đã ghi lại trong test.
- Cùng input, nến từ `build_chart_document` bằng nến `chart_write` ghi ra file.
- Spec bị từ chối khi thiếu `id`, có cả `swings` lẫn `candles`, thiếu cả hai, sai `synth`, quá 16 KB.
- Gọi `chart_preview` và endpoint render không tạo file nào dưới `<vault>/charts/`.
- Xanh qua `scripts/agent-test.sh`: test đích `charts` và test route knowledge của `vela-server`.
