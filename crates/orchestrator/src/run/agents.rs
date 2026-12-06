//! Live view of the agent definitions and their replacement.
use super::Orchestrator;
use crate::{AgentDefinition, OrchestratorError};
use std::collections::HashSet;

pub struct Agents<'a>(pub(super) &'a Orchestrator);

impl Agents<'_> {
    /// Ids of the active definitions, sorted.
    pub fn ids(&self) -> Vec<String> {
        self.0.agents.list().into_iter().map(|a| a.id).collect()
    }

    /// The active definitions, sorted by id.
    pub fn definitions(&self) -> Vec<AgentDefinition> {
        self.0.agents.list()
    }

    /// Replaces every definition for runs that start afterwards; a run keeps the definition it
    /// started with. Providers are read again from the gateway, so a provider the host added
    /// since `build` is accepted. On error nothing changes.
    pub async fn reconfigure(
        &self,
        definitions: Vec<AgentDefinition>,
    ) -> Result<(), OrchestratorError> {
        let _admission = self.0.supervisor.admission().await?;
        let mut definitions = definitions;
        definitions.extend(self.0.recipes.root_agents().iter().cloned());
        let providers: HashSet<String> = self
            .0
            .gateway
            .providers()
            .into_iter()
            .map(|p| p.id)
            .collect();
        self.0
            .agents
            .replace(definitions, &providers, &self.0.tool_names)
            .await
    }
}
