# 14: `orchestrator`: subagent, compaction, cancel, recovery, shutdown

Status: ready-for-agent

**What to build:** Phần còn lại của module `run`: subagent cha–con, chạy liên tục có compaction, cancel lan từ cha xuống con, phục hồi sau crash, shutdown drain. Đây là các hành vi TK §8 coi là rủi ro mất nhiều nhất, nên test cũ phải chuyển đủ.

Xem spec: [Quy tắc chung](../spec.md#quy-tắc-chung-cho-mọi-ticket) (chuyển test trước). TK §4.1 (`run`), §8 (rủi ro khối lượng lớn).

**Blocked by:** 13

## Nguồn (`libs/orchestrator_agent_rs/src/`)

| Phần | File |
|---|---|
| Subagent | `subagent/{manager,outcome,input,mod}.rs` |
| Compaction | `compaction.rs`, `runtime/compact.rs` |
| Recovery | `store/recovery.rs` (984 dòng, phải tách), `orchestrator/recovery.rs` |
| Cancel, shutdown | `orchestrator/lifecycle.rs`, `runtime/terminal.rs` |
| Chờ con, resume | `resume_waiting`, `waiting_descendant` trong `orchestrator/session.rs` |

## Chi tiết

- Tool `subagent` foreground, child session riêng, admission atomic (cha chờ con trong cùng transaction claim).
- Compaction tự động khi vượt `compaction_threshold_percent` của `context_limit_tokens`, giữ `compaction_keep_recent` message gần nhất.
- Cancel cha → con đang chạy. Cancel trong lúc tool chạy: tool nhận `CancelSignal`, sau `shutdown_grace` thì bỏ.
- Recovery khi khởi động: có giới hạn (`max_resume_attempts`), run dở được resume hoặc đánh dấu lỗi `RECOVERY_ATTEMPTS_EXHAUSTED` (giữ mã lỗi này; auto-flow của server đọc nó, xem spec D9). Invocation bị ngắt được `resolve_interrupted_invocation`.
- `shutdown()`: drain, quiesce, join. Run đang chạy được lưu trạng thái để recovery lần sau.
- Mọi mã lỗi public (`ErrorCode`, `CODE_BUDGET_EXHAUSTED`, `CODE_STEP_LIMIT_REACHED`, …) giữ nguyên chuỗi, vì Admin và auto-flow của server so sánh chuỗi.

## Test

- Chuyển: `tests/m3_parent_child.rs` (31), `tests/m4_continuous.rs` (27), `tests/m5_recovery.rs` (51), `tests/m5_process.rs` (4), `src/subagent/tests.rs`.
- `m5_process.rs` có thể spawn chính binary test để giả crash. Được phép vì nằm ở `tests/`, không phải `src/`. Nếu cần tokio feature `process` cho test thì bật trong `[dev-dependencies]`, **không** trong dependency thường.
- Các file `m*_live_provider.rs`, `m8_live_*`, `m9_live_gateway.rs`, `playlist_live.rs` gọi provider thật qua crate `llm`: không chuyển. Ghi danh sách vào Comments.

## Acceptance

- [ ] Mọi test của m3, m4, m5_recovery, m5_process có mặt (cùng tên hàm) và xanh, trừ test có lý do bỏ trong Comments.
- [ ] `cancel_parent_cancels_active_child`.
- [ ] `crash_mid_tool_recovers_on_next_build`: fault hook dừng giữa tool, build lại trên cùng `store_dir` → run tiếp tục hoặc kết thúc đúng như test cũ.
- [ ] `cargo tree -p orchestrator -e normal,features` không có tokio `process` (chỉ có ở dev-dependency nếu cần).
- [ ] `scripts/agent-test.sh package orchestrator` xanh.

## Comments
