//! Runtime construction and lifecycle.
use crate::store::SessionStore;
use crate::{AgentRegistry, ModelGateway, OrchestratorError};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

#[derive(Clone)]
pub struct OrchestratorConfig {
    pub store_dir: PathBuf,
    pub runtime: crate::RuntimeConfig,
    pub skills_dir: Option<PathBuf>,
    /// Root agent of a Task created without `root_agent`; `None` picks the first `Primary` agent.
    pub default_root_agent: Option<String>,
    /// IANA timezone name for calendar schedules (used by the scheduler).
    pub default_timezone: String,
    /// How often the scheduler loop looks for due schedules.
    pub scheduler_tick: std::time::Duration,
}
impl OrchestratorConfig {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            store_dir: path.into(),
            runtime: crate::RuntimeConfig::default(),
            skills_dir: None,
            default_root_agent: None,
            default_timezone: "UTC".to_owned(),
            scheduler_tick: std::time::Duration::from_secs(5),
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

/// State behind [`Orchestrator`]; shared so task tools can reach the runtime from inside a run.
pub struct Core {
    store: SessionStore,
    agents: AgentRegistry,
    gateway: Arc<dyn ModelGateway>,
    emitter: crate::feed::Emitter,
    supervisor: Arc<supervisor::Supervisor>,
    scheduler: schedules::Scheduler,
    recovery: recovery::Recovery,
    artifacts: crate::artifact::ArtifactStore,
    skills: crate::skill::SkillHandle,
    tasks: Arc<tasks::TaskCore>,
    recipes: Arc<crate::recipe::RecipeSet>,
    skills_dir: Option<PathBuf>,
    tool_names: HashSet<String>,
    store_dir: PathBuf,
    runtime: crate::RuntimeConfig,
}

pub struct Orchestrator {
    core: Arc<Core>,
}

impl std::ops::Deref for Orchestrator {
    type Target = Core;
    fn deref(&self) -> &Core {
        &self.core
    }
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
        self.scheduler.abort();
        self.tasks.abort_watchers();
        self.emitter.feed().close();
        self.store.close().await;
    }
    #[cfg(feature = "test-support")]
    pub fn fail_next_admission_before_commit(&self) {
        self.store
            .fail_admission
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
    pub fn sessions(&self) -> Sessions<'_> {
        Sessions(self)
    }
    pub fn operations(&self) -> Operations<'_> {
        Operations(self)
    }
    pub fn artifacts(&self) -> Artifacts<'_> {
        Artifacts(self)
    }
    pub fn skills(&self) -> Skills<'_> {
        Skills(self)
    }
    pub fn agents(&self) -> Agents<'_> {
        Agents(self)
    }
    pub fn tasks(&self) -> Tasks<'_> {
        Tasks(self)
    }
    pub fn schedules(&self) -> Schedules<'_> {
        Schedules(self)
    }
    fn task_ctx(&self) -> tasks::TaskCtx {
        tasks::TaskCtx {
            supervisor: self.supervisor.clone(),
            artifacts: self.artifacts.clone(),
            tasks: self.tasks.clone(),
        }
    }
    pub fn builder(config: OrchestratorConfig) -> OrchestratorBuilder {
        OrchestratorBuilder {
            config,
            gateway: None,
            agents: Vec::new(),
            tools: Vec::new(),
            clock: None,
            recipes: Vec::new(),
            recipe_context_limit_tokens: builder::DEFAULT_RECIPE_CONTEXT_LIMIT_TOKENS,
            #[cfg(feature = "test-support")]
            feed_fault: None,
            #[cfg(feature = "test-support")]
            artifact_fault: None,
        }
    }
    /// Stops admission, drains, cancels cooperatively, joins every task, then closes the store and
    /// releases the owner lock. Interrupted runs resume at the next startup. Calling it again is a no-op.
    pub async fn shutdown(&self) -> Result<(), OrchestratorError> {
        self.scheduler.stop().await;
        self.supervisor.shutdown().await?;
        self.tasks.join_watchers().await;
        self.emitter.feed().close();
        self.store.close().await;
        Ok(())
    }
}
mod agents;
mod artifacts;
mod builder;
mod observe;
mod operations;
mod skills;
mod compaction;
pub(crate) use compaction::SUMMARY_SYSTEM;
mod executor;
mod prompt;
mod recovery;
mod resolve;
mod router;
mod sessions;
mod sessions_read;
mod sessions_submit;
#[cfg(test)]
#[path = "router_tests.rs"]
mod router_tests;
mod subagent;
mod supervisor;
mod turn;

pub use agents::Agents;
pub use artifacts::Artifacts;
pub use builder::OrchestratorBuilder;
pub use operations::Operations;
pub use sessions::Sessions;
pub use sessions_submit::MAX_SUBMIT_ARTIFACTS;
pub use skills::Skills;
mod tasks;
pub use tasks::Tasks;
mod schedules;
pub use schedules::Schedules;
mod task_tools;
pub use task_tools::TaskTools;
