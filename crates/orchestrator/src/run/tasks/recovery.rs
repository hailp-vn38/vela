//! Startup recovery of Tasks. It runs on the same database as the sessions, so there is no
//! second store to reconcile: each unfinished Task is settled from the result of its own turn.
use super::core::TaskCore;
use crate::OrchestratorError;
use crate::store::TerminalUpdate;
use crate::task::{TaskEvent, TaskStatus};
use std::sync::Arc;

impl TaskCore {
    /// Settles every unfinished Task and re-attaches a watcher to those still running. Call it
    /// after the supervisor has resumed interrupted runs.
    pub(crate) async fn recover(self: &Arc<Self>) -> Result<(), OrchestratorError> {
        for task in self.store().list_active_tasks().await? {
            match self.settle_or_advance(&task).await {
                Ok(true) => {}
                Ok(false) => {
                    if let Ok(Some(latest)) = self.store().get_task_unscoped(&task.id).await
                        && !latest.status.is_terminal()
                    {
                        self.ensure_watcher(latest);
                    }
                }
                Err(error) => {
                    tracing::warn!(task_id = %task.id, %error, "task could not be reconciled");
                    let finished = self
                        .store()
                        .finish_task(
                            &task.id,
                            TerminalUpdate {
                                status: TaskStatus::Interrupted,
                                output_preview: None,
                                error_code: Some("RECOVERY_FAILED"),
                                error_message: Some("Task session could not be reconciled on startup"),
                            },
                            self.now_ms(),
                        )
                        .await;
                    if let Ok(Some(task)) = finished {
                        self.emit(TaskEvent::Terminal { task });
                    }
                }
            }
        }
        Ok(())
    }
}
