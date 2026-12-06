use orchestrator::{
    AgentDefinition, CallerContext, GatewayError, ModelGateway, ModelProvider, ModelRequest,
    ModelResponse, Orchestrator, OrchestratorConfig, StreamSink,
};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

struct PendingGateway;
#[async_trait::async_trait]
impl ModelGateway for PendingGateway {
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

#[tokio::test]
async fn concurrent_submit_yields_exactly_one_claim() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(PendingGateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let sessions = orch.sessions();
    let (first, second) = tokio::join!(
        sessions.submit(&caller, &session, "first"),
        sessions.submit(&caller, &session, "second")
    );
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    orch.shutdown().await;
}
