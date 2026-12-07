# 25a: Server: ledger auto-flow, tool wiki và tool thu thập trên crate mới (chưa đăng ký)

Status: ready-for-agent

**What to build:** Phần code server mà ticket 25 cần nhưng không phụ thuộc việc chuyển runtime: ledger thu thập trong `voice-agent.db`, bộ bọc tool wiki thành `orchestrator::HostTool`, và các tool thu thập chuyển từ flow về server. Tất cả cài trên `orchestrator` + `wiki` mới, có test ở mức tool, nhưng **chưa đăng ký** vào runtime đang chạy (server vẫn chạy lib cũ). Merge vào `main`. Mục đích: thu nhỏ nhánh tích hợp của ticket 25.

Xem spec: [Thứ tự và nhánh](../spec.md#thứ-tự-và-nhánh), D9 (không có `source_ingest_attempts`). TK §3.2, §6 (`tools/`, `autoflow/ledger.rs`).

**Blocked by:** 06, 15, 24

## Phạm vi

| Nhóm | File mới | Việc |
|---|---|---|
| Ledger | `services/task_flow/autoflow/{mod.rs, ledger.rs, ledger_tests.rs}`, `crates/vela-server/migrations/0150_autoflow_ledger.sql` | Bảng `collection_items` (giữ schema của flow `0003`) và `deferred_wiki_ingest` (schema `0005`). **Không** có `source_ingest_attempts` (spec D9). Ledger không lưu `task_id`. API: `defer_for_video`, `record_deferred_source_path`, `resume_for_video`, `resume_for_source_path`, `deferred_video_ids`, `deferred_paths`, và các hàm `collection_items` mà tool thu thập cần. `autoflow/mod.rs` chỉ khai `ledger` ở ticket này |
| Tool wiki | `services/task_flow/tools/wiki.rs` (+ `wiki_tests.rs`) | Bọc mỗi tool của `wiki.tools().definitions(&Policy::agent_default())` thành một `orchestrator::HostTool`; `execute` gọi `wiki.tools().call(&CallCtx { access, cancel: ctx.cancel_token(), budget: ReadBudget::for_context_limit(cfg.context_limit_tokens) }, ..)`. `Access::ReadWrite` chỉ cho agent được quyền ghi (giữ quy tắc của `WikiEngineBridgeTool`, `wiki_readonly_host_tools`) |
| Tool thu thập | `services/task_flow/tools/{sources/, youtube/, pdf/}` | Chuyển từ flow: `add_to_sources.rs`, `source_identity.rs`, `youtube.rs` (`yt_list_playlist`, `yt_fetch_transcript`, `collection_status`), `pdf.rs` (`anydoc_save_to_sources`, dùng `SharedPdfState` của ticket 24). Cài `orchestrator::HostTool`; ghi source qua `wiki.files()`; ledger qua `autoflow::ledger`. Tool nhận một callback `on_source_saved(path)` (ticket 26 nối vào vòng auto-flow); ở ticket này truyền no-op |

## Chi tiết

- Tên tool, schema JSON, thông báo lỗi giữ nguyên chuỗi của flow.
- Ledger chạy trên pool `voice-agent.db` của server. Migration `0150` lên `main` tạo hai bảng rỗng; code đang chạy chưa đọc chúng (flow vẫn dùng ledger trong `tasks.db` tới ticket 25). Không có code chép dữ liệu từ `tasks.db` (spec D11).
- Không đăng ký tool nào vào `init_orchestrator_and_task_manager`, không đổi `state`. Thêm `#[allow(dead_code)]` ở mức module nếu cần, kèm comment "đăng ký ở ticket 25".
- Mỗi file dưới ~300 dòng; test ở file riêng theo quy tắc repo.

## Test

- Ledger: test cho từng hàm API trên SQLite tạm, dùng migrator của server.
- Tool wiki: chạy trên `wiki` (tempdir) + `orchestrator::test_support`; agent chỉ đọc gọi tool ghi → lỗi `Denied`; kết quả dài bị cắt theo budget.
- Tool thu thập: chuyển test của flow (`add_to_sources`, `source_identity`, `youtube`, `anydoc_save_to_sources`) sang mức tool. Phần kiểm tra auto-flow trong `sources_guardrails.rs` để ticket 26.

## Acceptance

- [ ] `scripts/agent-test.sh targeted autoflow vela-server`, `targeted tools::wiki vela-server`, `targeted tools::sources vela-server` xanh.
- [x] Không bảng hay cột nào trong `0150` lưu `task_id`.
- [x] Danh sách tool orchestrator nhận khi build (runtime cũ) không đổi.
- [ ] `scripts/agent-test.sh package vela-server` xanh.

## Comments

- Đưa `collection_items` và `deferred_wiki_ingest` thuộc schema flow 0.6.1 vào migration `0150` của server. `CollectionLedger` nhận pool `voice-agent.db`. Đường dẫn deferred và callback lưu source dùng dạng vault-relative (`sources/…`).
- Bọc catalog `wiki` mặc định qua `orchestrator::HostTool`, truyền quyền ghi theo agent, token hủy của invocation và ngân sách đọc theo config. `wiki_schema` và `wiki_log` có chế độ ghi nên được runtime phân loại mutating dù vẫn nhận lệnh đọc.
- Theo Comments của ticket 24, chuyển cả `anydoc_inspect_pdf` cùng `anydoc_save_to_sources` và nhánh PDF của `add_to_sources` để dùng chung cache chuyển đổi. Dependency trực tiếp gồm `anydoc`, `lopdf`, `pdf-inspector`, `blake3` theo phiên bản có sẵn trong lockfile, cùng crate workspace `orchestrator` (feature `test-support` chỉ trong dev-dependencies).
- Code lấy từ registry `orchestrator-flow-0.6.1` và helper transcript từ `llm-wiki-rs-0.2.3`. Test hồi quy dưới `tests/integration/{collection_batch,sources_guardrails,autoflow_and_toolkit}.rs` của flow được đối chiếu với tag `v0.6.1`. Các ca nguồn, PDF và YouTube chạy qua tool của orchestrator mới. Lớp test lịch chạy, chữ ký vault, điều phối nhiều nguồn, cách ly, lỗi provider và kết quả ghi chưa xác định thuộc runtime auto-flow hoặc task, chưa chuyển ở ticket này.
- Tool mới chưa được đăng ký vào runtime cũ. Ticket 25 nối catalog vào server. Ticket 26 nối callback nguồn vào vòng auto-flow.
- Giữ `ingest_to_wiki` của schema mà server đang công bố qua `NormalizedWikiHostTool`. Adapter mới xử lý lựa chọn trực tiếp trên ledger. Khi chuyển runtime, không cần bọc tool mới bằng wrapper cũ.

- Kiểm thử tại nhánh ticket: `targeted tools::sources vela-server` xanh 4 ca, `targeted tools::wiki vela-server` xanh 2 ca và 2 ca ledger xanh khi chạy binary test qua wrapper. Gate `targeted autoflow vela-server` theo bộ lọc rộng và gate package cần ghi kết quả riêng.
- Thay đổi hành vi (ghi nhận khi review ticket 22–24): `anydoc_inspect_pdf` nay chỉ được đăng ký khi server có database, vì nó nằm trong `tools::sources::collection_host_tools` (cần `CollectionLedger`). Ở flow 0.6.1, tool này luôn có. Chưa tách ra để giữ chung một `SharedPdfState` với `anydoc_save_to_sources`.
