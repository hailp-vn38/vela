mod child;
use child::admit_child_inner;
// Admission của turn (Root) và child turn (delegation depth 1).

use super::SessionStore;
use super::artifact::PublishError;
use super::codec::{budget_json, db, new_id, parse_budget, parse_policy, policy_json, text_json};
use super::run::{turn_active_secs_on, turn_tokens_on};
use super::types::{ChildAdmission, ChildAdmitError, ChildTarget, RunRoute};
use crate::error::{ErrorCode, OrchestratorError};
use crate::types::{AcceptedTurn, ArtifactRef, CallerContext, RunBudget, SessionPolicy};
use sqlx::Row;

pub(in crate::store) enum AdmitInTxError {
    Rejected,
    Other(OrchestratorError),
}

impl SessionStore {
    /// Một transaction ngắn: cấp sequence, claim run `running` (partial unique index) và
    /// persist user message. Chỉ trả `AcceptedTurn` sau commit; không gọi LLM ở đây.
    #[cfg(test)]
    pub(crate) async fn admit_turn(
        &self,
        caller: &CallerContext,
        session_id: &str,
        text: &str,
        resolve: impl Fn(&str) -> Option<RunRoute>,
    ) -> Result<AcceptedTurn, OrchestratorError> {
        self.admit_turn_with_artifacts(caller, session_id, text, resolve, &[], 0, None)
            .await
    }

