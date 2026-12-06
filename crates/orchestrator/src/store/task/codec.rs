//! Row mapping of `tasks` and `task_followups`.
use crate::task::{Followup, FollowupStatus, Task, TaskSource, TaskStatus};
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

pub(super) fn encode_references(references: &[String]) -> String {
    serde_json::to_string(references).unwrap_or_else(|_| "[]".to_owned())
}

fn decode_references(raw: &str) -> Vec<String> {
    serde_json::from_str(raw).unwrap_or_default()
}

pub(super) fn map_task(row: &SqliteRow) -> Task {
    let status: String = row.get("status");
    let source: String = row.get("source");
    let references: String = row.get("references_json");
    Task {
        id: row.get("id"),
        owner_id: row.get("owner_id"),
        workspace_id: row.get("workspace_id"),
        title: row.get("title"),
        instructions: row.get("instructions"),
        agent_id: row.get("agent_id"),
        source: TaskSource::from_db(&source),
        schedule_id: row.get("schedule_id"),
        dedupe_key: row.get("dedupe_key"),
        session_id: row.get("session_id"),
        active_session_id: row.get("active_session_id"),
        followup_session_id: row.get("followup_session_id"),
        latest_turn_id: row.get("latest_turn_id"),
        status: TaskStatus::from_db(&status),
        active_subagent: row.get("active_subagent"),
        active_tool: row.get("active_tool"),
        progress_summary: row.get("progress_summary"),
        output_preview: row.get("output_preview"),
        references: decode_references(&references),
        wait_reason: row.get("wait_reason"),
        next_attempt_at: row.get("next_attempt_at"),
        error_code: row.get("error_code"),
        error_message: row.get("error_message"),
        created_at: row.get("created_at"),
        started_at: row.get("started_at"),
        updated_at: row.get("updated_at"),
        finished_at: row.get("finished_at"),
    }
}

pub(super) fn map_followup(row: &SqliteRow) -> Followup {
    let source: String = row.get("source");
    let status: String = row.get("status");
    Followup {
        id: row.get("id"),
        task_id: row.get("task_id"),
        text: row.get("text"),
        source: TaskSource::from_db(&source),
        status: FollowupStatus::from_db(&status),
        submitted_turn_id: row.get("submitted_turn_id"),
        created_at: row.get("created_at"),
        submitted_at: row.get("submitted_at"),
    }
}
