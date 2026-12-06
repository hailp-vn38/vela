//! Creating a Task together with its session and first turn in one transaction.
use super::codec::encode_references;
use crate::error::{ErrorCode, OrchestratorError};
use crate::store::admission::AdmitInTxError;
use crate::store::codec::{db, new_id, policy_json};
use crate::store::session::authorize_on;
use crate::store::{RunRoute, ScheduleFire, SessionStore};
use crate::task::{Task, TaskSource, TaskStatus};
use crate::types::{ArtifactRef, CallerContext, RunBudget, SessionPolicy};

#[derive(Clone)]
pub(crate) struct NewTask {
    pub id: String,
    pub caller: CallerContext,
    pub title: String,
    pub instructions: String,
    pub agent_id: String,
    pub source: TaskSource,
    pub schedule_id: Option<String>,
    pub dedupe_key: Option<String>,
    pub references: Vec<String>,
    /// Submit into this session instead of creating one.
    pub existing_session_id: Option<String>,
    pub now_ms: i64,
    /// Schedule fire recorded in the same transaction as the Task.
    pub fire: Option<ScheduleFire>,
}

pub(crate) enum TaskInsertError {
    /// Another unfinished Task already has the `dedupe_key`.
    DuplicateKey,
    /// The existing session already has an active run.
    SessionBusy,
    /// The schedule was fired, paused or deleted since the scheduler read it.
    AlreadyFired,
    Other(OrchestratorError),
}

impl From<OrchestratorError> for TaskInsertError {
    fn from(error: OrchestratorError) -> Self {
        Self::Other(error)
    }
}

impl NewTask {
    fn into_task(
        self,
        session_id: String,
        latest_turn_id: Option<String>,
        status: TaskStatus,
    ) -> Task {
        let running = status == TaskStatus::Running;
        Task {
            id: self.id,
            owner_id: self.caller.owner_id,
            workspace_id: self.caller.workspace_id,
            title: self.title,
            instructions: self.instructions,
            agent_id: self.agent_id,
            source: self.source,
            schedule_id: self.schedule_id,
            dedupe_key: self.dedupe_key,
            active_session_id: session_id.clone(),
            session_id,
            followup_session_id: None,
            latest_turn_id,
            status,
            active_subagent: None,
            active_tool: None,
            progress_summary: Some(
                if running {
                    "Starting agent turn..."
                } else {
                    "Queued (waiting for active session)..."
                }
                .to_owned(),
            ),
            output_preview: None,
            references: self.references,
            wait_reason: None,
            next_attempt_at: None,
            error_code: None,
            error_message: None,
            created_at: self.now_ms,
            started_at: running.then_some(self.now_ms),
            updated_at: self.now_ms,
            finished_at: None,
        }
    }
}

fn map_insert(error: sqlx::Error, has_key: bool) -> TaskInsertError {
    match error {
        sqlx::Error::Database(d) if has_key && d.is_unique_violation() => {
            TaskInsertError::DuplicateKey
        }
        other => TaskInsertError::Other(db("insert task")(other)),
    }
}

async fn insert_task_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    task: &Task,
) -> Result<(), TaskInsertError> {
    sqlx::query(
        "INSERT INTO tasks(id, owner_id, workspace_id, title, instructions, agent_id, source, \
         schedule_id, dedupe_key, session_id, active_session_id, latest_turn_id, status, \
         progress_summary, references_json, created_at, started_at, updated_at) \
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
    )
    .bind(&task.id)
    .bind(&task.owner_id)
    .bind(&task.workspace_id)
    .bind(&task.title)
    .bind(&task.instructions)
    .bind(&task.agent_id)
    .bind(task.source.as_str())
    .bind(&task.schedule_id)
    .bind(&task.dedupe_key)
    .bind(&task.session_id)
    .bind(&task.active_session_id)
    .bind(&task.latest_turn_id)
    .bind(task.status.as_str())
    .bind(&task.progress_summary)
    .bind(encode_references(&task.references))
    .bind(task.created_at)
    .bind(task.started_at)
    .bind(task.updated_at)
    .execute(&mut **tx)
    .await
    .map_err(|e| map_insert(e, task.dedupe_key.is_some()))?;
    Ok(())
}

/// Records the schedule fire of `task`, if any. `false` when the fire no longer applies.
async fn apply_fire(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    fire: Option<&ScheduleFire>,
    task: &Task,
) -> Result<bool, TaskInsertError> {
    let Some(fire) = fire else { return Ok(true) };
    Ok(fire.apply_in_tx(tx, Some((&task.id, &task.session_id))).await?)
}

