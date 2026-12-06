use super::*;
struct ArtifactGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for ArtifactGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        request: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(
                request
                    .tools
                    .iter()
                    .any(|tool| tool.name == "artifact_read")
            );
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "call-artifact".into(),
                    name: "artifact_read".into(),
                    arguments: serde_json::json!({"artifact_id":"missing"}),
                }],
                usage: None,
            })
        } else {
            assert!(
                request
                    .messages
                    .iter()
                    .any(|message| message.text.contains("ARTIFACT_NOT_FOUND"))
            );
            Ok(ModelResponse {
                text: "done".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        }
    }
}
#[tokio::test]
async fn artifact_read_reports_missing_artifact_to_model() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ArtifactGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_allowed_tools(["artifact_read"]),
        ])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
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
    assert_eq!(result.output.as_deref(), Some("done"));
    orch.shutdown().await.unwrap();
}
