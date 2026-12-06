Phần Device MCP và Session Tool Catalog được triển khai thêm trong [thiết kế lại flow MCP](mcp-redesign.md); tài liệu này giữ thiết kế của Tool-round Executor.

# Thiết kế lại tầng dispatch của tool round

Trạng thái: đã chấp nhận ([ADR 0148](adr/0148-uniform-tool-result-and-bounded-async-tool-calls.md)), đã triển khai (ticket 01–05 resolved). Ngày: 2026-11-15. Ticket: `.scratch/tool-round-dispatch/`.

Phạm vi: phần ghép nối tool trong `SessionActor` (`crates/vela-server/src/session/actor/tools/` và `session/actor/mcp.rs`). Các module `tools/external_mcp`, `tools/system_mcp`, `tools/knowledge_mcp` và crate `wiki` (binary `wiki-mcp`) không đổi interface.

Tài liệu dùng từ vựng deep-module: **module**, **interface**, **seam**, **adapter**, **depth**, **leverage**, **locality**.

## 1. Hiện trạng

Một tool round chạy tuần tự, mỗi lúc một call:

```
start_tool_batch → dispatch_next_tool → resolve_tool(name) → ToolTarget
    Builtin      → execute_builtin_tool   (exit, switch, task suite, reminder, memory, wiki)
    DeviceMcp    → dispatch_device_mcp_tool (WebSocket thiết bị, pending map + deadline)
    SystemMcp    → dispatch_system_tool     (spawn → SystemMcp::call_tool)
    ExternalMcp  → dispatch_external_tool   (spawn → ExternalMcpClient::call_tool_guarded)
→ async_calls mailbox / on_mcp_message
→ complete_* → record_tool_call → finish_tool_batch → commit history → LlmThenTts | DirectTts | Silent
```

Bất biến phải giữ nguyên sau khi thiết kế lại:

- Thực thi tuần tự theo thứ tự model trả về, tối đa một call in-flight (ADR 0029, 0060).
- Catalog của session bất biến trong suốt session.
- Không retry một call đã gửi đi (side effect có thể đã xảy ra).
- Completion đến muộn (sai `call_id`, `turn_id` hoặc `generation`) bị bỏ, không khởi động lại LLM.
- `completed_calls` và `results` chỉ được ghi ở `record_tool_call`.
- Tham số và kết quả của Memory, Wiki không được log (ADR 0024).
- Admission gate đóng thì không bắt đầu call mới.

## 2. Các vấn đề

| # | Vấn đề | Vị trí | Hệ quả |
|---|--------|--------|--------|
| P1 | Khuôn "async tool call" bị chép tay 6 lần | `memory.rs`, `wiki.rs`, `builtin_actions.rs` (reminder), `system.rs`, `external.rs`, `job.rs` | Mỗi bản lệch nhau: Memory và Reminder không nhận `budget` của round; Wiki và Task Suite tự đọc `tool_rounds.remaining()` |
| P2 | Phân loại họ builtin lặp ở 5 chỗ | `catalog.rs` (`is_builtin_tool_name`, `resolve_tool`, `round_result_delivery`), `round.rs` (`finish_tool_batch`, `complete_tool_call`) | Thêm một họ builtin phải sửa 5–6 chỗ; quên một chỗ thì sai lặng lẽ |
| P3 | Ba đường hoàn tất, ba hình dạng kết quả | `complete_tool_call`, `complete_external_tool_call`, `complete_builtin_tool_call` | Kết quả System và builtin bị bọc giả envelope MCP rồi đi qua bộ nhận diện direct response và redact ảnh của Device; lỗi External là `{"error":…}`, lỗi khác là `{"ok":false,"code":…}` |
| P4 | Mailbox chung sống trong adapter External | `external.rs::drain_async_call_completions` | Call không phải External phải điền `server_key: String::new()`; `note_memory_receipt` nằm trong file External |
| P5 | Ba vòng lọc gần giống nhau | `catalog.rs::available_llm_tools` | Nhỏ; tự hết khi làm P2 |

