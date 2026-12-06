# 11: `orchestrator`: module `model`, `agent`, `tool`, `skill`

Status: ready-for-agent

**What to build:** Các kiểu và hợp đồng nền của orchestrator, chưa có runtime: port `ModelGateway` và kiểu message, `AgentDefinition` nhận instructions dạng chuỗi, hợp đồng `HostTool`, quét và nạp skill.

Xem spec: [D8](../spec.md#d8-gateway-mới-là-modelgateway-duy-nhất). TK §3.3 (bảng `orchestrator`, dòng "Kiểu dữ liệu" trong bề mặt), §3.4 (truyền prompt bằng chuỗi), §4.1 (`agent`, `model`, `tool`, `skill`), §4.2 (bỏ crate `llm`, prompt là chuỗi, bỏ `project_instructions`).

**Blocked by:** 01

## Nguồn

| Phần | Lấy từ `libs/orchestrator_agent_rs/src/` | Ghi chú |
|---|---|---|
| `model` | `gateway/types.rs`, `gateway/error.rs` (bỏ phần đổi lỗi của crate `llm`), `gateway/runtime.rs` (hình dạng `ProviderRuntime`), `gateway/watchdog.rs` nếu không phụ thuộc `llm` | **Không** lấy `gateway/client.rs`, `convert.rs`, `collect.rs` (dùng crate `llm`) |
| `agent` | `agent.rs` | `with_prompt_path` → `with_instructions(String)` |
| `tool` | `tool.rs` (602 dòng, phải tách) | |
| `skill` | `skill.rs` (636 dòng, phải tách) | |
| Config | `config.rs`: `RequestLimits`, phần `RuntimeConfig` thuộc agent | **Không** lấy `LlmBackend`, `LlmConfig`, `LlmProviderConfig`, `ProviderAuth`, `CustomModelExecutor` |
| Lỗi | `error.rs` | |

## Chi tiết

- `model`:
  - Trait `ModelGateway` đúng hình dạng ở spec D8. `ModelProvider { id, fingerprint }` thay `RuntimeProvider`.
  - Kiểu: `ModelRole`, `ModelMessage`, `ModelToolCall`, `ModelTool`, `ModelParams`, `ReasoningEffort`, `ModelRequest`, `ModelResponse`, `ModelUsage` (gồm `estimate`, `or_estimated`), `StreamEvent`, `StreamSink`, `GatewayError`, `strip_thinking_blocks`.
  - Không có code vendor, không dependency `llm`, `reqwest`.
- `agent`: `AgentDefinition { id, mode: AgentMode, provider_id, instructions: String, tools, skills, limits: RequestLimits, reasoning_effort, .. }`, `AgentMode`, `AgentRegistry` (validate id trùng, provider tồn tại thì kiểm ở `build()` của ticket 15). Bỏ `prompt_path` và `project_instructions`.
- `tool`: `HostTool`, `ToolDescriptor`, `ToolContext`, `ToolOutcome`, `ToolError`, `ToolEffect`, `ToolScope`, `CancelSignal`/`CancelReason`, kiểu operation dài hạn (`ToolOperation`, `ToolOperationStatus`, `ToolOperationSummary`, `OperationUpdate`, `ToolOperationHandle`), `CODE_TOOL_RETRY_LATER`. `ToolArtifacts` và `ToolCheckpoint` là capability trong `ToolContext`: khai báo trait/kiểu ở đây, cài đặt ở ticket 13/15.
- `skill`: `scan_skill_catalog`, `valid_skill_id`, `SkillDocument`, `SkillSummary`, `SkillCatalogScan`, `SkillReloadReport`. Quét thư mục skill do server đưa đường dẫn (không đọc env).
- `RequestLimits`, `ReasoningEffort`, `CallerContext` (nếu không phụ thuộc store) cũng ở đây.
- `lib.rs` re-export đúng các kiểu trong bảng "Bề mặt orchestrator mà server cần" (TK §3.3) thuộc 4 module này. Còn lại `pub(crate)`.
- Doc comment ngắn cho mỗi trait public (một hai câu, nói hợp đồng: ví dụ "chỉ trả Ok khi response đã hoàn tất").

## Test

- Chuyển test thuần kiểu của `orchestrator_agent_rs` (test inline hoặc trong `tests/m0_library_shell.rs`, `tests/m2_tools_skills.rs` phần skill scan, `gateway/tests.rs` phần không dùng crate `llm`).
- `skill`: quét thư mục có skill hợp lệ, id sai, file quá `skill_max_bytes`.
- Test của `gateway/tests.rs` dùng `ClientGateway`/crate `llm`: không chuyển (ticket 20 viết lại ở server). Ghi danh sách vào Comments.

## Acceptance

- [ ] `cargo tree -p orchestrator -e normal` không có `llm`, `reqwest`.
- [ ] `AgentDefinition::with_instructions("...")` dựng được agent; không còn API nào nhận đường dẫn prompt.
- [ ] Không còn `project_instructions` trong crate.
- [ ] `ModelUsage::estimate`, `strip_thinking_blocks` cho cùng kết quả với bản cũ (chép ca test).
- [ ] `scripts/agent-test.sh package orchestrator` xanh; `scripts/check-crate-seams.sh` xanh.

## Comments
