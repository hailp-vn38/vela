//! `reminder_*` handlers (schedules).
use super::TaskTools;
use super::args::{invalid, opt_str, opt_u32, req_str, string_vec};
use crate::OrchestratorError;
use crate::schedule::time::{parse_due_at_ms, parse_timezone};
use crate::schedule::{
    CreateSchedule, Priority, ScheduleActionKind, ScheduleFilter, ScheduleSessionMode,
    ScheduleStatus,
};
use crate::task::{ScopeFilter, TaskScope};
use serde_json::{Value, json};

type Out = Result<Value, OrchestratorError>;

fn parse_priority(raw: &str) -> Result<Priority, OrchestratorError> {
    [Priority::Low, Priority::Medium, Priority::High]
        .into_iter()
        .find(|p| p.as_str() == raw)
        .ok_or_else(|| invalid(format!("unknown priority '{raw}'")))
}

fn parse_action(raw: &str) -> Result<ScheduleActionKind, OrchestratorError> {
    [
        ScheduleActionKind::NotifyOnly,
        ScheduleActionKind::SpawnTask,
    ]
    .into_iter()
    .find(|a| a.as_str() == raw)
    .ok_or_else(|| invalid(format!("unknown action_kind '{raw}'")))
}

fn parse_schedule_status(raw: &str) -> Result<ScheduleStatus, OrchestratorError> {
    [
        ScheduleStatus::Pending,
        ScheduleStatus::Active,
        ScheduleStatus::Paused,
        ScheduleStatus::Completed,
        ScheduleStatus::Cancelled,
    ]
    .into_iter()
    .find(|s| s.as_str() == raw)
    .ok_or_else(|| invalid(format!("unknown reminder status '{raw}'")))
}

impl TaskTools {
    pub(super) async fn reminder_create(&self, scope: &TaskScope, args: &Value) -> Out {
        let target = opt_str(args, "target_agent");
        if let Some(agent) = target
            && !self
                .orch
                .tasks()
                .available_agents()
                .iter()
                .any(|a| a.agent_id == agent)
        {
            return Err(invalid(format!(
                "agent '{agent}' cannot be the root of a task"
            )));
        }
        let req = CreateSchedule {
            title: req_str(args, "title")?.to_owned(),
            notes: opt_str(args, "notes").map(String::from),
            action_kind: opt_str(args, "action_kind")
                .map(parse_action)
                .transpose()?
                .unwrap_or(ScheduleActionKind::NotifyOnly),
            root_agent: target.map(String::from),
            session_mode: ScheduleSessionMode::NewSession,
            priority: opt_str(args, "priority")
                .map(parse_priority)
                .transpose()?
                .unwrap_or(Priority::Medium),
            references: string_vec(args, "related_wiki_links"),
            scope: scope.clone(),
            due_at_iso: opt_str(args, "due_at").map(String::from),
            delay_seconds: args.get("delay_seconds").and_then(Value::as_u64),
            cron_expr: opt_str(args, "repeat_cron")
                .or_else(|| opt_str(args, "cron_expr"))
                .map(String::from),
            timezone: None,
        };
        let created = self.orch.schedules().create(req).await?;
        let next_run_at_iso = created.next_due_at.and_then(|ms| {
            let dt = chrono::DateTime::from_timestamp_millis(ms)?;
            match created.timezone.parse::<chrono_tz::Tz>() {
                Ok(tz) => Some(dt.with_timezone(&tz).to_rfc3339()),
                Err(_) => Some(dt.to_rfc3339()),
            }
        });
        Ok(json!({
            "reminder_id": created.id,
            "schedule_id": created.id,
            "title": created.title,
            "priority": created.priority.as_str(),
            "action_kind": created.action_kind.as_str(),
            "schedule_kind": created.schedule_kind.as_str(),
            "status": created.status.as_str(),
            "timezone": created.timezone,
            "next_run_at": created.next_due_at,
            "next_run_at_iso": next_run_at_iso,
            "related_wiki_links": created.references,
        }))
    }

    pub(super) async fn reminder_list(&self, scope: &TaskScope, args: &Value) -> Out {
        let tz = parse_timezone(&self.orch.tasks.default_timezone)?;
        let (status, active_only) = match opt_str(args, "status") {
            None | Some("pending") => (None, true),
            Some("all") => (None, false),
            Some(raw) => (Some(parse_schedule_status(raw)?), false),
        };
        let bound = |key| {
            opt_str(args, key)
                .map(|s| parse_due_at_ms(s, tz))
                .transpose()
        };
        let filter = ScheduleFilter {
            scope: ScopeFilter::Of(scope.clone()),
            status,
            active_only,
            action_kind: None,
            from_ms: bound("from_date")?,
            to_ms: bound("to_date")?,
            limit: Some(opt_u32(args, "limit").unwrap_or(20)),
        };
        let items = self.orch.schedules().list(&filter).await?;
        Ok(json!({ "count": items.len(), "reminders": items }))
    }

    pub(super) async fn reminder_complete(&self, scope: &TaskScope, args: &Value) -> Out {
        let updated = self
            .orch
            .schedules()
            .complete(
                req_str(args, "reminder_id")?,
                opt_str(args, "resolution_note"),
                &ScopeFilter::Of(scope.clone()),
            )
            .await?;
        Ok(json!({
            "reminder_id": updated.id,
            "status": updated.status.as_str(),
            "resolution_note": updated.resolution_note,
        }))
    }

    pub(super) async fn reminder_delete(&self, scope: &TaskScope, args: &Value) -> Out {
        let id = req_str(args, "reminder_id")?;
        self.orch
            .schedules()
            .delete(id, &ScopeFilter::Of(scope.clone()))
            .await?;
        Ok(json!({ "reminder_id": id, "deleted": true }))
    }
}