Ghi chú về P1: ở tầng round không có deadline nào cho Memory và Reminder. Chưa kiểm tra bên trong `services/memory` và reminder handle có timeout riêng hay không; cần xác nhận trước khi làm giai đoạn 2.

## 3. Thiết kế đề xuất

Ba thay đổi, mỗi cái là một module nhỏ về interface và che được nhiều hành vi.

### 3.1. `ToolOutcome`: một hình dạng kết quả (giải P3)

Đặt trong `tools/round.rs`, cạnh `ToolRoundFailure`.

```rust
pub struct ToolOutcome {
    pub ok: bool,
    pub code: Option<Cow<'static, str>>,
    pub content: String,
    pub truncated: bool,
    /// Câu nói thẳng ra TTS, bỏ qua LLM (exit goodbye, action RESPONSE của thiết bị).
    pub speak: Option<String>,
}

impl ToolOutcome {
    pub fn failed(code: impl Into<Cow<'static, str>>) -> Self;
    /// Kết quả JSON từ phía server: cắt theo max_chars, không diễn giải nội dung.
    pub fn from_server_json(value: serde_json::Value, max_chars: usize) -> Self;
    /// Nơi duy nhất sinh chuỗi ToolResult cho LLM.
    pub fn to_tool_result(&self) -> String;
}
```

Mỗi nguồn có một hàm chuyển đổi, nằm trong adapter của nguồn đó:

| Nguồn | Hàm chuyển đổi | Nội dung |
|-------|----------------|----------|
| Device MCP | `device_outcome(value, max_chars)` trong `session/actor/mcp.rs` | Giữ `parse_device_direct_response`, `redact_photo_data_from_tool_result`, `normalize_tool_result`. Chỉ Device đi qua đây |
| External MCP | `From<Result<&ExternalToolOutcome, ExternalMcpError>>` | Thay `external_tool_result` |
| System MCP | `from_server_json` / `failed(error.to_string())` | Bỏ envelope giả |
| Builtin async | `from_server_json` / `failed(code)` | Bỏ envelope giả |
| Exit, switch | dựng trực tiếp với `speak` | Thay `complete_builtin_tool_call` |

Ba hàm `complete_*` gộp thành một:

```rust
fn complete_tool_call(&mut self, call: ToolCall, outcome: ToolOutcome)
```

Hàm này xoá `in_flight`, gọi `record_tool_call`, ghi `speak` vào `batch.direct_response` (giữ luật `get_or_insert`), rồi `dispatch_next_tool`.

Thay đổi hành vi:

- **Lỗi External đổi hình dạng (đã quyết định 2026-11-15: thống nhất)** từ `{"error":"external_tool_timeout"}` sang `{"ok":false,"code":"external_tool_timeout","content":"","truncated":false}`. Năm class lỗi và `external_tool_error_class` giữ nguyên; chỉ lớp vỏ JSON đổi. Không có code nào ngoài server đọc khoá `error` này (đã grep `crates`, `apps`, `docs`). Hai assertion phải cập nhật:
  - `crates/vela-server/src/tools/round.rs:174`
  - `crates/vela-server/tests/tool_round_executor/failure.rs:42`

  `external_tool_result` và `external_tool_error_result` được thay bằng `From<…> for ToolOutcome`; doc comment đầu `tools/round.rs` (dòng 15) cần sửa theo.
- **Kết quả System và builtin không còn được đọc thẳng ra TTS** khi chứa `{"action":"RESPONSE","response":…}`. Đây là sửa lỗi, không phải mất tính năng.
- Trường hợp riêng của Task Suite (`voice_rejection` khi lỗi, ghi nguyên JSON không chuẩn hoá) chuyển vào hàm chuyển đổi của Task Suite, ra khỏi `complete_tool_call`.

### 3.2. `spawn_tool_call`: một seam cho call bất đồng bộ (giải P1, P4)

File mới `session/actor/tools/async_call.rs`. `drain_async_call_completions` chuyển từ `external.rs` sang đây.

