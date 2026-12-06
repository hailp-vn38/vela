mod resolve;
mod resume;
mod wake;
use resolve::*;
use resume::*;
pub(super) use wake::session_awaits_reconciliation;
use wake::{WAITING_FAMILY_CTE, tally, wake_waiting_run_in_tx};
// - Attempt mới nhận lại các invocation chưa settle (đổi `run_id`, về `requested`) để chạy
//   tiếp đúng thứ tự provider; message của attempt cũ giữ nguyên `run_id` (lineage).

use sqlx::Row;

use super::Settled;
use super::codec::{budget_json, db, new_id, parse_budget, sanitize_message};
use super::{RunRoute, SessionStore};
use crate::error::{ErrorCode, OrchestratorError};
const CODE_OUTCOME_UNKNOWN: &str = "TOOL_OUTCOME_UNKNOWN";
use crate::types::{CODE_BUDGET_EXHAUSTED, WaitingDescendant};

pub(crate) const CODE_INTERRUPTED: &str = "INTERRUPTED";
pub(crate) const CODE_SHUTTING_DOWN: &str = "SHUTTING_DOWN";
pub(crate) const CODE_CONFIG_CHANGED: &str = "PROVIDER_CONFIG_CHANGED";
pub(crate) const CODE_BLOCKED: &str = "RECOVERY_BLOCKED";
pub(crate) const CODE_EXHAUSTED: &str = "RECOVERY_ATTEMPTS_EXHAUSTED";
pub(crate) const CODE_RETRY_DUE: &str = "RETRY_DUE";
/// Supervisor bỏ cuộc sau nhiều lần liên tiếp không commit được (store ghi lỗi kéo dài).
/// Phục hồi được ở lần khởi động sau, theo đúng điều kiện an toàn như mọi attempt khác.
pub(crate) const CODE_STORE_UNAVAILABLE: &str = "STORE_UNAVAILABLE";
/// Child turn không được resume vì tool call `subagent` của parent đã có kết quả (parent đã
/// nhận lỗi và đi tiếp): không ai tiêu thụ output nữa. Không chặn admission của child session.
pub(crate) const CODE_DELEGATION_CLOSED: &str = "DELEGATION_CLOSED";
/// Operator xác nhận tool không tạo side effect: invocation thành technical failure.
pub(crate) const CODE_NO_EFFECT: &str = "TOOL_NO_EFFECT_CONFIRMED";

/// `error_code` của một attempt `interrupted` mà startup/operator/supervisor được phép thử phục hồi.
/// `RECOVERY_ATTEMPTS_EXHAUSTED` cố ý không có ở đây: cần người xử lý, không vòng lặp vô hạn.
const RECOVERABLE_CODES: &str = "'INTERRUPTED','SHUTTING_DOWN','TOOL_OUTCOME_UNKNOWN',\
                                 'PROVIDER_CONFIG_CHANGED','RECOVERY_BLOCKED','STORE_UNAVAILABLE',\
                                 'RETRY_DUE'";

/// Điều kiện của attempt đáng được phục hồi (tham số `r` là alias của `agent_runs`): attempt
/// mới nhất của turn mới nhất trong session, đã `interrupted` vì lý do phục hồi được, và
/// session không còn run active (`running`, `waiting_retry`, `waiting_user`).
pub(super) fn candidate_filter() -> String {
    format!(
        "r.status = 'interrupted' AND r.error_code IN ({RECOVERABLE_CODES}) \
         AND r.resume_attempt = (SELECT MAX(x.resume_attempt) FROM agent_runs x \
              WHERE x.session_id = r.session_id AND x.turn_id = r.turn_id) \
         AND NOT EXISTS (SELECT 1 FROM agent_runs z WHERE z.session_id = r.session_id \
              AND z.turn_id <> r.turn_id AND z.rowid > r.rowid) \
         AND NOT EXISTS (SELECT 1 FROM agent_runs y WHERE y.session_id = r.session_id \
              AND y.status IN ('running', 'waiting_retry', 'waiting_user'))"
    )
}

/// Chính sách recovery do engine cung cấp (store không biết registry/tool).
pub(crate) struct RecoveryPolicy<'a> {
    /// Trần `resume_attempt` được phép tạo (attempt đầu tiên là 0).
    pub max_resume_attempt: u32,
    /// Routing hiện hành của agent; `None` nếu agent không còn được cấu hình.
    pub route: &'a (dyn Fn(&str) -> Option<RunRoute> + Sync),
    /// Tool có thể chạy lại an toàn dù outcome lần trước không xác định (skill, subagent đã
    /// idempotent theo invocation ID, tool ReadOnly). Tool không rõ → `false`.
    pub replay_safe: &'a (dyn Fn(&str) -> bool + Sync),
}

/// Kết luận phục hồi của một attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TurnRecovery {
    /// Đã tạo attempt mới (`running`) giữ nguyên `turn_id`.
    Resumed,
    /// Bị chặn: giữ `interrupted` với mã này; session/result phản ánh đúng trạng thái.
    Blocked(&'static str),
    /// Hết `resume_attempt`: cần người xử lý.
    Exhausted,
    /// Không còn điều kiện phục hồi (đã xử lý, session bận, turn đã cũ…).
    NotApplicable,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RecoveryReport {
    pub resumed: u32,
    pub blocked: u32,
    pub exhausted: u32,
}

/// Quyết định của operator đã được chuẩn hóa để store ghi trong một transaction.
pub(crate) struct Resolution {
    pub operator_id: String,
    pub evidence: String,
    /// Provider call ID mà operator tuyên bố outcome thuộc về (nếu có) — phải khớp invocation.
    pub outcome_call_id: Option<String>,
    pub settled: Settled,
}

struct Unsettled {
    tool_name: String,
    status: String,
    child_session_id: Option<String>,
    child_turn_id: Option<String>,
}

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
        let ids: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT r.id FROM agent_runs r JOIN sessions s ON s.id = r.session_id \
             WHERE {} ORDER BY (s.parent_session_id IS NULL), r.rowid",
            candidate_filter()
        ))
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
            let id: Option<String> = sqlx::query_scalar(&format!(
                "SELECT r.id FROM agent_runs r WHERE r.session_id = ?1 AND {}",
                candidate_filter()
            ))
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
        let rows = sqlx::query(&format!(
            "{WAITING_FAMILY_CTE} \
             SELECT r.id AS run_id, r.session_id AS sid FROM agent_runs r \
             JOIN family f ON f.sid = r.session_id \
             WHERE r.status IN ('waiting_retry', 'waiting_user') \
             ORDER BY f.depth DESC"
        ))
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
        let row = sqlx::query(&format!(
            "{WAITING_FAMILY_CTE} \
             SELECT r.session_id, r.retry_reason, r.next_attempt_at, r.error_code, r.error_message \
             FROM agent_runs r JOIN family f ON f.sid = r.session_id \
             WHERE f.depth > 0 AND r.status IN ('waiting_retry', 'waiting_user') \
             ORDER BY f.depth DESC, r.started_at LIMIT 1"
        ))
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
