//! Validated construction of an [`Orchestrator`].
use super::{Orchestrator, executor, recovery, router, schedules, supervisor, turn};
use crate::store::SessionStore;
use crate::{
    AgentDefinition, AgentMode, AgentRegistry, ConfigReason, HostTool, ModelGateway,
    OrchestratorConfig, OrchestratorError,
};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

/// Default context window of a recipe root, large enough that compaction does not drop tool
/// results the recipe reads back.
pub(super) const DEFAULT_RECIPE_CONTEXT_LIMIT_TOKENS: usize = 1_000_000;

pub struct OrchestratorBuilder {
    pub(super) config: OrchestratorConfig,
    pub(super) gateway: Option<Arc<dyn ModelGateway>>,
    pub(super) agents: Vec<AgentDefinition>,
    pub(super) tools: Vec<Arc<dyn HostTool>>,
    pub(super) clock: Option<Arc<dyn crate::Clock>>,
    pub(super) recipes: Vec<Arc<dyn crate::TaskRecipe>>,
    pub(super) recipe_context_limit_tokens: usize,
    #[cfg(feature = "test-support")]
    pub(super) feed_fault: Option<Arc<crate::feed::FeedFault>>,
    #[cfg(feature = "test-support")]
    pub(super) artifact_fault: Option<Arc<crate::artifact::ArtifactFault>>,
}
impl OrchestratorBuilder {
    pub fn gateway(mut self, gateway: Arc<dyn ModelGateway>) -> Self {
        self.gateway = Some(gateway);
        self
    }
    pub fn agents(mut self, agents: Vec<AgentDefinition>) -> Self {
        self.agents = agents;
        self
    }
    /// Adds tools; calling it again appends to the ones already given.
    pub fn host_tools(mut self, tools: Vec<Arc<dyn HostTool>>) -> Self {
        self.tools.extend(tools);
        self
    }
    /// Wall clock for task timestamps; defaults to the system clock.
    pub fn clock(mut self, clock: Arc<dyn crate::Clock>) -> Self {
        self.clock = Some(clock);
        self
    }
    /// Recipes Tasks may run (`CreateTask::recipe`). Each becomes a root agent `recipe_<id>`;
    /// `build()` rejects a recipe that names a tool or sub-agent that does not exist, and an
    /// alias `recipe` that the gateway already serves.
    pub fn recipes(mut self, recipes: Vec<Arc<dyn crate::TaskRecipe>>) -> Self {
        self.recipes = recipes;
        self
    }
    /// Context window of recipe root agents (default 1,000,000 tokens).
    pub fn recipe_context_limit_tokens(mut self, tokens: usize) -> Self {
        self.recipe_context_limit_tokens = tokens;
        self
    }
    /// Test hook: distorts feed publication after the database commit.
    #[cfg(feature = "test-support")]
    pub fn feed_fault(mut self, fault: Arc<crate::feed::FeedFault>) -> Self {
        self.feed_fault = Some(fault);
        self
    }
    /// Test hook: fails artifact staging, publication or checkpoint writes on demand.
    #[cfg(feature = "test-support")]
    pub fn artifact_fault(mut self, fault: Arc<crate::artifact::ArtifactFault>) -> Self {
        self.artifact_fault = Some(fault);
        self
    }

