# Thiết kế lại: gộp 3 lib thành crate `orchestrator` và `wiki`

Trạng thái: Đề xuất, 2026-12-06. Khi chốt, ghi ADR mới thay thế phần thư viện của [ADR 0127](adr/0127-orchestrator-flow-task-and-wiki-runtime.md).

## 1. Bối cảnh

Server đang dùng 3 crate publish trên crates.io, code nằm ở `~/Desktop/project_rust/libs/`:

| Lib | Code src / test | Vai trò hiện tại |
|---|---|---|
| `orchestrator-agent` 0.7.1 | ~19.6k / 18.6k dòng | Runtime agent: session, run, tool loop, subagent, skill, artifact, gateway LLM (crate `llm`) |
| `orchestrator-flow` 0.6.1 | ~20k / 5.3k dòng | Task, followup, schedule, recipe, Wiki auto-flow **và** ~8.9k dòng tool nghiệp vụ (media, web, youtube, pdf), prompt agent |
| `llm-wiki-rs` 0.2.3 | ~13k / 1.6k dòng | Engine wiki: vault Markdown, index SQLite (FTS + vector), graph, ingest/lint, tool LLM, prompt |

Vấn đề đã thấy:

- Ba lib luôn release cùng lúc (khoảng 23 bản trong 3 tuần), server phải lặp lại vòng patch → publish → bỏ patch.
- Task (`tasks.db`) và session agent (store riêng) nằm ở hai DB, hai owner lock. Task tham chiếu `session_id` qua ranh giới DB nên cần cơ chế reconcile khi khởi động.
- `orchestrator-flow` chứa code chỉ server dùng (media backend, youtube, prompt sản phẩm). Cơ chế nhiều Flow (`flow_id`, `register_flow`) không được dùng: server chỉ dựng một `Orchestrator`.
- `WikiEngine` là một struct có 51 hàm public trong `lib.rs` dài 1.2k dòng. `wiki-core` của server lại bọc thêm một lớp vault + git sync quanh nó.
- Có hai bộ tool wiki: `llm-wiki-rs/src/tools` (16 tool, agent gọi qua `WikiEngineBridgeTool`) và `crates/wiki-mcp` (`ToolHost`, 15 tool cho MCP). 12 tool trùng tên nhưng mỗi bộ có code riêng.
- Phần gọi LLM theo wire format của vendor (crate `llm`) nằm trong lib, trong khi server đã có `providers/llm` và `services/llm_gateway`.

## 2. Quyết định đã chốt

1. Hai crate trong workspace, cả hai `publish = false`:

   | Thư mục | Package | Tên trong code | Thay cho |
   |---|---|---|---|
   | `crates/orchestrator` | `orchestrator` | `orchestrator::…` | `orchestrator-agent`, `orchestrator-flow` |
   | `crates/wiki` | `wiki` | `wiki::…` | `llm-wiki-rs`, `crates/wiki-core`, `crates/wiki-mcp` |

   Các repo trong `libs/` đóng băng; ngừng publish trên crates.io.
2. Viết lại API và schema. **Bỏ dữ liệu cũ** của agent store, `tasks.db` và index wiki. Các file DB cũ được xóa trước khi triển khai bản mới (§3.1), nên code mới không cần phát hiện hay chuyển đổi schema cũ.
3. Tool nghiệp vụ (media, web, youtube, pdf), prompt agent sản phẩm và vòng auto-flow chuyển về `vela-server`.
4. `wiki` gộp `llm-wiki-rs`, `crates/wiki-core` và `crates/wiki-mcp`. Hai bộ tool wiki hợp nhất thành một catalog. Binary `wiki-mcp` nằm trong crate `wiki`, sau feature `mcp`. Riêng phần chạy `git` của sync chuyển về server (§3.3). Xóa `wiki-core` và `wiki-mcp` sau khi chuyển xong. Workspace còn 4 crate: `vela-server`, `orchestrator`, `wiki`, `web-crawl`.
5. Hai crate chỉ là logic xử lý: không biết gì về server, không nói chuyện với thế giới bên ngoài. Mỗi crate vẫn giữ storage riêng của mình. Quy tắc cụ thể ở §3.3.

