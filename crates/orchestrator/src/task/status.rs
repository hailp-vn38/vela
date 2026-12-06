//! Status and source enums of a Task and its followups.
use crate::types::RunStatus;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Running,
    Waiting,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
    Stopped,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
            Self::Stopped => "stopped",
        }
    }

    pub(crate) fn from_db(s: &str) -> Self {
        match s {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            "interrupted" => Self::Interrupted,
            "stopped" => Self::Stopped,
            _ => Self::Failed,
        }
    }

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSource {
    Voice,
    Api,
    Chat,
    Schedule,
    Autoflow,
}

impl TaskSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Voice => "voice",
            Self::Api => "api",
            Self::Chat => "chat",
            Self::Schedule => "schedule",
            Self::Autoflow => "autoflow",
        }
    }

    pub(crate) fn from_db(s: &str) -> Self {
        match s {
            "voice" => Self::Voice,
            "chat" => Self::Chat,
            "schedule" => Self::Schedule,
            "autoflow" => Self::Autoflow,
            _ => Self::Api,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowupStatus {
    Pending,
    Submitted,
    Cancelled,
}

impl FollowupStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Submitted => "submitted",
            Self::Cancelled => "cancelled",
        }
    }

    pub(crate) fn from_db(s: &str) -> Self {
        match s {
            "submitted" => Self::Submitted,
            "cancelled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }
}
