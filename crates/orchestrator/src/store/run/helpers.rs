//! Vòng đời của `agent_runs`: load, usage, steps, kết thúc.

use super::super::SessionStore;
use super::super::codec::{
    db, new_id, parse_budget, parse_policy, sanitize_message, text_json, text_of,
};
use super::super::types::RunRecord;
use crate::error::{ErrorCode, OrchestratorError};
use crate::types::{AgentResult, CallerContext, ResultError, RunBudget, RunStatus};
use sqlx::Row;

/// Số attempt liên tiếp tính tới `attempt` (kể cả nó) chưa tạo được step mới. Một turn dài có thể
/// gặp lỗi tạm thời rải rác; chỉ chuỗi không tiến độ mới được coi là không hồi phục được.
pub(in crate::store) async fn attempts_without_progress_on(
    conn: &mut sqlx::SqliteConnection,
    session_id: &str,
    turn_id: &str,
    attempt: i64,
) -> Result<u32, OrchestratorError> {
    let last_progress: Option<i64> = sqlx::query_scalar(
        "SELECT MAX(resume_attempt) FROM agent_runs \
         WHERE session_id = ?1 AND turn_id = ?2 AND steps > 0",
    )
    .bind(session_id)
    .bind(turn_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(db("find last attempt with progress"))?;
    let streak = attempt.saturating_sub(last_progress.unwrap_or(-1)).max(0);
    Ok(u32::try_from(streak).unwrap_or(u32::MAX))
}

pub(in crate::store) async fn turn_active_secs_on(
    conn: &mut sqlx::SqliteConnection,
    session_id: &str,
    turn_id: &str,
    budget: &RunBudget,
    now: i64,
) -> Result<u64, OrchestratorError> {
    let raw_secs: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(MAX(0, COALESCE(finished_at, ?3) - started_at)), 0) \
         FROM agent_runs WHERE session_id = ?1 AND turn_id = ?2",
    )
    .bind(session_id)
    .bind(turn_id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(db("sum turn attempt durations"))?;
    let ongoing_child_wait: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(MAX(0, ?2 - COALESCE(cr.finished_at, cr.started_at))), 0) \
         FROM tool_invocations ti \
         JOIN agent_runs pr ON pr.id = ti.run_id AND pr.status = 'running' \
         JOIN agent_runs cr ON cr.session_id = ti.child_session_id \
              AND cr.turn_id = ti.child_turn_id \
              AND cr.status IN ('waiting_retry', 'waiting_user') \
         WHERE ti.session_id = ?1 AND ti.status IN ('requested', 'running') \
           AND ti.child_session_id IS NOT NULL",
    )
    .bind(session_id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(db("sum ongoing child wait"))?;
    let raw = u64::try_from(raw_secs.max(0)).unwrap_or(u64::MAX);
    let ongoing = u64::try_from(ongoing_child_wait.max(0)).unwrap_or(0);
    let waited = budget.waited_secs.saturating_add(ongoing);
    Ok(raw.saturating_sub(waited))
}

pub(in crate::store) async fn turn_tokens_on(
    conn: &mut sqlx::SqliteConnection,
    session_id: &str,
    turn_id: &str,
) -> Result<u64, OrchestratorError> {
    let tokens: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(input_tokens + output_tokens), 0) \
         FROM agent_runs WHERE session_id = ?1 AND turn_id = ?2",
    )
    .bind(session_id)
    .bind(turn_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(db("sum turn tokens"))?;
    Ok(u64::try_from(tokens.max(0)).unwrap_or(u64::MAX))
}
