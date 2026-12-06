//! Validated construction of an [`Orchestrator`].
use super::{Orchestrator, executor, recovery, router, supervisor, turn};
use crate::store::SessionStore;
use crate::{
    AgentDefinition, AgentRegistry, ConfigReason, HostTool, ModelGateway, OrchestratorConfig,
    OrchestratorError,
};
use std::{collections::{BTreeMap, HashSet}, sync::Arc};

pub struct OrchestratorBuilder {
    pub(super) config: OrchestratorConfig,
    pub(super) gateway: Option<Arc<dyn ModelGateway>>,
    pub(super) agents: Vec<AgentDefinition>,
    pub(super) tools: Vec<Arc<dyn HostTool>>,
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
    pub fn host_tools(mut self, tools: Vec<Arc<dyn HostTool>>) -> Self {
        self.tools = tools;
        self
    }
    pub async fn build(self) -> Result<Orchestrator, OrchestratorError> {
        self.config.runtime.validate()?;
        let gateway: Arc<dyn ModelGateway> = Arc::new(router::GatewayRouter::new(vec![
            self.gateway.ok_or_else(|| {
                OrchestratorError::config(ConfigReason::NoProviders, "model gateway required")
            })?,
        ]));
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
        let agents = AgentRegistry::build(self.agents, &providers, &tools).await?;
        let store = SessionStore::open(&self.config.store_dir).await?;
        let emitter = crate::feed::Emitter::new(
            crate::feed::ExecutionFeed::new(
                self.config.runtime.event_capacity,
                self.config.runtime.event_delta_max_bytes,
                Vec::new(),
            ),
            store.clone(),
        );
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
            None,
        )
        .await?;
        let tool_map: Arc<BTreeMap<String, Arc<dyn HostTool>>> = Arc::new(
            self.tools
                .into_iter()
                .map(|tool| (tool.descriptor().name, tool))
                .collect(),
        );
        let page_size = self.config.runtime.page_size;
        let recovery = recovery::Recovery::new(
            agents.clone(),
            gateway.clone(),
            executor::permissions::replay_safe_names(&tool_map),
            self.config.runtime.max_resume_attempts,
        );
        recovery.at_startup(&store).await?;
        let env = turn::Env {
            store: store.clone(),
            agents: agents.clone(),
            gateway: gateway.clone(),
            emitter: emitter.clone(),
            artifacts: artifacts.clone(),
            tools: tool_map,
            runtime: self.config.runtime.clone(),
            skills: Arc::new(skills),
            shutdown: tokio_util::sync::CancellationToken::new(),
            wake: Arc::new(tokio::sync::Notify::new()),
            drop_wakes: Arc::default(),
        };
        let supervisor = supervisor::Supervisor::start(env, recovery.clone());
        Ok(Orchestrator {
            store,
            agents,
            gateway,
            emitter,
            supervisor,
            recovery,
            artifacts,
            runtime: self.config.runtime,
            page_size,
        })
    }
}

