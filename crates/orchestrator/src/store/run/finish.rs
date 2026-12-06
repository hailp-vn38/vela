//! Vòng đời của `agent_runs`: load, usage, steps, kết thúc.

use super::super::SessionStore;
use super::super::codec::{
    db, new_id, parse_budget, parse_policy, sanitize_message, text_json, text_of,
};
use super::super::types::RunRecord;
use crate::error::{ErrorCode, OrchestratorError};
use crate::types::{AgentResult, CallerContext, ResultError, RunBudget, RunStatus};
use sqlx::Row;

impl SessionStore {
    /// Tổng `(steps, input_tokens, output_tokens)` đã ghi nhận của `run_id`.
    pub(crate) async fn run_usage_summary(
        &self,
        run_id: &str,
    ) -> Result<Option<(u32, u64, u64)>, OrchestratorError> {
        let row =
            sqlx::query("SELECT steps, input_tokens, output_tokens FROM agent_runs WHERE id = ?1")
                .bind(run_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(db("read run usage summary"))?;
        let Some(row) = row else { return Ok(None) };
        let steps: i64 = row.try_get("steps").map_err(db("read steps"))?;
        let input: i64 = row.try_get("input_tokens").map_err(db("read input"))?;
        let output: i64 = row.try_get("output_tokens").map_err(db("read output"))?;
        Ok(Some((
            u32::try_from(steps).unwrap_or(u32::MAX),
            u64::try_from(input).unwrap_or_default(),
            u64::try_from(output).unwrap_or_default(),
        )))
    }

    /// Final assistant message, `final_message_id` và terminal `completed` cùng transaction.
    /// `Ok(None)`: run không còn `running` (đã terminal) — không ghi đè.
    pub(crate) async fn complete_run(
        &self,
        run_id: &str,
        text: &str,
        error_code: Option<&str>,
    ) -> Result<Option<String>, OrchestratorError> {
        let now = self.now_secs();
        let mut tx = self.pool.begin().await.map_err(db("begin completion"))?;
        let claimed = sqlx::query(
            "UPDATE sessions SET next_sequence = next_sequence + 1, \
             state_revision = state_revision + 1, updated_at = unixepoch() \
             WHERE id = (SELECT session_id FROM agent_runs WHERE id = ?1 AND status = 'running') \
             RETURNING id, next_sequence - 1 AS seq",
        )
        .bind(run_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db("claim final sequence"))?;
        let Some(row) = claimed else {
            let _ = tx.rollback().await;
            return Ok(None);
        };
        let session_id: String = row.try_get("id").map_err(db("read session"))?;
        let seq: i64 = row.try_get("seq").map_err(db("read sequence"))?;
        let message_id = new_id();
        sqlx::query(
            "INSERT INTO messages(id, session_id, sequence, role, content_json, run_id) \
             VALUES(?1, ?2, ?3, 'assistant', ?4, ?5)",
        )
        .bind(&message_id)
        .bind(&session_id)
        .bind(seq)
        .bind(text_json(text))
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("insert final message"))?;
        let error_message = error_code.map(|code| {
            if code == crate::types::CODE_BUDGET_EXHAUSTED {
                "the execution budget was reached; partial summary saved".to_owned()
            } else if code == crate::types::CODE_STEP_LIMIT_REACHED {
                "the agent step limit was reached; progress summary saved".to_owned()
            } else {
                code.to_owned()
            }
        });
        let changed = sqlx::query(
            "UPDATE agent_runs SET status = 'completed', final_message_id = ?1, \
             steps = steps + 1, finished_at = ?2, error_code = ?3, error_message = ?4 \
             WHERE id = ?5 AND status = 'running'",
        )
        .bind(&message_id)
        .bind(now)
        .bind(error_code)
        .bind(error_message)
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("finish run"))?
        .rows_affected();
        if changed != 1 {
            let _ = tx.rollback().await;
            return Ok(None);
        }
        tx.commit().await.map_err(db("commit completion"))?;
        Ok(Some(message_id))
    }

    /// Tạm dừng run sang `waiting_retry` (kèm `next_attempt_at`) hoặc `waiting_user` (`None`).
    /// Không đóng các invocation `requested` để attempt kế tiếp tiếp tục.
    pub(crate) async fn suspend_run(
        &self,
        run_id: &str,
        status: RunStatus,
        error_code: &str,
        error_message: &str,
        retry_reason: &str,
        next_attempt_at: Option<i64>,
    ) -> Result<bool, OrchestratorError> {
        debug_assert!(status.is_waiting());
        let now = self.now_secs();
        let mut tx = self.pool.begin().await.map_err(db("begin suspend"))?;
        let bumped = sqlx::query(
            "UPDATE sessions SET state_revision = state_revision + 1, updated_at = unixepoch() \
             WHERE id = (SELECT session_id FROM agent_runs WHERE id = ?1 AND status = 'running')",
        )
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("bump revision on suspend"))?
        .rows_affected();
        if bumped == 0 {
            let _ = tx.rollback().await;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE agent_runs SET status = ?1, error_code = ?2, error_message = ?3, \
             retry_reason = ?4, next_attempt_at = ?5, finished_at = ?6 \
             WHERE id = ?7 AND status = 'running'",
        )
        .bind(status.as_str())
        .bind(error_code)
        .bind(sanitize_message(error_message))
        .bind(retry_reason)
        .bind(next_attempt_at)
        .bind(now)
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("suspend run"))?;
        tx.commit().await.map_err(db("commit suspend"))?;
        Ok(true)
    }

    /// Terminal không-completed (failed/timed_out/interrupted/cancelled). `Ok(false)`:
    /// run không còn active (`running`/`waiting_retry`/`waiting_user`). Invocation chưa settle
    /// của run được đưa về terminal cùng transaction (không để `requested`/`running` treo) mà
    /// **không** giả outcome.
    ///
    /// `interrupted` là trạng thái có thể phục hồi (M5): invocation `running` (outcome chưa
    /// biết) thành `interrupted`, còn invocation `requested` (chưa từng chạy) được **giữ**
    /// `requested` để attempt phục hồi kế tiếp chạy chúng, không mất.
    pub(crate) async fn finish_run_without_final(
        &self,
        run_id: &str,
        status: RunStatus,
        error_code: &str,
        error_message: &str,
    ) -> Result<bool, OrchestratorError> {
        debug_assert!(status.is_terminal() && status != RunStatus::Completed);
        let now = self.now_secs();
        let mut tx = self.pool.begin().await.map_err(db("begin terminal"))?;
        let bumped = sqlx::query(
            "UPDATE sessions SET state_revision = state_revision + 1, updated_at = unixepoch() \
             WHERE id = (SELECT session_id FROM agent_runs WHERE id = ?1 \
                 AND status IN ('running', 'waiting_retry', 'waiting_user'))",
        )
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("bump revision"))?
        .rows_affected();
        if bumped == 0 {
            let _ = tx.rollback().await;
            return Ok(false);
        }
        sqlx::query(
            "UPDATE agent_runs SET status = ?1, error_code = ?2, error_message = ?3, \
             next_attempt_at = NULL, finished_at = COALESCE(finished_at, ?4) \
             WHERE id = ?5 AND status IN ('running', 'waiting_retry', 'waiting_user')",
        )
        .bind(status.as_str())
        .bind(error_code)
        .bind(sanitize_message(error_message))
        .bind(now)
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .map_err(db("finish run"))?;
        // `requested` chỉ được giữ cho run `interrupted` (có thể resume); mọi terminal khác
        // đưa chúng về terminal vì run đó sẽ không chạy lại.
        sqlx::query(
            "UPDATE tool_invocations SET status = ?1, error_code = ?2, finished_at = ?3 \
             WHERE run_id = ?4 AND (status = 'running' OR (status = 'requested' AND ?5))",
        )
        .bind(if status == RunStatus::Cancelled {
            "cancelled"
        } else {
            "interrupted"
        })
        .bind(error_code)
        .bind(now)
        .bind(run_id)
        .bind(status != RunStatus::Interrupted)
        .execute(&mut *tx)
        .await
        .map_err(db("interrupt invocations"))?;
        tx.commit().await.map_err(db("commit terminal"))?;
        Ok(true)
    }

    /// Projection của attempt mới nhất; `output` chỉ từ `final_message_id` của chính attempt đó.
    pub(crate) async fn result(
        &self,
        caller: &CallerContext,
        session_id: &str,
        turn_id: &str,
    ) -> Result<AgentResult, OrchestratorError> {
        self.authorize(caller, session_id).await?;
        self.load_result(session_id, turn_id).await
    }

    /// Như [`Self::result`] nhưng không kiểm scope: chỉ dùng nội bộ cho parent invocation đã
    /// được admit (child do runtime tạo, đã kiểm owner/workspace/ancestry lúc admission).
    pub(crate) async fn load_result(
        &self,
        session_id: &str,
        turn_id: &str,
    ) -> Result<AgentResult, OrchestratorError> {
        let row = sqlx::query(
            "SELECT id, resume_attempt, status, steps, input_tokens, output_tokens, \
             final_message_id, error_code, error_message, next_attempt_at, retry_reason \
             FROM agent_runs WHERE session_id = ?1 AND turn_id = ?2 \
             ORDER BY resume_attempt DESC LIMIT 1",
        )
        .bind(session_id)
        .bind(turn_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(db("load result"))?;
        let Some(row) = row else {
            return Err(OrchestratorError::new(
                ErrorCode::NotFound,
                "turn not found",
            ));
        };
        let run_id: String = row.try_get("id").map_err(db("read run id"))?;
        let attempt: i64 = row.try_get("resume_attempt").map_err(db("read attempt"))?;
        let status: String = row.try_get("status").map_err(db("read status"))?;
        let steps: i64 = row.try_get("steps").map_err(db("read steps"))?;
        let input_tokens: i64 = row.try_get("input_tokens").map_err(db("read input"))?;
        let output_tokens: i64 = row.try_get("output_tokens").map_err(db("read output"))?;
        let final_message_id: Option<String> =
            row.try_get("final_message_id").map_err(db("read final"))?;
        let error_code: Option<String> = row.try_get("error_code").map_err(db("read error"))?;
        let error_message: Option<String> =
            row.try_get("error_message").map_err(db("read error"))?;
        let next_attempt_at: Option<i64> = row
            .try_get("next_attempt_at")
            .map_err(db("read next_attempt_at"))?;
        let retry_reason: Option<String> = row
            .try_get("retry_reason")
            .map_err(db("read retry_reason"))?;

        let output = match &final_message_id {
            None => None,
            Some(id) => {
                let json: Option<String> = sqlx::query_scalar(
                    "SELECT content_json FROM messages \
                     WHERE id = ?1 AND run_id = ?2 AND session_id = ?3",
                )
                .bind(id)
                .bind(&run_id)
                .bind(session_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(db("load final message"))?;
                json.map(|j| text_of(&j))
            }
        };
        let partial_output = if output.is_some() {
            None
        } else {
            self.latest_turn_text(session_id, turn_id).await?
        };
        Ok(AgentResult {
            session_id: session_id.to_owned(),
            turn_id: turn_id.to_owned(),
            run_id,
            attempt: attempt as u32,
            status: RunStatus::parse(&status)
                .ok_or_else(|| OrchestratorError::new(ErrorCode::Internal, "unknown run status"))?,
            steps: u32::try_from(steps).unwrap_or(u32::MAX),
            input_tokens: u64::try_from(input_tokens).unwrap_or_default(),
            output_tokens: u64::try_from(output_tokens).unwrap_or_default(),
            output,
            partial_output,
            final_message_id,
            error: error_code.map(|code| ResultError {
                code,
                message: error_message.unwrap_or_default(),
            }),
            next_attempt_at,
            retry_reason,
            artifact_preview: Vec::new(),
            artifacts_next_cursor: None,
        })
    }
}
