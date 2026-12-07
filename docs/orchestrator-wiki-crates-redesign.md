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
3. Tool nghiệp vụ (media, web, youtube, pdf), prompt agent sản phẩm, vòng auto-flow **và ledger của auto-flow** chuyển về `vela-server` (§3.2).
4. `wiki` gộp `llm-wiki-rs`, `crates/wiki-core` và `crates/wiki-mcp`. Hai bộ tool wiki hợp nhất thành một catalog. Binary `wiki-mcp` nằm trong crate `wiki`, sau feature `mcp`. Điều phối sync vẫn nằm trong `wiki`; chỉ việc chạy process `git` đi qua port `VaultRemote` do server cài (§3.3). Xóa `wiki-core` và `wiki-mcp` sau khi chuyển xong. Workspace còn 4 crate: `vela-server`, `orchestrator`, `wiki`, `web-crawl`.
5. Hai crate chỉ là logic xử lý: không biết gì về server, không nói chuyện với thế giới bên ngoài. Mỗi crate vẫn giữ storage riêng của mình. Quy tắc cụ thể ở §3.3.

Giả định cần xác nhận: "bỏ dữ liệu cũ" **không** bao gồm các file Markdown trong vault (`sources/`, `wiki/`, `SCHEMA.md`). Vault là dữ liệu gốc của người dùng, mở được bằng Obsidian; index được build lại từ vault.

## 3. Kiến trúc đích

```text
vela-server ──► orchestrator
     │
     └────────► wiki   (lib; binary wiki-mcp khi bật feature `mcp`)
```

- `orchestrator` và `wiki` **không phụ thuộc lẫn nhau**. Server là nơi ghép: nó bọc tool của wiki thành `HostTool` và chạy auto-flow bằng API Task của orchestrator cùng ledger của chính server.
- Binary `wiki-mcp` chỉ cần `wiki`, không phải biên dịch runtime agent, sqlx hay gateway LLM.

### 3.1 File DB sau khi đổi

| File | Chủ sở hữu | Ghi chú |
|---|---|---|
| `data/voice-agent.db` | `vela-server` | Thêm hai bảng ledger auto-flow (migration mới của server): `collection_items` (trạng thái từng video của playlist) và `deferred_wiki_ingest` (lựa chọn của người vận hành: giữ một source ngoài auto-flow) |
| `data/orchestrator-store/orchestrator.db` | `orchestrator` | Schema mới. Gồm cả task, followup, schedule. Owner lock duy nhất là `orchestrator-store/owner.lock` |
| `data/wiki-vault/.wiki/wiki.sqlite` | `wiki` | Index, schema mới. Build lại được từ vault bất kỳ lúc nào. Tên file khác `index.sqlite` của `llm-wiki-rs` để hai engine không đụng nhau trong lúc chuyển đổi (§7) |

Bảng `source_ingest_attempts` của flow không chuyển sang đâu cả: số lần thử ingest một source được đếm từ các Task có cùng `dedupe_key` (§3.2, §4.2).

**Xóa trước khi triển khai** (dừng server, xóa, rồi mới chạy bản mới ở bước 5 của §7): `data/tasks-store/` (gồm `tasks.db`, `tasks.owner.lock`), toàn bộ `data/orchestrator-store/` cũ (gồm `orchestrator.db`, `owner.lock`, `jobs/`, `wiki/`; hai thư mục sau còn sót từ bản dual-flow, lần ghi cuối 21/10) và `data/wiki-vault/.wiki/index.sqlite`. File `data/voice_agent.db` (dấu gạch dưới) không có code nào trỏ tới: kiểm tra rồi xóa cùng lúc. Vì DB cũ đã bị xóa, migrator mới luôn bắt đầu từ file trống.

### 3.2 Quan hệ wiki – orchestrator

Hai crate không import nhau. Mọi chỗ nối do server điều phối:

| Chỗ nối | Ai giữ | Cách làm |
|---|---|---|
| Agent gọi tool wiki | Server | Bọc `wiki.tools()` thành `HostTool` rồi đăng ký vào orchestrator |
| Auto-flow ingest | Server | Liệt kê source trong vault (`wiki.files()`), bỏ các source bị deferred, gọi `orch.tasks().create(CreateTask { dedupe_key: Some("ingest:<đường dẫn source>"), .. })` với agent ingestor. Source đã ingest = có Task thành công cùng `dedupe_key`; số lần thử = số Task thất bại cùng `dedupe_key` |
| Chờ video xong mới ingest | Server | Pipeline media ghi `deferred_wiki_ingest` trong `voice-agent.db` |
| Liên kết tài liệu trong Task/Schedule | Orchestrator lưu, server diễn giải | Đổi `related_wiki_links` thành `references: Vec<String>`. Orchestrator coi đó là chuỗi mờ, không kiểm tra hay resolve. Tool schema phía server có thể giữ tên `related_wiki_links` cho prompt |
| Chuẩn hóa link media khi hiển thị message | Server | Làm ở tầng projection Admin (thay `normalize_media_markdown_links` trong view của flow) |
| `slugify` | `wiki` | Server gọi `wiki::slugify` khi cần |

Những ràng buộc ngầm còn lại, đều do server giữ:

1. **Không có trạng thái ingest nằm ở hai store.** Trạng thái "đang ingest / đã ingest / đã thử N lần" chỉ có trong `orchestrator.db`, dưới dạng Task mang `dedupe_key`. Ledger của server chỉ giữ những gì Task không biết (playlist, lựa chọn deferred) và không lưu `task_id`, nên không cần đối chiếu khi khởi động. Tạo trùng Task bị chặn trong orchestrator bằng ràng buộc unique của `dedupe_key` trên Task chưa kết thúc (§4.2).
2. **Tên tool.** Prompt của agent ingestor/curator (ở server) phụ thuộc vào tên tool trong catalog `wiki`. Đây là thỏa thuận giữa server và wiki, không liên quan đến orchestrator.

### 3.3 Quy tắc seam

Mỗi phụ thuộc được phân loại. Loại phụ thuộc quyết định nó nằm trong crate hay đi qua một port do server cắm adapter.

**`orchestrator`**

| Phụ thuộc | Loại | Cách xử lý |
|---|---|---|
| SQLite `orchestrator.db`, file artifact | Local-substitutable (tempdir, SQLite in-memory) | Nằm trong crate. Server chỉ đưa đường dẫn thư mục |
| Gọi LLM | True external | Port `ModelGateway`. Adapter: `providers/llm` của server và gateway giả trong `test-support` |
| Tool nghiệp vụ | Server sở hữu | Port `HostTool`, nhiều adapter |
| Đồng hồ thực (cron, due time của schedule) | External (wall clock) | Port `Clock`. Adapter: đồng hồ hệ thống (mặc định, server không phải cắm) và đồng hồ giả trong `test-support`. Cần port vì cron tính theo `Utc::now`, mà `tokio::time::pause` không điều khiển được |
| Timeout, chờ, interval | In-process | Không cần port; test dùng `tokio::time::pause` |
| Tác vụ nền | Chạy trên runtime tokio của host | Supervisor và vòng scheduler do crate spawn; `build()` khởi động, `shutdown()` dừng và join |

**`wiki`**

| Phụ thuộc | Loại | Cách xử lý |
|---|---|---|
| Vault Markdown, `wiki.sqlite` | Local-substitutable | Nằm trong crate |
| Embedder | External | Port `EmbeddingProvider`. Adapter: `LocalNgramEmbedder` và adapter model của server |
| Reranker | — | Bỏ `RerankProvider`: hiện không có adapter nào. Thêm lại khi có reranker thật |
| Sync: thứ tự fetch → phát hiện thay đổi → merge Markdown khi xung đột → commit → push, trạng thái, phân loại lỗi | In-process | Nằm trong crate (từ wiki-core `sync/mod.rs`, `sync/merge.rs`, `vault/changes.rs`). Server chỉ gọi `wiki.sync().run()` như `VaultSync::sync_now()` hiện nay |
| Chạy `git`, deploy key, remote, kill process tree | True external | Port `VaultRemote` (fetch, commit, push, đọc branch/remote). Adapter: process `git` của server (từ wiki-core `sync/git.rs`, đặt ở `app/wiki_sync/git.rs`) và remote giả trong `test-support` (thư mục bare trong tempdir hoặc bản ghi lệnh) |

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
    .agents(agents)               // dữ liệu, server soạn
    .host_tools(server_tools)     // port: tool
    .build()                      // Clock mặc định là đồng hồ hệ thống; test gọi .clock(FakeClock)
    .await?;