Giả định cần xác nhận: "bỏ dữ liệu cũ" **không** bao gồm các file Markdown trong vault (`sources/`, `wiki/`, `SCHEMA.md`). Vault là dữ liệu gốc của người dùng, mở được bằng Obsidian; index được build lại từ vault.

## 3. Kiến trúc đích

```text
vela-server ──► orchestrator
     │
     └────────► wiki   (lib; binary wiki-mcp khi bật feature `mcp`)
```

- `orchestrator` và `wiki` **không phụ thuộc lẫn nhau**. Server là nơi ghép: nó bọc tool của wiki thành `HostTool` và chạy auto-flow bằng API Task của orchestrator cùng API ledger của wiki.
- Binary `wiki-mcp` chỉ cần `wiki`, không phải biên dịch runtime agent, sqlx hay gateway LLM.

### 3.1 File DB sau khi đổi

| File | Chủ sở hữu | Ghi chú |
|---|---|---|
| `data/voice-agent.db` | `vela-server` | Không đổi |
| `data/orchestrator-store/orchestrator.db` | `orchestrator` | Schema mới. Gồm cả task, followup, schedule. Owner lock duy nhất là `orchestrator-store/owner.lock` |
| `data/wiki-vault/.wiki/wiki.sqlite` | `wiki` | Index, schema mới. Build lại được từ vault bất kỳ lúc nào. Tên file khác `index.sqlite` của `llm-wiki-rs` để hai engine không đụng nhau trong lúc chuyển đổi (§7) |
| `data/wiki-vault/.wiki/ledger.sqlite` | `wiki` | Ledger ingest. **Không** build lại được từ vault, nên không bao giờ bị xóa khi rebuild index |

`.wiki/` nằm trong `.gitignore` của vault, nên ledger chỉ có trên máy chạy server, không đi theo git sync. Điều này đúng ý đồ: chỉ server chạy auto-flow.

**Xóa trước khi triển khai** (dừng server, xóa, rồi mới chạy bản mới ở bước 5 của §7): `data/tasks-store/` (gồm `tasks.db`, `tasks.owner.lock`), toàn bộ `data/orchestrator-store/` cũ (gồm `orchestrator.db`, `owner.lock`, `jobs/`, `wiki/`; hai thư mục sau còn sót từ bản dual-flow, lần ghi cuối 21/10) và `data/wiki-vault/.wiki/index.sqlite`. File `data/voice_agent.db` (dấu gạch dưới) không có code nào trỏ tới: kiểm tra rồi xóa cùng lúc. Vì DB cũ đã bị xóa, migrator mới luôn bắt đầu từ file trống.

### 3.2 Quan hệ wiki – orchestrator

Hai crate không import nhau. Mọi chỗ nối do server điều phối:

| Chỗ nối | Ai giữ | Cách làm |
|---|---|---|
| Agent gọi tool wiki | Server | Bọc `wiki.tools()` thành `HostTool` rồi đăng ký vào orchestrator |
| Auto-flow ingest | Server | Đọc `wiki.ledger()` để biết source nào chờ ingest, gọi `orch.tasks().create(...)` với agent ingestor, nghe `orch.subscribe()` để biết Task xong, rồi cập nhật ledger |
| Chờ video xong mới ingest | Server + `wiki.ledger()` | Pipeline media của server ghi trạng thái "deferred" vào ledger của wiki |
| Liên kết tài liệu trong Task/Schedule | Orchestrator lưu, server diễn giải | Đổi `related_wiki_links` thành `references: Vec<String>`. Orchestrator coi đó là chuỗi mờ, không kiểm tra hay resolve. Tool schema phía server có thể giữ tên `related_wiki_links` cho prompt |
| Chuẩn hóa link media khi hiển thị message | Server | Làm ở tầng projection Admin (thay `normalize_media_markdown_links` trong view của flow) |
| `slugify` | `wiki` | Server gọi `wiki::slugify` khi cần |