    /// Admit turn và đồng thời INSERT danh sách `staged` artifacts vào đúng `(session_id, turn_id)`
    /// vừa cấp phát trong cùng một write transaction SQLite.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn admit_turn_with_artifacts(
        &self,
        caller: &CallerContext,
        session_id: &str,
        text: &str,
        resolve: impl Fn(&str) -> Option<RunRoute>,
        staged: &[(ArtifactRef, String)],
        workspace_quota_bytes: u64,
        budget: Option<&RunBudget>,
    ) -> Result<AcceptedTurn, OrchestratorError> {
        let now = self.now_secs();
        let mut tx = self.pool.begin().await.map_err(db("begin admission"))?;
        let (turn, _run_id) =
            match Self::admit_turn_in_tx(&mut tx, caller, session_id, text, resolve, now, budget)
                .await
            {
                Ok(pair) => pair,
                Err(AdmitInTxError::Rejected) => {
                    let _ = tx.rollback().await;
                    return Err(self.explain_rejection(caller, session_id).await);
                }
                Err(AdmitInTxError::Other(err)) => {
                    let _ = tx.rollback().await;
                    return Err(err);
                }
            };

        if let Err(err) = Self::insert_staged_in_tx(
            &mut tx,
            caller,
            session_id,
            &turn.turn_id,
            staged,
            workspace_quota_bytes,
        )
        .await
        {
            let _ = tx.rollback().await;
            return Err(err);
        }
        self.commit_admission(tx).await?;
        Ok(turn)
    }

    /// Commit của một admission; hook test có thể làm nó thất bại sau khi mọi câu lệnh đã chạy.
    pub(in crate::store) async fn commit_admission(
        &self,
        tx: sqlx::Transaction<'_, sqlx::Sqlite>,
    ) -> Result<(), OrchestratorError> {
        #[cfg(feature = "test-support")]
        if self
            .fail_admission
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            tx.rollback().await.map_err(db("rollback admission"))?;
            return Err(OrchestratorError::new(
                ErrorCode::Unavailable,
                "injected admission failure",
            ));
        }
        tx.commit().await.map_err(db("commit admission"))
    }

    /// INSERT các artifact đã stage vào `(session_id, turn_id)` trong transaction của admission.
    pub(in crate::store) async fn insert_staged_in_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        caller: &CallerContext,
        session_id: &str,
        turn_id: &str,
        staged: &[(ArtifactRef, String)],
        workspace_quota_bytes: u64,
    ) -> Result<(), OrchestratorError> {
        let record_scope = super::artifact::ArtifactRecordScope {
            owner_id: &caller.owner_id,
            workspace_id: &caller.workspace_id,
            session_id,
            turn_id,
            producer_invocation_id: None,
        };
        for (reference, storage_key) in staged {
            if let Err(err) = Self::insert_artifact_in_tx(
                tx,
                &record_scope,
                reference,
                storage_key,
                workspace_quota_bytes,
            )
            .await
            {
                return Err(match err {
                    PublishError::QuotaExceeded => OrchestratorError::new(
                        ErrorCode::Unavailable,
                        format!(
                            "{}: workspace artifact storage quota exceeded",
                            crate::artifact::CODE_WORKSPACE_QUOTA_EXCEEDED
                        ),
                    ),
                    PublishError::Db(msg) => OrchestratorError::new(
                        ErrorCode::Unavailable,
                        format!("{}: {msg}", crate::artifact::CODE_ARTIFACT_UNAVAILABLE),
                    ),
                    PublishError::SessionOutOfScope
                    | PublishError::InvocationInactive
                    | PublishError::TurnNotInSession => OrchestratorError::new(
                        ErrorCode::PermissionDenied,
                        "artifact publication denied",
                    ),
                });
            }
        }
        Ok(())
    }

    pub(in crate::store) async fn admit_turn_in_tx(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        caller: &CallerContext,
        session_id: &str,
        text: &str,
        resolve: impl Fn(&str) -> Option<RunRoute>,
        now: i64,
        budget: Option<&RunBudget>,
    ) -> Result<(AcceptedTurn, String), AdmitInTxError> {
        let claimed = sqlx::query(
            "UPDATE sessions SET next_sequence = next_sequence + 1, \
             state_revision = state_revision + 1, updated_at = unixepoch() \
             WHERE id = ?1 AND owner_id = ?2 AND workspace_id = ?3 AND status = 'open' \
             AND parent_session_id IS NULL \
             RETURNING next_sequence - 1 AS seq, agent_id",
        )
        .bind(session_id)
        .bind(&caller.owner_id)
        .bind(&caller.workspace_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| AdmitInTxError::Other(db("claim sequence")(e)))?;
        let Some(row) = claimed else {
            return Err(AdmitInTxError::Rejected);
        };
        let seq: i64 = row
            .try_get("seq")
            .map_err(|e| AdmitInTxError::Other(db("read sequence")(e)))?;
        let agent_id: String = row
            .try_get("agent_id")
            .map_err(|e| AdmitInTxError::Other(db("read agent")(e)))?;
        // Turn mới nhất đang chờ reconcile outcome không xác định: không được đi tiếp tới
        // model request kế tiếp (docs/18 §18.4.2 `RECOVERY_BLOCKED`).
        if crate::store::recovery::session_awaits_reconciliation(tx, session_id)
            .await
            .map_err(AdmitInTxError::Other)?
        {
            return Err(AdmitInTxError::Other(OrchestratorError::new(
                ErrorCode::RecoveryBlocked,
                "the session has an interrupted tool call whose outcome must be resolved first",
            )));
        }
        let Some(route) = resolve(&agent_id) else {
            return Err(AdmitInTxError::Other(OrchestratorError::new(
                ErrorCode::InvalidInput,
                "the session's agent is no longer configured",
            )));
        };

        let run_id = new_id();
        let turn_id = new_id();
        let run_started_at = budget.map_or(now, |b| b.started_at);
        let serialized_budget = budget.map(budget_json);
        let inserted = sqlx::query(
            "INSERT INTO agent_runs(id, session_id, agent_id, turn_id, resume_attempt, \
             provider_id, model_id, provider_config_fingerprint, status, started_at, budget_json) \
             VALUES(?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, 'running', ?8, ?9)",
        )
        .bind(&run_id)
        .bind(session_id)
        .bind(&agent_id)
        .bind(&turn_id)
        .bind(&route.provider_id)
        .bind(&route.model_id)
        .bind(&route.fingerprint)
        .bind(run_started_at)
        .bind(serialized_budget)
        .execute(&mut **tx)
        .await;
        match inserted {
            Ok(_) => {}
            Err(sqlx::Error::Database(d)) if d.is_unique_violation() => {
                return Err(AdmitInTxError::Other(OrchestratorError::new(
                    ErrorCode::SessionBusy,
                    "the session already has an active run",
                )));
            }
            Err(e) => return Err(AdmitInTxError::Other(db("claim run")(e))),
        }

        sqlx::query(
            "INSERT INTO messages(id, session_id, sequence, role, content_json, turn_id) \
             VALUES(?1, ?2, ?3, 'user', ?4, ?5)",
        )
        .bind(new_id())
        .bind(session_id)
        .bind(seq)
        .bind(text_json(text))
        .bind(&turn_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| AdmitInTxError::Other(db("insert user message")(e)))?;
        Ok((
            AcceptedTurn {
                session_id: session_id.to_owned(),
                turn_id,
            },
            run_id,
        ))
    }

    /// Một transaction ngắn (docs/06 §6.3): verify ownership/ancestry, append child input,
    /// claim child run và persist `child_session_id/child_turn_id` lên parent invocation.
    /// `tool_invocations.id` là idempotency key: gọi lại cho cùng invocation trả đúng turn đã
    /// admit (kể cả khi child đã terminal), không append/claim thêm. Invocation mới luôn tạo
    /// logical turn mới dù prompt giống hệt. Không await LLM trong transaction.
    pub(crate) async fn admit_child_turn(
        &self,
        parent_invocation_id: &str,
        target: ChildTarget<'_>,
        prompt: &str,
        resolve: impl Fn(&str) -> Option<RunRoute>,
    ) -> Result<ChildAdmission, ChildAdmitError> {
        let now = self.now_secs();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(db("begin child admission"))?;
        match admit_child_inner(&mut tx, parent_invocation_id, target, prompt, resolve, now).await {
            Ok(admission) => {
                tx.commit().await.map_err(db("commit child admission"))?;
                Ok(admission)
            }
            Err(e) => {
                let _ = tx.rollback().await;
                Err(e)
            }
        }
    }
}
