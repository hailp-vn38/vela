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
    orch.shutdown().await.unwrap();
}

struct TextGateway;
#[async_trait::async_trait]
impl ModelGateway for TextGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        Ok(ModelResponse {
            text: "Xin chào!".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}

#[tokio::test]
async fn at01_text_chat_persists_and_survives_close_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let build = || {
        Orchestrator::builder(OrchestratorConfig::new(dir.path()))
            .gateway(Arc::new(TextGateway))
            .agents(vec![AgentDefinition::new("agent", "provider", "model")])
    };
    let caller = CallerContext::new("owner", "workspace");
    let orch = build().build().await.unwrap();
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let turn = orch
        .sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            let result = orch
                .sessions()
                .result(&caller, &session, &turn.turn_id)
                .await
                .unwrap();
            if result.status != orchestrator::RunStatus::Running {
                break result;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(result.status, orchestrator::RunStatus::Completed);
    assert_eq!(result.output.as_deref(), Some("Xin chào!"));
    orch.shutdown().await.unwrap();
    let reopened = build().build().await.unwrap();
    let restored = reopened
        .sessions()
        .result(&caller, &session, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(restored.output.as_deref(), Some("Xin chào!"));
    let history = reopened
        .sessions()
        .history(&caller, &session, orchestrator::PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(
        history
            .items
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        vec!["hello", "Xin chào!"]
    );
    reopened.shutdown().await.unwrap();
}

struct MultiGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for MultiGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        request: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let n = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 1 {
            assert!(request.messages.iter().any(|m| m.text == "one"));
            assert!(request.messages.iter().any(|m| m.text == "first"));
        }
        Ok(ModelResponse {
            text: if n == 0 { "first" } else { "second" }.into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}
#[tokio::test]
async fn multi_turn_history_reaches_the_model_and_results_are_per_turn() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(MultiGateway(std::sync::atomic::AtomicUsize::new(
            0,
        ))))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    for (input, output) in [("one", "first"), ("two", "second")] {
        let turn = orch
            .sessions()
            .submit(&caller, &session, input)
            .await
            .unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let r = orch
                    .sessions()
                    .result(&caller, &session, &turn.turn_id)
                    .await
                    .unwrap();
                if r.status != orchestrator::RunStatus::Running {
                    break r;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(result.output.as_deref(), Some(output));
    }
    orch.shutdown().await.unwrap();
}