Những ràng buộc ngầm còn lại, đều do server giữ:

1. **Hai store phải nhất quán với nhau.** Ledger nằm trong `ledger.sqlite`, Task nằm trong `orchestrator.db`, và không có transaction chung. Server phải:
   - Ghi `task_id` vào entry ledger khi tạo Task ingest, và dùng đường dẫn source làm khóa idempotent để không tạo trùng Task.
   - Khi khởi động, đối chiếu các entry ledger đang "in_progress" với trạng thái Task: Task đã xong thì cập nhật ledger, Task không còn thì đặt lại thành pending.
2. **Tên tool.** Prompt của agent ingestor/curator (ở server) phụ thuộc vào tên tool trong catalog `wiki`. Đây là thỏa thuận giữa server và wiki, không liên quan đến orchestrator.

### 3.3 Quy tắc seam

Mỗi phụ thuộc được phân loại. Loại phụ thuộc quyết định nó nằm trong crate hay đi qua một port do server cắm adapter.

**`orchestrator`**

| Phụ thuộc | Loại | Cách xử lý |
|---|---|---|
| SQLite `orchestrator.db`, file artifact | Local-substitutable (tempdir, SQLite in-memory) | Nằm trong crate. Server chỉ đưa đường dẫn thư mục |
| Gọi LLM | True external | Port `ModelGateway`. Adapter: `providers/llm` của server và gateway giả trong `test-support` |
| Tool nghiệp vụ | Server sở hữu | Port `HostTool`, nhiều adapter |
| Đồng hồ thực (cron, due time của schedule) | External (wall clock) | Port `Clock`. Adapter: đồng hồ hệ thống và đồng hồ giả trong `test-support`. Cần port vì cron tính theo `Utc::now`, mà `tokio::time::pause` không điều khiển được |
| Timeout, chờ, interval | In-process | Không cần port; test dùng `tokio::time::pause` |
| Tác vụ nền | Chạy trên runtime tokio của host | Supervisor và vòng scheduler do crate spawn; `build()` khởi động, `shutdown()` dừng và join |

**`wiki`**

| Phụ thuộc | Loại | Cách xử lý |
|---|---|---|
| Vault Markdown, `wiki.sqlite`, `ledger.sqlite` | Local-substitutable | Nằm trong crate |
| Embedder | External | Port `EmbeddingProvider`. Adapter: `LocalNgramEmbedder` và adapter model của server |
| Reranker | — | Bỏ `RerankProvider`: hiện không có adapter nào. Thêm lại khi có reranker thật |
| Logic sync: phát hiện thay đổi vault, merge Markdown khi xung đột | In-process | Nằm trong crate (từ wiki-core `vault/changes.rs`, `sync/merge.rs`) |
| Chạy `git`, deploy key, remote, kill process tree | True external | **Chuyển về server**, vào module có sẵn `app/wiki_sync/` (đã giữ lịch sync và trạng thái). Lấy từ wiki-core `sync/git.rs` và phần điều phối của `sync/mod.rs` |

**Crate không được có:**

- Đọc config file hay biến môi trường. Mọi cấu hình đi qua struct config do server tạo.
- Biết HTTP/axum, device, provider, Admin UI.
- Prompt agent sản phẩm.
- Spawn process. `orchestrator` không bật tokio feature `process`; `wiki` không gọi `Command`.
- Tự cấu hình logging. Chỉ dùng macro `tracing`.
- Seam chỉ có một adapter. Port chỉ được thêm khi có ít nhất hai adapter (thường là server và test).

