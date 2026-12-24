//! Commands on an existing Task: cancel, delete, followup, resume, resolve a stuck tool.
//! Commands that delegate to `Sessions` leave the admission gate to the delegate.
use super::Tasks;
use super::core::lock;
use crate::store::TerminalUpdate;
use crate::task::{
    Followup, FollowupStatus, ResolveStuckTool, ScopeFilter, StuckToolDecision, Task, TaskEvent,
    TaskScope, TaskSource, TaskStatus,
};
use crate::{ErrorCode, OperatorContext, OrchestratorError, ToolOutcome, VerifiedToolResolution};

impl Tasks<'_> {
    pub async fn cancel(&self, id: &str, scope: &ScopeFilter) -> Result<Task, OrchestratorError> {
        let core = &self.0.tasks;
        let task = core.store().get_task(scope, id).await?;
        core.store().cancel_pending_followups(&task.id).await?;
        if task.status.is_terminal() {
            return Ok(task);
        }
        let caller = TaskScope::new(&task.owner_id, &task.workspace_id).to_caller_context();
        let _ = self
            .0
            .sessions()
            .cancel(&caller, &task.active_session_id)
            .await;
        let finished = core
            .store()
            .finish_task(
                &task.id,
                TerminalUpdate {
                    status: TaskStatus::Cancelled,
                    output_preview: None,
                    error_code: Some("CANCELLED"),
                    error_message: Some("Cancelled by caller"),
                },
                core.now_ms(),
            )
            .await?;
        match finished {
            Some(updated) => {
                core.emit(TaskEvent::Terminal {
                    task: updated.clone(),
                });
                Ok(updated)
            }
            None => Ok(task),
        }
    }

    /// Cancels the Task if needed, then removes it. Its session family goes with it unless
    /// another Task shares the session.
    pub async fn delete(&self, id: &str, scope: &ScopeFilter) -> Result<(), OrchestratorError> {
        let core = &self.0.tasks;
        let task = self.cancel(id, scope).await?;
        if let Some(handle) = lock(&core.watchers).remove(&task.id) {
            handle.abort();
        }
        let caller = TaskScope::new(&task.owner_id, &task.workspace_id).to_caller_context();
        if core
            .store()
            .count_tasks_for_session(&task.session_id)
            .await?
            <= 1
        {
            // The cancelled run may still be unwinding.
            let deadline = tokio::time::Instant::now() + core.env.runtime.shutdown_grace;
            loop {
                match self.0.sessions().delete(&caller, &task.session_id).await {
                    Err(e)
                        if e.code() == ErrorCode::SessionBusy
                            && tokio::time::Instant::now() < deadline =>
                    {
                        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    }
                    other => break other?,
                }
            }
            // The cascade removed the row.
        } else {
            core.store().delete_task(scope, &task.id).await?;
        }
        if let Some(session) = task.followup_session_id.as_deref() {
            let _ = self.0.sessions().delete(&caller, session).await;
        }
        core.emit(TaskEvent::Deleted {
            task_id: task.id,
            session_id: task.session_id,
            owner_id: task.owner_id,
            workspace_id: task.workspace_id,
            timestamp_ms: core.now_ms(),
        });
        Ok(())
    }

    /// Deletes Tasks that finished more than `older_than` ago, with their sessions and artifacts.
    /// The newest `keep_per_key` Tasks of each `dedupe_key` stay, for callers that count attempts
    /// from them. Removes at most 100 per call and returns how many.
    pub async fn prune(
        &self,
        older_than: std::time::Duration,
        keep_per_key: u32,
    ) -> Result<usize, OrchestratorError> {
        let core = &self.0.tasks;
        let age = i64::try_from(older_than.as_millis()).unwrap_or(i64::MAX);
        let before = core.now_ms().saturating_sub(age);
        let expired = core
            .store()
            .expired_task_ids(before, keep_per_key, 100)
            .await?;
        let mut deleted = 0;
        for id in expired {
            match self.delete(&id, &ScopeFilter::Any).await {
                Ok(()) => deleted += 1,
                // One Task that cannot go yet must not keep the others.
                Err(error) => {
                    tracing::warn!(task_id = %id, %error, "expired task could not be deleted");
                }
            }
        }
        Ok(deleted)
    }

    /// Queues `text` for the Task. A finished Task takes it as a new turn at once; otherwise it
    /// waits until the current turn ends.
    pub async fn send_followup(
        &self,
        id: &str,
        scope: &ScopeFilter,
        text: &str,
    ) -> Result<Followup, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let core = &self.0.tasks;
        let text = text.trim();
        if text.is_empty() {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "followup text must not be empty",
            ));
        }
        let task = core.store().get_task(scope, id).await?;
        let source = TaskSource::Api;
        if task.status.is_terminal() {
            if let Some(key) = &task.dedupe_key
                && core.store().find_active_task_by_key(key).await?.is_some()
            {
                return Err(OrchestratorError::new(
                    ErrorCode::InvalidInput,
                    "another unfinished task already has the same dedupe key",
                ));
            }
            let (session, prompt) = core.followup_target(&task, text).await?;
            let followup = core
                .store()
                .enqueue_followup(&task.id, text, source, core.now_ms())
                .await?;
            let caller = TaskScope::new(&task.owner_id, &task.workspace_id).to_caller_context();
            if let Ok(turn) = core.submit(&caller, &session, &prompt, source).await {
                core.store()
                    .mark_followup_submitted(&followup.id, &turn.turn_id, core.now_ms())
                    .await?;
                if let Some(updated) = core
                    .store()
                    .mark_task_turn_running(
                        &task.id,
                        &session,
                        &turn.turn_id,
                        "Running follow-up turn...",
                        core.now_ms(),
                    )
                    .await?
                {
                    core.ensure_watcher(updated);
                }
                return Ok(Followup {
                    status: FollowupStatus::Submitted,
                    submitted_turn_id: Some(turn.turn_id),
                    submitted_at: Some(core.now_ms()),
                    ..followup
                });
            }
            return Ok(followup);
        }
        let followup = core
            .store()
            .enqueue_followup(&task.id, text, source, core.now_ms())
            .await?;
        core.emit(TaskEvent::FollowupQueued {
            task_id: task.id.clone(),
            followup_id: followup.id.clone(),
            owner_id: task.owner_id.clone(),
            workspace_id: task.workspace_id.clone(),
        });
        core.ensure_watcher(task);
        Ok(followup)
    }

    /// Resumes a Task parked in `waiting_retry` or `waiting_user` without waiting for its schedule.
    pub async fn resume_waiting(
        &self,
        id: &str,
        scope: &ScopeFilter,
    ) -> Result<Task, OrchestratorError> {
        let core = &self.0.tasks;
        let task = core.store().get_task(scope, id).await?;
        let caller = TaskScope::new(&task.owner_id, &task.workspace_id).to_caller_context();
        self.0
            .sessions()
            .resume_waiting(&caller, &task.active_session_id)
            .await?;
        let updated = core
            .store()
            .clear_task_waiting(&task.id, "Resuming waiting turn...", core.now_ms())
            .await?
            .unwrap_or(task);
        core.ensure_watcher(updated.clone());
        Ok(updated)
    }

    /// Records an operator's verdict for a tool whose outcome was unknown, then lets the Task
    /// continue. The tool is never run again.
    pub async fn resolve_stuck_tool(
        &self,
        id: &str,
        request: ResolveStuckTool,
    ) -> Result<Task, OrchestratorError> {
        let core = &self.0.tasks;
        let task = core.store().get_task(&ScopeFilter::Any, id).await?;
        let operator =
            OperatorContext::new(request.operator_id, &task.owner_id, &task.workspace_id)
                .with_resolve_capability();
        let session = request
            .session_id
            .as_deref()
            .unwrap_or(&task.active_session_id);
        let decision = match request.decision {
            StuckToolDecision::NoEffect { evidence } => {
                VerifiedToolResolution::ConfirmedNoEffect { evidence }
            }
            StuckToolDecision::Completed {
                tool_call_id,
                result_text,
                evidence,
            } => VerifiedToolResolution::ConfirmedCompleted {
                outcome: ToolOutcome {
                    call_id: tool_call_id,
                    content: result_text,
                    metadata: serde_json::Value::Null,
                },
                evidence,
            },
        };
        self.0
            .resolve_interrupted_invocation(&operator, session, &request.invocation_id, decision)
            .await?;
        let updated = core
            .store()
            .reopen_task(
                &task.id,
                "Resuming after tool outcome was resolved...",
                core.now_ms(),
            )
            .await?
            .unwrap_or(task);
        core.ensure_watcher(updated.clone());
        Ok(updated)
    }
}
