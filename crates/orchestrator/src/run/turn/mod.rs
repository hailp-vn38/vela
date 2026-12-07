//! Building model requests from durable state.
use crate::artifact::ArtifactStore;
use crate::feed::Emitter;
use crate::store::{RunRecord, SessionStore};
use crate::{
    AgentDefinition, AgentRegistry, HostTool, ModelGateway, ModelRequest, ModelTool,
    OrchestratorError,
};
use std::{collections::BTreeMap, sync::Arc};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Everything a worker needs from the runtime; cheap to clone per run.
#[derive(Clone)]
pub(crate) struct Env {
    pub store: SessionStore,
    pub agents: AgentRegistry,
    pub gateway: Arc<dyn ModelGateway>,
    pub emitter: Emitter,
    pub artifacts: ArtifactStore,
    pub tools: Arc<BTreeMap<String, Arc<dyn HostTool>>>,
    pub runtime: crate::RuntimeConfig,
    pub skills: crate::skill::SkillHandle,
    /// Cancelled when the whole orchestrator shuts down.
    pub shutdown: CancellationToken,
    /// Wakes the supervisor after a durable admission (new child run).
    pub wake: Arc<Notify>,
    /// Test hook: lose the wake-ups after a durable admission so only the sweep finds the claim.
    pub drop_wakes: Arc<std::sync::atomic::AtomicBool>,
}

impl Env {
    pub(crate) fn wake_supervisor(&self) {
        if !self.drop_wakes.load(std::sync::atomic::Ordering::Acquire) {
            self.wake.notify_one();
        }
    }
}

pub(crate) async fn build_request(
    store: &SessionStore,
    run: &RunRecord,
    agent: &AgentDefinition,
    system: String,
    tools: Vec<ModelTool>,
) -> Result<ModelRequest, OrchestratorError> {
    let history = crate::store::settle_sql(store.conversation(&run.session_id)).await?;
    Ok(ModelRequest {
        provider_id: run.provider_id.clone(),
        model_id: run.model_id.clone(),
        system,
        messages: super::prompt::context_messages(history),
        tools,
        params: agent.llm,
        limits: agent.limits.clone(),
    })
}

mod budget;
mod builtin;
mod compact;
mod gateway;
mod model_call;
mod model_step;
mod watchdog;
pub(super) mod worker;

mod terminal;
pub(super) mod tool_calls;
