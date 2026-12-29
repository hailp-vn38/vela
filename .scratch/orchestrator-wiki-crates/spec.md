# Gộp 3 lib thành crate `orchestrator` và `wiki` trong workspace

Status: ready-for-agent

Tài liệu thiết kế: [docs/adr/0194-background-tasks-orchestrator.md](../../docs/adr/0194-background-tasks-orchestrator.md) (gọi tắt là **TK**, ví dụ "TK §3.3"). Spec này không lặp lại TK. Spec chốt những gì TK để mở, ghi những chỗ khảo sát code thấy TK chưa phủ, và chia việc thành ticket ở `issues/`.

Quyết định kiến trúc ghi ở [ADR 0166](../../docs/adr/0179-process-startup-shutdown-and-crates.md) (thay ADR 0127) và [ADR 0167](../../docs/adr/0197-wiki-autoflow-ingest-and-review.md) (thay một phần ADR 0136), đang ở trạng thái Đề xuất. Người dùng chuyển hai ADR sang Chấp nhận trước khi bắt đầu ticket 01; ticket 28 cập nhật các ADR cũ khi code đã đổi.

## Problem Statement

Server phụ thuộc 3 crate trên crates.io (`orchestrator-agent` 0.7.1, `orchestrator-flow` 0.6.1, `llm-wiki-rs` 0.2.3) và 2 crate trong workspace (`wiki-core`, `wiki-mcp`). Mỗi thay đổi phải đi qua vòng patch → publish → bỏ patch. Task và session agent nằm ở hai DB, nên server phải reconcile khi khởi động. Có hai bộ tool wiki viết riêng. Code nghiệp vụ của server (tool media, prompt sản phẩm, ledger auto-flow) nằm trong lib. Chi tiết ở TK §1.

## Solution

Hai crate `publish = false` trong workspace:

- `crates/orchestrator`: runtime agent và Task trên **một** SQLite DB, một owner lock. Gọi LLM qua port `ModelGateway`.
- `crates/wiki`: vault, index, graph, maintain, sync và **một** catalog tool. Binary `wiki-mcp` nằm sau feature `mcp`.

Tool nghiệp vụ, prompt sản phẩm, auto-flow và ledger chuyển về `vela-server`. Hai crate không import nhau. Kiến trúc đích ở TK §3, module ở TK §4.1 và §5.1.

## Mục tiêu

- Workspace còn 4 crate: `vela-server`, `orchestrator`, `wiki`, `web-crawl`. `Cargo.toml` của server không còn `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow`, `wiki-core`, `wiki-mcp`.
- Task, followup, schedule, session, run cùng nằm trong `data/orchestrator-store/orchestrator.db`. Không còn code reconcile giữa hai store.
- Một catalog tool wiki dùng chung cho agent, Admin knowledge Ask và MCP.
- `cargo build -p wiki` (không feature) không kéo `orchestrator`, `sqlx`, phần server/stdio của `rmcp`.
- Mọi hành vi đã có test trong lib cũ vẫn có test ở crate mới (crash recovery, owner lock, cancel cha → con, compaction, schedule, recipe, sync, merge Markdown).

## Không thuộc mục tiêu

- Chuyển đổi dữ liệu cũ. Agent store, `tasks.db`, index wiki bị xóa trước khi triển khai (TK §3.1). Code mới không đọc schema cũ.
- Giữ tương thích API với các crate trên crates.io.
- Đổi tên tool wiki, hay đổi hành vi client MCP bên ngoài.
- Gộp helper HTML của flow với `crates/web-crawl/markup` (TK §6, để sau).
- Reranker (bỏ `RerankProvider`, TK §3.3).
- Hỗ trợ nhiều Flow (`flow_id`, `register_flow`).

## Quy tắc chung cho mọi ticket

