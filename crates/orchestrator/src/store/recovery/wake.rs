use super::*;
/// bị chặn). Dùng để từ chối input mới trước khi có model request tiếp theo.
pub(in crate::store) async fn session_awaits_reconciliation(
    tx: &mut sqlx::SqliteConnection,
    session_id: &str,
) -> Result<bool, OrchestratorError> {
    let blocked: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM agent_runs r WHERE r.session_id = ?1 AND r.status = 'interrupted' \
         AND r.error_code IN ('TOOL_OUTCOME_UNKNOWN', 'RECOVERY_BLOCKED') \
         AND r.resume_attempt = (SELECT MAX(x.resume_attempt) FROM agent_runs x \
              WHERE x.session_id = r.session_id AND x.turn_id = r.turn_id) \
         AND NOT EXISTS (SELECT 1 FROM agent_runs z WHERE z.session_id = r.session_id \
              AND z.turn_id <> r.turn_id AND z.rowid > r.rowid)",
    )
    .bind(session_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("check reconciliation state"))?;
    Ok(blocked.is_some())
}

/// Session gốc `?1` và các session con cháu còn được ủy quyền, kèm độ sâu.
pub(super) const WAITING_FAMILY_CTE: &str = "WITH RECURSIVE family(sid, depth) AS ( \
     SELECT ?1, 0 \
     UNION ALL \
     SELECT ti.child_session_id, f.depth + 1 FROM tool_invocations ti \
     JOIN family f ON ti.session_id = f.sid \
     WHERE ti.child_session_id IS NOT NULL AND ti.status IN ('requested', 'running') \
 )";

pub(super) fn tally(report: &mut RecoveryReport, outcome: TurnRecovery) {
    match outcome {
        TurnRecovery::Resumed => report.resumed += 1,
        TurnRecovery::Blocked(_) => report.blocked += 1,
        TurnRecovery::Exhausted => report.exhausted += 1,
        TurnRecovery::NotApplicable => {}
    }
}

pub(super) async fn wake_waiting_run_in_tx(
    tx: &mut sqlx::SqliteConnection,
    run_id: &str,
    policy: &RecoveryPolicy<'_>,
    now: i64,
) -> Result<Option<TurnRecovery>, OrchestratorError> {
    let row = sqlx::query(
        "UPDATE agent_runs SET status = status \
         WHERE id = ?1 AND status IN ('waiting_retry', 'waiting_user') \
         RETURNING session_id, turn_id, started_at, finished_at, budget_json",
    )
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("lock waiting run"))?;
    let Some(row) = row else {
        return Ok(None);
    };
    let session_id: String = row.try_get("session_id").map_err(db("read session"))?;
    let turn_id: String = row.try_get("turn_id").map_err(db("read turn"))?;
    let started_at: i64 = row.try_get("started_at").map_err(db("read started_at"))?;
    let finished_at: Option<i64> = row.try_get("finished_at").map_err(db("read finished_at"))?;
    let raw_budget: Option<String> = row.try_get("budget_json").map_err(db("read budget_json"))?;

    let wait_start = finished_at.unwrap_or(started_at);
    let waited_delta = u64::try_from(now.saturating_sub(wait_start).max(0)).unwrap_or(0);
    if waited_delta > 0 {
        let parent_row = sqlx::query(
            "SELECT pr.id, pr.budget_json FROM tool_invocations ti \
             JOIN agent_runs pr ON pr.id = ti.run_id \
             WHERE ti.child_session_id = ?1 AND ti.child_turn_id = ?2 \
               AND ti.status IN ('requested', 'running', 'interrupted') \
             LIMIT 1",
        )
        .bind(&session_id)
        .bind(&turn_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db("find parent run for child wait credit"))?;
        if let Some(parent_row) = parent_row {
            let parent_run_id: String =
                parent_row.try_get("id").map_err(db("read parent run id"))?;
            let parent_budget_raw: Option<String> = parent_row
                .try_get("budget_json")
                .map_err(db("read parent budget"))?;
            if let Some(mut parent_budget) = parse_budget(parent_budget_raw.as_deref()) {
                parent_budget.waited_secs = parent_budget.waited_secs.saturating_add(waited_delta);
                sqlx::query("UPDATE agent_runs SET budget_json = ?1 WHERE id = ?2")
                    .bind(budget_json(&parent_budget))
                    .bind(&parent_run_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(db("credit child wait to parent budget"))?;
            }
        }
    }

    if let Some(budget) = parse_budget(raw_budget.as_deref()) {
        if now >= budget.total_deadline_at {
            sqlx::query(
                "UPDATE agent_runs SET status = 'failed', error_code = ?1, \
                 error_message = 'the execution budget expired while the run was waiting', \
                 next_attempt_at = NULL, finished_at = COALESCE(finished_at, ?2) \
                 WHERE id = ?3",
            )
            .bind(CODE_BUDGET_EXHAUSTED)
            .bind(now)
            .bind(run_id)
            .execute(&mut *tx)
            .await
            .map_err(db("expire waiting run on budget"))?;
            sqlx::query(
                "UPDATE tool_invocations SET status = 'interrupted', error_code = ?1, \
                 finished_at = ?2 WHERE run_id = ?3 AND status IN ('requested', 'running')",
            )
            .bind(CODE_BUDGET_EXHAUSTED)
            .bind(now)
            .bind(run_id)
            .execute(&mut *tx)
            .await
            .map_err(db("interrupt invocations on budget expiry"))?;
            bump_revision(tx, &session_id).await?;
            return Ok(Some(TurnRecovery::Exhausted));
        }
    }

    let changed = sqlx::query(
        "UPDATE agent_runs SET status = 'interrupted', error_code = ?1, \
         next_attempt_at = NULL, finished_at = COALESCE(finished_at, ?2) \
         WHERE id = ?3 AND status IN ('waiting_retry', 'waiting_user')",
    )
    .bind(CODE_RETRY_DUE)
    .bind(now)
    .bind(run_id)
    .execute(&mut *tx)
    .await
    .map_err(db("mark waiting run retry due"))?
    .rows_affected();
    if changed != 1 {
        return Ok(None);
    }
    recover_run_inner(tx, run_id, policy, now).await.map(Some)
}