**Scheduler:** chọn để crate tự spawn vòng scheduler (B1). Phương án server tự lái bằng `next_due()` / `fire_due(now)` (B2) bị bỏ, vì chỉ có một cách lái scheduler: tách ra chỉ thêm lớp gián tiếp, và server phải biết thêm một ràng buộc thứ tự. Xem xét lại nếu server cần gom mọi timer về một chỗ.

**Interface server thấy:**

```rust
// orchestrator
let orch = Orchestrator::builder(OrchestratorConfig::new(store_dir))
    .gateway(server_gateway)      // port: LLM
    .clock(SystemClock)           // port: đồng hồ thực
    .agents(agents)               // dữ liệu, server soạn
    .host_tools(server_tools)     // port: tool
    .build()
    .await?;
// orch.tasks(), orch.schedules(), orch.subscribe(), orch.shutdown()

// wiki: embedder phải có trước khi mở index, vì open có thể sync vector
let wiki = Wiki::builder(WikiConfig::new(vault_dir))
    .embedder(server_embedder)    // port: embedding
    .open()?;
// wiki.files(), search(), graph(), maintain(), ledger(), tools(), sync_logic()
```

## 4. Crate `orchestrator`

### 4.1 Module

| Module | Trách nhiệm | Lấy từ |
|---|---|---|
| `agent` | `AgentDefinition`, registry, mode | agent `agent.rs` |
| `model` | Trait `ModelGateway` (request, response, stream, usage). Không có code của vendor | agent `gateway/` (chỉ phần kiểu dữ liệu) |
| `tool` | Hợp đồng `HostTool`, `ToolContext`, operation dài hạn | agent `tool.rs` |
| `skill` | Quét và nạp skill | agent `skill.rs` |
| `run` | Supervisor, executor tool loop, subagent, compaction, prompt builder, cancel/shutdown | agent `supervisor`, `executor/`, `subagent/`, `compaction`, `runtime/` |
| `artifact` | Artifact store local | agent `artifact/` |
| `task` | Task, followup, schedule (one-shot + cron), scheduler, recipe, port `Clock` | flow `manager/`, `runtime/scheduler`, `recipe.rs` |
| `task::tools` | Tool task/reminder cho cả voice (JSON thô) và `HostTool` | flow `tools/catalog`, `voice_handler`, `host_adapter` |
| `store` | **Một** SQLite DB, một migrator, một owner lock | agent `store/` + flow `store/` |
| `feed` | Sự kiện commit, `subscribe`, `snapshot` | agent `feed/` + flow `event_bus` |

### 4.2 Thay đổi chính

- **Một runtime, một bước khởi tạo.** Bỏ khởi tạo hai pha `TaskManager::prepare` → `with_orchestrator` → `start`, vốn chỉ tồn tại vì Task và Orchestrator nằm ở hai crate và cần nhau. API mới:

  ```rust
  let orch = Orchestrator::builder(config)
      .gateway(gateway)          // server cài ModelGateway
      .agents(agents)
      .host_tools(tools)
      .build()
      .await?;
  orch.tasks().create(CreateTask::new(title, instructions)).await?;
  orch.schedules().create(...).await?;
  ```

  Tool task/reminder tự đăng ký cho agent được cấp quyền, không cần host chuyển qua lại.
- **Một DB `orchestrator.db`.** Gồm các bảng `sessions`, `runs`, `messages`, `tool_invocations`, `tool_operations`, `llm_attempts`, `artifacts`, `tasks`, `task_followups`, `schedules`. Schema chỉ có một migration `0001`. `tasks.session_id` là khóa ngoại thật. Tạo Task và submit turn đầu chạy trong cùng một transaction, nên không cần reconcile giữa hai DB.
- **Bỏ nhiều Flow.** Bỏ `flow_id`, `register_flow`, `TargetAgent` theo flow. Mỗi Task chỉ trỏ tới một root agent.
- **Bỏ crate `llm`.** Orchestrator chỉ định nghĩa `ModelGateway`. Server cài trait này bằng `providers/llm`, đúng quy tắc "vendor chỉ ở translator wire format". `CustomModelExecutor`, `LlmBackend::OpenAi*` và `ProviderAuth` rời khỏi API của orchestrator.
- **Bỏ khỏi API public:** helper HTML, toàn bộ tool media/youtube/pdf/web, các hằng prompt, `WikiAutoFlowBinding`, kiểu ledger `collection_items`, `deferred_wiki_ingest`, `source_ingest_attempts`.
- Feature `test-support` (gateway giả, đồng hồ giả, fault hook) giữ lại cho test của server.

