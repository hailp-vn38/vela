# 24: Server: tool web/HTML, PDF inspect, report

Status: resolved

**What to build:** Các tool không gắn với wiki hay ledger chuyển về server: `fetch_html`, `html_extract_article`, `html_extract_feed`, `html_extract_links`, `html_extract_metadata`, `html_select_elements`, `anydoc_inspect_pdf`, `markdown_create`, `markdown_read`, cùng `HtmlWorkspace`. Vẫn trên `HostTool` của lib cũ.

Xem spec: [Thứ tự và nhánh](../spec.md#thứ-tự-và-nhánh). TK §6 (`tools/web/`, `tools/pdf/`, `tools/report/`; ghi chú helper HTML trùng `web-crawl/markup` để sau).

**Blocked by:** —

## Nguồn (`libs/orchestrator_task_rs/src/tools/`)

| Tool | File |
|---|---|
| `fetch_html`, `html_*`, `HtmlWorkspace`, `HtmlTool`, `HtmlToolKind`, `HTML_TOOL_NAMES` | `web.rs`, `web_html_extract.rs`, `web_html_parser.rs`, `web_tests.rs` |
| `anydoc_inspect_pdf` | `pdf.rs` (phần inspect), `pdf_convert.rs` (`convert_document_with_anydoc`, `SharedPdfState`) |
| `markdown_create`, `markdown_read` | `markdown_report.rs` |

Caller ở server: `services/task_flow/fetch_rendered.rs` + `fetch_rendered/` (dùng `HtmlWorkspace`, `HtmlTool`, `HtmlToolKind`), `services/task_flow/mod.rs` (`toolkit.html_workspace`, `.with_html_work_dir`).

**Không thuộc ticket này** (ticket 25a, vì gắn với wiki mới hoặc ledger): `anydoc_save_to_sources`, `add_to_sources`, `yt_list_playlist`, `yt_fetch_transcript`, `collection_status`, `source_identity.rs`.

## Chi tiết

- `services/task_flow/tools/{web/, pdf/, report/}`; mỗi thư mục có `mod.rs` + file theo trách nhiệm + `tests.rs`.
- `HtmlWorkspace` thuộc server; `FetchRenderedHtmlTool` dùng bản của server.
- Helper HTML (`strip_tags`, `extract_article`, …): chuyển nguyên, **không** gộp với `crates/web-crawl/markup` (ngoài phạm vi). Thêm một dòng TODO ở `tools/web/mod.rs` trỏ tới TK §6.
- `anydoc_inspect_pdf`: nếu dùng chung `SharedPdfState` với `anydoc_save_to_sources` (ticket 25a), đặt `SharedPdfState` ở `tools/pdf/state.rs` để ticket 25a dùng lại; trong lúc chờ, `anydoc_save_to_sources` vẫn là bản của flow, nên chỉ chuyển được nếu hai tool không cần chung một instance state. Nếu cần chung, chuyển cả `anydoc_inspect_pdf` sang ticket 25a và ghi vào Comments.
- Đăng ký bản của server, lọc tên khỏi toolkit của flow, bỏ `.with_html_work_dir` nếu toolkit cho phép.
- Tên tool, schema, thông báo lỗi giữ nguyên.

## Acceptance

- [x] `grep -rn "orchestrator_flow_rs::.*Html\|HTML_TOOL_NAMES" crates/vela-server/src` không còn kết quả.
- [x] `web_tests.rs` và test PDF/report của flow có mặt và xanh.
- [x] Test `fetch_rendered` hiện có xanh.
- [x] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- `fetch_html`, 5 tool `html_*`, `HtmlWorkspace`, `markdown_create`, `markdown_read` chuyển sang `services/task_flow/tools/{web,report}/` (có `tools/host.rs` giữ `host_tool_err`/`host_tool_outcome` thay cho helper `pub(crate)` của lib). `HtmlTool`/`HtmlToolKind` chỉ còn export cho test (`cfg(test)`).
- **`anydoc_inspect_pdf` chưa chuyển, để ticket 25a**: nó và `anydoc_save_to_sources`/`add_to_sources` dùng chung một instance `SharedPdfState` (cache `docs`, `input_paths` qua `ensure_converted`), nên không tách được. Vì vậy cũng chưa có `tools/pdf/`; 25a tạo `tools/pdf/state.rs`. Test PDF của flow không thuộc ticket này.
- Đăng ký: `init_orchestrator_and_task_manager` lọc tên server-owned (`tools::is_server_owned`) khỏi `toolkit.all_host_tools`, rồi thêm `web_host_tools`, `report_host_tools(cfg.reports_dir)`, và `FetchRenderedHtmlTool` dùng chung một `HtmlWorkspace` của server (`work_dir/html`). Bỏ `.with_html_work_dir` (toolkit vẫn tự dựng một workspace không dùng).
- `web_tests.rs` chuyển nguyên thành `tools/web/tests.rs`; thêm `tools/report/tests.rs` (tên/effect + vòng create→read qua orchestrator). Thêm TODO ở `tools/web/mod.rs` về trùng `web-crawl/markup`. `parser.rs`/`extract.rs`/`tool.rs` hơi trên 300 dòng vì chuyển nguyên, chưa tách thêm.

- `grep HTML_TOOL_NAMES` vẫn còn khớp vì server tự định nghĩa hằng này (trong `tools/web/`); nửa `orchestrator_flow_rs::.*Html` của grep đã sạch.
