# Thiết kế lại flow MCP

Ngày: 2026-11-19. Trạng thái: Đã triển khai; spec resolved sau khi full workspace gate PASS ngày 2026-11-19.
Đánh giá gốc: [mcp-flow-design-review.md](mcp-flow-design-review.md). ADR: [ADR 0157](adr/0157-session-tool-catalog-routes-every-tool-call.md). Spec và tickets: [.scratch/mcp-redesign/spec.md](../.scratch/mcp-redesign/spec.md).
Thuật ngữ theo `CONTEXT.md`: Session Tool Catalog, Tool Origin, Tool-round Executor, Tool Execution Budget, External Tool Call, Tool Failure Code.

## 1. Mục tiêu

Bốn thay đổi về hình dạng code, hành vi bên ngoài giữ gần như nguyên vẹn:

1. **Một Session Tool Catalog** quyết định tool nào được liệt kê, tên nào route tới đâu, và xử lý trùng tên giữa các nguồn.
2. **Một cơ chế cho call bất đồng bộ.** Device MCP cũng đi qua `spawn_tool_call`, giống System và External.
3. **Một interface cho lõi MCP phía server.** System MCP và Knowledge MCP cùng implement `ServerToolHost`, dùng được cả trong Voice Session và qua HTTP inbound.
4. **Một quy tắc đặt Tool Failure Code** cho mọi nguồn.

Phần External MCP được làm sâu hơn theo cùng hướng: actor gọi `SessionExternalMcp::call`, client giao thức không còn biết database, và việc nhận External MCP vào phiên có module riêng.

## 2. Kiến trúc đích

```
Admission ─► CatalogBuilder ─► SessionToolCatalog
                                   │ resolve(name) -> ToolRoute
Tool-round Executor ───────────────┤ (tuần tự, cap, Tool Execution Budget)
                                   │ invoke(route) -> Future<ToolOutcome>
                                   ▼
                          spawn_tool_call  (deadline, huỷ, bỏ completion muộn)
         ┌──────────────┬──────────────────┬───────────────────┬───────────────────┐
     Builtin (actor)   Host              External             Device             Disabled{code}
                       ServerToolHost    SessionExternalMcp   DeviceMcpLink
                       ├ SystemMcp         ::call()           (id → oneshot)
                       └ KnowledgeVoiceView

Inbound HTTP:  McpEndpoint<H: ServerToolHost>  +  auth riêng (/mcp/system: JWT + jti, /mcp/knowledge: token/API key)
```

## 3. Session Tool Catalog

```rust
pub(crate) struct SessionToolCatalog { /* definitions: Vec<ToolDefinition>, routes: HashMap<String, ToolRoute> */ }

impl SessionToolCatalog {
    pub fn definitions(&self) -> &[ToolDefinition];
    pub fn resolve(&self, llm_name: &str) -> Option<&ToolRoute>;
    pub fn delivery(&self, routes: &[Option<&ToolRoute>], device: &DeviceDelivery) -> McpResultDelivery;
    pub fn offers_answer_changing_tools(&self) -> bool;
    pub fn with_device_tools(&self, tools: Vec<LlmVisibleTool>) -> Self;
}

pub(crate) enum ToolRoute {
    Builtin(BuiltinTool),
    Host(HostRoute),                          // System MCP, Knowledge (Wiki)
    External { server: usize, tool: usize },
    Device { original_name: String },
    Disabled { code: &'static str },          // builtin đã biết nhưng phiên không được cấp
}

impl ToolRoute {
    /// Quy tắc ép continuation duy nhất; `delivery` cũng dựa vào nó cho builtin và `Disabled`.
    pub fn requires_llm_continuation(&self) -> bool;
}
```

`CatalogBuilder` nhận các nguồn đã admit theo đúng thứ tự hiển thị hiện nay:

1. exit;
2. Task Suite;
3. Reminder;
4. Memory;
5. Wiki;
6. switch template;
7. Device;
8. External;
9. System.

**Quy tắc trùng tên** (một chỗ duy nhất):

- Builtin luôn thắng. Tool của nguồn khác trùng tên builtin không được liệt kê. Quy tắc này giữ nguyên như hiện nay.
- Nếu hai nguồn không phải builtin trùng một tên, **cả hai** bị loại, kèm event `session_tool_name_collision`. Không có chuyện nguồn nào duyệt trước thì thắng, giống tinh thần của ADR 0053.
- Trùng tên trong một nguồn vẫn do nguồn đó xử lý: Device bỏ cả walk, External loại server. Nếu một nguồn vẫn để lọt tên trùng (ví dụ System), builder giữ ứng viên đầu và ghi `session_tool_name_duplicate`, nên LLM không bao giờ thấy hai định nghĩa cùng tên.

**Route `Disabled`** thay cho việc từng adapter tự kiểm tra lại. Builtin có tên đã biết nhưng phiên không được cấp sẽ không được liệt kê. Gọi tên đó vẫn trả đúng code như hiện nay (`memory_disabled`, `wiki_disabled`, …). Ticket 01 chốt bảng code này bằng test.

