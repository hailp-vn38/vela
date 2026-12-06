use super::*;
pub(super) async fn recover_run_inner(
    tx: &mut sqlx::SqliteConnection,
    run_id: &str,
    policy: &RecoveryPolicy<'_>,
    now: i64,
) -> Result<TurnRecovery, OrchestratorError> {
    // Ghi no-op đầu tiên để lấy write lock ngay (tránh SQLITE_BUSY_SNAPSHOT).
    let row = sqlx::query(
        "UPDATE agent_runs SET status = status WHERE id = ?1 \
         RETURNING session_id, agent_id, turn_id, resume_attempt, provider_id, model_id, \
         provider_config_fingerprint, error_code, budget_json",
    )
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("lock recovery run"))?;
    let Some(row) = row else {
        return Ok(TurnRecovery::NotApplicable);
    };
    let eligible: Option<i64> = sqlx::query_scalar(&format!(
        "SELECT 1 FROM agent_runs r WHERE r.id = ?1 AND {}",
        candidate_filter()
    ))
    .bind(run_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("check recovery eligibility"))?;
    if eligible.is_none() {
        return Ok(TurnRecovery::NotApplicable);
    }

    let session_id: String = row.try_get("session_id").map_err(db("read session"))?;
    let agent_id: String = row.try_get("agent_id").map_err(db("read agent"))?;
    let turn_id: String = row.try_get("turn_id").map_err(db("read turn"))?;
    let attempt: i64 = row.try_get("resume_attempt").map_err(db("read attempt"))?;
    let provider_id: String = row.try_get("provider_id").map_err(db("read provider"))?;
    let model_id: String = row.try_get("model_id").map_err(db("read model"))?;
    let fingerprint: Option<String> = row
        .try_get("provider_config_fingerprint")
        .map_err(db("read fingerprint"))?;
    let current_code: Option<String> = row.try_get("error_code").map_err(db("read code"))?;
    let raw_budget: Option<String> = row.try_get("budget_json").map_err(db("read budget"))?;

    if let Some(budget) = parse_budget(raw_budget.as_deref()) {
        if now >= budget.total_deadline_at {
            sqlx::query(
                "UPDATE agent_runs SET status = 'failed', error_code = ?1, \
                 error_message = 'the execution budget expired before recovery' WHERE id = ?2",
            )
            .bind(CODE_BUDGET_EXHAUSTED)
            .bind(run_id)
            .execute(&mut *tx)
            .await
            .map_err(db("mark budget expired before recovery"))?;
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
            return Ok(TurnRecovery::Exhausted);
        }
    }

    let unsettled = load_unsettled(tx, run_id).await?;
    let mut block: Option<(&'static str, &'static str)> = None;
    for inv in &unsettled {
        // `requested` chưa từng chạy; mọi trạng thái khác nghĩa là tool có thể đã tạo effect.
        if inv.status != "requested" && !(policy.replay_safe)(&inv.tool_name) {
            block = Some((
                CODE_OUTCOME_UNKNOWN,
                "a tool call started but its outcome was not recorded; an operator must resolve it",
            ));
            break;
        }
    }
    if block.is_none() {
        for inv in &unsettled {
            if let (Some(child), Some(turn)) = (&inv.child_session_id, &inv.child_turn_id) {
                if child_is_blocked(tx, child, turn).await? {
                    block = Some((
                        CODE_BLOCKED,
                        "the delegated subagent turn is blocked and must be recovered first",
                    ));
                    break;
                }
            }
        }
    }
    let route = (policy.route)(&agent_id);
    if block.is_none() {
        match &route {
            None => {
                block = Some((CODE_BLOCKED, "the run's agent is no longer configured"));
            }
            Some(r)
                if r.provider_id != provider_id
                    || r.model_id != model_id
                    || fingerprint.as_deref() != Some(r.fingerprint.as_str()) =>
            {
                block = Some((
                    CODE_CONFIG_CHANGED,
                    "the provider routing identity changed since the interrupted attempt; \
                     restore the original configuration to resume",
                ));
            }
            Some(_) => {}
        }
    }
    if let Some((code, message)) = block {
        set_blocked(
            tx,
            run_id,
            &session_id,
            current_code.as_deref(),
            code,
            message,
        )
        .await?;
        tracing::warn!(session_id = %session_id, run_id, code, "recovery blocked");
        return Ok(TurnRecovery::Blocked(code));
    }
    if delegation_closed(tx, &session_id, &turn_id).await? {
        set_blocked(
            tx,
            run_id,
            &session_id,
            current_code.as_deref(),
            CODE_DELEGATION_CLOSED,
            "the delegating tool call already has a result; the subagent turn was not resumed",
        )
        .await?;
        tracing::info!(session_id = %session_id, run_id, "child turn not resumed: delegation closed");
        return Ok(TurnRecovery::NotApplicable);
    }
    let route = route.expect("route checked above");

    let next = attempt + 1;
    let streak =
        crate::store::run::attempts_without_progress_on(&mut *tx, &session_id, &turn_id, attempt)
            .await?;
    if streak > policy.max_resume_attempt {
        let terminal_status = if current_code.as_deref() == Some(CODE_RETRY_DUE) {
            "failed"
        } else {
            "interrupted"
        };
        sqlx::query(
            "UPDATE agent_runs SET status = ?1, error_code = ?2, error_message = ?3 WHERE id = ?4",
        )
        .bind(terminal_status)
        .bind(CODE_EXHAUSTED)
        .bind("automatic recovery attempts are exhausted; the turn needs attention")
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("mark attempts exhausted"))?;
        if terminal_status == "failed" {
            // Run `failed` không chạy lại; không để invocation của tool Resumable treo `running`.
            sqlx::query(
                "UPDATE tool_invocations SET status = 'interrupted', error_code = ?1, \
                 finished_at = ?2 WHERE run_id = ?3 AND status IN ('requested', 'running')",
            )
            .bind(CODE_EXHAUSTED)
            .bind(now)
            .bind(run_id)
            .execute(&mut *tx)
            .await
            .map_err(db("interrupt invocations on exhausted retries"))?;
        }
        bump_revision(tx, &session_id).await?;
        tracing::warn!(session_id = %session_id, run_id, "recovery attempts exhausted");
        return Ok(TurnRecovery::Exhausted);
    }

    let new_run = new_id();
    let inserted = sqlx::query(
        "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, \
         provider_id, model_id, provider_config_fingerprint, status, started_at, budget_json) \
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'running', ?9, ?10)",
    )
    .bind(&new_run)
    .bind(&session_id)
    .bind(&agent_id)
    .bind(&turn_id)
    .bind(next)
    .bind(&route.provider_id)
    .bind(&route.model_id)
    .bind(&route.fingerprint)
    .bind(now)
    .bind(raw_budget)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
            return Ok(TurnRecovery::NotApplicable);
        }
        Err(e) => return Err(db("create recovery attempt")(e)),
    }
    // Invocation chưa settle chuyển sang attempt mới và chạy lại theo thứ tự provider.
    sqlx::query(
        "UPDATE tool_invocations SET run_id = ?1, status = 'requested', error_code = NULL, \
         finished_at = NULL WHERE run_id = ?2 AND status IN ('requested', 'running', 'interrupted')",
    )
    .bind(&new_run)
    .bind(run_id)
    .execute(&mut *tx)
    .await
    .map_err(db("move invocations"))?;
    bump_revision(tx, &session_id).await?;
    tracing::info!(
        session_id = %session_id,
        turn_id = %turn_id,
        previous_run_id = run_id,
        run_id = %new_run,
        resume_attempt = next,
        "interrupted turn resumed as a new attempt"
    );
    Ok(TurnRecovery::Resumed)
}

