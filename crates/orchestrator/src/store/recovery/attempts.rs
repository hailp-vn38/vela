use super::*;

impl SessionStore {
    /// Lúc build, dưới owner lock: run còn `running` từ process trước không còn owner nào.
    /// Chuyển `interrupted` (`INTERRUPTED`) và invocation `running` (outcome chưa biết) thành
    /// `interrupted`; invocation `requested` giữ nguyên (chưa từng chạy). Chưa tạo attempt mới.
    pub(crate) async fn mark_stale_runs_interrupted(&self) -> Result<u64, OrchestratorError> {
        let now = self.now_secs();
        let mut tx = self.pool.begin().await.map_err(db("begin stale scan"))?;
        sqlx::query(
            "UPDATE sessions SET state_revision = state_revision + 1, updated_at = unixepoch() \
             WHERE id IN (SELECT session_id FROM agent_runs WHERE status = 'running')",
        )
        .execute(&mut *tx)
        .await
        .map_err(db("bump stale sessions"))?;
        sqlx::query(
            "UPDATE tool_invocations SET status = 'interrupted', error_code = ?1, \
             finished_at = ?2 WHERE status = 'running' \
             AND run_id IN (SELECT id FROM agent_runs WHERE status = 'running')",
        )
        .bind(CODE_INTERRUPTED)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db("interrupt stale invocations"))?;
        let n = sqlx::query(
            "UPDATE agent_runs SET status = 'interrupted', error_code = ?1, \
             error_message = 'the process stopped before the run finished', \
             finished_at = ?2 WHERE status = 'running'",
        )
        .bind(CODE_INTERRUPTED)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db("interrupt stale runs"))?
        .rows_affected();
        tx.commit().await.map_err(db("commit stale scan"))?;
        Ok(n)
    }

    /// Thử phục hồi mọi attempt đáng phục hồi; child session trước parent để parent thấy
    /// trạng thái đã quyết định của child.
    pub(crate) async fn recover_all(
        &self,
        policy: &RecoveryPolicy<'_>,
    ) -> Result<RecoveryReport, OrchestratorError> {
        let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT r.id FROM agent_runs r JOIN sessions s ON s.id = r.session_id \
             WHERE {} ORDER BY (s.parent_session_id IS NULL), r.rowid",
            candidate_filter()
        )))
        .fetch_all(&self.pool)
        .await
        .map_err(db("list recoverable runs"))?;
        let mut report = RecoveryReport::default();
        for id in ids {
            tally(&mut report, self.recover_run(&id, policy).await?);
        }
        Ok(report)
    }

    /// Sau khi operator resolve một invocation của `session_id`: thử phục hồi session đó rồi
    /// parent của nó (parent có thể đang chờ child bị chặn).
    pub(crate) async fn recover_after_resolution(
        &self,
        session_id: &str,
        policy: &RecoveryPolicy<'_>,
    ) -> Result<RecoveryReport, OrchestratorError> {
        let mut report = RecoveryReport::default();
        let mut next = Some(session_id.to_owned());
        while let Some(sid) = next.take() {
            let id: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT r.id FROM agent_runs r WHERE r.session_id = ?1 AND {}",
                candidate_filter()
            )))
            .bind(&sid)
            .fetch_optional(&self.pool)
            .await
            .map_err(db("find recoverable run"))?;
            if let Some(id) = id {
                tally(&mut report, self.recover_run(&id, policy).await?);
            }
            next = sqlx::query_scalar("SELECT parent_session_id FROM sessions WHERE id = ?1")
                .bind(&sid)
                .fetch_optional(&self.pool)
                .await
                .map_err(db("read parent session"))?
                .flatten();
        }
        Ok(report)
    }

    /// Một transaction: quyết định `Resumed`/`Blocked`/`Exhausted` cho attempt `run_id`.
    pub(crate) async fn recover_run(
        &self,
        run_id: &str,
        policy: &RecoveryPolicy<'_>,
    ) -> Result<TurnRecovery, OrchestratorError> {
        let now = self.now_secs();
        let mut tx = self.pool.begin().await.map_err(db("begin recovery"))?;
        match recover_run_inner(&mut tx, run_id, policy, now).await {
            Ok(outcome) => {
                tx.commit().await.map_err(db("commit recovery"))?;
                Ok(outcome)
            }
            Err(e) => {
                let _ = tx.rollback().await;
                Err(e)
            }
        }
    }

    /// Ghi kết quả đã được operator xác minh cho invocation `interrupted`: tool-result
    /// message, terminal update và audit trong **một** transaction. Không replay tool.
    pub(crate) async fn resolve_invocation(
        &self,
        scope: (&str, &str),
        session_id: &str,
        invocation_id: &str,
        resolution: &Resolution,
    ) -> Result<(), OrchestratorError> {
        let mut tx = self.pool.begin().await.map_err(db("begin resolution"))?;
        match resolve_inner(&mut tx, scope, session_id, invocation_id, resolution).await {
            Ok(()) => {
                tx.commit().await.map_err(db("commit resolution"))?;
                Ok(())
            }
            Err(e) => {
                let _ = tx.rollback().await;
                Err(e)
            }
        }
    }
}
