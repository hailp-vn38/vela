//! Schedules: one-shot and cron triggers stored in `orchestrator.db`, fired by a loop the
//! orchestrator spawns itself (`scheduler`), each fire creating a Task through the same path as
//! `Tasks::create`.
use super::Orchestrator;
use crate::OrchestratorError;
use crate::schedule::time::{next_cron_ms, parse_timezone};
use crate::schedule::{ScheduleFilter, ScheduleKind, ScheduleStatus, ScheduleView};
use crate::task::ScopeFilter;

mod create;
mod scheduler;

pub(super) use scheduler::Scheduler;

pub struct Schedules<'a>(pub(super) &'a Orchestrator);

impl Schedules<'_> {
    pub async fn get(
        &self,
        id: &str,
        scope: &ScopeFilter,
    ) -> Result<ScheduleView, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.tasks.store().get_schedule(scope, id).await
    }

    /// Soonest due first, at most `RuntimeConfig::page_size` entries.
    pub async fn list(
        &self,
        filter: &ScheduleFilter,
    ) -> Result<Vec<ScheduleView>, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0
            .tasks
            .store()
            .list_schedules(filter, self.0.runtime.page_size)
            .await
    }

    /// Marks the schedule done; it never fires again.
    pub async fn complete(
        &self,
        id: &str,
        note: Option<&str>,
        scope: &ScopeFilter,
    ) -> Result<ScheduleView, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let core = &self.0.tasks;
        core.store()
            .set_schedule_status(
                scope,
                id,
                ScheduleStatus::Completed,
                None,
                note,
                core.now_ms(),
            )
            .await
    }

    pub async fn pause(
        &self,
        id: &str,
        scope: &ScopeFilter,
    ) -> Result<ScheduleView, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let core = &self.0.tasks;
        core.store()
            .set_schedule_status(scope, id, ScheduleStatus::Paused, None, None, core.now_ms())
            .await
    }

    /// A cron schedule continues from the next matching time after now; a one-shot returns to
    /// its original due time (which fires right away when that is already past).
    pub async fn resume(
        &self,
        id: &str,
        scope: &ScopeFilter,
    ) -> Result<ScheduleView, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let core = &self.0.tasks;
        let store = core.store();
        let existing = store.get_schedule(scope, id).await?;
        let now = core.now_ms();
        let (status, next_due_at) = match existing.schedule_kind {
            ScheduleKind::Cron => {
                let expr = existing.cron_expr.as_deref().unwrap_or_default();
                let tz = parse_timezone(&existing.timezone)?;
                (ScheduleStatus::Active, next_cron_ms(expr, tz, now)?.1)
            }
            ScheduleKind::Once => (ScheduleStatus::Pending, existing.due_at.unwrap_or(now)),
        };
        let updated = store
            .set_schedule_status(scope, id, status, Some(next_due_at), None, now)
            .await?;
        self.0.scheduler.wake();
        Ok(updated)
    }

    pub async fn delete(&self, id: &str, scope: &ScopeFilter) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        self.0.tasks.store().delete_schedule(scope, id).await
    }
}
