//! Long-running tool operations seen from the host.
use super::Orchestrator;
use crate::{OperationUpdate, OrchestratorError, ToolOperationSummary};

pub struct Operations<'a>(pub(super) &'a Orchestrator);

impl Operations<'_> {
    /// Every operation, oldest first, with the state of its invocation and session family.
    pub async fn list(&self) -> Result<Vec<ToolOperationSummary>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.list_tool_operations().await
    }

    /// Applies the set fields of `update` to one operation; `NotFound` for an unknown id.
    pub async fn update(
        &self,
        operation_id: &str,
        update: OperationUpdate,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.update_operation(operation_id, &update).await
    }

    /// Expires open operations past their deadline and fails those whose invocation ended.
    /// Returns how many changed.
    pub async fn sweep_stale(&self) -> Result<u64, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.sweep_stale_tool_operations().await
    }
}