    pub async fn build(mut self) -> Result<Orchestrator, OrchestratorError> {
        self.config.runtime.validate()?;
        let task_slot = super::task_tools::Slot::default();
        self.tools.extend(super::task_tools::host_tools(&task_slot));
        let recipes = Arc::new(crate::recipe::RecipeSet::new(
            self.recipes,
            self.recipe_context_limit_tokens,
        )?);
        let host_gateway = self.gateway.ok_or_else(|| {
            OrchestratorError::config(ConfigReason::NoProviders, "model gateway required")
        })?;
        let mut gateways = vec![host_gateway];
        if !recipes.is_empty() {
            if gateways[0]
                .providers()
                .iter()
                .any(|p| p.id == crate::recipe::RECIPE_PROVIDER)
            {
                return Err(OrchestratorError::config(
                    ConfigReason::ProviderRuntimeConflict,
                    "the gateway already serves the provider alias used by recipes",
                ));
            }
            gateways.push(Arc::new(crate::recipe::RecipeProviderRuntime::new(
                recipes.clone(),
            )));
        }
        let gateway: Arc<dyn ModelGateway> = Arc::new(router::GatewayRouter::new(gateways));
        let mut providers = HashSet::new();
        for provider in gateway.providers() {
            if provider.id.trim().is_empty() {
                return Err(OrchestratorError::config(
                    ConfigReason::EmptyProviderId,
                    "provider id must not be empty",
                ));
            }
            if !providers.insert(provider.id.clone()) {
                return Err(OrchestratorError::config(
                    ConfigReason::DuplicateProviderId,
                    format!("duplicate provider '{}'", provider.id),
                ));
            }
        }
        if providers.is_empty() {
            return Err(OrchestratorError::config(
                ConfigReason::NoProviders,
                "at least one provider is required",
            ));
        }
        let mut tools = HashSet::new();
        for tool in &self.tools {
            let descriptor = tool.descriptor();
            crate::tool::validate_descriptor(&descriptor)?;
            if tool.timeout().is_some_and(|t| t.is_zero()) {
                return Err(OrchestratorError::config(
                    ConfigReason::InvalidTimeout,
                    format!("tool '{}': timeout must be > 0", descriptor.name),
                ));
            }
            if !tools.insert(descriptor.name.clone()) {
                return Err(OrchestratorError::config(
                    ConfigReason::DuplicateTool,
                    format!("duplicate tool '{}'", descriptor.name),
                ));
            }
        }
        let host_agents: HashSet<String> = self.agents.iter().map(|a| a.id.clone()).collect();
        recipes.validate_references(&tools, &host_agents)?;
        let mut definitions = self.agents;
        definitions.extend(recipes.root_agents().iter().cloned());
        let agents = AgentRegistry::build(definitions, &providers, &tools).await?;
        if let Some(id) = &self.config.default_root_agent
            && agents.get(id).is_none_or(|a| a.mode != AgentMode::Primary)
        {
            return Err(OrchestratorError::config(
                ConfigReason::InvalidDefaultRootAgent,
                format!("default_root_agent '{id}' must be a configured Primary agent"),
            ));
        }
        let store = SessionStore::open(&self.config.store_dir).await?;
        let feed = crate::feed::ExecutionFeed::new(
            self.config.runtime.event_capacity,
            self.config.runtime.event_delta_max_bytes,
            Vec::new(),
        );
        #[cfg(feature = "test-support")]
        let feed = match self.feed_fault {
            Some(fault) => feed.with_fault(fault),
            None => feed,
        };
        let emitter = crate::feed::Emitter::new(feed, store.clone());
        let skills = match &self.config.skills_dir {
            Some(path) => {
                crate::scan_skill_catalog(path, self.config.runtime.skill_max_bytes)
                    .await?
                    .manager
            }
            None => crate::skill::SkillManager::empty(self.config.runtime.skill_max_bytes),
        };
        let artifacts = crate::artifact::ArtifactStore::open(
            store.clone(),
            &self.config.store_dir,
            crate::artifact::ArtifactLimits::from_runtime(&self.config.runtime),
            #[cfg(feature = "test-support")]
            self.artifact_fault,
            #[cfg(not(feature = "test-support"))]
            None,
        )
        .await?;
        let tool_map: Arc<BTreeMap<String, Arc<dyn HostTool>>> = Arc::new(
            self.tools
                .into_iter()
                .map(|tool| (tool.descriptor().name, tool))
                .collect(),
        );
        let tool_names: HashSet<String> = tool_map.keys().cloned().collect();
        let skills = crate::skill::SkillHandle::new(skills);
        let recovery = recovery::Recovery::new(
            agents.clone(),
            gateway.clone(),
            executor::permissions::replay_safe_names(&tool_map),
            self.config.runtime.max_resume_attempts,
        );
        // Under the owner lock: files from a crashed publish are removed, committed ones are kept.
        artifacts.sweep_configured_orphans().await?;
        recovery.at_startup(&store).await?;
        let env = turn::Env {
            store: store.clone(),
            agents: agents.clone(),
            gateway: gateway.clone(),
            emitter: emitter.clone(),
            artifacts: artifacts.clone(),
            tools: tool_map,
            runtime: self.config.runtime.clone(),
            skills: skills.clone(),
            shutdown: tokio_util::sync::CancellationToken::new(),
            wake: Arc::new(tokio::sync::Notify::new()),
            drop_wakes: Arc::default(),
        };
        let tasks = Arc::new(super::tasks::TaskCore::new(
            env.clone(),
            self.clock.unwrap_or_else(|| Arc::new(crate::SystemClock)),
            self.config.default_root_agent.clone(),
            self.config.default_timezone.clone(),
            recipes.clone(),
        ));
        let supervisor = Arc::new(supervisor::Supervisor::start(env, recovery.clone()).await);
        tasks.recover().await?;
        let scheduler = schedules::Scheduler::start(
            super::tasks::TaskCtx {
                supervisor: supervisor.clone(),
                artifacts: artifacts.clone(),
                tasks: tasks.clone(),
            },
            self.config.scheduler_tick,
        );
        let core = Arc::new(super::Core {
            tasks,
            recipes,
            store,
            agents,
            gateway,
            emitter,
            supervisor,
            scheduler,
            recovery,
            artifacts,
            skills,
            skills_dir: self.config.skills_dir,
            tool_names,
            store_dir: self.config.store_dir,
            runtime: self.config.runtime,
        });
        task_slot.set(Arc::downgrade(&core));
        Ok(Orchestrator { core })
    }
}
