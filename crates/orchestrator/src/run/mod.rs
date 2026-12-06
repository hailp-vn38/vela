//! Runtime construction and lifecycle.
use crate::store::SessionStore;
use crate::{
    AgentDefinition, AgentRegistry, ConfigReason, HostTool, ModelGateway, OrchestratorError,
};
use std::{collections::{BTreeMap, HashSet}, path::PathBuf, sync::Arc};

pub struct OrchestratorConfig {
    pub store_dir: PathBuf,
    pub runtime: crate::RuntimeConfig,
    pub skills_dir: Option<PathBuf>,
}
impl OrchestratorConfig {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            store_dir: path.into(),
            runtime: crate::RuntimeConfig::default(),
            skills_dir: None,
        }
    }
    pub fn with_skills_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.skills_dir = Some(path.into());
        self
    }
    pub fn with_runtime(mut self, runtime: crate::RuntimeConfig) -> Self {
        self.runtime = runtime;
        self
    }
}

pub struct Orchestrator {
    store: SessionStore,
    agents: AgentRegistry,
    gateway: Arc<dyn ModelGateway>,
    emitter: crate::feed::Emitter,
    supervisor: supervisor::Supervisor,
    recovery: recovery::Recovery,
    artifacts: crate::artifact::ArtifactStore,
    runtime: crate::RuntimeConfig,
    page_size: u32,
}

impl Orchestrator {
    #[cfg(feature = "test-support")]
    pub fn set_drop_admission_triggers(&self, enabled: bool) {
        self.supervisor.set_drop_triggers(enabled);
    }
    #[cfg(feature = "test-support")]
    /// Simulates a process crash: aborts every worker without writing anything and releases
    /// the store, so the next `build` on the same directory runs startup recovery.
    pub async fn crash(&self) {
        self.supervisor.crash().await;
        self.emitter.feed().close();
        self.store.close().await;
    }
    #[cfg(feature = "test-support")]
    pub fn fail_next_admission_before_commit(&self) {
        self.store
            .fail_admission
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    pub async fn subscribe(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
    ) -> Result<crate::Subscription, OrchestratorError> {
        self.store.authorize(caller, session_id).await?;
        Ok(self.emitter.feed().subscribe(session_id))
    }
    pub fn sessions(&self) -> Sessions<'_> {
        Sessions(self)
    }
    pub fn builder(config: OrchestratorConfig) -> OrchestratorBuilder {
        OrchestratorBuilder {
            config,
            gateway: None,
            agents: Vec::new(),
            tools: Vec::new(),
        }
    }
    /// Stops admission, drains, cancels cooperatively, joins every task, then closes the store and
    /// releases the owner lock. Interrupted runs resume at the next startup. Calling it again is a no-op.
    pub async fn shutdown(&self) -> Result<(), OrchestratorError> {
        self.supervisor.shutdown().await?;
        self.emitter.feed().close();
        self.store.close().await;
        Ok(())
    }
}
mod builder;
mod compaction;
#[cfg(feature = "test-support")]
pub(crate) use compaction::SUMMARY_SYSTEM;
mod executor;
mod prompt;
mod recovery;
mod resolve;
mod router;
mod sessions;
#[cfg(test)]
#[path = "router_tests.rs"]
mod router_tests;
mod subagent;
mod supervisor;
mod turn;

pub use builder::OrchestratorBuilder;
pub use sessions::Sessions;
