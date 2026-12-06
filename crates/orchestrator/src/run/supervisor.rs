//! Own background workers and reconcile durable admissions.
use crate::{AgentRegistry, ErrorCode, HostTool, ModelGateway, OrchestratorError};
use crate::{artifact::ArtifactStore, feed::Emitter, store::SessionStore};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{
    sync::{Mutex, Notify, RwLock},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

struct Shared {
    store: SessionStore,
    agents: AgentRegistry,
    gateway: Arc<dyn ModelGateway>,
    emitter: Emitter,
    artifacts: ArtifactStore,
    tools: Arc<BTreeMap<String, Arc<dyn HostTool>>>,
    runtime: crate::RuntimeConfig,
    skills: Arc<crate::skill::SkillManager>,
    cancel: CancellationToken,
    wake: Arc<Notify>,
    active: Mutex<HashMap<String, (bool, JoinHandle<()>)>>,
}
pub(super) struct Supervisor {
    shared: Arc<Shared>,
    loop_task: Mutex<Option<JoinHandle<()>>>,
    gate: RwLock<()>,
    closed: AtomicBool,
    #[cfg(feature = "test-support")]
    drop_triggers: AtomicBool,
}
impl Supervisor {
    pub(super) fn start(
        store: SessionStore,
        agents: AgentRegistry,
        gateway: Arc<dyn ModelGateway>,
        emitter: Emitter,
        artifacts: ArtifactStore,
        tools: Arc<BTreeMap<String, Arc<dyn HostTool>>>,
        runtime: crate::RuntimeConfig,
        skills: Arc<crate::skill::SkillManager>,
    ) -> Self {
        let shared = Arc::new(Shared {
            store,
            agents,
            gateway,
            emitter,
            artifacts,
            tools,
            runtime,
            skills,
            cancel: CancellationToken::new(),
            wake: Arc::new(Notify::new()),
            active: Mutex::new(HashMap::new()),
        });
        let handle = tokio::spawn(shared.clone().run());
        Self {
            shared,
            loop_task: Mutex::new(Some(handle)),
            gate: RwLock::new(()),
            closed: AtomicBool::new(false),
            #[cfg(feature = "test-support")]
            drop_triggers: AtomicBool::new(false),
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
    pub(super) fn notify(&self) {
        #[cfg(feature = "test-support")]
        if self.drop_triggers.load(Ordering::Acquire) {
            return;
        }
        self.shared.wake.notify_one();
    }
    #[cfg(feature = "test-support")]
    pub(super) fn set_drop_triggers(&self, enabled: bool) {
        self.drop_triggers.store(enabled, Ordering::Release);
    }
    pub(super) async fn shutdown(&self) -> Result<(), OrchestratorError> {
        self.closed.store(true, Ordering::Release);
        drop(self.gate.write().await);
        if !self.shared.runtime.shutdown_drain.is_zero() {
            self.shared.wake.notify_one();
            let drain = async {
                loop {
                    match self.shared.store.running_claims().await {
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
            let _ = tokio::time::timeout(self.shared.runtime.shutdown_drain, drain).await;
        }
        self.shared.cancel.cancel();
        if let Some(mut task) = self.loop_task.lock().await.take() {
            match tokio::time::timeout(self.shared.runtime.shutdown_grace, &mut task).await {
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
        self.shared.cancel.cancel();
    }
}
impl Shared {
    async fn run(self: Arc<Self>) {
        loop {
            self.reconcile().await;
            tokio::select! {
                () = self.cancel.cancelled() => break,
                () = self.wake.notified() => {},
                () = tokio::time::sleep(self.runtime.supervisor_sweep) => {},
            }
        }
        let tasks = std::mem::take(&mut *self.active.lock().await);
        for (_, (_, task)) in tasks {
            if let Err(error) = task.await {
                tracing::warn!(%error, "run task failed");
            }
        }
    }
    async fn reconcile(&self) {
        let mut active = self.active.lock().await;
        let finished: Vec<_> = active
            .iter()
            .filter(|(_, (_, task))| task.is_finished())
            .map(|(id, _)| id.clone())
            .collect();
        for id in finished {
            if let Some((_, task)) = active.remove(&id) {
                if let Err(error) = task.await {
                    tracing::warn!(%error, "run task failed");
                }
            }
        }
        let claims = match self.store.running_claims().await {
            Ok(claims) => claims,
            Err(error) => {
                tracing::warn!(%error, "could not list run claims");
                return;
            }
        };
        for (id, is_child) in claims {
            if active.contains_key(&id) {
                continue;
            }
            let root_count = active.values().filter(|(root, _)| *root).count();
            if !is_child
                && self
                    .runtime
                    .max_concurrent_root_runs
                    .is_some_and(|max| root_count >= max)
            {
                continue;
            }
            let run = match self.store.load_run(&id).await {
                Ok(Some(run)) => run,
                _ => continue,
            };
            let Some(agent) = self.agents.get(&run.agent_id).cloned() else {
                continue;
            };
            let worker = super::turn::worker::execute(
                self.store.clone(),
                self.gateway.clone(),
                self.emitter.clone(),
                run,
                agent,
                self.cancel.child_token(),
                self.cancel.clone(),
                self.tools.clone(),
                self.artifacts.clone(),
                self.runtime.clone(),
                self.skills.clone(),
            );
            let wake = self.wake.clone();
            let task = tokio::spawn(async move {
                worker.await;
                wake.notify_one();
            });
            active.insert(id, (!is_child, task));
        }
    }
}