- Tuân theo `AGENTS.md` của repo: file dưới ~300 dòng (trên 400 phải tách), không viết `mod tests { }` inline, test để ở `foo/tests.rs` hoặc `foo_tests.rs`. Test chỉ dùng API public để ở `crates/<crate>/tests/`.
- Chạy test bằng `scripts/agent-test.sh`, không gọi `cargo test` trực tiếp. Chạy targeted trước, package sau, `full` khi ticket đụng nhiều crate.
- Code lấy từ lib cũ: nguồn chuẩn là gói đã publish trong `~/.cargo/registry/src/*/<crate>-<version>/`, đúng version trong `Cargo.lock` (`orchestrator-agent-0.7.1`, `orchestrator-flow-0.6.1`, `llm-wiki-rs-0.2.3`), vì đó là code server đang chạy. Bảng "Nguồn" của ticket ghi đường dẫn dạng `libs/<repo>/<path>`: đọc cùng `<path>` trong gói registry. Repo `~/Desktop/project_rust/libs/` có thể có commit chưa publish (nhánh, worktree `*-task-recipes-integration`); chỉ đọc ở đó khi file không có trong gói publish (thường là `tests/`), và trước khi chép phải kiểm `git diff v<version> -- <path>` (hoặc commit khớp version nếu không có tag) không có thay đổi; có thay đổi thì ghi vào Comments. Code của `crates/wiki-core`, `crates/wiki-mcp` đọc ngay trong repo. Repo `libs/` chỉ để đọc, không sửa, không publish.
- **Chuyển test trước, xóa code cũ sau.** Ticket nào chuyển một module thì chuyển test của module đó trong cùng ticket. Mỗi test cũ bị bỏ phải ghi lý do trong mục Comments của ticket (ví dụ: test cho `flow_id`, test cho schema cũ).
- Không đặt tên theo vendor hay "xiaozhi" (xem memory của repo). Kiểu gọi LLM là `ModelGateway`, không phải `OpenAi…`.
- Ràng buộc seam của TK §3.3 ("Crate không được có") là acceptance chung của mọi ticket trong `crates/orchestrator` và `crates/wiki`:
  - không đọc env hay file config;
  - không biết axum, device, provider, Admin;
  - không chứa prompt agent sản phẩm;
  - không spawn process: `orchestrator` không bật tokio feature `process`, `wiki` không gọi `std::process::Command`;
  - không cấu hình logging, chỉ dùng macro `tracing`;
  - không thêm port chỉ có một adapter.
- Ticket 01 thêm một script kiểm tra tự động một phần các ràng buộc trên (xem ticket 01).
- **Dependency:** ticket 01 chỉ khai dependency tối thiểu. Ticket nào cần thêm dependency thì thêm trong chính ticket đó và ghi vào mục "Dependency" của ticket. `orchestrator` và `wiki` không dùng `tokio.workspace = true` (workspace bật `process`): khai version tokio trực tiếp và liệt kê feature, không có `process`. Feature dự kiến cho `wiki`: ticket 02 `tokio` (`sync`) và `libc`; ticket 03 `rusqlite` (`bundled`) và `tempfile`; ticket 06 thêm `tokio` (`rt`) và `tokio-util` (chỉ dùng `CancellationToken`).

## Thứ tự và nhánh

```text
Bước 1 (TK §7)   01 khung crate
Bước 2 wiki      02 vault+markdown ─┬─ 03 index+search ─ 04 graph+maintain ─ 06 catalog tool ─ 07 binary wiki-mcp
                                    └─ 05 sync+VaultRemote
                 08 server: Wiki dùng chung + knowledge MCP + wiki_sync      (cần 05, 06)
                 09 server: Admin knowledge, crawl, memory                   (cần 08)
                 10 xóa wiki-core, wiki-mcp                                  (cần 07, 09)
Bước 3 agent     11 model/agent/tool/skill ─ 12 store+feed ─ 13 run đơn agent ─ 14 subagent/compaction/recovery ─ 15 artifact/operation/read API
Bước 4 task      16 task+dedupe_key+Clock (cần 15) ─┬─ 17 schedule+scheduler ─┬─ 19 task::tools
                                                   └─ 18 recipe ─────────────┘
Bước 5 server    20 adapter ModelGateway (cần 15)      21 prompt về server (cần 06)
                 22 tool media: artifact/TTS/ASR/image ─ 23 tool media: video/concat      24 tool web/pdf inspect/report
                 25a ledger, tool wiki, tool thu thập trên crate mới, chưa đăng ký (cần 06, 15, 24)
                 25 chuyển server sang orchestrator + wiki (cần 10, 19, 20, 21, 23, 25a)
                 26 vòng auto-flow về server (cần 25)
                 27 triển khai, làm mới vault (người vận hành, cần 26)
Bước 6           28 dọn dẹp (cần 27)
```

