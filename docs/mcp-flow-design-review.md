# Đánh giá thiết kế flow MCP

Ngày: 2026-11-19. Phạm vi: `crates/vela-server` (khoảng 11k dòng MCP, cộng 5k dòng `session/actor/tools`) và crate `wiki-mcp`. Phần 1–5 ghi baseline trước khi triển khai; kết quả sau ticket 01–12 nằm ở mục 6.
Thuật ngữ: **module**, **interface**, **depth**, **seam**, **adapter**, **leverage**, **locality** theo nghĩa của skill `codebase-design`.

## 1. Bản đồ flow hiện tại

Project có năm nhánh MCP. Hai nhánh là MCP client (server gọi ra ngoài), hai nhánh là MCP server (bên ngoài gọi vào), và một nhánh đi trong tiến trình.

```
                         ┌───────────── Admission (app/state.rs, websocket/session.rs) ─────────────┐
                         │ resolve_external_mcp ─► ExternalMcpManager::resolve_snapshot             │
                         │                       ─► review_external_catalog ─► ExternalToolGuard    │
                         │ resolve_system_mcp    ─► SessionSystemMcp (chỉ web assistant)            │
                         │ with_device_mcp(features.mcp && !assistant)                              │
                         └──────────────────────────────────────────────────────────────────────────┘
                                                        │
LLM round ─► start_tool_batch ─► resolve_tool(name) ─► ToolTarget ─► dispatch_next_tool (tuần tự)
                                                        │
        ┌──────────────────┬────────────────────────────┼───────────────────────┬──────────────────┐
   Builtin(Wiki…)     SystemMcp                    ExternalMcp                DeviceMcp
   execute_builtin    dispatch_system_tool         dispatch_external_tool    dispatch_device_mcp_tool
        │                  │                            │                        │
        │           ┌──────┴── spawn_tool_call (AsyncCallSpec: deadline,      mcp.pending + WS control
        │           │          cancellation, generation, late-discard)        expire_mcp_requests
        ▼           ▼                                   ▼                        ▼
   KnowledgeMcp   SystemMcp::call_tool         ExternalMcpClient::call_tool_guarded   device (WebSocket)
        │                                       (limiter + guard + rmcp)
        └──────────────► ToolOutcome ─► to_tool_result() ─► history ─► delivery (LlmThenTts/DirectTts/Silent)

Inbound:  /mcp/system    ─► app/mcp_server/mod.rs       (JWT + jti) ─► SystemMcp
          /mcp/knowledge ─► app/mcp_server/knowledge.rs (token/API key) ─► KnowledgeMcp ─► wiki-mcp ToolHost
```

## 2. Điểm làm tốt (nên giữ)

| Module | Vì sao nó deep |
|---|---|
| `ToolOutcome` + `to_tool_result()` ([tools/outcome.rs](../crates/vela-server/src/tools/outcome.rs)) | Đây là chỗ duy nhất mọi nguồn biến thành nội dung cho LLM. Bốn nguồn chỉ cần học một envelope, và test kiểm tra shape chung một lần. |
| `ToolRoundLimits` / `ToolRoundFailure` | Phần này pure. Nó tách rõ lỗi ở mức turn (cap, budget, shutdown) với lỗi của một call. |
| `spawn_tool_call` ([async_call.rs](../crates/vela-server/src/session/actor/tools/async_call.rs)) | Interface nhỏ gồm `call`, `spec` và `future`. Bên trong nó giấu turn identity, cancellation, deadline, mailbox giới hạn và việc bỏ response đến muộn. System và External là hai adapter thật của seam này. |
| `ExternalMcpManager::resolve_snapshot` | Một lời gọi giấu resolve song song, budget theo server và budget tổng, xử lý collision, cap tổng và fail-soft. Có leverage cao. |
| `ExternalMcpClient` giữ credential | Ownership rõ ràng: secret không vào actor, không vào log, và không bị resolve lại. |
| `SystemMcp` / `KnowledgeMcp` "transport-independent core" | Mỗi core có **hai adapter thật**: HTTP rmcp cho client ngoài và in-process cho voice/web session. Seam này có thật, đúng theo nguyên tắc "two adapters = real seam". |

## 3. Vấn đề, xếp theo mức đòn bẩy

### 3.1 Device MCP đi ngoài seam async và có cơ chế in-flight riêng (ưu tiên cao)

Hiện có hai cơ chế cùng giải một bài toán: "call thuộc về turn và generation nào, deadline ra sao, response muộn thì bỏ".

- System và External đi qua `spawn_tool_call`, `InFlightAsyncCall` và `drain_async_call_completions`.
- Device dùng `DeviceMcpState.pending` cùng `PendingMcpRequest { generation, deadline }`. Nó tự expire và tự bỏ ownership trong [mcp.rs](../crates/vela-server/src/session/actor/mcp.rs).