`with_device_tools` được gọi đúng một lần khi Device discovery xong. Discovery lỗi thì phiên không có tool Device, như hiện nay.

## 4. Một cơ chế cho call bất đồng bộ

```rust
pub(crate) struct DeviceMcpLink { /* trạng thái discovery + HashMap<McpRequestId, oneshot::Sender<DeviceReply>> */ }

impl DeviceMcpLink {
    pub fn begin_call(&mut self, original_name: &str, args: Map<String, Value>)
        -> Result<(McpOutgoing, oneshot::Receiver<DeviceReply>), ToolFailure>;
    pub fn on_incoming(&mut self, incoming: McpIncoming) -> LinkEvent; // ghép id vào sender, hoặc tiến bước discovery
}
```

Actor gửi `McpOutgoing` qua turn control, rồi chuyển một future đọc `rx` cho `spawn_tool_call`, với deadline `min(mcp.call_timeout, budget)`.

- Hết hạn, huỷ theo turn và bỏ completion muộn chỉ còn một chỗ.
- Ngoại lệ có chủ ý: client External giữ deadline riêng `min(budget, call_timeout)` của server, vì deadline này còn chặn lúc chờ permit của limiter, trước khi request tồn tại. Hai deadline cùng gốc `budget`, nên `spawn_tool_call` vẫn là nơi quyết định cuối cùng. Khi deadline chung thắng, `CancellationTelemetry` đếm call đó là timeout đúng một lần.
- Event `async_tool_late_response_discarded` giờ cũng thấy Device.
- `expire_mcp_requests` chỉ còn lo các request discovery.
- `device_outcome` (nhận diện direct response, redact `photo_data`, chuẩn hoá text) vẫn là việc của adapter Device. Nó chạy trên `DeviceReply` bên trong future.

Gửi thất bại vẫn xử lý đồng bộ trước khi spawn (`fail_speech_delivery`), như hiện nay.

Hai ngoại lệ của ADR 0148 giữ nguyên: Task Suite (`job_mailbox`) và việc chuẩn bị template switch.

## 5. Tool Failure Code

Quy tắc: **lỗi gắn với một nguồn** có dạng `<source>_tool_<class>`. **Lỗi không phụ thuộc nguồn** giữ code chung.

| Class | Device | External | System | Knowledge |
|---|---|---|---|---|
| timeout | `device_tool_timeout` (trước là `timeout`) | `external_tool_timeout` | `system_tool_timeout` | `knowledge_tool_timeout` |
| unavailable | `device_tool_unavailable` (trước là `mcp_unavailable`, `request_id_exhausted`) | `external_tool_unavailable` | `system_tool_unavailable` | `knowledge_tool_unavailable` |
| remote error | `device_tool_error` | `external_tool_error` | — | `knowledge_tool_error` |
| denied | — | — | `system_tool_denied` | `knowledge_tool_denied` |
| khác | — | `external_tool_auth_failed`, `_invalid_response`, `_protocol_error` | `system_tool_cancelled` | `knowledge_tool_cancelled`, `_read_only` |

Code chung giữ nguyên: `unknown_tool`, `invalid_arguments`, `resource_not_found`, `tool_result_too_large`, `*_outcome_unknown`, `*_disabled`.

Chỉ Device đổi code. Code sinh ra từ một kiểu duy nhất:

```rust
pub(crate) enum ToolSource { Device, External, System, Knowledge }
pub(crate) enum FailureClass { Timeout, Unavailable, Error, Denied, AuthFailed, InvalidResponse, ProtocolError, Cancelled, ReadOnly }
pub(crate) enum ToolFailure { Source { source: ToolSource, class: FailureClass }, Common(CommonFailure), Message { failure: Box<ToolFailure>, message: String } }
// code() -> &'static str luôn là mã canonical; message() giữ detail Knowledge cho transport cũ.
```

Phần thông điệp kèm theo trong `KnowledgeToolError::InvalidArguments(String)` và `ExecutionFailed(String)` giữ nguyên. Việc này nằm ngoài phạm vi thiết kế lại.

## 6. Lõi MCP phía server

```rust
#[async_trait]
pub(crate) trait ServerToolHost: Send + Sync {
    fn list_tools(&self, ctx: &HostContext) -> Vec<ToolDefinition>;
    async fn call_tool(&self, ctx: &HostContext, name: &str, args: Value) -> Result<Value, ToolFailure>;
}

pub(crate) struct HostRoute {
    host: Arc<dyn ServerToolHost>,
    ctx: HostContext,                 // caller, grants/access, revoked; cancellation và deadline gán lúc dispatch
    max_result_chars: usize,
    budget_cap: Option<Duration>,     // Wiki: 5 s như hiện nay
    requires_llm_continuation: bool,  // Wiki: true, System: false (giữ nguyên)
}
```

- `SystemMcp` implement trait. `SessionSystemMcp` bị thay bằng `HostRoute`.
- `KnowledgeMcp` tách thành hai phần:
  - `KnowledgeMcp` (call path): `verify_token`, `try_acquire_permit`, `ServerToolHost`;
  - `KnowledgeMcpAdmin`: `admin_snapshot`, `update_settings`, `create_token`, `delete_token`, `reload_from_disk`.