- Ticket 01–24 và 25a merge riêng vào `main`, mỗi ticket xanh khi merge. Ticket 20–24 chạy trên lib cũ (server vẫn dùng `orchestrator-agent`/`orchestrator-flow`), nên merge được trước bước chuyển. Ticket 25a viết code server trên crate mới nhưng chưa đăng ký vào runtime đang chạy, nên cũng merge được trước.
- Trong lúc server còn chạy lib cũ, không ticket nào trên `main` được làm prompt hay tool agent đang chạy lệch nhau. Vì vậy ticket 21 chỉ chép prompt nguyên văn; phần sửa prompt theo schema tool mới làm ở ticket 25 (D14).
- Ticket 25 và 26 làm trên nhánh tích hợp `feat/orchestrator-crate-switch`. Mỗi ticket là các commit xanh trên nhánh; nhánh chỉ merge vào `main` khi 26 xong. Lý do: sau 25, auto-flow tạm tắt trên nhánh cho tới khi 26 đưa nó về server.
- Ticket 27 là việc của người vận hành (`ready-for-human`). Ticket 28 làm sau 27.
- Ticket không chặn nhau có thể chạy song song: nhánh wiki (02–10), nhánh orchestrator (11–19), 22–24, 25a. Dòng **Blocked by** trong từng ticket là nguồn chính xác.

## Quyết định spec chốt thêm (TK để mở hoặc chưa phủ)

### D1. Migration `0001` sửa được cho tới ticket 27

TK nói `orchestrator.db` chỉ có một migration `0001`. Ticket 12 viết `0001` cho phần agent, ticket 16 và 17 thêm bảng `tasks`, `task_followups`, `schedules` **vào chính `0001`**, không tạo `0002`. Được phép vì chưa DB thật nào chạy schema mới trước ticket 27. Từ sau ticket 27, mọi đổi schema là migration mới.

Tương tự cho `wiki.sqlite`: index build lại được từ vault, nên đổi schema index chỉ cần tăng hằng `INDEX_SCHEMA_VERSION`. Khi `open()` thấy version khác thì xóa và build lại file index. Đây là cơ chế duy nhất `wiki` dùng cho schema index, không có migrator.

### D2. Server dùng thêm hàm tự do của `wiki`

Khảo sát thấy server gọi `llm_wiki` ở ngoài Admin knowledge, TK chưa liệt kê:

| Chỗ gọi | Hàm cũ | Thay bằng |
|---|---|---|
| `services/memory/fact_file.rs` | `llm_wiki::parse_frontmatter` | `wiki::parse_frontmatter` |
| `services/memory/normalize.rs` | `llm_wiki::fold_vietnamese` | `wiki::fold_vietnamese` |
| `services/memory/apply.rs`, `task_flow/agent_settings/media_backend.rs` | `llm_wiki::slugify` | `wiki::slugify` |
| `services/crawl/{service,publish}.rs` | `WikiEngine`, `config().sources_dir()` | `Wiki`, `wiki.files()` (ghi source qua API, không tự ghi file vào `sources/`) |
| `services/system/logs/sanitize.rs` | lọc target `llm_wiki` | lọc target `wiki` |
| `config/orchestrator_wiki.rs` | `WikiTemplateId` | `wiki::TemplateId` |

Ba hàm `parse_frontmatter`, `fold_vietnamese`, `slugify` là `pub` ở gốc crate `wiki`. Không thêm hàm tự do nào khác.

### D3. Ngữ nghĩa `Vault` của wiki-core được giữ

`wiki::Wiki` thay cả `llm_wiki::WikiEngine` lẫn `wiki_core::Vault`. Các hành vi của `wiki_core::Vault` phải còn nguyên:

- **Khóa vault:** một process giữ file khóa của vault thì là writer. Process khác mở vault ở chế độ chỉ đọc, index vào một file SQLite tạm riêng, và không bao giờ ghi vào vault (`vault/lifecycle.rs`). `Wiki::is_writable()` và `try_acquire_write()` giữ nguyên nghĩa.
- **Revision và optimistic concurrency:** ghi có thể kèm `Revision` mong đợi; lệch thì trả lỗi xung đột (`Change`, `Applied`, `Revision`).
- **Sự kiện:** `wiki.subscribe()` phát `VaultEvent` cho thay đổi do chính process ghi và cho thay đổi ngoài (`notice_external`). Bỏ qua sự kiện do chính process ghi (`self_writes`).
- **Origin:** mỗi thay đổi mang `Origin` (agent, MCP, Admin, sync) như hiện nay.

