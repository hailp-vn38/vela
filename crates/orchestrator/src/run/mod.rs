//! Runtime construction and lifecycle.
use crate::store::SessionStore;
use crate::{
    AgentDefinition, AgentRegistry, ConfigReason, HostTool, ModelGateway, OrchestratorError,
};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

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
    page_size: u32,
}

pub struct Sessions<'a>(&'a Orchestrator);
impl Sessions<'_> {
    pub async fn history(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        page: crate::types::PageRequest,
    ) -> Result<crate::types::Page<crate::types::MessageView>, OrchestratorError> {
        crate::store::settle_sql(self.0.store.history_page(
            caller,
            session_id,
            page,
            self.0.page_size,
        ))
        .await
    }

    pub async fn result(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        turn_id: &str,
    ) -> Result<crate::types::AgentResult, OrchestratorError> {
        crate::store::settle_sql(self.0.store.result(caller, session_id, turn_id)).await
    }

    pub async fn submit(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        text: &str,
    ) -> Result<crate::types::AcceptedTurn, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        if text.trim().is_empty() {
            return Err(OrchestratorError::new(
                crate::ErrorCode::InvalidInput,
                "text must not be empty",
            ));
        }
        let providers = self.0.gateway.providers();
        let turn = crate::store::settle_sql(self.0.store.admit_turn_with_artifacts(
                caller,
                session_id,
                text,
                |agent_id| {
                    let agent = self.0.agents.get(agent_id)?;
                    let provider = providers.iter().find(|p| p.id == agent.provider_id)?;
                    Some(crate::store::RunRoute {
                        provider_id: agent.provider_id.clone(),
                        model_id: agent.model_id.clone(),
                        fingerprint: provider.fingerprint.clone(),
                    })
                },
                &[],
                0,
                None,
            ))
            .await?;
        self.0
            .emitter
            .committed_session(session_id, None, "session.changed", serde_json::json!({}))
            .await;
        self.0.supervisor.notify();
        Ok(turn)
    }

    pub async fn create(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
    ) -> Result<String, OrchestratorError> {
        self.create_with_policy(caller, agent_id, crate::types::SessionPolicy::default())
            .await
    }
    pub async fn create_with_policy(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
        policy: crate::types::SessionPolicy,
    ) -> Result<String, OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let agent =
            self.0.agents.get(agent_id).ok_or_else(|| {
                OrchestratorError::new(crate::ErrorCode::NotFound, "agent not found")
            })?;
        if agent.mode == crate::AgentMode::Subagent {
            return Err(OrchestratorError::new(
                crate::ErrorCode::PermissionDenied,
                "agent cannot be used as a root session",
            ));
        }
        crate::store::settle_sql(self.0.store.create_root_session_with(caller, agent_id, &policy))
            .await
    }
}
pub struct OrchestratorBuilder {
    config: OrchestratorConfig,
    gateway: Option<Arc<dyn ModelGateway>>,
    agents: Vec<AgentDefinition>,
    tools: Vec<Arc<dyn HostTool>>,
}
impl Orchestrator {
    #[cfg(feature = "test-support")]
    pub fn set_drop_admission_triggers(&self, enabled: bool) {
        self.supervisor.set_drop_triggers(enabled);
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
    pub async fn shutdown(self) -> Result<(), OrchestratorError> {
        self.supervisor.shutdown().await?;
        self.emitter.feed().close();
        self.store.close().await;
        Ok(())
    }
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
        let tool_map = Arc::new(
            self.tools
                .into_iter()
                .map(|tool| (tool.descriptor().name, tool))
                .collect(),
        );
        let page_size = self.config.runtime.page_size;
        let supervisor = supervisor::Supervisor::start(
            store.clone(),
            agents.clone(),
            gateway.clone(),
            emitter.clone(),
            artifacts,
            tool_map,
            self.config.runtime,
            Arc::new(skills),
        );
        Ok(Orchestrator {
            store,
            agents,
            gateway,
            emitter,
            supervisor,
            page_size,
        })
    }
}

mod executor;
mod prompt;
mod router;
#[cfg(test)]
#[path = "router_tests.rs"]
mod router_tests;
mod supervisor;
mod turn;
