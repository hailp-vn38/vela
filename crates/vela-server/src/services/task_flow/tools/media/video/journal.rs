//! Durable `tool_operations` journal helpers for `video_create`.

use orchestrator::{ToolError, ToolOperation, ToolOperationStatus};

use crate::services::task_flow::tools::host_tool_err;

/// Lỗi đọc/ghi journal không chứng minh upstream đã từ chối (ADR 0134): giữ invocation để đối soát.
pub(super) fn journal_outcome_unknown(err: ToolError) -> ToolError {
    host_tool_err(
        "TOOL_OUTCOME_UNKNOWN",
        format!(
            "could not access the durable video operation: {}",
            err.message
        ),
    )
}

/// Operation đã có việc trên remote để nối lại. `submitting` chỉ tính khi đã có baseline đối soát;
/// thiếu baseline nghĩa là chưa gửi gì nên báo lỗi thường để model quyết định.
pub(super) fn operation_can_resume_later(op: &ToolOperation) -> bool {
    use ToolOperationStatus as Status;
    match op.status {
        Status::Running | Status::Downloading => true,
        Status::Submitting => op.user_turns_before.is_some(),
        _ => false,
    }
}