## 5. Crate `wiki`

### 5.1 Module

| Module | Trách nhiệm | Lấy từ |
|---|---|---|
| `vault` | Đọc, ghi, di chuyển, xóa file, chống path traversal, cây thư mục, layout `sources/` + `wiki/` | llm-wiki `fs/` + wiki-core `vault/` |
| `markdown` | Parse, frontmatter, wikilink, chunk | llm-wiki `markdown/` |
| `index` | Schema SQLite (`wiki.sqlite`), đồng bộ index, FTS, vector, filter metadata, RRF | llm-wiki `db/`, `search/` |
| `graph` | Backlink, outgoing, orphan, dữ liệu graph | llm-wiki `graph/` |
| `maintain` | Lập kế hoạch ingest, lint, `index.md`, `log.md`, template | llm-wiki `wiki/` |
| `ledger` | Trạng thái ingest của từng source (thay ba bảng ledger của flow), lưu ở file riêng `ledger.sqlite` | flow `store` (phần wiki) |
| `sync` | Logic sync: phát hiện thay đổi vault, merge Markdown khi xung đột. Không chạy `git` (§3.3) | wiki-core `vault/changes.rs`, `sync/merge.rs` |
| `tools` | Catalog tool duy nhất: JSON Schema, dispatch, `Access`/`Policy`, timeout, cancel, giới hạn đồng thời, cắt kết quả dài. Không phụ thuộc orchestrator hay rmcp | llm-wiki `tools/` + wiki-mcp `host`, `dispatch`, `schema`, `paths`, `tree`, `result` |
| `bin/wiki-mcp.rs` | Binary MCP stdio, chỉ build khi bật feature `mcp` | wiki-mcp `src/bin/` |

### 5.2 API

Thay `WikiEngine` (51 hàm) bằng một facade mỏng chia thành các handle theo nhóm:

```rust
let wiki = Wiki::builder(WikiConfig::new(root)).embedder(embedder).open()?;
wiki.files().write("wiki/rust.md", body)?;
wiki.search().hybrid(&query)?;
wiki.graph().backlinks("wiki/rust.md")?;
wiki.maintain().lint()?;
wiki.ledger().pending_sources()?;
wiki.tools().definitions();
wiki.sync_logic().changes_since(&snapshot)?;   // server tự chạy git
```

- Giữ `rusqlite`, vì index dùng scalar function tự đăng ký (`db/schema.rs`) mà sqlx không hỗ trợ. API đồng bộ; caller async gọi qua `spawn_blocking`.
- Index nằm ở `<root>/.wiki/wiki.sqlite` và có thể build lại từ vault bất kỳ lúc nào. Ledger nằm ở `<root>/.wiki/ledger.sqlite`; rebuild index không đụng tới file này. Bỏ bảng `llm_cache` vì không có code nào đọc nó.
- Prompt của wiki (~2.1k dòng trong `prompts/`) chuyển về server, cạnh các agent dùng chúng (curator, ingestor, researcher).
- Bỏ dev-dependency `orchestrator-agent 0.2.0`.

### 5.3 Catalog tool hợp nhất

