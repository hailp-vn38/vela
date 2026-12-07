use orchestrator::{
    AgentDefinition, GatewayError, ModelGateway, ModelProvider, ModelRequest, ModelResponse,
    Orchestrator, OrchestratorConfig, StreamSink,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

struct Gateway;
#[async_trait::async_trait]
impl ModelGateway for Gateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        std::future::pending().await
    }
}

struct RecordingGateway(tokio::sync::mpsc::UnboundedSender<ModelRequest>);
#[async_trait::async_trait]
impl ModelGateway for RecordingGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        request: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.0.send(request.clone()).unwrap();
        Ok(ModelResponse {
            text: "done".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}

#[path = "runtime_contract/foundation.rs"]
mod foundation;
#[path = "runtime_contract/observation.rs"]
mod observation;
#[path = "runtime_contract/skills.rs"]
mod skills;
#[path = "runtime_contract/tools.rs"]
mod tools;

#[path = "runtime_contract/artifacts.rs"]
mod artifacts;

#[path = "runtime_contract/tool_failure.rs"]
mod tool_failure;
#[path = "runtime_contract/tool_permissions.rs"]
mod tool_permissions;
#[path = "runtime_contract/tool_sequence.rs"]
mod tool_sequence;

#[path = "runtime_contract/session_policy.rs"]
mod session_policy;
#[path = "runtime_contract/tool_progress.rs"]
mod tool_progress;
