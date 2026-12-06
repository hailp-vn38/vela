//! Read API and housekeeping of sessions: listing, searching, runs, turns, delete, archive.
//! Every call checks the owner and workspace of the `CallerContext`.
use super::Sessions;
use crate::types::{
    HistoryHit, HistorySearch, RunSummary, SessionFilter, SessionSearch, SessionSummary,
    TurnSummary,
};
use crate::{CallerContext, OrchestratorError, Page, PageRequest};

impl Sessions<'_> {
    /// Root sessions of the caller (no children), newest first, filtered by metadata.
    pub async fn list(
        &self,
        caller: &CallerContext,
        filter: &SessionFilter,
        page: PageRequest,
    ) -> Result<Page<SessionSummary>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .store
            .list_root_sessions(caller, filter, None, page, self.0.runtime.page_size)
            .await
    }

    /// Like [`Self::list`], keeping families whose agent id or user/assistant text matches.
    pub async fn search(
        &self,
        caller: &CallerContext,
        search: &SessionSearch,
        page: PageRequest,
    ) -> Result<Page<SessionSummary>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .store
            .list_root_sessions(
                caller,
                &search.filter,
                Some(&search.text),
                page,
                self.0.runtime.page_size,
            )
            .await
    }

    /// Metadata of one session, root or child.
    pub async fn get(
        &self,
        caller: &CallerContext,
        session_id: &str,
    ) -> Result<SessionSummary, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.get_session(caller, session_id).await
    }

    /// Every attempt of a session in creation order, retries included; `turn_id` narrows it.
    pub async fn list_runs(
        &self,
        caller: &CallerContext,
        session_id: &str,
        turn_id: Option<&str>,
        page: PageRequest,
    ) -> Result<Page<RunSummary>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .store
            .list_runs(caller, session_id, turn_id, page, self.0.runtime.page_size)
            .await
    }

    /// One run (attempt) by id.
    pub async fn get_run(
        &self,
        caller: &CallerContext,
        run_id: &str,
    ) -> Result<RunSummary, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.store.get_run(caller, run_id).await
    }

    /// Turns of a session in creation order with their attempts and committed output.
    pub async fn list_turns(
        &self,
        caller: &CallerContext,
        session_id: &str,
        page: PageRequest,
    ) -> Result<Page<TurnSummary>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .store
            .list_turns(caller, session_id, page, self.0.runtime.page_size)
            .await
    }

    /// Messages matching a keyword across the caller's sessions, newest first.
    pub async fn search_history(
        &self,
        caller: &CallerContext,
        search: &HistorySearch,
        page: PageRequest,
    ) -> Result<Page<HistoryHit>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .store
            .search_history(caller, search, page, self.0.runtime.page_size)
            .await
    }

    /// Permanently deletes a **root** session with every child, message, run, invocation and
    /// artifact (files included). `SESSION_BUSY` while the family has an active run: cancel it
    /// and wait first.
    pub async fn delete(
        &self,
        caller: &CallerContext,
        root_session_id: &str,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let keys = crate::store::settle_sql(self.0.store.delete_family(caller, root_session_id))
            .await?;
        self.0.artifacts.remove_committed(&keys).await;
        Ok(())
    }

    /// Blocks new turns; history stays readable and a running run is not cancelled. Idempotent.
    pub async fn archive(
        &self,
        caller: &CallerContext,
        session_id: &str,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        crate::store::settle_sql(self.0.store.archive_session(caller, session_id)).await?;
        self.0
            .emitter
            .committed_session(
                session_id,
                None,
                "session.changed",
                serde_json::json!({ "reason": "archived" }),
            )
            .await;
        Ok(())
    }

    /// Marks every operation of a remote session as deleted there; returns how many changed.
    pub async fn mark_remote_deleted(
        &self,
        remote_session_id: &str,
    ) -> Result<u64, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .store
            .mark_remote_session_deleted(remote_session_id)
            .await
    }
}
