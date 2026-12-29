use super::*;

impl SessionStore {
    /// Run đang active (`running`, `waiting_retry`, `waiting_user`) của `session_id` và của child
    /// đang được invocation của nó chờ (depth 1).
    /// Thứ tự: chính session trước, child sau (parent phải dừng trước khi child bị hủy).
    pub(crate) async fn active_run_family(
        &self,
        session_id: &str,
    ) -> Result<Vec<String>, OrchestratorError> {
        let mut out: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM agent_runs WHERE session_id = ?1 \
             AND status IN ('running', 'waiting_retry', 'waiting_user')",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db("find active run"))?;
        let children: Vec<String> = sqlx::query_scalar(
            "SELECT r.id FROM tool_invocations ti \
             JOIN agent_runs pr ON pr.id = ti.run_id \
                  AND pr.status IN ('running', 'waiting_retry', 'waiting_user') \
             JOIN agent_runs r ON r.session_id = ti.child_session_id \
                  AND r.turn_id = ti.child_turn_id \
                  AND r.status IN ('running', 'waiting_retry', 'waiting_user') \
             WHERE ti.session_id = ?1 AND ti.child_session_id IS NOT NULL \
             AND ti.status IN ('requested', 'running')",
        )
        .bind(session_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db("find active children"))?;
        out.extend(children);
        Ok(out)
    }

    /// Danh sách `run_id` của các run `waiting_retry` đã tới hạn (`next_attempt_at <= now_secs()`)
    /// hoặc run đang chờ đã quá `budget.total_deadline_at`, sắp xếp child trước parent.
    pub(crate) async fn due_waiting_runs(&self) -> Result<Vec<String>, OrchestratorError> {
        let now = self.now_secs();
        sqlx::query_scalar(
            "SELECT r.id FROM agent_runs r JOIN sessions s ON s.id = r.session_id \
             WHERE (r.status = 'waiting_retry' AND r.next_attempt_at <= ?1) \
                OR (r.status IN ('waiting_retry', 'waiting_user') \
                    AND r.budget_json IS NOT NULL \
                    AND CAST(json_extract(r.budget_json, '$.total_deadline_at') AS INTEGER) <= ?1) \
             ORDER BY (s.parent_session_id IS NULL), COALESCE(r.next_attempt_at, 0), r.id",
        )
        .bind(now)
        .fetch_all(&self.pool)
        .await
        .map_err(db("list due waiting runs"))
    }

    /// Đánh thức mọi run `waiting_retry` đã tới hạn (hoặc đã hết `total_deadline_at`).
    pub(crate) async fn resume_due_waiting(
        &self,
        policy: &RecoveryPolicy<'_>,
    ) -> Result<RecoveryReport, OrchestratorError> {
        let due_ids = self.due_waiting_runs().await?;
        let mut report = RecoveryReport::default();
        let now = self.now_secs();
        for run_id in due_ids {
            let mut tx = self.pool.begin().await.map_err(db("begin resume due"))?;
            match wake_waiting_run_in_tx(&mut tx, &run_id, policy, now).await {
                Ok(Some(outcome)) => {
                    tx.commit().await.map_err(db("commit resume due"))?;
                    tally(&mut report, outcome);
                }
                Ok(None) => {
                    let _ = tx.rollback().await;
                }
                Err(e) => {
                    let _ = tx.rollback().await;
                    return Err(e);
                }
            }
        }
        Ok(report)
    }

    /// Tiếp tục ngay một session (và mọi con cháu đang được nó chờ) đang ở `waiting_retry`
    /// hoặc `waiting_user`. Báo cáo tách attempt mới tạo khỏi run bị chặn hoặc hết lượt.
    pub(crate) async fn resume_waiting_session(
        &self,
        session_id: &str,
        policy: &RecoveryPolicy<'_>,
    ) -> Result<RecoveryReport, OrchestratorError> {
        // Con cháu trước cha để cha thấy con đã được phục hồi.
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{WAITING_FAMILY_CTE} \
             SELECT r.id AS run_id, r.session_id AS sid FROM agent_runs r \
             JOIN family f ON f.sid = r.session_id \
             WHERE r.status IN ('waiting_retry', 'waiting_user') \
             ORDER BY f.depth DESC"
        )))
        .bind(session_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db("find waiting runs for session"))?;

        let now = self.now_secs();
        let mut report = RecoveryReport::default();
        for row in rows {
            let run_id: String = row.try_get("run_id").map_err(db("read run_id"))?;
            let sid: String = row.try_get("sid").map_err(db("read sid"))?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(db("begin resume waiting session"))?;
            match wake_waiting_run_in_tx(&mut tx, &run_id, policy, now).await {
                Ok(Some(outcome)) => {
                    tx.commit()
                        .await
                        .map_err(db("commit resume waiting session"))?;
                    tally(&mut report, outcome);
                }
                Ok(None) => {
                    let _ = tx.rollback().await;
                    continue;
                }
                Err(e) => {
                    let _ = tx.rollback().await;
                    return Err(e);
                }
            }
            let rep = self.recover_after_resolution(&sid, policy).await?;
            report.resumed += rep.resumed;
            report.blocked += rep.blocked;
            report.exhausted += rep.exhausted;
        }
        Ok(report)
    }

    /// Run đang chờ của con cháu còn được session này ủy quyền. Root khi đó vẫn `running`,
    /// nên đây là nguồn duy nhất để Task hiện đúng lý do và lịch chờ.
    pub(crate) async fn waiting_descendant(
        &self,
        session_id: &str,
    ) -> Result<Option<WaitingDescendant>, OrchestratorError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{WAITING_FAMILY_CTE} \
             SELECT r.session_id, r.retry_reason, r.next_attempt_at, r.error_code, r.error_message \
             FROM agent_runs r JOIN family f ON f.sid = r.session_id \
             WHERE f.depth > 0 AND r.status IN ('waiting_retry', 'waiting_user') \
             ORDER BY f.depth DESC, r.started_at LIMIT 1"
        )))
        .bind(session_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("find waiting descendant"))?;
        row.map(|r| {
            Ok(WaitingDescendant {
                session_id: r.try_get("session_id").map_err(db("read session"))?,
                retry_reason: r.try_get("retry_reason").map_err(db("read reason"))?,
                next_attempt_at: r.try_get("next_attempt_at").map_err(db("read schedule"))?,
                error_code: r.try_get("error_code").map_err(db("read code"))?,
                error_message: r.try_get("error_message").map_err(db("read message"))?,
            })
        })
        .transpose()
    }
}