- `KnowledgeVoiceView: ServerToolHost` bọc `KnowledgeMcp` cho Voice Session. Nó giữ đúng tên `server_wiki_search` và `server_wiki_read`, cùng schema, giới hạn 6.000 ký tự và 80 dòng, và budget 5 giây. Tất cả là hằng nằm trong view. `BuiltinTool::Wiki` bị xoá.
- `McpEndpoint<H: ServerToolHost>` là **một** `impl rmcp::ServerHandler` cho cả `/mcp/system` và `/mcp/knowledge`.
  - Đọc `HostContext` từ extension của request.
  - Ánh xạ `Ok(Value)` thành `CallToolResult::structured`, `Err` thành `CallToolResult::error(message)`. Với failure không có detail, `message` là canonical code; Knowledge giữ `invalid_arguments: …` và `knowledge_tool_error: …` như trước.
  - Middleware auth, cấu hình rmcp (origin, host, body) và concurrency vẫn riêng cho từng endpoint.

## 7. External MCP

```rust
impl SessionExternalMcp {
    pub fn new(servers: Vec<ResolvedExternalMcp>, authority: Arc<dyn ToolAuthority>) -> Self;
    pub async fn call(&self, server: usize, tool: usize, args: &Value, budget: Duration)
        -> Result<ExternalToolOutcome, ExternalMcpError>;
}

#[async_trait]
pub(crate) trait ToolAuthority: Send + Sync {
    /// Kiểm tra quyền trong lúc giữ khoá publication. Permit phải sống tới khi operation đã bắt đầu.
    async fn begin(&self, server_key: &str, original_name: &str) -> Option<AuthorityPermit>;
    fn close_token(&self) -> Arc<CancellationToken>;
}

pub(crate) struct ExternalMcpAdmission { database: Database, manager: Arc<ExternalMcpManager>, secrets: Arc<dyn SecretResolver> }
impl ExternalMcpAdmission { pub async fn admit(&self, agent_id: i64) -> SessionExternalMcp; }
```

- `SessionExternalMcp::default()` là catalog rỗng, không có authority; `call` trên đó trả `external_tool_unavailable`. Mọi catalog dựng bằng `new` đều có authority.
- `ExternalToolGuard` implement `ToolAuthority`. `ExternalMcpClient::call_tool_once` nhận `&dyn ToolAuthority` và không còn import `database::*`.
- Các field `client`, `limiter` và `tools` của `ResolvedExternalMcp` thành private. Field `guard: Option<_>` bị bỏ.
- Kiểu `ToolOrigin` trong `registry.rs` bị xoá. Khái niệm Tool Origin giờ do `ToolRoute` biểu diễn.
- `ExternalMcpAdmission::admit` chuyển nguyên logic của `AppState::resolve_external_mcp`, kể cả việc trả catalog rỗng khi database lỗi. Thêm event `external_mcp_admission_degraded` với `reason`, để lỗi không còn im lặng.

## 8. Bố cục thư mục đích

```
tools/
  outcome.rs        ToolOutcome, ToolFailure, ToolSource, FailureClass
  limits.rs         ToolRoundLimits, ToolRoundFailure
  catalog/          mod.rs (SessionToolCatalog), builder.rs, route.rs, delivery.rs
  host.rs           ServerToolHost, HostContext, HostRoute
  device_mcp/       link.rs, wire.rs, outcome.rs
  external_mcp/     admission.rs, session.rs, authority.rs, client.rs, transport.rs, rmcp_adapter.rs, registry.rs, diagnostic.rs, manager.rs
  system_mcp/       (impl ServerToolHost)
  knowledge_mcp/    mod.rs (call path), admin.rs, voice_view.rs, settings.rs, staging.rs
app/mcp_server/     endpoint.rs (McpEndpoint<H>), mod.rs (auth System), knowledge.rs (auth Knowledge)
session/actor/tools/ round.rs (executor), invoke.rs (route -> future), async_call.rs, builtin_actions.rs, …
```

## 9. Thay đổi hành vi có chủ đích

1. Device đổi Tool Failure Code: `timeout` thành `device_tool_timeout`, còn `mcp_unavailable` và `request_id_exhausted` thành `device_tool_unavailable`.
2. Hai nguồn không phải builtin trùng tên: cả hai bị loại. Hiện nay Device thắng System. Trường hợp này chưa xảy ra được, vì admission không bật cả hai cùng lúc.
3. Completion muộn của Device được ghi bằng `async_tool_late_response_discarded`.
4. External admission bị suy giảm thì ghi `external_mcp_admission_degraded`.

Mọi hành vi khác giữ nguyên: tên, schema và thứ tự tool LLM thấy; delivery; direct response của Device; một outbound attempt cho External; auth và giới hạn của endpoint inbound; telemetry hiện có.

## 10. Không làm

- Global tool registry, cache catalog External giữa các phiên, retry External.
- Đưa builtin của actor (exit, switch template, Memory, Reminder, Task Suite) sang `ServerToolHost`, vì chúng sửa trạng thái của actor.
- Trừu tượng hoá auth inbound.
- Đổi wire format MCP với Device hay External.
