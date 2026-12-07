//! State shared by the `Tasks` handle, the watchers and startup recovery.
use crate::run::{recovery, turn::Env};
use crate::store::SessionStore;
use crate::task::{Task, TaskEvent, TaskScope, TaskSource};
use crate::types::{AcceptedTurn, RunBudget};
use crate::{CallerContext, Clock, OrchestratorError};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

pub(crate) struct TaskCore {
    pub(in crate::run) env: Env,
    pub(in crate::run) clock: Arc<dyn Clock>,
    pub(super) watchers: Mutex<HashMap<String, JoinHandle<()>>>,
    pub(super) default_root_agent: Option<String>,
    pub(in crate::run) recipes: Arc<crate::recipe::RecipeSet>,
    pub(in crate::run) default_timezone: String,
}

pub(super) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl TaskCore {
    pub(crate) fn new(
        env: Env,
        clock: Arc<dyn Clock>,
        default_root_agent: Option<String>,
        default_timezone: String,
        recipes: Arc<crate::recipe::RecipeSet>,
    ) -> Self {
        Self {
            env,
            clock,
            watchers: Mutex::new(HashMap::new()),
            default_root_agent,
            recipes,
            default_timezone,
        }
    }

    pub(in crate::run) fn store(&self) -> &SessionStore {
        &self.env.store
    }

    pub(in crate::run) fn now_ms(&self) -> i64 {
        self.clock.now().timestamp_millis()
    }

    pub(in crate::run) fn emit(&self, event: TaskEvent) {
        self.env.emitter.feed().publish_task(event);
    }

    pub(super) fn emit_progress(
        &self,
        task: &Task,
        status: crate::task::TaskStatus,
        subagent: Option<&str>,
        tool: Option<&str>,
        summary: Option<&str>,
    ) {
        self.emit(TaskEvent::Progress {
            task_id: task.id.clone(),
            owner_id: task.owner_id.clone(),
            workspace_id: task.workspace_id.clone(),
            status,
            active_subagent: subagent.map(str::to_owned),
            active_tool: tool.map(str::to_owned),
            progress_summary: summary.map(str::to_owned),
            timestamp_ms: self.now_ms(),
        });
    }

    pub(super) fn caller_of(task: &Task) -> CallerContext {
        TaskScope::new(&task.owner_id, &task.workspace_id).to_caller_context()
    }

    /// Run budget by origin. It is measured by the engine's own time (which follows a paused
    /// tokio clock), not by the wall-clock port.
    pub(super) fn budget_for(&self, source: TaskSource) -> RunBudget {
        let now = self.env.store.now_secs();
        let (active_limit_secs, total_secs, reserve_secs) = match source {
            TaskSource::Voice => (5 * 60, 5 * 60, 30),
            TaskSource::Api | TaskSource::Chat => (2 * 3600, 24 * 3600, 10 * 60),
            TaskSource::Schedule | TaskSource::Autoflow => (2 * 3600, 12 * 3600, 10 * 60),
        };
        RunBudget {
            started_at: now,
            total_deadline_at: now.saturating_add(total_secs),
            active_limit_secs,
            reserve_secs,
            max_tokens: None,
            waited_secs: 0,
        }
    }

    /// Submits a turn into a Task's session without going through the admission gate (the
    /// watcher runs while the gate is closing).
    pub(super) async fn submit(
        &self,
        caller: &CallerContext,
        session_id: &str,
        text: &str,
        source: TaskSource,
    ) -> Result<AcceptedTurn, OrchestratorError> {
        let env = &self.env;
        let budget = self.budget_for(source);
        let turn = crate::store::settle_sql(env.store.admit_turn_with_artifacts(
            caller,
            session_id,
            text,
            |agent_id| recovery::route_of(&env.agents, env.gateway.as_ref(), agent_id),
            crate::store::StagedInputs::NONE,
            Some(&budget),
        ))
        .await?;
        env.emitter
            .committed_session(session_id, None, "session.changed", serde_json::json!({}))
            .await;
        env.wake_supervisor();
        Ok(turn)
    }

    pub(super) fn is_closing(&self) -> bool {
        self.env.shutdown.is_cancelled()
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn abort_watchers(&self) {
        for (_, handle) in lock(&self.watchers).drain() {
            handle.abort();
        }
    }

    /// Joins every watcher (they stop once the shutdown token is cancelled); call before the
    /// store closes.
    pub(crate) async fn join_watchers(&self) {
        let handles: Vec<_> = lock(&self.watchers).drain().map(|(_, h)| h).collect();
        let grace = self.env.runtime.shutdown_grace;
        let join = async {
            for handle in handles {
                let _ = handle.await;
            }
        };
        let _ = crate::store::settle_sql(tokio::time::timeout(grace, join)).await;
    }
}
