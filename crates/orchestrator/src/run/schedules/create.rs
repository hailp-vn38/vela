//! `Schedules::create`: validation and the first due time.
use super::Schedules;
use crate::schedule::time::{next_cron_ms, parse_due_at_ms, parse_timezone};
use crate::schedule::{
    CreateSchedule, ScheduleActionKind, ScheduleKind, ScheduleStatus, ScheduleView,
};
use crate::{AgentMode, ErrorCode, OrchestratorError};

fn invalid(message: impl Into<String>) -> OrchestratorError {
    OrchestratorError::new(ErrorCode::InvalidInput, message)
}

fn non_empty(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

impl Schedules<'_> {
    pub async fn create(&self, req: CreateSchedule) -> Result<ScheduleView, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let core = &self.0.tasks;
        req.scope.validate()?;
        let title = req.title.trim().to_owned();
        if title.is_empty() {
            return Err(invalid("schedule title must not be empty"));
        }
        let agent_id = non_empty(req.root_agent);
        if req.action_kind == ScheduleActionKind::SpawnTask
            && let Some(id) = &agent_id
        {
            match core.env.agents.get(id) {
                None => return Err(invalid(format!("agent '{id}' is not configured"))),
                Some(agent) if agent.mode == AgentMode::Subagent => {
                    return Err(invalid(format!(
                        "agent '{id}' is a subagent and cannot be the root of a task"
                    )));
                }
                Some(_) => {}
            }
        }
        let tz_name = non_empty(req.timezone).unwrap_or_else(|| core.default_timezone.clone());
        let tz = parse_timezone(&tz_name)?;
        let now = core.now_ms();
        let (schedule_kind, due_at, cron_expr, next_due_at, status) =
            if let Some(expr) = req.cron_expr.as_deref().filter(|e| !e.trim().is_empty()) {
                let next = next_cron_ms(expr, &tz_name, now)?;
                (
                    ScheduleKind::Cron,
                    None,
                    Some(expr.trim().to_owned()),
                    next,
                    ScheduleStatus::Active,
                )
            } else if let Some(delay) = req.delay_seconds {
                let due = i64::try_from(delay)
                    .ok()
                    .and_then(|s| s.checked_mul(1000))
                    .and_then(|ms| now.checked_add(ms))
                    .ok_or_else(|| invalid("delay_seconds is out of range"))?;
                (
                    ScheduleKind::Once,
                    Some(due),
                    None,
                    due,
                    ScheduleStatus::Pending,
                )
            } else if let Some(raw) = req.due_at_iso.as_deref().filter(|d| !d.trim().is_empty()) {
                let due = parse_due_at_ms(raw, &tz)?;
                (
                    ScheduleKind::Once,
                    Some(due),
                    None,
                    due,
                    ScheduleStatus::Pending,
                )
            } else {
                return Err(invalid(
                    "schedule requires one of: cron_expr, delay_seconds or due_at_iso",
                ));
            };
        let schedule = ScheduleView {
            id: crate::store::new_id(),
            owner_id: req.scope.owner_id,
            workspace_id: req.scope.workspace_id,
            title,
            notes: non_empty(req.notes),
            action_kind: req.action_kind,
            agent_id,
            session_mode: req.session_mode,
            reused_session_id: None,
            priority: req.priority,
            references: req.references,
            schedule_kind,
            due_at,
            cron_expr,
            timezone: tz_name,
            status,
            resolution_note: None,
            next_due_at: Some(next_due_at),
            last_run_at: None,
            last_task_id: None,
            created_at: now,
            updated_at: now,
        };
        core.store().insert_schedule(&schedule).await?;
        self.0.scheduler.wake();
        Ok(schedule)
    }
}