### D4. Catalog tool nhận ngân sách đọc

Admin knowledge Ask (`app/admin/knowledge/ask.rs`) và `tools/knowledge_mcp` đang gọi `execute_llm_tool_with_budget` với `AdaptiveReadBudget`. Catalog mới giữ khái niệm này: `wiki::tools::ReadBudget` (thay `AdaptiveReadBudget`, cùng công thức `for_context_limit`), truyền trong `CallCtx`. Agent, Ask và MCP đều đi qua cùng `call`.

### D5. Recipe nằm trong `orchestrator`, server khai báo recipe

Server đang đăng ký `PlaylistSourcesRecipe` qua `TaskManager::prepare(..).register_recipe(..)`, lấy `recipe_provider_runtime()` cắm vào `Orchestrator::builder(..).with_provider_runtime(..)`, rồi gọi `validate_recipe_registry`. API mới:

- `Orchestrator::builder(..).recipes(Vec<Arc<dyn TaskRecipe>>)`.
- Runtime chạy bước recipe là chi tiết bên trong orchestrator (ghép với `ModelGateway` như `MixedGateway` hiện nay). Server không thấy `RecipeProviderRuntime`.
- `build()` tự kiểm tra recipe tham chiếu tool và agent có thật (thay `validate_recipe_registry`). Sai thì `build()` trả lỗi cấu hình.
- Tool `task_recipe_start` của server cần handle Task: lấy `orch.tasks()` sau `build()` (giữ `OnceLock` như hiện nay, hoặc tool nhận handle trễ).
- Root agent của recipe do orchestrator tự tạo (`recipe_<id>`, provider `recipe`), server không khai báo; không hiện trong `available_agents()`. Builder có thêm `recipe_context_limit_tokens(n)` (mặc định 1_000_000, thay hằng của server).
- Recipe bị gỡ khỏi cấu hình sau restart: root agent không còn, recovery chặn run (`RECOVERY_BLOCKED`), không chạy lại tool, Task không `Completed`. Không còn `Failed/RECIPE_VERSION_UNAVAILABLE` của flow cho ca này (mã đó vẫn dùng khi model `id@version` lệch). Chốt sau review ticket 18.

### D6. Kiểm tra Task ingest đang chạy trước khi sync

`app/wiki_sync/mod.rs::ingest_job_running` đang dùng `TaskManager::list_all_tasks` lọc `agent_id = "wiki_root"`. Theo D9, Task auto-flow không còn chạy dưới `wiki_root`, còn Task tay vẫn có thể chạy dưới `wiki_root` (hoặc `wiki_ingestor`/`wiki_curator`, vì hai agent này đổi sang `AgentMode::All`). Server định nghĩa một hằng duy nhất `WIKI_WRITER_AGENTS = ["wiki_root", "wiki_ingestor", "wiki_curator"]` và một hàm `is_wiki_task(task) = task.source == TaskSource::Autoflow || WIKI_WRITER_AGENTS.contains(task.agent_id)`.

- `ingest_job_running`: `orch.tasks().list(&TaskFilter { active_only: true, .. })` rồi `any(is_wiki_task)`. `TaskFilter` phải có `source`, `agent_id` và `active_only` (Task chưa kết thúc).
- `services/notification_hub/bridge.rs` đang nhận biết Task wiki bằng `task.flow_id == "wiki" || task.agent_id == "wiki_root"`. Đổi thành `is_wiki_task(task)`.
- Vòng auto-flow (D9 mục 5) dùng cùng hàm.

### D7. Khôi phục Muse job session từ operation

`services/task_flow/mod.rs` gọi `orchestrator.list_tool_operations()` ngay sau build để `restore_job_sessions_from_operations`. API mới: `orch.operations().list(..)`, gọi ở cùng chỗ.

### D8. Gateway mới là `ModelGateway` duy nhất

