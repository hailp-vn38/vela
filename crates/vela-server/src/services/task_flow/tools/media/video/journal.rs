//! Durable `tool_operations` journal helpers for `video_create`.

use orchestrator_agent_rs::{
    OperationUpdate, ToolContext, ToolError, ToolOperation, ToolOperationStatus,
};

use crate::services::task_flow::tools::host_tool_err;

/// Giao diện ghi nhật ký tiến trình bền vững vào bảng `tool_operations` của `Orchestrator`.
#[async_trait::async_trait]
pub trait VideoOperationJournal: Send + Sync {
    async fn advance(&self, update: OperationUpdate) -> Result<(), ToolError>;
}

#[async_trait::async_trait]
impl VideoOperationJournal for ToolContext {
    async fn advance(&self, update: OperationUpdate) -> Result<(), ToolError> {
        self.operation().advance(update).await
    }
}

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
