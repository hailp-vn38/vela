//! `HostTool` wrappers over the catalog. They are built before the orchestrator exists, so they
//! reach it through a slot that `build()` fills last (weakly, to avoid a reference cycle).
use super::TaskTools;
use crate::run::{Core, Orchestrator};
use crate::task::tools::{self, TaskToolSpec};
use crate::task::{TaskScope, TaskSource};
use crate::{HostTool, ToolContext, ToolDescriptor, ToolEffect, ToolError, ToolOutcome};
use std::sync::{Arc, OnceLock, Weak};

#[derive(Clone, Default)]
pub(in crate::run) struct Slot(Arc<OnceLock<Weak<Core>>>);

impl Slot {
    pub(in crate::run) fn set(&self, core: Weak<Core>) {
        let _ = self.0.set(core);
    }

    fn orchestrator(&self) -> Option<Orchestrator> {
        self.0.get()?.upgrade().map(|core| Orchestrator { core })
    }
}

struct TaskHostTool {
    slot: Slot,
    name: &'static str,
}

impl TaskHostTool {
    fn spec(&self) -> TaskToolSpec {
        let agents = self
            .slot
            .orchestrator()
            .map(|o| o.tasks().available_agents())
            .unwrap_or_default();
        tools::definitions(&agents)
            .into_iter()
            .find(|s| s.name == self.name)
            .expect("catalog name")
    }
}

#[async_trait::async_trait]
impl HostTool for TaskHostTool {
    fn descriptor(&self) -> ToolDescriptor {
        let spec = self.spec();
        let read_only = matches!(
            self.name,
            tools::TOOL_TASK_LIST | tools::TOOL_TASK_DETAIL | tools::TOOL_REMINDER_LIST
        );
        ToolDescriptor {
            name: spec.name,
            description: spec.description,
            input_schema: spec.parameters,
            effect: if read_only {
                ToolEffect::ReadOnly
            } else {
                ToolEffect::Mutating
            },
        }
    }

    async fn execute(
        &self,
        ctx: ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError> {
        let orch = self.slot.orchestrator().ok_or_else(|| ToolError {
            code: "SHUTTING_DOWN".into(),
            message: "orchestrator is shut down".into(),
        })?;
        let scope = TaskScope::new(
            ctx.scope().owner_id.clone(),
            ctx.scope().workspace_id.clone(),
        );
        // A Task made by an agent keeps the source of the Task it runs in.
        let source = orch
            .tasks
            .store()
            .task_source_of_session(&ctx.scope().root_session_id)
            .await
            .map_err(|e| ToolError {
                code: e.code().as_str().to_owned(),
                message: e.message().to_owned(),
            })?
            .unwrap_or(TaskSource::Api);
        let value = TaskTools { orch, source }
            .call_raw(&scope, self.name, args)
            .await
            .map_err(|e| ToolError {
                code: e.code().as_str().to_owned(),
                message: e.message().to_owned(),
            })?;
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string()),
            metadata: value,
        })
    }
}

/// One tool per catalog name, bound to `slot`.
pub(in crate::run) fn host_tools(slot: &Slot) -> Vec<Arc<dyn HostTool>> {
    tools::NAMES
        .iter()
        .map(|name| {
            Arc::new(TaskHostTool {
                slot: slot.clone(),
                name,
            }) as Arc<dyn HostTool>
        })
        .collect()
}