// orch.tasks(), schedules(), sessions(), operations(), artifacts(), skills(), subscribe(), shutdown()

let wiki = Wiki::builder(WikiConfig::new(vault_dir))
    .embedder(server_embedder)    // port: embedding
    .remote(server_git_remote)    // port: git; bỏ qua thì sync bị tắt
    .open()?;                     // chỉ mở vault và index, không gọi embedder
// wiki.files(), search(), graph(), maintain(), tools(), sync()
```

**Bề mặt orchestrator mà server cần** (lấy từ các chỗ server đang gọi `orchestrator-agent` và `orchestrator-flow`). Đây là interface đầy đủ; thứ gì không có trong bảng thì để `pub(crate)`.

| Handle / kiểu | Server dùng để | Thay cho |
|---|---|---|
| `tasks()` | Tạo (có `dedupe_key`), get, list theo filter, cancel; dùng cho voice tool, Admin và auto-flow | `TaskManager::create_task`, `get_task_any_scope`, `list_all_tasks` |
| `schedules()` | Reminder, cron | API schedule của `TaskManager` |
| `sessions()` | Tạo session cho job Admin, đánh dấu session từ xa đã xóa, đọc `RunSummary`/`RunStatus` cho Admin | `create_session`, `mark_remote_session_deleted` |
| `operations()` | Liệt kê và cập nhật tool chạy dài (`ToolOperation`, `OperationUpdate`), muse gateway dùng nhiều | `list_tool_operations` |
| `artifacts()` | Đưa file đầu vào (`ArtifactInput`) và đọc artifact ra Admin | API artifact của agent |
| `skills()` | Quét, kiểm tra id, đọc `SkillDocument` | `SkillDocument`, `valid_skill_id` |
| `subscribe()`, `snapshot()` | Feed Task/run cho Admin và auto-flow | `TaskManager::subscribe`, feed của agent |
| Kiểu dữ liệu | `AgentDefinition`, `AgentMode`, `ReasoningEffort`, `RequestLimits`, `CallerContext`, `ToolContext`/`ToolOutcome`/`ToolError`, `ModelMessage`/`ModelToolCall` (qua `ModelGateway`), `RecipeMetadata` | Giữ nguyên vai trò |

Bỏ khỏi bề mặt: `LlmBackend`, `LlmProviderConfig`, `ProviderAuth` (sang `providers/llm`), backend media/ASR/TTS, `HtmlWorkspace`/`HtmlTool` (sang server), `wiki_engine()`, `deferred_wiki_ingest_video_ids()`, `resume_wiki_ingest_for_video()` (ledger chuyển về server).

### 3.4 Quản lý prompt

Prompt sản phẩm thuộc server; hai crate chỉ giữ phần prompt thuộc runtime của chúng.

| Phần | Chủ sở hữu | Cách làm |
|---|---|---|
| Prompt mặc định của agent (daily_root, wiki_root, ingestor, curator, researcher, media…) | Server | File `crates/vela-server/prompts/<agent_id>.md`, nhúng bằng `include_str!` như `builtin-skills/`. Thay các hằng `*_PROMPT` của flow, llm-wiki và `CLOUD_WORKER_PROMPT` trong `workspace_seed.rs` |
| Bản sửa của Admin và bước ghép (`<active_subagents>`, `<required_job_skills>`, routing của daily_root) | Server | Giữ nguyên trong `services/task_flow/agent_settings/` |
| Base instructions có version, khung ghép base → agent → `<available_skills>` | `orchestrator` | Giữ trong module `run` (prompt builder) |
| Quét và nạp skill | `orchestrator` (module `skill`) | Nội dung skill vẫn ở `builtin-skills/` của server |
| Mẫu `SCHEMA.md` của vault (`templates.rs`) | `wiki` | Không phải prompt; thuộc khởi tạo vault, nằm trong `maintain` |

**Truyền prompt cho orchestrator bằng chuỗi, không qua file.** `AgentDefinition::with_instructions(String)` thay `with_prompt_path`. Server đưa thẳng chuỗi đã ghép khi build; orchestrator không đọc `prompts_dir`. Như vậy bỏ được ràng buộc "ghi file xong mới được `build()`" và test không cần thư mục tạm. Server có thể vẫn ghi `prompts_dir/<agent_id>.md` để người vận hành xem prompt thực tế, nhưng file đó chỉ để đọc và orchestrator không dùng nó.

**Bản mặc định cũ mà Admin đã lưu.** Settings agent của Admin không nằm trong các DB bị xóa (§3.1), nên vẫn có thể chứa bản sao nguyên văn của prompt mặc định cũ (tên tool cũ). Giữ cơ chế đang có trong `persistence.rs` (bỏ override trùng hash một bản mặc định cũ), và ở bước 5 của §7 thêm hash của các prompt mặc định hiện tại trong lib vào danh sách đó. Từ sau bước 5, prompt cùng repo với code nên danh sách hash chỉ được cập nhật trong cùng commit đổi prompt mặc định, không phải khớp theo commit của repo khác.

**Test thỏa thuận tên tool (§3.2, ràng buộc 2).** Một test ở server quét các file trong `prompts/` và builtin skill: mọi tên `wiki_*` được nhắc tới phải có trong `wiki.tools().definitions()`, mọi tên tool task phải có trong `task::tools`. Test này bắt lỗi khi hợp nhất catalog (§5.3) làm đổi tên tool.

## 4. Crate `orchestrator`

### 4.1 Module

| Module | Trách nhiệm | Lấy từ |
|---|---|---|
| `agent` | `AgentDefinition` (instructions là chuỗi, §3.4), registry, mode | agent `agent.rs` |
| `model` | Trait `ModelGateway` (request, response, stream, usage). Không có code của vendor | agent `gateway/` (chỉ phần kiểu dữ liệu) |
| `tool` | Hợp đồng `HostTool`, `ToolContext`, operation dài hạn | agent `tool.rs` |
| `skill` | Quét và nạp skill | agent `skill.rs` |
| `run` | Supervisor, executor tool loop, subagent, compaction, prompt builder (gồm base instructions), cancel/shutdown | agent `supervisor`, `executor/`, `subagent/`, `compaction`, `runtime/` |
| `artifact` | Artifact store local | agent `artifact/` |
| `task` | Task, followup, schedule (one-shot + cron), scheduler, recipe, port `Clock` | flow `manager/`, `runtime/scheduler`, `recipe.rs` |
| `task::tools` | Catalog tool task/reminder: `definitions()` và `call_raw(scope, name, json)`. Agent dùng qua `HostTool`; kênh voice của server là một caller khác của `call_raw`, crate không biết "voice" hay device | flow `tools/catalog`, `voice_handler`, `host_adapter` |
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

  Tool task/reminder tự đăng ký cho agent được cấp quyền, không cần host chuyển qua lại. `Clock` không cần cắm: mặc định là đồng hồ hệ thống.
- **`dedupe_key` cho Task.** `CreateTask` có trường `dedupe_key: Option<String>`, unique trên các Task chưa kết thúc. Tạo Task với key đang có Task chạy thì trả về Task đó thay vì tạo mới. `TaskFilter` lọc được theo key để caller đếm Task thành công/thất bại. Orchestrator coi key là chuỗi mờ. Đây là thứ thay cho ledger `source_ingest_attempts` và bước đối chiếu ledger ↔ Task (§3.2).
- **Một DB `orchestrator.db`.** Gồm các bảng `sessions`, `runs`, `messages`, `tool_invocations`, `tool_operations`, `llm_attempts`, `artifacts`, `tasks` (có cột `dedupe_key` với unique index một phần trên Task chưa kết thúc), `task_followups`, `schedules`. Schema chỉ có một migration `0001`. `tasks.session_id` là khóa ngoại thật. Tạo Task và submit turn đầu chạy trong cùng một transaction, nên không cần reconcile giữa hai DB.
- **Bỏ nhiều Flow.** Bỏ `flow_id`, `register_flow`, `TargetAgent` theo flow. Mỗi Task chỉ trỏ tới một root agent.
- **Bỏ crate `llm`.** Orchestrator chỉ định nghĩa `ModelGateway`. Server cài trait này bằng `providers/llm`, đúng quy tắc "vendor chỉ ở translator wire format". `CustomModelExecutor`, `LlmBackend::OpenAi*` và `ProviderAuth` rời khỏi API của orchestrator.
- **Prompt agent là chuỗi.** `AgentDefinition::with_instructions(String)` thay `with_prompt_path`; build không đọc file prompt nào (§3.4). Bỏ tùy chọn `project_instructions` và khối `<project_instructions>`: server không đặt nó ở đâu cả. Thêm lại khi có nhu cầu thật.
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
| `sync` | Điều phối sync (fetch → phát hiện thay đổi → merge Markdown → commit → push), trạng thái, `SyncErrorKind`, port `VaultRemote`. Không chạy process (§3.3) | wiki-core `sync/mod.rs`, `sync/merge.rs`, `sync/types.rs`, `vault/changes.rs` |
| `tools` | Catalog tool duy nhất: JSON Schema, dispatch, `Access`/`Policy`, cancel token, cắt kết quả dài. Timeout và giới hạn đồng thời là chính sách của caller: orchestrator cho agent, binary `wiki-mcp` cho MCP. Không phụ thuộc orchestrator hay rmcp | llm-wiki `tools/` + wiki-mcp `dispatch`, `schema`, `paths`, `tree`, `result` |
| `bin/wiki-mcp.rs` | Binary MCP stdio, chỉ build khi bật feature `mcp`. Giữ timeout và giới hạn đồng thời của MCP | wiki-mcp `src/bin/`, `host` |

### 5.2 API

Thay `WikiEngine` (51 hàm). Chia nhóm thành handle chỉ là đặt tên lại; phần làm module sâu hơn là **giấu các ràng buộc thứ tự mà caller đang phải nhớ**. Hiện Admin knowledge phải tự gọi `rebuild_or_sync_index_md()` sau mỗi lần ghi, và `sync_index()` rồi `embed_pending()` rồi `rebuild_or_sync_index_md()` khi làm mới. Ở API mới:

```rust
let wiki = Wiki::builder(WikiConfig::new(root)).embedder(embedder).remote(remote).open()?;
wiki.files().write("wiki/rust.md", body)?;     // tự cập nhật index và index.md
wiki.search().run(&query, SearchMode::Hybrid)?; // Hybrid | Lex | Vec, một hàm thay ba
wiki.graph().backlinks("wiki/rust.md")?;
wiki.maintain().refresh()?;                    // sync index → embed phần còn thiếu → index.md
wiki.maintain().lint()?;
wiki.tools().definitions();
wiki.sync().run()?;                            // như VaultSync::sync_now()
```

Handle nào cũng có caller thật ở server: `files`, `search`, `graph`, `maintain` cho Admin knowledge, `tools` cho agent và MCP, `sync` cho `app/wiki_sync`. Hàm chỉ catalog tool dùng (docid, scoped path, markdown body…) để `pub(crate)`.

- **Interface của `open()`:** chỉ mở vault, tạo schema nếu trống và đồng bộ index FTS từ file Markdown (không mạng, thời gian tỉ lệ với số file thay đổi). Không gọi embedder; embedder lỗi không làm `open()` thất bại. Vector còn thiếu được embed trong `maintain().refresh()`; tới lúc đó `SearchMode::Vec` và `Hybrid` chỉ trả kết quả trên phần đã có vector.
- Giữ `rusqlite`, vì index dùng scalar function tự đăng ký (`db/schema.rs`) mà sqlx không hỗ trợ. API đồng bộ; caller async gọi qua `spawn_blocking`.
- Index nằm ở `<root>/.wiki/wiki.sqlite` và có thể build lại từ vault bất kỳ lúc nào. Bỏ bảng `llm_cache` vì không có code nào đọc nó.
- `src/prompts/` của llm-wiki-rs (~2.1k dòng) gồm ba loại, xử lý khác nhau:

  | File | Dòng | Thực chất | Xử lý |
  |---|---|---|---|
  | `subagents.rs` | 115 | Prompt agent `wiki_ingestor`, `wiki_curator`; `ROOT_DISPATCHER_PROMPT` và `SOURCE_COLLECTOR_PROMPT` trùng vai trò với bản của flow | Ingestor, curator chuyển thành `crates/vela-server/prompts/*.md` (§3.4); hai bản trùng bỏ |
  | `templates.rs` | 278 | Mẫu `SCHEMA.md` theo domain, server dùng qua `apply_template` | Giữ trong `wiki`, module `maintain` |
  | `ingest.rs`, `query_lint.rs`, `language.rs` | ~1.5k | Hàm dựng prompt và parser cho pipeline LLM bên trong engine; server và flow không gọi, chỉ được re-export | Xóa, không chuyển |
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
- Prompt mặc định: `crates/vela-server/prompts/<agent_id>.md` (cạnh `builtin-skills/`), nhúng bằng `include_str!`; `workspace_seed.rs` và `agent_settings/specs.rs` trỏ tới đó thay cho hằng của lib. `agent_settings` ghép prompt rồi đưa chuỗi vào `AgentDefinition::with_instructions` (§3.4). Thêm test thỏa thuận tên tool.
- `autoflow/`: watcher và vòng auto-flow (flow `runtime/autoflow.rs`, `watcher.rs`), ghép với `sources_watch.rs` đang có. Ledger `collection_items` và `deferred_wiki_ingest` (migration mới trong `voice-agent.db`) đặt ở `autoflow/ledger.rs`. Tạo Task ingest bằng `dedupe_key`, nên không có bước đối chiếu khi khởi động (§3.2).
- `model_gateway.rs`: cài `orchestrator::ModelGateway` bằng `providers/llm`.

Ngoài `services/task_flow/`, sửa hai module đã có:

- `src/tools/knowledge_mcp/`: đổi từ `wiki_mcp::ToolHost` sang `wiki::tools`. Phần token và settings MCP vẫn ở server.
- `src/app/wiki_sync/` (đã giữ lịch sync và trạng thái): thêm `git.rs` cài port `wiki::VaultRemote` bằng process `git` (fetch, commit, push, deploy key, timeout lệnh, kill process tree), từ wiki-core `sync/git.rs`. Lịch sync vẫn gọi một hàm `wiki.sync().run()` như `sync_now()` hiện nay; phần điều phối và merge không chuyển về server. `mod.rs` đang có ~340 dòng nên không thêm logic vào đó.

Ghi nhận để làm sau, ngoài phạm vi: helper HTML của flow trùng một phần với `crates/web-crawl/markup`.

## 7. Lộ trình

Server giữ nguyên các crate trên crates.io cho tới bước 4, nên mỗi bước đều merge được riêng.

1. **Khung crate.** Tạo `crates/orchestrator`, `crates/wiki` (edition 2024, `publish = false`) và thêm vào workspace.
   → kiểm tra: `scripts/agent-test.sh` build được workspace.
2. **`wiki`.** Viết lại theo §5, chuyển test của llm-wiki-rs, wiki-core và wiki-mcp sang làm spec hành vi. Hợp nhất catalog tool (§5.3), chuyển binary `wiki-mcp` vào sau feature `mcp` (§5.4). Cài port `VaultRemote` bằng process `git` ở `vela-server/src/app/wiki_sync/git.rs` (§3.3); test sync của wiki-core chạy trên remote giả trong `test-support`, thêm một test tích hợp ở server với `git` thật. Đổi các chỗ server đang dùng `wiki-core`/`wiki-mcp` (Admin knowledge, `tools/knowledge_mcp`, `app/wiki_sync`) sang crate mới, xóa `crates/wiki-core` và `crates/wiki-mcp` khỏi workspace.
   Trong bước 2–4, `orchestrator-flow` vẫn dùng `llm-wiki-rs` cho tool wiki của agent và auto-flow, với index `.wiki/index.sqlite` và ledger trong `tasks.db`. Crate `wiki` dùng `.wiki/wiki.sqlite` nên hai engine không đụng file của nhau; cả hai cùng đọc vault và tự đồng bộ index từ file Markdown. Ledger auto-flow vẫn nằm trong `tasks.db` cho tới bước 5.
   → kiểm tra: test của `wiki` (cả khi bật `--features mcp`) và test wiki/knowledge MCP của `vela-server` đều xanh; chạy binary `wiki-mcp` qua stdio, `list_tools` ra đúng danh sách tool như trước.
3. **`orchestrator`: phần agent.** Viết `model`, `tool`, `skill`, `run`, `artifact`, `store`, `feed`. Chuyển các test tích hợp của orchestrator-agent (crash recovery, cancel, subagent, compaction).
   → kiểm tra: test của `orchestrator` xanh.
4. **`orchestrator`: phần task.** Thêm `task` (gồm `dedupe_key`), `task::tools` trên cùng DB. Chuyển test của flow, trừ test tool media/web và test ledger.
   → kiểm tra: test của `orchestrator` xanh.
5. **Server.** Chuyển tool, prompt (§3.4), auto-flow, ledger, gateway về server (§6). Trước khi bỏ lib, thêm hash của các prompt mặc định hiện tại vào danh sách bản mặc định cũ trong `persistence.rs`. Đổi `services/task_flow` sang API mới, bỏ `llm-wiki-rs`, `orchestrator-agent`, `orchestrator-flow` khỏi `Cargo.toml`. Server không có code xử lý store cũ.
   → kiểm tra: toàn bộ test workspace xanh.
   → triển khai: dừng server, xóa các file DB cũ theo §3.1, rồi chạy bản mới; tạo Task, reminder, ingest một source.
6. **Dọn dẹp.** Viết ADR mới thay phần thư viện của ADR 0127. Sửa mục "Library crates" trong `AGENTS.md`. Ghi chú "đã chuyển" ở README các repo `libs/`. Gỡ các worktree `-task-recipes-integration`.

## 8. Rủi ro

- **Khối lượng lớn:** khoảng 52k dòng src và 25k dòng test. Rủi ro nằm ở việc làm mất các hành vi đã được test (crash recovery, owner lock, cancel cha → con). Test cũ phải được chuyển trước, sau đó mới xóa code cũ.
- **Gateway:** server phải cài lại phần stream, tool call và đếm usage mà crate `llm` đang lo cho OpenAI và các backend tương thích OpenAI.
- **Quy tắc file:** code chuyển sang phải theo `AGENTS.md`: mỗi file dưới ~300 dòng, test để ở file riêng (hiện có 10 file trong các lib đang viết `mod tests { }` inline).
- **Dữ liệu:** trước bước 5, cần kiểm tra lại giả định ở §2 rằng vault Markdown được giữ nguyên.
- **Mất dữ liệu người dùng thấy được:** xóa agent store và `tasks.db` làm mất reminder và schedule cron đang chờ, lịch sử session trên Admin, cùng trạng thái ingest, playlist và lựa chọn deferred (auto-flow sẽ coi mọi source là chưa ingest). Trước khi xóa, liệt kê các schedule còn hiệu lực để tạo lại bằng tay nếu cần, và xuất danh sách `deferred_wiki_ingest` để ghi lại vào ledger mới của server.
