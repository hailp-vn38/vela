//! Own background workers and reconcile durable admissions.
use crate::{ErrorCode, OrchestratorError};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{
    sync::{Mutex, RwLock},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

struct Shared {
    env: super::turn::Env,
    active: Mutex<HashMap<String, Active>>,
    recovery: super::recovery::Recovery,
}
struct Active {
    root: bool,
    cancel: CancellationToken,
    task: JoinHandle<()>,
}
pub(super) struct Supervisor {
    shared: Arc<Shared>,
    loop_task: Mutex<Option<JoinHandle<()>>>,
    gate: RwLock<()>,
    closed: AtomicBool,
}
impl Supervisor {
    /// Spawns the supervisor loop and returns once its first sweep has finished, so claims
    /// admitted after `build` are never raced by the start-up sweep.
    pub(super) async fn start(env: super::turn::Env, recovery: super::recovery::Recovery) -> Self {
        let shared = Arc::new(Shared {
            env,
            active: Mutex::new(HashMap::new()),
            recovery,
        });
        let (first_sweep, swept) = tokio::sync::oneshot::channel();
        let handle = tokio::spawn(shared.clone().run(first_sweep));
        let _ = swept.await;
        Self {
            shared,
            loop_task: Mutex::new(Some(handle)),
            gate: RwLock::new(()),
            closed: AtomicBool::new(false),
        }
    }
    pub(super) async fn admission(
        &self,
    ) -> Result<tokio::sync::RwLockReadGuard<'_, ()>, OrchestratorError> {
        let gate = self.gate.read().await;
        if self.closed.load(Ordering::Acquire) {
            return Err(OrchestratorError::new(
                ErrorCode::ShuttingDown,
                "the orchestrator is shutting down",
            ));
        }
        Ok(gate)
    }
    /// Cancels the worker of `run_id`; `false` when this process has no worker for it.
    pub(super) async fn cancel_run(&self, run_id: &str) -> bool {
        match self.shared.active.lock().await.get(run_id) {
            Some(active) if !active.task.is_finished() => {
                active.cancel.cancel();
                true
            }
            _ => false,
        }
    }
    pub(super) fn notify(&self) {
        self.shared.env.wake_supervisor();
    }
    #[cfg(feature = "test-support")]
    pub(super) fn set_drop_triggers(&self, enabled: bool) {
        self.shared
            .env
            .drop_wakes
            .store(enabled, Ordering::Release);
    }
    /// Test hook: die like a killed process. Workers are aborted mid-await, nothing is written.
    #[cfg(feature = "test-support")]
    pub(super) async fn crash(&self) {
        self.closed.store(true, Ordering::Release);
        if let Some(task) = self.loop_task.lock().await.take() {
            task.abort();
            let _ = task.await;
        }
        for (_, active) in self.shared.active.lock().await.drain() {
            active.task.abort();
            let _ = active.task.await;
        }
    }
    pub(super) async fn shutdown(&self) -> Result<(), OrchestratorError> {
        self.closed.store(true, Ordering::Release);
        drop(self.gate.write().await);
        if !self.shared.env.runtime.shutdown_drain.is_zero() {
            self.shared.env.wake.notify_one();
            let drain = async {
                loop {
                    match self.shared.env.store.running_claims().await {
                        Ok(claims) if claims.is_empty() => break,
                        Ok(_) => {}
                        Err(error) => {
                            tracing::warn!(%error, "could not inspect runs while draining");
                            break;
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
            };
            let _ = tokio::time::timeout(self.shared.env.runtime.shutdown_drain, drain).await;
        }
        self.shared.env.shutdown.cancel();
        if let Some(mut task) = self.loop_task.lock().await.take() {
            // `settle_sql`: a paused test clock must not outrun the database thread while joining.
            let grace = self.shared.env.runtime.shutdown_grace;
            let joined = crate::store::settle_sql(tokio::time::timeout(grace, &mut task)).await;
            match joined {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    tracing::warn!(%error, "supervisor task failed");
                    return Err(OrchestratorError::new(
                        ErrorCode::Unavailable,
                        "supervisor task failed",
                    ));
                }
                Err(_) => {
                    return Err(OrchestratorError::new(
                        ErrorCode::Unavailable,
                        "shutdown is incomplete: a local task is still running; the store stays owned",
                    ));
                }
            }
        }
        Ok(())
    }
}
impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shared.env.shutdown.cancel();
    }
}
impl Shared {
    async fn run(self: Arc<Self>, first_sweep: tokio::sync::oneshot::Sender<()>) {
        let mut first_sweep = Some(first_sweep);
        loop {
            self.reconcile().await;
            if let Some(done) = first_sweep.take() {
                let _ = done.send(());
            }
            tokio::select! {
                () = self.env.shutdown.cancelled() => break,
                () = self.env.wake.notified() => {},
                () = tokio::time::sleep(self.env.runtime.supervisor_sweep) => {},
            }
        }
        let tasks = std::mem::take(&mut *self.active.lock().await);
        for (_, active) in tasks {
            if let Err(error) = active.task.await {
                tracing::warn!(%error, "run task failed");
            }
        }
    }
    /// A family still running past its budget deadline plus reserve is failed with
    /// `BUDGET_EXHAUSTED`; the run's worker is then cancelled.
    async fn enforce_budgets(&self) {
        let Ok(expired) = self.env.store.expired_budget_root_sessions().await else {
            return;
        };
        for root_session_id in expired {
            let Ok(runs) = self.env.store.active_run_family(&root_session_id).await else {
                continue;
            };
            for run_id in runs {
                let code = crate::types::CODE_BUDGET_EXHAUSTED;
                let stopped = self
                    .env
                    .store
                    .finish_run_without_final(
                        &run_id,
                        crate::types::RunStatus::Failed,
                        code,
                        "the run exceeded its execution budget and reserve",
                    )
                    .await;
                if let Ok(true) = stopped {
                    self.env
                        .emitter
                        .run_terminal(&run_id, crate::types::RunStatus::Failed, Some(code))
                        .await;
                }
                if let Some(active) = self.active.lock().await.get(&run_id) {
                    active.cancel.cancel();
                }
            }
        }
    }
    async fn reconcile(&self) {
        crate::store::settle_sql(self.reconcile_sql()).await
    }
    async fn reconcile_sql(&self) {
        self.enforce_budgets().await;
        if let Err(error) = self.recovery.resume_due(&self.env.store).await {
            tracing::warn!(%error, "could not resume due waiting runs");
        }
        let mut active = self.active.lock().await;
        let finished: Vec<_> = active
            .iter()
            .filter(|(_, active)| active.task.is_finished())
            .map(|(id, _)| id.clone())
            .collect();
        for id in finished {
            if let Some(active) = active.remove(&id) {
                if let Err(error) = active.task.await {
                    tracing::warn!(%error, "run task failed");
                }
            }
        }
        let claims = match self.env.store.running_claims().await {
            Ok(claims) => claims,
            Err(error) => {
                tracing::warn!(%error, "could not list run claims");
                return;
            }
        };
        // A root waiting on a parked child (`waiting_retry`/`waiting_user`) yields its slot.
        let parked = self
            .env
            .store
            .roots_parked_on_waiting_child()
            .await
            .unwrap_or_default();
        for (id, is_child) in claims {
            if active.contains_key(&id) {
                continue;
            }
            let root_count = active
                .iter()
                .filter(|(run_id, a)| a.root && !parked.contains(*run_id))
                .count();
            if !is_child
                && self
                    .env
                    .runtime
                    .max_concurrent_root_runs
                    .is_some_and(|max| root_count >= max)
            {
                continue;
            }
            let run = match self.env.store.load_run(&id).await {
                Ok(Some(run)) => run,
                _ => continue,
            };
            let Some(agent) = self.env.agents.get(&run.agent_id) else {
                continue;
            };
            let run_cancel = self.env.shutdown.child_token();
            let mut run_env = self.env.clone();
            // The run keeps the skill catalog it started with, even across a reload.
            run_env.skills = run_env.skills.pinned();
            let worker = super::turn::worker::execute(run_env, run, agent, run_cancel.clone());
            let wake = self.env.wake.clone();
            let task = tokio::spawn(async move {
                worker.await;
                wake.notify_one();
            });
            active.insert(
                id,
                Active {
                    root: !is_child,
                    cancel: run_cancel,
                    task,
                },
            );
        }
    }
}