**Hậu quả về locality:** muốn đổi chính sách deadline, cancellation hay telemetry cho response muộn thì phải sửa hai nơi. Hiện hai nơi đã lệch nhau:

- Device trả code `timeout` và `mcp_unavailable`. External trả `external_tool_timeout`, System trả `system_tool_timeout`.
- Telemetry `async_tool_late_response_discarded` không bao giờ thấy Device.

**Hướng deepen:** biến Device thành adapter thứ tư của `spawn_tool_call`. `dispatch_device_mcp_tool` gửi `tools/call` và đăng ký một `oneshot::Sender` theo `McpRequestId`, rồi truyền `rx` làm future `work`. Khi đó `on_mcp_message` chỉ còn việc correlate id với sender. Deadline, cancellation và late-discard về một chỗ.

`DeviceMcpState.pending` chỉ còn giữ discovery (`Initialize`/`ToolsList`). Phần này đúng là của Device và có thể giữ nguyên.

*Lưu ý:* `send_turn_control` và `fail_speech_delivery` khi gửi thất bại vẫn nằm trong actor, vì gửi là việc đồng bộ trước khi spawn.

### 3.2 Catalog phiên: "cái LLM thấy" và "cái route được" là hai lần duyệt song song (ưu tiên cao)

[catalog.rs](../crates/vela-server/src/session/actor/tools/catalog.rs) có bốn hàm phải đồng ý với nhau:

- `available_llm_tools` (dòng 86)
- `resolve_tool` (dòng 148)
- `offers_answer_changing_tools` (dòng 135)
- `ToolTarget::delivery`

Mỗi hàm duyệt các nguồn theo cách riêng. Không có cấu trúc nào ép buộc invariant "chỉ route được tool đã liệt kê". Các triệu chứng đang có:

- `resolve_tool` trả `Builtin(Wiki)`, `Builtin(Reminder)` và `Builtin(Memory)` **kể cả khi** tool đó không được liệt kê. Vì vậy từng adapter phải tự kiểm tra lại, ví dụ `wiki_disabled` trong baseline `session/actor/tools/wiki.rs`.
- Device và System MCP không bao giờ cùng tồn tại, nhưng điều này đúng **chỉ nhờ admission**: `features.mcp && assistant_connection.is_none()` ở [session.rs](../crates/vela-server/src/app/transport/websocket/session.rs). Catalog không biết invariant này. Nếu một ngày Device được bật cho web assistant, tên device như `system_get_status` sẽ được liệt kê hai lần, và Device sẽ âm thầm che System vì `resolve_tool` duyệt Device trước.
- Lookup trộn nhiều kiểu: duyệt tuyến tính `mcp.visible`, duyệt tuyến tính `system.tools`, rồi dùng `HashMap` cho External.

**Hướng deepen:** tạo module `SessionToolCatalog`, xây một lần khi admission (và khi Device discovery xong). Module giữ một map `llm_name → ToolTarget` cùng thứ tự hiển thị. Collision bị phát hiện và loại **lúc xây**, theo một quy tắc duy nhất.

Interface còn: `definitions()`, `resolve(name)`, `delivery(targets)` và `offers_answer_changing_tools()`. Thêm một nguồn mới chỉ cần sửa một chỗ. Có thể test cả catalog mà không cần `SessionActor`.

### 3.3 `ToolOrigin` là seam giả (trung bình, dọn dẹp)

`ToolOrigin` ([registry.rs](../crates/vela-server/src/tools/external_mcp/registry.rs)) được mô tả là "typed identity" phân biệt Device với External. Thực tế:

- Biến thể `Device` không bao giờ được tạo. `SessionExternalMcp::find` có một nhánh `Device { .. } => return None` mà không ai chạm tới.
- Type này nằm trong `external_mcp`, nên không phải nơi chung cho các nguồn.
- Routing thật diễn ra ở `ToolTarget`, và `ToolTarget` mới là identity thật (gồm cả Builtin và System).

Đề xuất: bỏ `ToolOrigin`, để `SessionExternalMcp.routes` map thẳng tới `(server_idx, tool_idx)`. Nếu làm 3.2 thì `ToolTarget` trong `SessionToolCatalog` chính là typed identity mà CONTEXT.md mô tả.

### 3.4 Interface gọi External quá nông và rò rỉ seam database (trung bình)

Actor đang phải tự lắp các mảnh nội bộ:

```rust
client.call_tool_guarded(&limiter, &tool, &arguments, budget, &guard)
```

