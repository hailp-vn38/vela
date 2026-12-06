//! Runtime construction and lifecycle.
use crate::store::SessionStore;
use crate::{
    AgentDefinition, AgentRegistry, ConfigReason, HostTool, ModelGateway, OrchestratorError,
};
use std::{collections::HashSet, path::PathBuf, sync::Arc};

pub struct OrchestratorConfig {
    pub store_dir: PathBuf,
}
impl OrchestratorConfig {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            store_dir: path.into(),
        }
    }
}

pub struct Orchestrator {
    store: SessionStore,
    agents: AgentRegistry,
    gateway: Arc<dyn ModelGateway>,
    emitter: crate::feed::Emitter,
    cancel: tokio_util::sync::CancellationToken,
    tasks: std::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

pub struct Sessions<'a>(&'a Orchestrator);
impl Sessions<'_> {
    pub async fn history(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        page: crate::types::PageRequest,
    ) -> Result<crate::types::Page<crate::types::MessageView>, OrchestratorError> {
        self.0
            .store
            .history_page(caller, session_id, page, 50)
            .await
    }

    pub async fn result(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        turn_id: &str,
    ) -> Result<crate::types::AgentResult, OrchestratorError> {
        self.0.store.result(caller, session_id, turn_id).await
    }

    pub async fn submit(
        &self,
        caller: &crate::CallerContext,
        session_id: &str,
        text: &str,
    ) -> Result<crate::types::AcceptedTurn, OrchestratorError> {
        let providers = self.0.gateway.providers();
        let turn = self
            .0
            .store
            .admit_turn_with_artifacts(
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
            )
            .await?;
        self.0
            .emitter
            .committed_session(session_id, None, "session.changed", serde_json::json!({}))
            .await;
        let result = self
            .0
            .store
            .result(caller, session_id, &turn.turn_id)
            .await?;
        if let Some(run) = self.0.store.load_run(&result.run_id).await? {
            if let Some(agent) = self.0.agents.get(&run.agent_id).cloned() {
                let task = tokio::spawn(turn::worker::execute(
                    self.0.store.clone(),
                    self.0.gateway.clone(),
                    self.0.emitter.clone(),
                    run,
                    agent,
                    self.0.cancel.child_token(),
                    Vec::new(),
                ));
                self.0
                    .tasks
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(task);
            }
        }
        Ok(turn)
    }

    pub async fn create(
        &self,
        caller: &crate::CallerContext,
        agent_id: &str,
    ) -> Result<String, OrchestratorError> {
        if self.0.agents.get(agent_id).is_none() {
            return Err(OrchestratorError::new(
                crate::ErrorCode::NotFound,
                "agent not found",
            ));
        }
        self.0
            .store
            .create_root_session_with(caller, agent_id, &crate::types::SessionPolicy::default())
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
    pub async fn shutdown(self) {
        self.cancel.cancel();
        let tasks = std::mem::take(&mut *self.tasks.lock().unwrap_or_else(|p| p.into_inner()));
        for task in tasks {
            if let Err(error) = task.await {
                tracing::warn!(%error, "worker task failed");
            }
        }
        self.emitter.feed().close();
        self.store.close().await;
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
        let gateway = self.gateway.ok_or_else(|| {
            OrchestratorError::config(ConfigReason::NoProviders, "model gateway required")
        })?;
        let providers: HashSet<_> = gateway.providers().into_iter().map(|p| p.id).collect();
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
            crate::feed::ExecutionFeed::new(4096, 4096, Vec::new()),
            store.clone(),
        );
        Ok(Orchestrator {
            store,
            agents,
            gateway,
            emitter,
            cancel: tokio_util::sync::CancellationToken::new(),
            tasks: std::sync::Mutex::new(Vec::new()),
        })
    }
}

mod executor;
mod prompt;
mod turn;
mod supervisor;
