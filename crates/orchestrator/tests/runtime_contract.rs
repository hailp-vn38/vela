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
        unreachable!()
    }
}

#[tokio::test]
async fn build_rejects_agent_with_unknown_provider() {
    let dir = tempfile::tempdir().unwrap();
    let result = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "unknown", "model")])
        .build()
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn shutdown_releases_store_for_next_builder() {
    let dir = tempfile::tempdir().unwrap();
    let build = || {
        Orchestrator::builder(OrchestratorConfig::new(dir.path()))
            .gateway(Arc::new(Gateway))
            .agents(vec![AgentDefinition::new("agent", "provider", "model")])
    };
    let first = build().build().await.unwrap();
    assert!(build().build().await.is_err());
    first.shutdown().await;
    build().build().await.unwrap().shutdown().await;
}
