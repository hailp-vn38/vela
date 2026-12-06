//! `(owner_id, workspace_id)` isolation of Tasks.
use crate::{CallerContext, ErrorCode, OrchestratorError, ToolScope};
use serde::{Deserialize, Serialize};

pub const DEFAULT_OWNER_ID: &str = "personal";
pub const DEFAULT_WORKSPACE_ID: &str = "homelab";

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TaskScope {
    pub owner_id: String,
    pub workspace_id: String,
}

impl Default for TaskScope {
    fn default() -> Self {
        Self::new(DEFAULT_OWNER_ID, DEFAULT_WORKSPACE_ID)
    }
}

impl TaskScope {
    pub fn new(owner_id: impl Into<String>, workspace_id: impl Into<String>) -> Self {
        Self {
            owner_id: owner_id.into(),
            workspace_id: workspace_id.into(),
        }
    }

    pub fn to_caller_context(&self) -> CallerContext {
        CallerContext::new(self.owner_id.clone(), self.workspace_id.clone())
    }

    pub fn from_tool_scope(scope: &ToolScope) -> Self {
        Self::new(scope.owner_id.clone(), scope.workspace_id.clone())
    }

    pub(crate) fn validate(&self) -> Result<(), OrchestratorError> {
        if self.owner_id.trim().is_empty() || self.workspace_id.trim().is_empty() {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "owner_id and workspace_id must not be empty",
            ));
        }
        Ok(())
    }
}

/// Which scopes a Task call may see: one scope, or every scope (Admin).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeFilter {
    Any,
    Of(TaskScope),
}

impl Default for ScopeFilter {
    fn default() -> Self {
        Self::Of(TaskScope::default())
    }
}

impl ScopeFilter {
    pub(crate) fn allows(&self, owner_id: &str, workspace_id: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Of(scope) => scope.owner_id == owner_id && scope.workspace_id == workspace_id,
        }
    }
}
