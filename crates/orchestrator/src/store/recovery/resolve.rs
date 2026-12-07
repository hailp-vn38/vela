use super::*;
pub(super) async fn resolve_inner(
    tx: &mut sqlx::SqliteConnection,
    scope: (&str, &str),
    session_id: &str,
    invocation_id: &str,
    resolution: &Resolution,
) -> Result<(), OrchestratorError> {
    let not_found = || OrchestratorError::new(ErrorCode::NotFound, "invocation not found");
    // Ghi no-op để lấy write lock và đọc invocation trong cùng snapshot.
    let row = sqlx::query(
        "UPDATE tool_invocations SET status = status WHERE id = ?1 \
         RETURNING session_id, run_id, tool_call_id, status",
    )
    .bind(invocation_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("lock invocation"))?
    .ok_or_else(not_found)?;
    let inv_session: String = row.try_get("session_id").map_err(db("read session"))?;
    if inv_session != session_id {
        return Err(not_found());
    }
    let owner = sqlx::query("SELECT owner_id, workspace_id FROM sessions WHERE id = ?1")
        .bind(session_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db("load session scope"))?
        .ok_or_else(not_found)?;
    let (owner_id, workspace_id): (String, String) = (
        owner.try_get("owner_id").map_err(db("read owner"))?,
        owner
            .try_get("workspace_id")
            .map_err(db("read workspace"))?,
    );
    if owner_id != scope.0 || workspace_id != scope.1 {
        return Err(OrchestratorError::new(
            ErrorCode::PermissionDenied,
            "the session is outside the operator's scope",
        ));
    }

    let status: String = row.try_get("status").map_err(db("read status"))?;
    let run_id: String = row.try_get("run_id").map_err(db("read run"))?;
    let call_id: String = row.try_get("tool_call_id").map_err(db("read call id"))?;
    let invalid = |m: &str| OrchestratorError::new(ErrorCode::InvalidInput, m.to_owned());
    if status != "interrupted" {
        return Err(invalid("the invocation is not awaiting resolution"));
    }
    // Chỉ attempt mới nhất của turn mới nhất, đã `interrupted`, mới đang chờ operator resolve.
    let awaiting: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM agent_runs r WHERE r.id = ?1 AND r.status = 'interrupted' \
         AND r.resume_attempt = (SELECT MAX(x.resume_attempt) FROM agent_runs x \
              WHERE x.session_id = r.session_id AND x.turn_id = r.turn_id) \
         AND NOT EXISTS (SELECT 1 FROM agent_runs z WHERE z.session_id = r.session_id \
              AND z.turn_id <> r.turn_id AND z.rowid > r.rowid)",
    )
    .bind(&run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("check awaiting run"))?;
    if awaiting.is_none() {
        return Err(invalid("the invocation is not awaiting resolution"));
    }
    if let Some(claimed) = &resolution.outcome_call_id {
        if claimed != &call_id {
            return Err(invalid("the outcome does not belong to this invocation"));
        }
    }

    let failed = resolution.settled.failed;
    sqlx::query(
        "UPDATE tool_invocations SET status = ?2, result_json = ?3, error_code = ?4, \
         finished_at = unixepoch(), resolved_by = ?5, resolution_evidence = ?6, \
         resolved_at = unixepoch() WHERE id = ?1",
    )
    .bind(invocation_id)
    .bind(if failed { "failed" } else { "completed" })
    .bind(&resolution.settled.result_json)
    .bind(&resolution.settled.error_code)
    .bind(&resolution.operator_id)
    .bind(&resolution.evidence)
    .execute(&mut *tx)
    .await
    .map_err(db("resolve invocation"))?;
    let seq: i64 = sqlx::query_scalar(
        "UPDATE sessions SET next_sequence = next_sequence + 1, \
         state_revision = state_revision + 1, updated_at = unixepoch() \
         WHERE id = ?1 RETURNING next_sequence - 1",
    )
    .bind(session_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(db("claim resolution sequence"))?;
    sqlx::query(
        "INSERT INTO messages(id, session_id, sequence, role, content_json, \
         tool_call_id, tool_invocation_id, run_id) \
         VALUES(?1, ?2, ?3, 'tool', ?4, ?5, ?6, ?7)",
    )
    .bind(new_id())
    .bind(session_id)
    .bind(seq)
    .bind(
        serde_json::json!({ "text": resolution.settled.model_text, "is_error": failed })
            .to_string(),
    )
    .bind(&call_id)
    .bind(invocation_id)
    .bind(&run_id)
    .execute(&mut *tx)
    .await
    .map_err(db("insert resolution result"))?;
    Ok(())
}
