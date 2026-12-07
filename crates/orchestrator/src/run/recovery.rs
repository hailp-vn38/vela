//! One live recovery context shared by startup, due-retry, operator and user resumption.
use crate::store::{RecoveryPolicy, RecoveryReport, RunRoute, SessionStore};
use crate::{AgentRegistry, ModelGateway, OrchestratorError};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone)]
pub(crate) struct Recovery {
    agents: AgentRegistry,
    gateway: Arc<dyn ModelGateway>,
    replay_safe: Arc<BTreeSet<String>>,
    max_resume_attempts: u32,
}

/// Routing of an agent against the providers the gateway exposes right now.
pub(crate) fn route_of(
    agents: &AgentRegistry,
    gateway: &dyn ModelGateway,
    agent_id: &str,
) -> Option<RunRoute> {
    let agent = agents.get(agent_id)?;
    let provider = gateway
        .providers()
        .into_iter()
        .find(|p| p.id == agent.provider_id)?;
    Some(RunRoute {
        provider_id: agent.provider_id.clone(),
        model_id: agent.model_id.clone(),
        fingerprint: provider.fingerprint,
    })
}

macro_rules! policy {
    ($self:ident, $p:ident) => {
        let route = |id: &str| route_of(&$self.agents, $self.gateway.as_ref(), id);
        let safe = |name: &str| $self.replay_safe.contains(name);
        let $p = RecoveryPolicy {
            max_resume_attempt: $self.max_resume_attempts,
            route: &route,
            replay_safe: &safe,
        };
    };
}

impl Recovery {
    pub(crate) fn new(
        agents: AgentRegistry,
        gateway: Arc<dyn ModelGateway>,
        replay_safe: BTreeSet<String>,
        max_resume_attempts: u32,
    ) -> Self {
        Self {
            agents,
            gateway,
            replay_safe: Arc::new(replay_safe),
            max_resume_attempts,
        }
    }

    /// At build, under the owner lock: runs left `running` by a dead process are resumed.
    pub(crate) async fn at_startup(&self, store: &SessionStore) -> Result<(), OrchestratorError> {
        store.mark_stale_runs_interrupted().await?;
        policy!(self, p);
        store.recover_all(&p).await.map(drop)
    }

    pub(crate) async fn resume_due(&self, store: &SessionStore) -> Result<(), OrchestratorError> {
        policy!(self, p);
        store.resume_due_waiting(&p).await.map(drop)
    }

    pub(crate) async fn after_resolution(
        &self,
        store: &SessionStore,
        session_id: &str,
    ) -> Result<RecoveryReport, OrchestratorError> {
        policy!(self, p);
        store.recover_after_resolution(session_id, &p).await
    }

    pub(crate) async fn resume_waiting(
        &self,
        store: &SessionStore,
        session_id: &str,
    ) -> Result<RecoveryReport, OrchestratorError> {
        policy!(self, p);
        store.resume_waiting_session(session_id, &p).await
    }
}