impl SessionStore {
    /// One transaction: session (unless one is given), first turn admission, input artifacts and
    /// the Task row. Any failure rolls all of it back, so no orphan Task or session remains.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn create_task_with_first_turn(
        &self,
        new: NewTask,
        text: &str,
        resolve: impl Fn(&str) -> Option<RunRoute>,
        staged: &[(ArtifactRef, String)],
        workspace_quota_bytes: u64,
        budget: Option<&RunBudget>,
    ) -> Result<Task, TaskInsertError> {
        let mut tx = self.pool.begin().await.map_err(db("begin task create"))?;
        let session_id = match &new.existing_session_id {
            Some(id) => id.clone(),
            None => {
                let id = new_id();
                sqlx::query(
                    "INSERT INTO sessions(id, agent_id, owner_id, workspace_id, permissions_json) \
                     VALUES(?1, ?2, ?3, ?4, ?5)",
                )
                .bind(&id)
                .bind(&new.agent_id)
                .bind(&new.caller.owner_id)
                .bind(&new.caller.workspace_id)
                .bind(policy_json(&SessionPolicy::default()))
                .execute(&mut *tx)
                .await
                .map_err(db("create task session"))?;
                id
            }
        };
        let admitted = Self::admit_turn_in_tx(
            &mut tx,
            &new.caller,
            &session_id,
            text,
            resolve,
            self.now_secs(),
            budget,
        )
        .await;
        let turn = match admitted {
            Ok((turn, _run_id)) => turn,
            Err(AdmitInTxError::Rejected) => {
                let _ = tx.rollback().await;
                return Err(self.explain_rejection(&new.caller, &session_id).await.into());
            }
            Err(AdmitInTxError::Other(error)) => {
                let _ = tx.rollback().await;
                return Err(if error.code() == ErrorCode::SessionBusy {
                    TaskInsertError::SessionBusy
                } else {
                    error.into()
                });
            }
        };
        if let Err(error) = Self::insert_staged_in_tx(
            &mut tx,
            &new.caller,
            &session_id,
            &turn.turn_id,
            staged,
            workspace_quota_bytes,
        )
        .await
        {
            let _ = tx.rollback().await;
            return Err(error.into());
        }
        let fire = new.fire.clone();
        let task = new.into_task(session_id, Some(turn.turn_id), TaskStatus::Running);
        if let Err(error) = insert_task_row(&mut tx, &task).await {
            let _ = tx.rollback().await;
            return Err(error);
        }
        match apply_fire(&mut tx, fire.as_ref(), &task).await {
            Ok(true) => {}
            Ok(false) => {
                let _ = tx.rollback().await;
                return Err(TaskInsertError::AlreadyFired);
            }
            Err(error) => {
                let _ = tx.rollback().await;
                return Err(error);
            }
        }
        self.commit_admission(tx).await?;
        Ok(task)
    }

    /// A Task for a session that is busy: stored `queued` with its first turn as a pending
    /// followup, which the watcher submits once the session is free.
    pub(crate) async fn create_queued_task(
        &self,
        new: NewTask,
        text: &str,
    ) -> Result<Task, TaskInsertError> {
        let Some(session_id) = new.existing_session_id.clone() else {
            return Err(OrchestratorError::new(
                ErrorCode::Internal,
                "a queued task needs an existing session",
            )
            .into());
        };
        let mut tx = self.pool.begin().await.map_err(db("begin queued task"))?;
        if let Err(error) = authorize_on(&mut tx, &new.caller, &session_id).await {
            let _ = tx.rollback().await;
            return Err(error.into());
        }
        let source = new.source;
        let now = new.now_ms;
        let fire = new.fire.clone();
        let task = new.into_task(session_id, None, TaskStatus::Queued);
        if let Err(error) = insert_task_row(&mut tx, &task).await {
            let _ = tx.rollback().await;
            return Err(error);
        }
        match apply_fire(&mut tx, fire.as_ref(), &task).await {
            Ok(true) => {}
            Ok(false) => {
                let _ = tx.rollback().await;
                return Err(TaskInsertError::AlreadyFired);
            }
            Err(error) => {
                let _ = tx.rollback().await;
                return Err(error);
            }
        }
        if let Err(error) =
            Self::insert_followup_in_tx(&mut tx, &new_id(), &task.id, text, source, now).await
        {
            let _ = tx.rollback().await;
            return Err(error.into());
        }
        tx.commit().await.map_err(db("commit queued task"))?;
        Ok(task)
    }
}
