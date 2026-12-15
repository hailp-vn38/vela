# 01: Các kiểu LLM xuống `llm-types`

Status: ready-for-agent

**What to build:** Các kiểu dữ liệu mà wire dùng (`LlmRequest`, `LlmEvent`, `LlmEventStream`, `LlmError`, `LlmOutput`, `ToolCall` và các kiểu con) chuyển từ `vela-server/src/providers/llm/mod.rs` sang crate `llm-types`. Hành vi không đổi.

Xem spec: [Các kiểu LLM xuống `llm-types`](../spec.md#các-kiểu-llm-xuống-llm-types). Invariant G3.

**Blocked by:** —

## Chi tiết

- Chuyển code, không đổi hành vi, trong một commit riêng.
- `providers::llm` re-export lại các kiểu đã chuyển. Không sửa đường dẫn ở các file đang dùng.
- `LlmProvider`, `LlmOperation`, `AgentTaskProvider`, `DurableMediaProvider` ở lại.
- Test của các kiểu đã chuyển đi theo, đặt trong file test riêng của crate, như `crates/llm-types/tests/tags.rs`.
- Nếu một kiểu kéo theo kiểu của `orchestrator` hoặc của `vela-server`, dừng lại và ghi vào Comments trước khi kéo thêm.

## Acceptance

- [ ] `llm-types` không phụ thuộc `vela-server`.
- [ ] `scripts/agent-test.sh package llm-types` pass.
- [ ] `scripts/agent-test.sh package vela-server` pass, không sửa test hiện có ngoài đường dẫn `use`.

## Comments
