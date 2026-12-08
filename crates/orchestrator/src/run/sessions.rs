//! Session commands and reads on a running orchestrator.
use super::Orchestrator;
use crate::OrchestratorError;

pub struct Sessions<'a>(pub(super) &'a Orchestrator);
impl Sessions<'_> {
    pub async fn history(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        page: crate::types::PageRequest,
    ) -> Result<crate::types::Page<crate::types::MessageView>, OrchestratorError> {
        crate::store::settle_sql(self.0.store.history_page(
            caller,
            session_id,
            page,
            self.0.runtime.page_size,
        ))
        .await
    }

    pub async fn result(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        turn_id: &str,
    ) -> Result<crate::types::AgentResult, OrchestratorError> {
        let mut result =
            crate::store::settle_sql(self.0.store.result(caller, session_id, turn_id)).await?;
        let preview = crate::store::settle_sql(self.0.artifacts.preview_for_turn(
            &caller.owner_id,
            &caller.workspace_id,
            session_id,
            turn_id,
        ))
        .await?;
        result.artifact_preview = preview.items;
        result.artifacts_next_cursor = preview.next_cursor;
        Ok(result)
    }

    /// Cancels the active run of a session and of the child it is waiting on. Idempotent.
    pub async fn cancel(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        crate::store::settle_sql(async {
            self.0.store.authorize(caller, session_id).await?;
            // Parent first: it stops before its child is cancelled, so no fake child result is stored.
            let family = self.0.store.active_run_family(session_id).await?;
            // Every token first, so a child is not left running while its parent's status is read.
            let mut signalled = Vec::with_capacity(family.len());
            for run_id in &family {
                signalled.push(self.0.supervisor.cancel_run(run_id).await);
            }
            for (run_id, signalled) in family.iter().zip(signalled) {
                // A worker that has already parked its run is past its last cancel check: the
                // run must be finished here. Its status is read after the token is cancelled.
                if signalled
                    && !matches!(
                        self.0.store.get_run(caller, run_id).await?.status,
                        crate::types::RunStatus::WaitingRetry
                            | crate::types::RunStatus::WaitingUser
                    )
                {
                    continue;
                }
                let cancelled = self
                    .0
                    .store
                    .finish_run_without_final(
                        run_id,
                        crate::types::RunStatus::Cancelled,
                        "CANCELLED",
                        "the run was cancelled",
                    )
                    .await?;
                if cancelled {
                    self.0
                        .emitter
                        .run_terminal(
                            run_id,
                            crate::types::RunStatus::Cancelled,
                            Some("CANCELLED"),
                        )
                        .await;
                } else {
                    // A worker was spawned in between.
                    self.0.supervisor.cancel_run(run_id).await;
                }
            }
            Ok(())
        })
        .await
    }

    /// Resumes a session (and the descendants it waits for) parked in `waiting_retry`/`waiting_user`.
    pub async fn resume_waiting(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.authorize(caller, session_id).await?;
        let report = self
            .0
            .recovery
            .resume_waiting(&self.0.store, session_id)
            .await?;
        if report.resumed == 0 {
            let message = if report.blocked + report.exhausted > 0 {
                "the waiting turn could not be resumed: recovery is blocked or exhausted"
            } else {
                "the session is not waiting to be resumed"
            };
            return Err(OrchestratorError::new(
                crate::ErrorCode::InvalidInput,
                message,
            ));
        }
        self.0.supervisor.notify();
        Ok(())
    }

    /// The run of a descendant this session is waiting for, with its retry reason and schedule.
    pub async fn waiting_descendant(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<Option<crate::types::WaitingDescendant>, OrchestratorError> {
        self.0.store.authorize(caller, session_id).await?;
        crate::store::settle_sql(self.0.store.waiting_descendant(session_id)).await
    }

    pub async fn create(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
    ) -> Result<String, OrchestratorError> {
        self.create_with_policy(caller, agent_id, crate::types::SessionPolicy::default())
            .await
    }
    pub async fn create_with_policy(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
        policy: crate::types::SessionPolicy,
    ) -> Result<String, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let agent =
            self.0.agents.get(agent_id).ok_or_else(|| {
                OrchestratorError::new(crate::ErrorCode::NotFound, "agent not found")
            })?;
        if agent.mode == crate::AgentMode::Subagent {
            return Err(OrchestratorError::new(
                crate::ErrorCode::PermissionDenied,
                "agent cannot be used as a root session",
            ));
        }
        crate::store::settle_sql(
            self.0
                .store
                .create_root_session_with(caller, agent_id, &policy),
        )
        .await
    }
}
