//! The stored form of a Schedule.
use super::{Priority, ScheduleActionKind, ScheduleKind, ScheduleSessionMode, ScheduleStatus};
use serde::{Deserialize, Serialize};

/// Timestamps are unix milliseconds from the `Clock` port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleView {
    pub id: String,
    pub owner_id: String,
    pub workspace_id: String,
    pub title: String,
    pub notes: Option<String>,
    pub action_kind: ScheduleActionKind,
    /// Root agent of the spawned Task; `None` picks the default root agent when it fires.
    pub agent_id: Option<String>,
    pub session_mode: ScheduleSessionMode,
    pub reused_session_id: Option<String>,
    pub priority: Priority,
    pub references: Vec<String>,
    pub schedule_kind: ScheduleKind,
    pub due_at: Option<i64>,
    pub cron_expr: Option<String>,
    pub timezone: String,
    pub status: ScheduleStatus,
    pub resolution_note: Option<String>,
    pub next_due_at: Option<i64>,
    pub last_run_at: Option<i64>,
    pub last_task_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}
