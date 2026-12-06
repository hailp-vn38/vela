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
}
pub struct OrchestratorBuilder {
    config: OrchestratorConfig,
    gateway: Option<Arc<dyn ModelGateway>>,
    agents: Vec<AgentDefinition>,
    tools: Vec<Arc<dyn HostTool>>,
}
impl Orchestrator {
    pub fn builder(config: OrchestratorConfig) -> OrchestratorBuilder {
        OrchestratorBuilder {
            config,
            gateway: None,
            agents: Vec::new(),
            tools: Vec::new(),
        }
    }
    pub async fn shutdown(self) {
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
        let tools: HashSet<_> = self.tools.iter().map(|t| t.descriptor().name).collect();
        AgentRegistry::build(self.agents, &providers, &tools).await?;
        let store = SessionStore::open(&self.config.store_dir).await?;
        Ok(Orchestrator { store })
    }
}