- `ResolvedExternalMcp` để lộ `pub client`, `pub limiter`, `pub tools`. Caller phải biết lấy limiter từ handle, rồi đưa lại vào client.
- `SessionExternalMcp.guard` là `pub Option<…>` và được gán **sau** `new()` ([manager.rs](../crates/vela-server/src/tools/external_mcp/manager.rs), [state.rs](../crates/vela-server/src/app/state.rs)). Nếu thiếu guard thì mọi call trả `ToolUnavailable` lúc runtime, chứ không phải lúc dựng.
- `ExternalMcpClient` (transport) đọc trực tiếp `guard.database.tool_security.publication` ([client.rs](../crates/vela-server/src/tools/external_mcp/client.rs)). Protocol client phụ thuộc vào cơ chế khóa publication của database.

**Hướng deepen:**

- Đưa ra `SessionExternalMcp::call(&self, llm_name, args, budget) -> Result<ExternalToolOutcome, ExternalMcpError>`. Limiter, guard và tra tool đều nằm bên trong.
- Bắt buộc có guard trong constructor.
- Chuyển "authority check + publication lock" vào một closure hoặc trait `ToolAuthority` mà client nhận. Client chỉ biết "hỏi phép rồi bắt đầu operation", không biết database.

Sau thay đổi này, `dispatch_external_tool` trong actor chỉ còn telemetry và `spawn_tool_call`.

### 3.5 Chính sách admission External nằm trong `AppState` (trung bình)

`AppState::resolve_external_mcp` ([state.rs](../crates/vela-server/src/app/state.rs)) điều phối theo thứ tự:

1. đọc binding;
2. gọi `resolve_snapshot`;
3. chọn exclusion nào thì `block_external_observation`;
4. `review_external_catalog`;
5. gắn guard.

Mỗi lỗi DB ở bước 3 hoặc 4 trả `SessionExternalMcp::default()` một cách im lặng. Đây là quy tắc nghiệp vụ thật (exclusion nào được coi là bằng chứng về catalog) nhưng lại nằm trong lớp app.

Đề xuất: gom thành một module `ExternalMcpAdmission`, với interface `admit(agent_id) -> SessionExternalMcp`. Module nhận `Database`, `ExternalMcpManager` và `SecretResolver` qua constructor. Test `external_mcp_admission` hiện có sẽ test thẳng qua interface này.

### 3.6 Hai core server-side, hai kiểu tích hợp vào voice session (thấp đến trung bình)

- System MCP vào session qua `ToolTarget::SystemMcp`. Tool list lấy từ `core.list_tools(ctx)`, và cap kết quả theo `max_tool_result_chars`.
- Knowledge vào session qua `Builtin(Wiki)` với schema riêng (`wiki_tool_definitions`). Budget là hằng `WIKI_CALL_BUDGET = 5s` và cap `6_000` ký tự, cả hai hard-code trong baseline `session/actor/tools/wiki.rs`, không đi qua `spawn_tool_call`.

Hai core có cùng hình dạng: `list_tools(ctx)` và `call_tool(ctx, name, args) -> Result<Value, E>`, mỗi core có `Context` riêng gồm cancellation và deadline. Đây đã là seam có hai adapter. Có thể thống nhất cách cắm vào session bằng một biến thể `ToolTarget::ServerMcp(Arc<dyn ServerToolHost>)` đi qua `spawn_tool_call`. Cách này bỏ được đường riêng của Wiki và các hằng hard-code.

Chỉ nên làm nếu bản trình bày wiki builtin (schema rút gọn cho voice) có thể biểu diễn như một "view" của `KnowledgeMcp::list_tools`. Nếu không biểu diễn được thì giữ nguyên, vì khác biệt đó là có chủ đích.

### 3.7 `KnowledgeMcp` trộn call path với admin (thấp)

Interface hiện có khoảng 12 hàm: `new`, `from_config`, `reload_from_disk`, `try_acquire_permit`, `verify_token`, `effective_write_allowed`, `list_tools`, `call_tool`, `admin_snapshot`, `update_settings`, `create_token`, `delete_token`. Caller của call path phải nhìn thấy cả bề mặt admin.

Có thể tách `KnowledgeMcpAdmin` (settings và token) khỏi `KnowledgeMcp` (verify, permit, list, call). Cả hai cùng dùng chung state bên trong.

### 3.8 Hai HTTP endpoint inbound lặp hạ tầng (thấp, chưa cần làm)

[mcp_server/mod.rs](../crates/vela-server/src/app/mcp_server/mod.rs) và [knowledge.rs](../crates/vela-server/src/app/mcp_server/knowledge.rs) đều tự làm các việc sau:

- dựng `StreamableHttpServerConfig`;
- viết middleware auth và semaphore (System dùng cố định `16`, Knowledge dùng `max_concurrency` thay đổi được lúc chạy);
- kiểm tra timeout và admission gate;
- ánh xạ `ServerHandler` sang core.

Phần lớn khác biệt là có chủ đích: kiểu auth, chính sách host (`enforce_origin_validation` so với `disable_allowed_hosts`), và giới hạn body. Mới có hai endpoint, nên **chưa** đáng trích một abstraction. Chỉ nên làm khi có endpoint thứ ba.

## 4. Drift giữa tài liệu và code

- CONTEXT.md mục **Agent Tool Allowlist** (dòng 730) vẫn nói allowlist xác định theo `device_id` **hoặc** External server key. ADR 0078 và ADR 0011 đã superseded ngày 2026-10-08: Device tool không còn approval. Code cũng không còn allowlist cho Device. Cần sửa glossary.
- Doc comment ở `registry.rs` nói Device tool có dạng `self.<tool>`, nhưng `sanitize_tool_name` không thêm prefix nào. Cần sửa comment hoặc code cho khớp.

## 5. Thứ tự đề xuất

| # | Việc | Lợi ích chính | Rủi ro |
|---|---|---|---|
| 1 | 3.2 `SessionToolCatalog` | Một invariant "liệt kê = route được", collision quyết định lúc xây | Thấp, thuần dữ liệu và test dễ |
| 2 | 3.1 Device qua `spawn_tool_call` | Một chính sách deadline, cancel và late-discard, code lỗi đồng nhất | Trung bình, chạm Reference Client MCP Gate |
| 3 | 3.4 + 3.3 interface `SessionExternalMcp::call` | Actor không còn biết limiter, guard hay DB; bỏ seam giả | Thấp đến trung bình |
| 4 | 3.5 `ExternalMcpAdmission` | Quy tắc admission có một chỗ và test được trực tiếp | Thấp |
| 5 | Sửa CONTEXT.md và comment (mục 4) | Tránh hiểu sai về authorization | Không |
| 6 | 3.6, 3.7 | Thống nhất cách cắm core server-side | Cân nhắc sau |

Đổi wire code của Device (`timeout` sang `device_tool_timeout`) ở bước 2 là thay đổi hợp đồng với LLM và với test. Cần quyết định rõ ràng, có thể kèm một ADR.

## 6. Kết quả

Các vấn đề trong baseline được xử lý trong MCP redesign như sau:

| Vấn đề | Kết quả và ticket |
|---|---|
| 3.1 Device có cơ chế in-flight riêng | `DeviceMcpLink` chuyển call sang `spawn_tool_call`; ticket 10 đóng băng hành vi cũ bằng test, ticket 11 triển khai deadline, huỷ và bỏ completion muộn qua seam chung. |
| 3.2 Danh sách tool và route được tính riêng | Ticket 01 thêm test đặc tả; ticket 02 triển khai `SessionToolCatalog`, collision policy và route `Disabled`. |
| 3.3 `ToolOrigin` là seam giả | Ticket 04 bỏ kiểu riêng khỏi External MCP; `ToolRoute` trong catalog trở thành origin duy nhất. |
| 3.4 External call để actor lắp limiter/authority | Ticket 04 thêm `SessionExternalMcp::call` và `ToolAuthority`, giữ một outbound attempt cùng kiểm tra authority khi giữ publication lock. |
| 3.5 Admission External nằm trong `AppState` | Ticket 05 chuyển logic vào `ExternalMcpAdmission` và thêm telemetry degraded fail-soft. |
| 3.6 System và Knowledge có adapter voice khác nhau | Ticket 06 thêm `ServerToolHost` cho System; ticket 08 dùng cùng seam cho Knowledge và thêm `KnowledgeVoiceView` để giữ schema, giới hạn và delivery Wiki. |
| 3.7 Call path Knowledge trộn phần admin | Ticket 07 tách `KnowledgeMcpAdmin` khỏi `KnowledgeMcp`. |
| 3.8 Hai HTTP endpoint lặp `ServerHandler` | Ticket 09 thêm một `McpEndpoint<H>`; middleware, auth, policy, semaphore và giới hạn vẫn riêng ở từng endpoint. |
| Device code và tài liệu không khớp origin/authorization | Ticket 10/11 cập nhật test, code và prompt cho Device codes; ticket 12 đồng bộ ADR và `CONTEXT.md`. |

ADR 0157 ghi quyết định cuối cùng và được Accepted sau khi các ticket đều resolved. Các bất biến và giới hạn không nằm trong phạm vi thay đổi được liệt kê trong [thiết kế MCP](mcp-redesign.md).
