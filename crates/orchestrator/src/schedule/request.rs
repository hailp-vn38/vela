//! Inputs of the `Schedules` handle.
use super::{Priority, ScheduleActionKind, ScheduleSessionMode, ScheduleStatus};
use crate::task::{ScopeFilter, TaskScope};

/// One of `cron_expr`, `delay_seconds` or `due_at_iso` is required (checked in that order).
#[derive(Debug, Clone)]
pub struct CreateSchedule {
    pub title: String,
    pub notes: Option<String>,
    pub action_kind: ScheduleActionKind,
    pub root_agent: Option<String>,
    pub session_mode: ScheduleSessionMode,
    pub priority: Priority,
    pub references: Vec<String>,
    pub scope: TaskScope,
    /// RFC 3339, a local time in `timezone`, or epoch milliseconds.
    pub due_at_iso: Option<String>,
    /// Delay from `Clock::now` for a quick one-shot timer.
    pub delay_seconds: Option<u64>,
    /// 5 fields (Unix) or 6 to 7 fields (with seconds).
    pub cron_expr: Option<String>,
    /// IANA name; `None` uses `OrchestratorConfig::default_timezone`.
    pub timezone: Option<String>,
}

impl CreateSchedule {
    fn base(title: String, action_kind: ScheduleActionKind) -> Self {
        Self {
            title,
            notes: None,
            action_kind,
            root_agent: None,
            session_mode: ScheduleSessionMode::NewSession,
            priority: Priority::Medium,
            references: Vec::new(),
            scope: TaskScope::default(),
            due_at_iso: None,
            delay_seconds: None,
            cron_expr: None,
            timezone: None,
        }
    }

    pub fn reminder(title: impl Into<String>, due_at_iso: impl Into<String>) -> Self {
        Self {
            due_at_iso: Some(due_at_iso.into()),
            ..Self::base(title.into(), ScheduleActionKind::NotifyOnly)
        }
    }

    /// `prompt` becomes the instructions of every spawned Task.
    pub fn scheduled_task(
        title: impl Into<String>,
        prompt: impl Into<String>,
        root_agent: impl Into<String>,
    ) -> Self {
        Self {
            notes: Some(prompt.into()),
            root_agent: Some(root_agent.into()),
            ..Self::base(title.into(), ScheduleActionKind::SpawnTask)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleFilter {
    pub scope: ScopeFilter,
    pub status: Option<ScheduleStatus>,
    /// Only `pending` and `active` schedules.
    pub active_only: bool,
    pub action_kind: Option<ScheduleActionKind>,
    /// Bounds on `next_due_at` (falling back to `due_at`, then `created_at`).
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    /// Clamped to `1..=RuntimeConfig::page_size`.
    pub limit: Option<u32>,
}