```rust
pub(super) struct AsyncCallSpec {
    pub budget: Duration,
    pub source: ToolSource,
    /// Code khi không có turn hoặc runtime (vd "memory_unavailable").
    pub unavailable: &'static str,
    /// Code khi hết budget (vd "timeout", "submission_outcome_unknown").
    pub timed_out: &'static str,
}

pub(super) enum ToolSource {
    Builtin(BuiltinTool),
    System,
    External { server_key: String },
}

impl SessionActor {
    pub(super) fn spawn_tool_call<F>(&mut self, call: ToolCall, spec: AsyncCallSpec, work: F)
    where
        F: Future<Output = ToolOutcome> + Send + 'static;
}
```

`spawn_tool_call` làm đúng những việc đang bị chép tay:

1. Lấy `turn_id`, `generation`, `cancellation` của turn; không có thì hoàn tất với `spec.unavailable`.
2. Lấy `tokio::runtime::Handle`; không có thì hoàn tất với `spec.unavailable`.
3. Spawn `select! { biased; cancelled => bỏ; timeout(spec.budget, work) => outcome }`. Hết budget thì outcome là `failed(spec.timed_out)`.
4. `try_send` một `AsyncCallCompletion { turn_id, generation, call_id, source, outcome: ToolOutcome }`.
5. Gán `batch.in_flight`.

Hệ quả:

- `AsyncToolOutcome` biến mất: mailbox chỉ chở `ToolOutcome`. `server_key: String` được thay bằng `ToolSource`.
- `drain_async_call_completions` còn một nhánh: khớp in-flight thì `complete_tool_call`, không khớp thì bỏ và báo telemetry theo `source`.
- Việc sau completion riêng của từng họ (ví dụ `note_memory_receipt`) chạy qua một `match completion.source` duy nhất trong drain, thay vì nằm trong file External.
- Mọi call async đều có deadline lấy từ `budget` mà `dispatch_next_tool` đã tính. `execute_builtin_tool` nhận thêm tham số `budget`; Wiki và Task Suite dùng `budget.min(giới hạn riêng)` thay vì tự đọc `remaining()`.
- Mỗi adapter còn lại phần riêng của nó: kiểm tra capability, log, và future thực thi.

Ví dụ Memory sau khi đổi:

```rust
pub(super) fn execute_memory_tool(&mut self, call: ToolCall, budget: Duration) {
    let Some(memory) = self.session_memory.clone() else {
        return self.reject_memory_tool(call, "memory_disabled");
    };
    let dispatched = call.clone();
    let max_chars = self.max_tool_result_chars;
    self.spawn_tool_call(
        call,
        AsyncCallSpec {
            budget,
            source: ToolSource::Builtin(BuiltinTool::Memory),
            unavailable: "memory_unavailable",
            timed_out: "memory_outcome_unknown",
        },
        async move {
            match run_memory_tool(&memory, &dispatched).await {
                Ok(value) => ToolOutcome::from_server_json(value, max_chars),
                Err(code) => ToolOutcome::failed(code),
            }
        },
    );
}
```

Điểm cần cẩn thận:

- **Timeout của lệnh ghi.** Memory write chạy trong task riêng của `apply`, nên hết budget không huỷ được lệnh ghi. Code trả về phải nói "không rõ kết quả" (`memory_outcome_unknown`), không nói "thất bại", và không được tính là Memory Receipt. Task Suite đã dùng `submission_outcome_unknown` cho cùng ý này.
- **Telemetry External.** `call_cancelled` và `late_response_discarded` hiện gọi trong task spawn. Phần huỷ nên nằm trong `work` (future của External tự bọc `select!` với cancellation để báo telemetry) hoặc `spawn_tool_call` nhận hook huỷ. Chọn cách thứ nhất để interface không phình.
- **Log Memory, Wiki.** Log `*_completed` với `duration_ms` và số lượng recall nằm trong `work`, không nằm trong `spawn_tool_call`, để seam chung không bao giờ chạm vào nội dung.
- **Task Suite** hoàn tất qua `job_mailbox` (`complete_job_submit`, `expire_job_submit`), không qua `async_calls`. Giai đoạn đầu để nguyên; chỉ chuyển sau khi đọc kỹ `job.rs` và xác nhận hai mailbox có thể gộp.
- **Device MCP không dùng seam này.** Nó không spawn task: gửi qua WebSocket và chờ `on_mcp_message` hoặc `expire_mcp_requests`. Nó chỉ dùng chung `ToolOutcome` và `complete_tool_call`.

