//! Status and source enums of a Task and its followups.
use crate::types::RunStatus;
use serde::{Deserialize, Serialize};

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum TaskStatus {
        Queued => "queued",
        Running => "running",
        Waiting => "waiting",
        Completed => "completed",
        Failed => "failed",
        Cancelled => "cancelled",
        Interrupted => "interrupted",
        Stopped => "stopped",
    } default Failed
}

impl TaskStatus {
    pub(crate) fn from_run_status(status: RunStatus) -> Self {
        match status {
            RunStatus::Running => Self::Running,
            RunStatus::WaitingRetry | RunStatus::WaitingUser => Self::Waiting,
            RunStatus::Completed => Self::Completed,
            RunStatus::Cancelled => Self::Cancelled,
            RunStatus::Interrupted => Self::Interrupted,
            _ => Self::Failed,
        }
    }

    /// Finished: no run is expected to change it any more (`dedupe_key` is free again).
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Failed | Self::Cancelled | Self::Interrupted | Self::Stopped
        )
    }
}

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum TaskSource {
        Voice => "voice",
        Api => "api",
        Chat => "chat",
        Schedule => "schedule",
        Autoflow => "autoflow",
    } default Api
}

text_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum FollowupStatus {
        Pending => "pending",
        Submitted => "submitted",
        Cancelled => "cancelled",
    } default Pending
}
