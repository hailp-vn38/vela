//! Row mapping of `schedules`.
use crate::schedule::{
    Priority, ScheduleActionKind, ScheduleKind, ScheduleSessionMode, ScheduleStatus, ScheduleView,
};
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

pub(super) fn encode_references(references: &[String]) -> String {
    serde_json::to_string(references).unwrap_or_else(|_| "[]".to_owned())
}

pub(super) fn map_schedule(row: &SqliteRow) -> ScheduleView {
    let action_kind: String = row.get("action_kind");
    let session_mode: String = row.get("session_mode");
    let priority: String = row.get("priority");
    let references: String = row.get("references_json");
    let schedule_kind: String = row.get("schedule_kind");
    let status: String = row.get("status");
    ScheduleView {
        id: row.get("id"),
        owner_id: row.get("owner_id"),
        workspace_id: row.get("workspace_id"),
        title: row.get("title"),
        notes: row.get("notes"),
        action_kind: ScheduleActionKind::from_db(&action_kind),
        agent_id: row.get("agent_id"),
        session_mode: ScheduleSessionMode::from_db(&session_mode),
        reused_session_id: row.get("reused_session_id"),
        priority: Priority::from_db(&priority),
        references: serde_json::from_str(&references).unwrap_or_default(),
        schedule_kind: ScheduleKind::from_db(&schedule_kind),
        due_at: row.get("due_at"),
        cron_expr: row.get("cron_expr"),
        timezone: row.get("timezone"),
        status: ScheduleStatus::from_db(&status),
        resolution_note: row.get("resolution_note"),
        next_due_at: row.get("next_due_at"),
        last_run_at: row.get("last_run_at"),
        last_task_id: row.get("last_task_id"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    }
}