- Mỗi tool chỉ có một định nghĩa và một implementation. `wiki.tools()` trả về catalog. Agent (qua server) và MCP dùng chung catalog này.
- Catalog là hợp của hai bộ cũ, tên giữ nguyên để prompt và [client-agent-wiki-kit](knowledge/client-agent-wiki-kit/) dùng lại được:
  - Đọc: `wiki_tree`, `wiki_get`, `wiki_multi_get`, `wiki_query`, `wiki_graph_neighbors`, `wiki_metadata`, `wiki_status`, `wiki_docid`, `wiki_rel_path`, `wiki_scoped_path`, `wiki_log`, `wiki_schema`, `wiki_markdown_body`, `wiki_lint`.
  - Ghi (chỉ khi `Access::ReadWrite`): `wiki_write_file`, `wiki_patch_file`, `wiki_delete_file`, `wiki_ingest_source`, `wiki_file_synthesis`.
- Có 4 tool trước đây chỉ agent thấy (`wiki_lint`, `wiki_log`, `wiki_schema`, `wiki_markdown_body`). Theo mặc định, `Policy` của MCP **ẩn** 4 tool này để client MCP không đổi hành vi. Bật lại sau nếu cần.
- Khi hai bản cũ của cùng một tool khác nhau về schema hay hành vi, chọn một bản và ghi lại trong test của tool đó. Bản MCP được ưu tiên, vì client bên ngoài đang dựa vào nó. Mỗi lần chọn bản MCP thay cho bản agent, rà lại prompt của agent ingestor/curator/researcher đang dùng tool đó và sửa theo schema mới.

### 5.4 Feature và binary

```toml
[features]
mcp = ["dep:rmcp", "dep:tokio-util"]

[[bin]]
name = "wiki-mcp"
path = "src/bin/wiki-mcp.rs"
required-features = ["mcp"]
```

- Build mặc định (server dùng) không kéo phần server/stdio của rmcp.
- Cài binary: `cargo install --path crates/wiki --features mcp`.
- Test stdio (`crates/wiki-mcp/tests/stdio.rs`) chuyển sang `crates/wiki/tests/mcp_stdio.rs`, khai `required-features = ["mcp"]` trong `[[test]]`.

## 6. Phần chuyển về `vela-server`

Đích đến là `services/task_flow/`, chia submodule theo quy tắc file ngắn:

- `tools/media/` (TTS, ASR, image, video, concat), `tools/web/`, `tools/youtube/`, `tools/pdf/`, `tools/report/`. Trait backend media có thể bỏ: server gọi thẳng `providers/*` thay vì cài `*Backend` của lib.
- `tools/wiki.rs`: bọc `wiki.tools()` thành `HostTool` (thay `WikiEngineBridgeTool` của flow).
- Đối chiếu ledger ↔ Task khi khởi động (§3.2), đặt trong `autoflow/`.
- `prompts/`: prompt agent sản phẩm từ flow và từ llm-wiki.
- `autoflow/`: watcher và vòng auto-flow (flow `runtime/autoflow.rs`, `watcher.rs`), ghép với `sources_watch.rs` đang có.
- `model_gateway.rs`: cài `orchestrator::ModelGateway` bằng `providers/llm`.

Ngoài `services/task_flow/`, sửa hai module đã có:

- `src/tools/knowledge_mcp/`: đổi từ `wiki_mcp::ToolHost` sang `wiki::tools`. Phần token và settings MCP vẫn ở server.
- `src/app/wiki_sync/` (đã giữ lịch sync và trạng thái): thêm phần chạy `git` (fetch, commit, push), deploy key, kill process tree; gọi logic merge và phát hiện thay đổi của `wiki`. `mod.rs` đang có ~340 dòng, nên phần git đặt ở submodule riêng (ví dụ `git.rs`).

Ghi nhận để làm sau, ngoài phạm vi: helper HTML của flow trùng một phần với `crates/web-crawl/markup`.

## 7. Lộ trình

Server giữ nguyên các crate trên crates.io cho tới bước 4, nên mỗi bước đều merge được riêng.