TK bỏ crate `llm` khỏi orchestrator. Hiện server có hai đường: provider gắn gateway đi qua `GatewayOrchestratorExecutor` (`CustomModelExecutor`), provider OpenAI-compatible trực tiếp đi qua `LlmBackend::OpenAi*` của lib. Ticket 20 viết **một** adapter `services/task_flow/model_gateway/` cài `orchestrator::ModelGateway` cho mọi `ResolvedLlmProvider`, gọi `providers/llm` cho cả hai đường. `providers/llm` vẫn được dùng crate `llm` (đó là translator wire format).

Hình dạng `ModelGateway` theo `ProviderRuntime` hiện có của orchestrator-agent (`gateway/runtime.rs`):

```rust
#[async_trait]
pub trait ModelGateway: Send + Sync {
    /// Alias + fingerprint không chứa secret. Đọc một lần khi build.
    fn providers(&self) -> Vec<ModelProvider>;
    /// Chỉ trả Ok khi response đã hoàn tất. Lỗi, hủy, timeout giữa chừng trả Err.
    async fn complete(&self, request: &ModelRequest, cancel: &CancellationToken, sink: StreamSink<'_>)
        -> Result<ModelResponse, GatewayError>;
    /// Chi tiết lỗi đã làm sạch của lần gọi cuối trên task hiện tại.
    fn take_last_error_detail(&self, _provider_id: &str) -> Option<String> { None }
}
```

`AgentDefinition::provider_id` phải có trong `providers()`, nếu không `build()` trả lỗi cấu hình.

### D9. Auto-flow: mỗi source một Task, tuần tự, gọi thẳng agent làm việc (đã chốt, Q1)

**Hiện trạng.** Auto-flow (`orchestrator_task_rs/src/runtime/autoflow.rs`) chạy theo lô: một Task `wiki_root` nhận tối đa `autoflow_batch_size = 10` source. Prompt `wiki_root` đã bắt gọi `wiki_ingestor` **cho từng source một**, tuần tự, mỗi lần là một session con có context mới, và truyền danh sách source vừa ingest để dùng lại slug. Nghĩa là chất lượng đã quyết định ở mức từng source; lô chỉ gom các lần gọi đó dưới một session điều phối. Khi Task lô lỗi, chỉ source đầu tiên còn dở bị tính lỗi.

**Quyết định.**

1. **Mỗi source pending là một Task**, `dedupe_key = "ingest:<đường dẫn source>"`, `references = [<đường dẫn source>]`, `source = TaskSource::Autoflow`.
2. **Gọi thẳng agent làm việc, bỏ dispatcher.** Task ingest có `root_agent = "wiki_ingestor"`; Task tổng hợp/lint có `root_agent = "wiki_curator"`. Hai agent này đổi sang `AgentMode::All` (làm được agent gốc của Task và vẫn là subagent của `wiki_root`). `wiki_root` vẫn giữ cho việc khác (`submit_wiki_source_analysis`, subagent wiki tùy chỉnh, Task tay), nhưng auto-flow không dùng nó. Hệ quả: auto-flow chỉ dùng `wiki_ingestor`/`wiki_curator`; subagent wiki tùy chỉnh gắn dưới `wiki_root` không tham gia auto-flow. `AgentMode::All` không làm hai agent này hiện trong danh sách agent cho người dùng chọn (D12).
3. **Tuần tự, không song song.** Chỉ một Task wiki chạy tại một thời điểm. Nhiều source thường cùng sửa một trang entity/concept; chạy song song sẽ ghi đè nhau và tạo slug trùng. "Task wiki" là Task chưa kết thúc mà `is_wiki_task` đúng (D6): Task auto-flow, và cả Task tay có agent gốc trong `WIKI_WRITER_AGENTS`. Còn Task wiki tay đang chạy thì vòng chờ nó xong, **không giới hạn thời gian** (giữ `has_active_autoflow_task` của flow, vốn chờ cả Task `source = autoflow` lẫn Task `agent_id = wiki_root`).
4. **Giữ ngữ cảnh giữa các source.** Prompt Task ingest do server dựng gồm: đường dẫn source, ghi chú "ingest dở, chỉ thiếu các trang …" nếu `ingest_state` báo vậy, và danh sách tối đa `RECENT_INGESTED_CONTEXT = 10` source đã ingest cùng topic folder (thay danh sách mà `wiki_root` từng truyền). Danh sách lấy từ vault, không từ Task: `IngestState.ingested_sources` (ticket 04) cho các source không còn pending kèm `modified_ms`; server lọc cùng folder, xếp `modified_ms` giảm dần, lấy 10. Vault là nguồn sự thật duy nhất về việc đã ingest; Task có thể bị xóa từ Admin. Ingestor vẫn tra `index.md`/`wiki_query` vì trang của source trước đã ghi xong.
5. **Thêm nhiều file cùng lúc.** Trước khi tạo Task, chỉ chờ chép xong: snapshot `sources/` không đổi qua một chu kỳ quét (`SOURCES_SETTLE = 30s`), để không ingest khi việc chép tay còn dở. Source do tool ghi được báo thẳng, bỏ qua bước chờ này.
   **Không chờ Task thu thập** (ADR 0167 bỏ quy tắc "chờ Task không phải Voice, tối đa 2 giờ" của ADR 0136; không có `COLLECTION_WAIT_MAX`). Mỗi source là một Task độc lập, nên ingest source đầu của một playlist trong khi collector còn tải các video sau không làm hỏng gì. Task không phải wiki (Task tay, Schedule, Chat, collector đang chạy) không làm auto-flow chờ; chỉ Task wiki (mục 3) làm auto-flow chờ.
   Hàng đợi xếp theo đường dẫn (file cùng topic đi liền nhau). Video chưa sẵn sàng vẫn đi qua `deferred_wiki_ingest`.