### 3.3. `ToolTarget` trả lời mọi câu hỏi về họ tool (giải P2, P5)

Một bộ phân loại tên duy nhất trong `tools/builtin.rs`:

```rust
impl BuiltinTool {
    /// Nơi duy nhất ánh xạ tên → họ builtin. Tên reminder cũ vẫn ra Reminder.
    pub fn from_name(name: &str) -> Option<Self>;
}
```

`is_builtin_tool_name(name)` trở thành `BuiltinTool::from_name(name).is_some()`. Các hàm `is_*_tool_name` còn dùng ở nơi khác (prompt, memory receipt) giữ nguyên.

`ToolTarget` nhận hai phương thức, thay cho các chuỗi `is_task_suite || is_reminder || is_memory || is_wiki`:

```rust
impl ToolTarget {
    /// Cách phát kết quả của call này.
    fn delivery(&self, device: &DeviceMcpState) -> McpResultDelivery;
    /// Kết quả phải quay lại LLM, kể cả khi round có direct response.
    fn requires_llm_continuation(&self) -> bool;
}
```

| Target | `delivery` | `requires_llm_continuation` |
|--------|-----------|-----------------------------|
| Builtin: TaskSuite, Reminder, Memory, Wiki | `LlmThenTts` | `true` |
| Builtin: EndConversation, SwitchTemplate | mặc định của Device (như hiện tại) | `false` |
| DeviceMcp | `tool_delivery[original_name]`, không có thì `result_delivery` | `false` |
| SystemMcp, ExternalMcp | `LlmThenTts` | `false` |

Bảng trên chép lại hành vi hiện tại của `round_result_delivery` và `requires_job_receipt`; phải đối chiếu lại từng ô với test hiện có trước khi đổi.

`start_tool_batch` resolve mỗi call một lần và lưu vào batch:

```rust
struct ToolBatchState {
    calls: Vec<ToolCall>,
    targets: Vec<Option<ToolTarget>>,   // cùng chỉ số với calls
    // …
}
```

Sau đó:

- `round_result_delivery` là một `fold` trên `targets` với luật ưu tiên `LlmThenTts > DirectTts > Silent`.
- `finish_tool_batch` dùng `targets.iter().flatten().any(ToolTarget::requires_llm_continuation)`.
- `dispatch_next_tool` lấy target từ batch thay vì resolve lại.
- `record_tool_call` không cần gọi `resolve_tool` lần nữa để quyết định có phát tool status hay không.

Lưu target trong batch là an toàn vì catalog bất biến trong session, và template switch chỉ áp dụng ở turn kế tiếp.

`available_llm_tools` gom ba vòng lọc Device, External, System thành một chuỗi iterator qua một bộ lọc `!is_builtin_tool_name` duy nhất.

### 3.4. Quy ước đặt tên

Không đặt hàm, kiểu, biến, test hay event log theo tên một firmware hoặc nhà cung cấp thiết bị. Tên phải nói vai trò trong hệ thống: `device_*`, `direct_response`, `action_response`.

Bốn định danh trong `session/actor/mcp.rs` vi phạm quy ước này đã được đổi tên ngày 2026-11-15 (đổi tên thuần, test `actor::mcp` xanh):

| Vị trí | Tên hiện tại |
|-----------------|---------|
| hàm tại `mcp.rs:305` (gọi từ `tools/round.rs:176`) | `parse_device_direct_response` |
| hàm tại `mcp.rs:294` | `extract_device_action_response` |
| test tại `mcp.rs:445` | `device_response_action_is_classified_before_generic_normalization` |
| test tại `mcp.rs:481` | `double_encoded_device_response_is_classified` |

Đây là đổi tên thuần, không đổi hành vi. Hình dạng payload `{"action":"RESPONSE","response":…}` trên wire giữ nguyên.