pub(super) async fn load_unsettled(
    tx: &mut sqlx::SqliteConnection,
    run_id: &str,
) -> Result<Vec<Unsettled>, OrchestratorError> {
    let rows = sqlx::query(
        "SELECT tool_name, status, child_session_id, child_turn_id FROM tool_invocations \
         WHERE run_id = ?1 AND status IN ('requested', 'running', 'interrupted') ORDER BY rowid",
    )
    .bind(run_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(db("load unsettled invocations"))?;
    rows.iter()
        .map(|r| {
            Ok(Unsettled {
                tool_name: r.try_get("tool_name").map_err(db("read tool"))?,
                status: r.try_get("status").map_err(db("read status"))?,
                child_session_id: r.try_get("child_session_id").map_err(db("read child"))?,
                child_turn_id: r.try_get("child_turn_id").map_err(db("read child turn"))?,
            })
        })
        .collect()
}

/// Tool call `subagent` của parent đã giao `child_turn` và đã có kết quả cuối (parent đã đi
/// tiếp). `false` cho root session hoặc khi parent vẫn đang chờ (vd. cùng bị ngắt do crash).
pub(super) async fn delegation_closed(
    tx: &mut sqlx::SqliteConnection,
    child_session: &str,
    child_turn: &str,
) -> Result<bool, OrchestratorError> {
    let closed: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM tool_invocations WHERE child_session_id = ?1 AND child_turn_id = ?2 \
         AND status IN ('completed', 'failed', 'cancelled')",
    )
    .bind(child_session)
    .bind(child_turn)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("read delegating invocation"))?;
    Ok(closed.is_some())
}

/// Child turn đang ở trạng thái chờ operator/config (không phải terminal cuối cùng).
pub(super) async fn child_is_blocked(
    tx: &mut sqlx::SqliteConnection,
    child_session: &str,
    child_turn: &str,
) -> Result<bool, OrchestratorError> {
    let row = sqlx::query(
        "SELECT status, error_code FROM agent_runs WHERE session_id = ?1 AND turn_id = ?2 \
         ORDER BY resume_attempt DESC LIMIT 1",
    )
    .bind(child_session)
    .bind(child_turn)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db("read child attempt"))?;
    let Some(row) = row else { return Ok(false) };
    let status: String = row.try_get("status").map_err(db("read child status"))?;
    let code: Option<String> = row.try_get("error_code").map_err(db("read child code"))?;
    Ok(status == "interrupted"
        && matches!(
            code.as_deref(),
            Some(CODE_OUTCOME_UNKNOWN | CODE_CONFIG_CHANGED | CODE_BLOCKED)
        ))
}

pub(super) async fn set_blocked(
    tx: &mut sqlx::SqliteConnection,
    run_id: &str,
    session_id: &str,
    current: Option<&str>,
    code: &str,
    message: &str,
) -> Result<(), OrchestratorError> {
    if current == Some(code) {
        return Ok(());
    }
    sqlx::query("UPDATE agent_runs SET error_code = ?1, error_message = ?2 WHERE id = ?3")
        .bind(code)
        .bind(sanitize_message(message))
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("mark blocked"))?;
    bump_revision(tx, session_id).await
}

pub(super) async fn bump_revision(
    tx: &mut sqlx::SqliteConnection,
    session_id: &str,
) -> Result<(), OrchestratorError> {
    sqlx::query(
        "UPDATE sessions SET state_revision = state_revision + 1, updated_at = unixepoch() \
         WHERE id = ?1",
    )
    .bind(session_id)
    .execute(&mut *tx)
    .await
    .map_err(db("bump revision"))?;
    Ok(())
}
