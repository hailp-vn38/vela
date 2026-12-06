//! Submitting a turn, optionally with input artifacts and a budget.
use super::{Sessions, recovery};
use crate::types::{AcceptedTurn, SubmitOptions};
use crate::{ArtifactInput, ArtifactRef, CallerContext, ErrorCode, OrchestratorError};

/// Most input artifacts one `submit_with_artifacts*` call may attach.
pub const MAX_SUBMIT_ARTIFACTS: usize = 4;

impl Sessions<'_> {
    pub async fn submit(
        &self,
        caller: &CallerContext,
        session_id: &str,
        text: &str,
    ) -> Result<AcceptedTurn, OrchestratorError> {
        self.submit_with_options(caller, session_id, text, SubmitOptions::default())
            .await
    }

    /// Like [`Self::submit`], with [`SubmitOptions`] such as a `RunBudget`.
    pub async fn submit_with_options(
        &self,
        caller: &CallerContext,
        session_id: &str,
        text: &str,
        options: SubmitOptions,
    ) -> Result<AcceptedTurn, OrchestratorError> {
        // The gate is held until the commit: shutdown cannot close in between.
        let _admission = self.0.supervisor.admission().await?;
        if text.trim().is_empty() {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "text must not be empty",
            ));
        }
        let turn = crate::store::settle_sql(self.0.store.admit_turn_with_artifacts(
            caller,
            session_id,
            text,
            |agent_id| recovery::route_of(&self.0.agents, self.0.gateway.as_ref(), agent_id),
            &[],
            0,
            options.budget.as_ref(),
        ))
        .await?;
        self.admitted(session_id).await;
        Ok(turn)
    }

    /// Stages `inputs` (at most [`MAX_SUBMIT_ARTIFACTS`]) first so `build_text` can name their
    /// refs, then commits the turn, its message and the artifact rows in one transaction.
    pub async fn submit_with_artifacts<F>(
        &self,
        caller: &CallerContext,
        session_id: &str,
        inputs: Vec<ArtifactInput>,
        build_text: F,
    ) -> Result<(AcceptedTurn, Vec<ArtifactRef>), OrchestratorError>
    where
        F: FnOnce(&[ArtifactRef]) -> String,
    {
        self.submit_with_artifacts_and_options(
            caller,
            session_id,
            inputs,
            SubmitOptions::default(),
            build_text,
        )
        .await
    }

    /// Like [`Self::submit_with_artifacts`], with [`SubmitOptions`].
    pub async fn submit_with_artifacts_and_options<F>(
        &self,
        caller: &CallerContext,
        session_id: &str,
        inputs: Vec<ArtifactInput>,
        options: SubmitOptions,
        build_text: F,
    ) -> Result<(AcceptedTurn, Vec<ArtifactRef>), OrchestratorError>
    where
        F: FnOnce(&[ArtifactRef]) -> String,
    {
        let _admission = self.0.supervisor.admission().await?;
        if inputs.is_empty() {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "inputs must not be empty",
            ));
        }
        if inputs.len() > MAX_SUBMIT_ARTIFACTS {
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                format!("at most {MAX_SUBMIT_ARTIFACTS} artifacts may be submitted at once"),
            ));
        }
        let mut staged = Vec::with_capacity(inputs.len());
        for input in inputs {
            match self
                .0
                .artifacts
                .stage(&caller.owner_id, &caller.workspace_id, input)
                .await
            {
                Ok(item) => staged.push(item),
                Err(error) => {
                    self.0.artifacts.discard_staged(&staged).await;
                    return Err(crate::artifact::map_tool_error_to_orchestrator(error));
                }
            }
        }
        let refs: Vec<ArtifactRef> = staged.iter().map(|s| s.reference.clone()).collect();
        let text = build_text(&refs);
        if text.trim().is_empty() {
            self.0.artifacts.discard_staged(&staged).await;
            return Err(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "text must not be empty",
            ));
        }
        let pairs: Vec<(ArtifactRef, String)> = staged
            .iter()
            .map(|s| (s.reference.clone(), s.storage_key.clone()))
            .collect();
        let admitted = crate::store::settle_sql(self.0.store.admit_turn_with_artifacts(
            caller,
            session_id,
            &text,
            |agent_id| recovery::route_of(&self.0.agents, self.0.gateway.as_ref(), agent_id),
            &pairs,
            self.0.artifacts.workspace_quota_bytes(),
            options.budget.as_ref(),
        ))
        .await;
        match admitted {
            Ok(turn) => {
                self.admitted(session_id).await;
                Ok((turn, refs))
            }
            Err(error) => {
                self.0.artifacts.discard_staged(&staged).await;
                Err(error)
            }
        }
    }

    async fn admitted(&self, session_id: &str) {
        self.0
            .emitter
            .committed_session(session_id, None, "session.changed", serde_json::json!({}))
            .await;
        self.0.supervisor.notify();
    }
}