6. **Kiểm tra sau ingest không phụ thuộc model.** Sau mỗi Task: `wiki.maintain().refresh()`. Bước lập kế hoạch kế tiếp đọc lại `ingest_state`/`lint`, nên source còn pending được tính lần thử ở mục 7 mà không cần kiểm tra riêng.
7. **Đếm lần thử** (không ledger): số Task cùng key, kết thúc sau `max(mtime của file, released_at nếu có)`, thuộc một trong hai loại:
   - kết thúc không phải `Completed` (`Failed`, `Cancelled`, `Interrupted`, `Stopped`) với `error_code` không bắt đầu bằng `PROVIDER_`, `MODEL_` và khác `RECOVERY_ATTEMPTS_EXHAUSTED`. Tính cả Task bị hủy: nếu không, hủy từ Admin làm vòng tạo lại Task mãi;
   - `Completed` nhưng lint vẫn báo source pending (ghi nhận ngay sau Task; vì lint là trạng thái hiện tại, Task `Completed` được tính khi source **hiện** còn pending).
   Lỗi provider không tính. Sau lỗi provider cả vòng (ingest lẫn tổng hợp) dừng `PROVIDER_RETRY_DELAY = 30 phút` rồi thử lại, vì provider dùng chung cho mọi source. Sửa file (mtime mới) thì đếm lại từ 0.
8. **Cách ly** khi số lần thử ≥ `MAX_SOURCE_ATTEMPTS = 3`. Admin thả cách ly: server ghi `(path, released_at)` vào ledger; không xóa Task nào.
9. **Tổng hợp chỉ khi hàng đợi trống.** Không còn source pending (sau khi loại deferred và cách ly) và chữ ký vault khác lần trước → một Task `wiki_curator`, `dedupe_key = "autoflow:synthesis"`. Chữ ký giữ trong bộ nhớ của vòng auto-flow, giữ hành vi của flow (`autoflow.rs`, `last_attempted_signature`):
   - Chữ ký được ghi **trước** khi tạo Task. Task tổng hợp `Failed` hay `Cancelled` với lỗi không phải provider → không thử lại cho tới khi vault đổi (hoặc danh sách cách ly/deferred đổi, hoặc restart). Không đếm lần thử, không cách ly cho Task tổng hợp.
   - Lỗi provider (`is_provider_fault`, cùng quy tắc mục 7) → xóa chữ ký đã ghi sau `PROVIDER_RETRY_DELAY`, để chu kỳ sau thử lại.
   - Danh sách cách ly hoặc deferred đổi → xóa chữ ký (hàng đợi đổi dù vault không đổi), như flow.
   - Tối đa `MAX_SYNTHESIS_STAGES_PER_PASS = 16` Task tổng hợp liên tiếp trong một lượt (giữ giới hạn chặng của flow), để curator không hội tụ không chạy vô hạn.
10. **Khởi động lại giữa chừng:** `create` với cùng `dedupe_key` trả lại Task đang chạy; vòng chờ tiếp Task đó. Không đối chiếu gì thêm.

