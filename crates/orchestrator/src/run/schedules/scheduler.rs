//! The scheduler loop: every tick it fires the schedules that are due by the `Clock`.
//! Recording a fire and creating its Task share one transaction, so a schedule fires once per
//! due time even across restarts.
use crate::run::tasks::TaskCtx;
use crate::schedule::ScheduleView;
use crate::schedule::time::{next_cron_ms, parse_timezone};
use crate::schedule::{ScheduleActionKind, ScheduleKind, ScheduleSessionMode, ScheduleStatus};
use crate::store::ScheduleFire;
use crate::task::{CreateTask, TaskEvent, TaskScope, TaskSource};
use crate::{ErrorCode, OrchestratorError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

pub(in crate::run) struct Scheduler {
    stop: CancellationToken,
    wake: Arc<Notify>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl Scheduler {
    pub(in crate::run) fn start(ctx: TaskCtx, tick: Duration) -> Self {
        let stop = CancellationToken::new();
        let wake = Arc::new(Notify::new());
        let handle = tokio::spawn(run_loop(ctx, tick, stop.clone(), wake.clone()));
        Self {
            stop,
            wake,
            handle: Mutex::new(Some(handle)),
        }
    }

    /// Looks for due schedules now instead of at the next tick.
    pub(in crate::run) fn wake(&self) {
        self.wake.notify_one();
    }

    /// Stops the loop and waits for the fire in flight, if any.
    pub(in crate::run) async fn stop(&self) {
        self.stop.cancel();
        let handle = self.handle.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.await;
        }
    }

    #[cfg(feature = "test-support")]
    pub(in crate::run) fn abort(&self) {
        if let Some(handle) = self.handle.lock().unwrap_or_else(|p| p.into_inner()).take() {
            handle.abort();
        }
    }
}

async fn run_loop(ctx: TaskCtx, tick: Duration, stop: CancellationToken, wake: Arc<Notify>) {
    loop {
        fire_due(&ctx, &stop).await;
        tokio::select! {
            biased;
            () = stop.cancelled() => break,
            () = wake.notified() => {}
            () = tokio::time::sleep(tick) => {}
        }
    }
}

async fn fire_due(ctx: &TaskCtx, stop: &CancellationToken) {
    let core = &ctx.tasks;
    let now = core.now_ms();
    let due = match core.store().due_schedules(now).await {
        Ok(due) => due,
        Err(error) => {
            tracing::warn!(%error, "scheduler could not list due schedules");
            return;
        }
    };
    for schedule in due {
        if stop.is_cancelled() {
            return;
        }
        if let Err(error) = fire_one(ctx, schedule, now).await {
            tracing::warn!(%error, "scheduler could not record a fire");
        }
    }
}

/// What the schedule becomes once the fire at `fired_at` is recorded.
fn after_fire(schedule: &ScheduleView, fired_at: i64) -> (ScheduleStatus, Option<i64>) {
    if schedule.schedule_kind == ScheduleKind::Once {
        return (ScheduleStatus::Completed, None);
    }
    let expr = schedule.cron_expr.as_deref().unwrap_or_default();
    let next = parse_timezone(&schedule.timezone).and_then(|tz| next_cron_ms(expr, tz, fired_at));
    match next {
        Ok((_, next)) => (ScheduleStatus::Active, Some(next)),
        Err(error) => {
            tracing::warn!(schedule_id = %schedule.id, %error, "invalid cron on fire; pausing");
            (ScheduleStatus::Paused, None)
        }
    }
}

async fn fire_one(
    ctx: &TaskCtx,
    schedule: ScheduleView,
    fired_at: i64,
) -> Result<(), OrchestratorError> {
    let core = &ctx.tasks;
    let Some(expected_due_at) = schedule.next_due_at else {
        return Ok(());
    };
    let (next_status, next_due_at) = after_fire(&schedule, fired_at);
    let fire = ScheduleFire {
        schedule_id: schedule.id.clone(),
        expected_due_at,
        fired_at,
        next_status,
        next_due_at,
    };
    if schedule.action_kind == ScheduleActionKind::NotifyOnly {
        if let Some(updated) = core.store().fire_schedule_without_task(&fire).await? {
            core.emit(TaskEvent::ReminderDue { schedule: updated });
        }
        return Ok(());
    }
    match ctx
        .create(spawn_request(&schedule), Some(fire.clone()))
        .await
    {
        Ok(Some(task)) => {
            if let Some(updated) = core.store().get_schedule_unscoped(&schedule.id).await? {
                core.emit(TaskEvent::ScheduleTriggered {
                    schedule: updated,
                    spawned_task_id: task.id,
                });
            }
        }
        Ok(None) => {}
        Err(error) if error.code() == ErrorCode::ShuttingDown => {}
        Err(error) => {
            // The same as the previous engine: a fire that cannot spawn still counts, so a
            // broken schedule does not retry every tick.
            tracing::warn!(schedule_id = %schedule.id, %error, "could not spawn scheduled task");
            core.store().fire_schedule_without_task(&fire).await?;
        }
    }
    Ok(())
}

fn spawn_request(schedule: &ScheduleView) -> CreateTask {
    let instructions = schedule
        .notes
        .as_deref()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(&schedule.title);
    let mut req = CreateTask::new(schedule.title.clone(), instructions);
    req.root_agent = schedule.agent_id.clone();
    req.source = TaskSource::Schedule;
    req.scope = TaskScope::new(&schedule.owner_id, &schedule.workspace_id);
    req.references = schedule.references.clone();
    req.schedule_id = Some(schedule.id.clone());
    if schedule.session_mode == ScheduleSessionMode::ReuseSession {
        req.existing_session_id = schedule.reused_session_id.clone();
    }
    req
}
