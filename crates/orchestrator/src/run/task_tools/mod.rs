//! Task and reminder tools: the raw JSON entry point and the `HostTool` wrappers that register
//! themselves for every orchestrator.
use super::Orchestrator;
use crate::ErrorCode;
use crate::task::tools::{TaskToolError, TaskToolSpec};
use crate::task::{TaskScope, TaskSource};
use serde_json::Value;

mod args;
mod call;
mod host;
mod reminder;

pub(super) use host::{Slot, host_tools};

/// Task and reminder tools of one [`Orchestrator`]; cheap to clone and own.
#[derive(Clone)]
pub struct TaskTools {
    orch: Orchestrator,
    /// Source of the Tasks `task_create` makes; [`TaskSource::Api`] unless the host sets it.
    source: TaskSource,
}

impl Clone for Orchestrator {
    fn clone(&self) -> Self {
        Self {
            core: self.core.clone(),
        }
    }
}

impl Orchestrator {
    pub fn task_tools(&self) -> TaskTools {
        TaskTools {
            orch: self.clone(),
            source: TaskSource::Api,
        }
    }
}

impl TaskTools {
    /// Tasks made through these tools get `source`, which also picks their run budget.
    pub fn with_source(mut self, source: TaskSource) -> Self {
        self.source = source;
        self
    }

    /// Definitions with the `target_agent` enum of the agents that may root a Task now.
    pub fn definitions(&self) -> Vec<TaskToolSpec> {
        crate::task::tools::definitions(&self.orch.tasks().available_agents())
    }

    /// Runs one tool by name for `scope`; `args` is the JSON the model would send.
    pub async fn call_raw(
        &self,
        scope: &TaskScope,
        name: &str,
        args: Value,
    ) -> Result<Value, TaskToolError> {
        use crate::task::tools::*;
        match name {
            TOOL_TASK_CREATE => self.task_create(scope, &args).await,
            TOOL_TASK_FOLLOWUP => self.task_followup(scope, &args).await,
            TOOL_TASK_LIST => self.task_list(scope, &args).await,
            TOOL_TASK_DETAIL => self.task_detail(scope, &args).await,
            TOOL_TASK_CANCEL => self.task_cancel(scope, &args).await,
            TOOL_TASK_DELETE => self.task_delete(scope, &args).await,
            TOOL_REMINDER_CREATE => self.reminder_create(scope, &args).await,
            TOOL_REMINDER_LIST => self.reminder_list(scope, &args).await,
            TOOL_REMINDER_COMPLETE => self.reminder_complete(scope, &args).await,
            TOOL_REMINDER_DELETE => self.reminder_delete(scope, &args).await,
            other => Err(TaskToolError::new(
                ErrorCode::InvalidInput,
                format!("unknown task/reminder tool '{other}'"),
            )),
        }
    }
}