**Đánh đổi.** Admin thấy một Task cho mỗi source (lọc theo nguồn `Autoflow`). Chi phí token gần như không đổi vì hiện mỗi source đã có một session ingestor riêng; bỏ session `wiki_root` còn bớt một lượt gọi LLM mỗi source.

### D10. Đổi agent và skill khi đang chạy

Bảng bề mặt của TK §3.3 thiếu hai lời gọi server đang dùng:

- `services/task_flow/agent_settings/validation.rs` gọi `orch.reconfigure(providers, defs)` sau khi Admin sửa agent hay subagent. API mới: `orch.agents().reconfigure(Vec<AgentDefinition>)`. Orchestrator đọc lại `gateway.providers()` trong lúc reconfigure, nên provider mới của server có hiệu lực mà không cần build lại. Run đang chạy giữ định nghĩa cũ tới hết turn, như `reconfigure` hiện nay.
- `services/task_flow/skills/mod.rs` gọi `orch.reload_skills()` sau khi lưu skill. API mới: `orch.skills().reload()`.

### D11. Vault làm mới từ đầu khi triển khai (Q2)

TK §2 giả định vault Markdown được giữ. Người dùng chốt ngược lại: ở ticket 27, xóa toàn bộ nội dung vault (`sources/`, `wiki/`, `SCHEMA.md`, `.wiki/`) và khởi tạo vault mới bằng template.

- **Sao lưu bắt buộc** trước khi xóa: nén `data/wiki-vault/` (gồm `.git`) ra ngoài `data/`.
- **Git remote.** Vault hiện là một git repo đồng bộ với remote (`origin`). Chỉ xóa file ở máy rồi bật sync lại thì lần fetch → merge đầu tiên sẽ kéo nội dung cũ về. Cách làm: trong chính repo vault, xóa nội dung bằng **một commit** ("reset vault") rồi push. Lịch sử trên remote giữ bản cũ để tra lại khi cần; nhánh hiện hành chỉ còn vault trống. Máy khác đang sync cùng remote (ví dụ app desktop) sẽ nhận commit xóa ở lần sync sau; trang nào máy đó đang sửa dở thì được giữ lại theo quy tắc xung đột delete/modify của sync. Không force-push, không xóa lịch sử.
- Vault mới: server khởi tạo bằng `wiki.maintain().apply_template(<template trong config>)` khi mở vault trống (như hiện nay).
- Dữ liệu còn trỏ tới vault cũ, **giữ nguyên, không xóa tự động**: hội thoại Wiki Chat trong `voice-agent.db` (`wiki_conversations`, migration 0142) có thể chứa link tới trang không còn tồn tại. Người vận hành xóa từ Admin nếu muốn.
- Vì vault trống, không cần xuất/nhập `deferred_wiki_ingest` và `collection_items` (chúng trỏ tới source đã xóa). Chỉ còn xuất schedule để tạo lại bằng tay.

### D12. Agent `All` không hiện trong danh sách chọn agent

Flow đưa vào catalog chọn agent (enum `target_agent` của `task_create`/`reminder_create`, Admin chọn agent) mọi agent không phải `Subagent`. Nếu giữ vậy, `wiki_ingestor`/`wiki_curator` ở mode `All` (D9) sẽ hiện cho voice và Admin chọn. Quy tắc mới:

- `tasks().available_agents()` và `task::tools::definitions(..)` chỉ liệt kê agent `AgentMode::Primary`.
- `tasks().create` nhận agent gốc `Primary` hoặc `All` khi caller ghi rõ `root_agent`; `Subagent` → lỗi.
- Tool `task_create` từ voice/agent chỉ nhận agent trong enum (tức `Primary`), như hiện nay.

### D13. Hai index trong giai đoạn chuyển (ticket 09 → 25)

Từ ticket 09, Admin knowledge đọc index `.wiki/wiki.sqlite` của `wiki`, trong khi agent của flow vẫn ghi vault qua `llm_wiki::WikiEngine`. `wiki` không tự biết những thay đổi đó. Quy tắc:

