//! Observation of a session family: live events and canonical snapshots.
use super::Orchestrator;
use crate::{CallerContext, FamilySnapshot, OrchestratorError, Subscription};

impl Orchestrator {
    /// Opens the event stream of one session family, addressed by its root session. Events are
    /// only a hint: subscribe before [`Self::snapshot`], refresh the snapshot when committed
    /// events arrive, and resubscribe plus resnapshot after `ResyncRequired` or end of stream.
    pub async fn subscribe(
        &self,
        caller: &CallerContext,
        root_session_id: &str,
    ) -> Result<Subscription, OrchestratorError> {
        let _admission = self.supervisor.admission().await?;
        self.store.check_root_scope(caller, root_session_id).await?;
        Ok(self.emitter.feed().subscribe(root_session_id))
    }

    /// Canonical state of a family, read in one transaction.
    pub async fn snapshot(
        &self,
        caller: &CallerContext,
        root_session_id: &str,
    ) -> Result<FamilySnapshot, OrchestratorError> {
        let _admission = self.supervisor.admission().await?;
        crate::store::settle_sql(self.store.family_snapshot(
            caller,
            root_session_id,
            self.runtime.page_size,
        ))
        .await
    }

    /// How often a host should refresh a snapshot while the family has active work.
    pub fn snapshot_refresh_interval(&self) -> std::time::Duration {
        self.runtime.snapshot_refresh
    }
}
