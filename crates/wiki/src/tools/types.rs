use super::ReadBudget;
use crate::WikiError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

/// Per-call context. Timeouts and concurrency limits belong to the caller.
#[derive(Debug, Clone)]
pub struct CallCtx {
    pub access: Access,
    pub cancel: CancellationToken,
    pub budget: ReadBudget,
}

impl CallCtx {
    /// A context with a fresh cancel token and the default read budget.
    pub fn new(access: Access) -> Self {
        Self {
            access,
            cancel: CancellationToken::new(),
            budget: ReadBudget::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum ToolError {
    #[error("knowledge_tool_denied")]
    Denied,
    #[error("invalid_arguments: {0}")]
    InvalidArguments(String),
    #[error("knowledge_tool_error: {0}")]
    ExecutionFailed(String),
    #[error("knowledge_tool_unavailable")]
    Unavailable,
    #[error("knowledge_tool_cancelled")]
    Cancelled,
    /// Never produced here; callers that enforce a timeout report it with this.
    #[error("knowledge_tool_timeout")]
    Timeout,
    #[error("knowledge vault is read-only")]
    ReadOnly,
}

impl From<WikiError> for ToolError {
    fn from(error: WikiError) -> Self {
        match error {
            WikiError::ReadOnly => Self::ReadOnly,
            WikiError::InvalidPath(message) => Self::InvalidArguments(message),
            other => Self::ExecutionFailed(other.to_string()),
        }
    }
}