## 4. Bố cục file sau khi đổi

```
tools/round.rs                      + ToolOutcome, to_tool_result
tools/builtin.rs                    + BuiltinTool::from_name
session/actor/tools/
    catalog.rs                      ToolTarget + delivery/requires_llm_continuation
    round.rs                        một complete_tool_call
    async_call.rs   (mới)           spawn_tool_call, AsyncCallSpec, ToolSource, drain
    external.rs                     chỉ còn future gọi External + telemetry
    system.rs, memory.rs, wiki.rs   chỉ còn kiểm tra capability + future
    builtin_actions.rs              reminder dùng spawn_tool_call
session/actor/mcp.rs                + device_outcome
```

## 5. Lộ trình

Mỗi giai đoạn tự đứng được, không đổi hành vi trừ chỗ ghi rõ.

| Giai đoạn | Nội dung | Thay đổi hành vi |
|-----------|----------|------------------|
| 1 | `ToolOutcome` + một `complete_tool_call`; `device_outcome` cho Device | System/builtin thôi đi qua bộ nhận diện direct response của Device; lỗi External đổi sang `{"ok":false,"code":…}` |
| 2 | `spawn_tool_call` + chuyển drain sang `async_call.rs`; chuyển System, External, Wiki trước | Không |
| 3 | Chuyển Memory, Reminder sang `spawn_tool_call` với budget | Memory và Reminder có deadline ở tầng round |
| 4 | `BuiltinTool::from_name`, phương thức trên `ToolTarget`, `targets` trong batch | Không |
| 5 | Giữ Task Suite trên `job_mailbox` để trả durable submission receipt về đúng Voice ToolCall; TaskFlow tiếp tục sở hữu lifecycle của Task | Không |

Giai đoạn 1 đi trước vì giai đoạn 2 cần mailbox chở một kiểu kết quả duy nhất.

## 6. Kiểm thử

Chạy qua `scripts/agent-test.sh`, test hẹp trước, workspace sau.

- **Test hiện có phải tiếp tục xanh:** `session/actor/tools/tests/` (`tool_rounds`, `external_mcp`, `tool_status`, `managed_switch`, `profile_switch`), `memory_tests.rs`, `wiki_tests.rs`, `system_tests.rs`, `job_tests.rs`, và các integration test `tests/tool_round_executor`, `tests/external_mcp_admission`, `tests/exit_intent_integration.rs`.
- **Test mới qua interface của `spawn_tool_call`:**
  - hết budget → kết quả mang `spec.timed_out`, round đi tiếp sang call kế;
  - huỷ turn → không có completion, `in_flight` được dọn bởi `cancel_tool_turn`;
  - completion sai `generation` hoặc `call_id` → bị bỏ, round không tiến;
  - không có turn → `spec.unavailable`.
- **Test mới cho `ToolOutcome`:**
  - kết quả System chứa `{"action":"RESPONSE","response":"x"}` không tạo direct response;
  - kết quả Device cùng nội dung vẫn tạo direct response;
  - mọi nguồn lỗi đều sinh cùng một hình dạng JSON.
- **Test bảng cho `ToolTarget::delivery` và `requires_llm_continuation`**, một dòng cho mỗi họ.
- **Test Memory:** hết budget ở lệnh ghi không ghi nhận Memory Receipt.

## 7. Câu hỏi mở

1. ~~Có đổi hình dạng lỗi External không?~~ Đã quyết định: thống nhất sang `{"ok":false,"code":…}` (xem mục 3.1).
2. Memory và Reminder đã có timeout bên trong service chưa? Nếu có, budget ở tầng round nên là `min` của hai giá trị.
3. ~~Code khi Reminder hết budget?~~ Đã quyết định: `reminder_outcome_unknown`.
4. Task Suite có nên chuyển sang seam chung, hay `job_mailbox` có lý do tồn tại riêng (ADR 0113, 0134)?
5. ~~Có cần ADR mới không?~~ Đã có: ADR 0148, mở rộng ADR 0060.
