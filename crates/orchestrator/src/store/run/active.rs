//! Vòng đời của `agent_runs`: load, usage, steps, kết thúc.

use super::super::SessionStore;
use super::super::codec::{
    db, new_id, parse_budget, parse_policy, sanitize_message, text_json, text_of,
};
use super::super::types::RunRecord;
use crate::error::{ErrorCode, OrchestratorError};
use crate::types::{AgentResult, CallerContext, ResultError, RunBudget, RunStatus};
use sqlx::Row;

use super::{attempts_without_progress_on, turn_active_secs_on, turn_tokens_on};

impl SessionStore {
    #[cfg(test)]
    pub(crate) async fn running_run_ids(&self) -> Result<Vec<String>, OrchestratorError> {
        sqlx::query_scalar(
            "SELECT id FROM agent_runs WHERE status = 'running' ORDER BY started_at, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db("list running runs"))
    }

    /// Mọi claim `running` theo thứ tự admission, kèm cờ child (session có parent) để
    /// supervisor áp giới hạn concurrency chỉ cho root.
    pub(crate) async fn running_claims(&self) -> Result<Vec<(String, bool)>, OrchestratorError> {
        let rows = sqlx::query(
            "SELECT r.id, s.parent_session_id IS NOT NULL AS is_child FROM agent_runs r \
             JOIN sessions s ON s.id = r.session_id WHERE r.status = 'running' \
             ORDER BY r.started_at, r.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db("list running runs"))?;
        rows.iter()
            .map(|r| {
                Ok((
                    r.try_get("id").map_err(db("read run id"))?,
                    r.try_get("is_child").map_err(db("read child flag"))?,
                ))
            })
            .collect()
    }

    pub(crate) async fn load_run(
        &self,
        run_id: &str,
    ) -> Result<Option<RunRecord>, OrchestratorError> {
        let row = sqlx::query(
            "SELECT r.session_id, r.turn_id, r.resume_attempt, r.agent_id, r.provider_id, \
             r.model_id, r.status, s.owner_id, s.workspace_id, s.permissions_json, \
             s.parent_session_id \
             FROM agent_runs r JOIN sessions s ON s.id = r.session_id WHERE r.id = ?1",
        )
        .bind(run_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("load run"))?;
        let Some(row) = row else { return Ok(None) };
        let status: String = row.try_get("status").map_err(db("read run status"))?;
        let attempt: i64 = row.try_get("resume_attempt").map_err(db("read attempt"))?;
        let permissions: Option<String> =
            row.try_get("permissions_json").map_err(db("read policy"))?;
        Ok(Some(RunRecord {
            run_id: run_id.to_owned(),
            session_id: row.try_get("session_id").map_err(db("read run"))?,
            turn_id: row.try_get("turn_id").map_err(db("read run turn"))?,
            resume_attempt: u32::try_from(attempt).unwrap_or(u32::MAX),
            agent_id: row.try_get("agent_id").map_err(db("read run"))?,
            provider_id: row.try_get("provider_id").map_err(db("read run"))?,
            model_id: row.try_get("model_id").map_err(db("read run"))?,
            status: RunStatus::parse(&status)
                .ok_or_else(|| OrchestratorError::new(ErrorCode::Internal, "unknown run status"))?,
            owner_id: row.try_get("owner_id").map_err(db("read run"))?,
            workspace_id: row.try_get("workspace_id").map_err(db("read run"))?,
            policy: parse_policy(permissions.as_deref()),
            parent_session_id: row
                .try_get("parent_session_id")
                .map_err(db("read run parent"))?,
        }))
    }

    /// Số step đã commit của run (assistant message có tool call hoặc final).
    pub(crate) async fn run_steps(&self, run_id: &str) -> Result<u32, OrchestratorError> {
        let steps: Option<i64> = sqlx::query_scalar("SELECT steps FROM agent_runs WHERE id = ?1")
            .bind(run_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(db("read run steps"))?;
        Ok(steps.unwrap_or(0).max(0) as u32)
    }

    /// Tổng số step đã commit xuyên suốt mọi attempt của cùng `(session_id, turn_id)`.
    pub(crate) async fn turn_steps(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<u32, OrchestratorError> {
        let steps: Option<i64> = sqlx::query_scalar(
            "SELECT COALESCE(SUM(steps), 0) FROM agent_runs WHERE session_id = ?1 AND turn_id = ?2",
        )
        .bind(session_id)
        .bind(turn_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("read turn steps"))?;
        Ok(steps.unwrap_or(0).max(0) as u32)
    }

    /// Xem [`attempts_without_progress_on`].
    pub(crate) async fn attempts_without_progress(
        &self,
        session_id: &str,
        turn_id: &str,
        attempt: u32,
    ) -> Result<u32, OrchestratorError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(db("acquire connection for retry streak"))?;
        attempts_without_progress_on(&mut conn, session_id, turn_id, i64::from(attempt)).await
    }

    /// Văn bản assistant gần nhất của `(session_id, turn_id)`; nếu chưa có thì lấy tool result
    /// gần nhất (không tính kết quả lỗi).
    pub(crate) async fn latest_turn_text(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<Option<String>, OrchestratorError> {
        let assistant_jsons: Vec<String> = sqlx::query_scalar(
            "SELECT m.content_json FROM messages m \
             JOIN agent_runs r ON r.id = m.run_id \
             WHERE m.session_id = ?1 AND r.turn_id = ?2 AND m.role = 'assistant' \
             ORDER BY m.sequence DESC LIMIT 16",
        )
        .bind(session_id)
        .bind(turn_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db("load turn assistant messages"))?;
        if let Some(found) = assistant_jsons
            .into_iter()
            .map(|j| text_of(&j))
            .find(|t| !t.trim().is_empty())
        {
            return Ok(Some(found));
        }
        let tool_jsons: Vec<String> = sqlx::query_scalar(
            "SELECT m.content_json FROM messages m \
             JOIN agent_runs r ON r.id = m.run_id \
             WHERE m.session_id = ?1 AND r.turn_id = ?2 AND m.role = 'tool' \
             ORDER BY m.sequence DESC LIMIT 16",
        )
        .bind(session_id)
        .bind(turn_id)
        .fetch_all(&self.pool)
        .await
        .map_err(db("load turn tool messages"))?;
        Ok(tool_jsons
            .into_iter()
            .map(|j| text_of(&j))
            .find(|t| !t.trim().is_empty()))
    }

    /// Số lần `llm_attempts` trong cùng `(session_id, turn_id)` ở bước `step` kết thúc với
    /// `outcome = 'REQUEST_LIMIT_EXCEEDED'`.
    pub(crate) async fn turn_step_limit_exceeded_count(
        &self,
        session_id: &str,
        turn_id: &str,
        step: u32,
    ) -> Result<u32, OrchestratorError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM llm_attempts a \
             JOIN agent_runs r ON r.id = a.run_id \
             WHERE r.session_id = ?1 AND r.turn_id = ?2 AND a.step = ?3 \
               AND a.outcome = 'REQUEST_LIMIT_EXCEEDED'",
        )
        .bind(session_id)
        .bind(turn_id)
        .bind(i64::from(step))
        .fetch_one(&self.pool)
        .await
        .map_err(db("count step limit exceeded"))?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    /// Danh sách `run_id` của các root run đang `running` nhưng thực chất đang chờ một subagent
    /// child ở trạng thái `waiting_retry` hoặc `waiting_user` (nhường slot `active_roots`).
    pub(crate) async fn roots_parked_on_waiting_child(
        &self,
    ) -> Result<std::collections::HashSet<String>, OrchestratorError> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT ti.run_id FROM tool_invocations ti \
             JOIN agent_runs pr ON pr.id = ti.run_id AND pr.status = 'running' \
             JOIN agent_runs cr ON cr.session_id = ti.child_session_id \
                  AND cr.turn_id = ti.child_turn_id \
                  AND cr.status IN ('waiting_retry', 'waiting_user') \
             WHERE ti.status = 'running' AND ti.child_session_id IS NOT NULL",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db("list roots parked on waiting child"))?;
        Ok(ids.into_iter().collect())
    }

    /// Cộng usage provider báo hoặc gateway ước lượng vào run đang chạy.
    pub(crate) async fn add_usage(
        &self,
        run_id: &str,
        input_tokens: u64,
        output_tokens: u64,
    ) -> Result<(), OrchestratorError> {
        sqlx::query(
            "UPDATE agent_runs SET input_tokens = input_tokens + ?2, \
             output_tokens = output_tokens + ?3 WHERE id = ?1 AND status = 'running'",
        )
        .bind(run_id)
        .bind(input_tokens.min(i64::MAX as u64) as i64)
        .bind(output_tokens.min(i64::MAX as u64) as i64)
        .execute(&self.pool)
        .await
        .map_err(db("add usage"))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_llm_attempt(
        &self,
        id: &str,
        run_id: &str,
        step: u32,
        first_byte_ms: Option<u64>,
        last_activity_ms: Option<u64>,
        chars_received: u64,
        outcome: &str,
    ) -> Result<(), OrchestratorError> {
        sqlx::query(
            "INSERT INTO llm_attempts(id, run_id, step, first_byte_ms, last_activity_ms, \
             chars_received, outcome) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(id)
        .bind(run_id)
        .bind(i64::from(step))
        .bind(first_byte_ms.map(|v| v.min(i64::MAX as u64) as i64))
        .bind(last_activity_ms.map(|v| v.min(i64::MAX as u64) as i64))
        .bind(chars_received.min(i64::MAX as u64) as i64)
        .bind(outcome)
        .execute(&self.pool)
        .await
        .map_err(db("record llm attempt"))?;
        Ok(())
    }

    /// Đọc `RunBudget` hiện hành của `run_id` (nếu có).
    pub(crate) async fn run_budget(
        &self,
        run_id: &str,
    ) -> Result<Option<RunBudget>, OrchestratorError> {
        let raw: Option<Option<String>> =
            sqlx::query_scalar("SELECT budget_json FROM agent_runs WHERE id = ?1")
                .bind(run_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(db("read run budget"))?;
        Ok(raw.flatten().and_then(|s| parse_budget(Some(s.as_str()))))
    }

    /// Tổng thời gian thực chạy (seconds) của `(session_id, turn_id)` qua mọi attempt,
    /// đã trừ `budget.waited_secs` và thời gian child đang ở `waiting_retry`/`waiting_user`.
    pub(crate) async fn turn_active_secs(
        &self,
        session_id: &str,
        turn_id: &str,
        budget: &RunBudget,
    ) -> Result<u64, OrchestratorError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(db("acquire connection for active secs"))?;
        turn_active_secs_on(&mut conn, session_id, turn_id, budget, self.now_secs()).await
    }

    /// Tổng token (`input_tokens + output_tokens`) đã ghi nhận xuyên suốt mọi attempt của turn.
    pub(crate) async fn turn_tokens(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<u64, OrchestratorError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(db("acquire connection for turn tokens"))?;
        turn_tokens_on(&mut conn, session_id, turn_id).await
    }

    /// Danh sách `root_session_id` có run đang `running` đã vượt quá `deadline + reserve`.
    pub(crate) async fn expired_budget_root_sessions(
        &self,
    ) -> Result<Vec<String>, OrchestratorError> {
        let rows = sqlx::query(
            "SELECT r.session_id, r.turn_id, r.budget_json, s.parent_session_id \
             FROM agent_runs r JOIN sessions s ON s.id = r.session_id \
             WHERE r.status = 'running' AND r.budget_json IS NOT NULL \
             ORDER BY (s.parent_session_id IS NOT NULL), r.started_at, r.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(db("list running runs with budget"))?;
        let now = self.now_secs();
        let mut expired_roots = Vec::new();
        for row in rows {
            let parent_sid: Option<String> = row
                .try_get("parent_session_id")
                .map_err(db("read parent_session_id"))?;
            if parent_sid.is_some() {
                continue;
            }
            let session_id: String = row.try_get("session_id").map_err(db("read session_id"))?;
            let turn_id: String = row.try_get("turn_id").map_err(db("read turn_id"))?;
            let raw: Option<String> = row.try_get("budget_json").map_err(db("read budget_json"))?;
            let Some(budget) = parse_budget(raw.as_deref()) else {
                continue;
            };
            let active_secs = self
                .turn_active_secs(&session_id, &turn_id, &budget)
                .await?;
            let hard_active = budget.active_limit_secs.saturating_add(budget.reserve_secs);
            let hard_total = budget
                .total_deadline_at
                .saturating_add(budget.reserve_secs.min(i64::MAX as u64) as i64);
            if active_secs >= hard_active || now >= hard_total {
                expired_roots.push(session_id);
            }
        }
        Ok(expired_roots)
    }
}