1. **Khung crate.** Tạo `crates/orchestrator`, `crates/wiki` (edition 2024, `publish = false`) và thêm vào workspace.
   → kiểm tra: `scripts/agent-test.sh` build được workspace.
2. **`wiki`.** Viết lại theo §5, chuyển test của llm-wiki-rs, wiki-core và wiki-mcp sang làm spec hành vi. Hợp nhất catalog tool (§5.3), chuyển binary `wiki-mcp` vào sau feature `mcp` (§5.4). Chuyển phần chạy `git` của sync về `vela-server/src/app/wiki_sync/` (§3.3). Đổi các chỗ server đang dùng `wiki-core`/`wiki-mcp` (Admin knowledge, `tools/knowledge_mcp`, `app/wiki_sync`) sang crate mới, xóa `crates/wiki-core` và `crates/wiki-mcp` khỏi workspace.
   Trong bước 2–4, `orchestrator-flow` vẫn dùng `llm-wiki-rs` cho tool wiki của agent và auto-flow, với index `.wiki/index.sqlite` và ledger trong `tasks.db`. Crate `wiki` dùng `.wiki/wiki.sqlite` nên hai engine không đụng file của nhau; cả hai cùng đọc vault và tự đồng bộ index từ file Markdown. `wiki.ledger()` chưa được server dùng cho tới bước 5.
   → kiểm tra: test của `wiki` (cả khi bật `--features mcp`) và test wiki/knowledge MCP của `vela-server` đều xanh; chạy binary `wiki-mcp` qua stdio, `list_tools` ra đúng danh sách tool như trước.
3. **`orchestrator`: phần agent.** Viết `model`, `tool`, `skill`, `run`, `artifact`, `store`, `feed`. Chuyển các test tích hợp của orchestrator-agent (crash recovery, cancel, subagent, compaction).
   → kiểm tra: test của `orchestrator` xanh.
4. **`orchestrator`: phần task.** Thêm `task`, `task::tools` trên cùng DB. Chuyển test của flow, trừ test tool media/web.
   → kiểm tra: test của `orchestrator` xanh.
5. **Server.** Chuyển tool, prompt, auto-flow, gateway về server (§6). Đổi `services/task_flow` sang API mới, bỏ `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow` khỏi `Cargo.toml`. Server không có code xử lý store cũ.
   → kiểm tra: toàn bộ test workspace xanh.
   → triển khai: dừng server, xóa các file DB cũ theo §3.1, rồi chạy bản mới; tạo Task, reminder, ingest một source.
6. **Dọn dẹp.** Viết ADR mới thay phần thư viện của ADR 0127. Sửa mục "Library crates" trong `AGENTS.md`. Ghi chú "đã chuyển" ở README các repo `libs/`. Gỡ các worktree `-task-recipes-integration`.

## 8. Rủi ro

- **Khối lượng lớn:** khoảng 52k dòng src và 25k dòng test. Rủi ro nằm ở việc làm mất các hành vi đã được test (crash recovery, owner lock, cancel cha → con). Test cũ phải được chuyển trước, sau đó mới xóa code cũ.
- **Gateway:** server phải cài lại phần stream, tool call và đếm usage mà crate `llm` đang lo cho OpenAI và các backend tương thích OpenAI.
- **Quy tắc file:** code chuyển sang phải theo `AGENTS.md`: mỗi file dưới ~300 dòng, test để ở file riêng (hiện có 10 file trong các lib đang viết `mod tests { }` inline).
- **Dữ liệu:** trước bước 5, cần kiểm tra lại giả định ở §2 rằng vault Markdown được giữ nguyên.
- **Mất dữ liệu người dùng thấy được:** xóa agent store và `tasks.db` làm mất reminder và schedule cron đang chờ, lịch sử session trên Admin, cùng trạng thái ingest (auto-flow sẽ coi mọi source là chưa ingest). Trước khi xóa, liệt kê các schedule còn hiệu lực để tạo lại bằng tay nếu cần.
