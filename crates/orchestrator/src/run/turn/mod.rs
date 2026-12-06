//! Building model requests from durable state.
use crate::store::{RunRecord, SessionStore};
use crate::{AgentDefinition, ModelRequest, ModelTool, OrchestratorError};

pub(crate) async fn build_request(
    store: &SessionStore,
    run: &RunRecord,
    agent: &AgentDefinition,
    system: String,
    tools: Vec<ModelTool>,
) -> Result<ModelRequest, OrchestratorError> {
    let history = store.conversation(&run.session_id).await?;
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

mod gateway;
mod model_call;
mod watchdog;
pub(super) mod worker;

mod terminal;
pub(super) mod tool_calls;