- `wiki.notice_external(paths)` cập nhật index của đúng các đường dẫn đó (đọc lại hoặc xóa dòng index), rồi phát `VaultEvent` (ticket 03).
- Ticket 09 mở rộng `sources_watch` thành quét cả `sources/` lẫn `wiki/`: snapshot đổi → tính các đường dẫn đổi → `wiki.notice_external(changed)`. Vẫn gọi `sync_index()` của engine cũ như hiện nay cho tới ticket 25.
- Từ ticket 25, mọi ghi vault đều đi qua `wiki`, phần quét `wiki/` bỏ đi; ticket 26 chỉ quét `sources/` cho chép tay.

### D14. Sửa prompt theo schema tool mới làm ở ticket 25

Ticket 06 chọn schema MCP cho tool trùng tên. Server chỉ dùng catalog mới cho agent từ ticket 25. Nếu ticket 21 (merge vào `main`) sửa prompt theo schema mới, prompt sẽ lệch với tool agent đang chạy trong khoảng 21 → 25. Vì vậy ticket 21 chỉ chép prompt nguyên văn và thêm hash; ticket 25 sửa prompt theo danh sách trong Comments của ticket 06, thêm hash bản trước khi sửa trong cùng commit.

### D15. Schema kết quả tool task đổi so với flow; nguồn Task do host đặt (chốt sau review ticket 19)

- Kết quả JSON của tool task theo crate, không theo flow: `task_list` trả `{count, tasks, next_cursor}` (bỏ `total`); `task_detail` trả `{task, followups, sessions[]}` thay `root_agent/subagents`; không nhận `canonical_key`. Ticket 25 sửa prompt và mọi chỗ server đọc kết quả theo schema này (cùng đợt với D14).
- `TaskTools` tạo Task với `TaskSource::Api` mặc định; host đặt nguồn bằng `orch.task_tools().with_source(..)` (server: kênh giọng nói dùng `TaskSource::Voice`, nhận budget voice). Task do agent tạo qua `HostTool` mang nguồn của Task chứa session đó, không có Task thì `Api`. Crate không gán cứng `Voice`.

## Câu hỏi mở

- **Q1 (đã chốt 2026-12-06).** Auto-flow: mỗi source một Task, tuần tự, gọi thẳng `wiki_ingestor`/`wiki_curator` (D9). Không giữ chạy theo lô, không có ledger `source_ingest_attempts`.
- **Q2 (đã chốt 2026-12-06).** Không giữ vault: xóa nội dung vault và làm lại từ đầu (D11). Ngược với giả định ở TK §2.

## Interface đích

TK §3.3 ("Interface server thấy", "Bề mặt orchestrator mà server cần") và TK §5.2 là interface đích. Thứ không có trong đó (cộng D2, D4, D5, D6, D7, D12, D13, D15 và bảng bổ sung dưới) thì để `pub(crate)`.

Bổ sung sau review tickets 11–19 (giữ public, test tích hợp dùng):

| API | Lý do |
|-----|-------|
| `Orchestrator::resolve_interrupted_invocation(operator, session, invocation, decision)` | Operator xử lý invocation `interrupted` (tool Mutating không rõ kết quả); kèm `OperatorContext`, `VerifiedToolResolution` |
| `sessions().submit_with_artifacts`, `submit_with_artifacts_and_options` | Submit turn kèm artifact input trong cùng transaction admission |
| `artifacts().list_all_families()` | Admin liệt kê artifact mọi session family |
| `Orchestrator::snapshot_refresh_interval()` | Host biết chu kỳ làm mới snapshot để poll |
| `TaskFilter.query` | Tìm Task theo chữ cho Admin |
| `builder.recipe_context_limit_tokens(n)` | Xem D5 |
| `TaskTools::with_source(..)` | Xem D15 | Ticket 15 và ticket 06 kiểm tra bề mặt public bằng test biên dịch ở `crates/<crate>/tests/public_api.rs`, dùng đúng các kiểu server sẽ dùng.

## Kiểm tra cuối (sau ticket 26)

- `scripts/agent-test.sh full` xanh.
- `scripts/agent-test.sh check wiki` (không feature) và `scripts/agent-test.sh run -- cargo build -p wiki --features mcp --bin wiki-mcp` xanh.
- `scripts/agent-test.sh run -- cargo tree -p wiki -e normal` không có `sqlx`, `orchestrator`, `axum`.
- `grep -rE "orchestrator_agent_rs|orchestrator_flow_rs|llm_wiki|wiki_core|wiki_mcp" crates/` không còn kết quả.
