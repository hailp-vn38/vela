use super::*;
struct ProgressTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for ProgressTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "progress_tool".into(),
            description: "Progress".into(),
            input_schema: serde_json::json!({"type":"object"}),
            effect: orchestrator::ToolEffect::ReadOnly,
        }
    }
    async fn execute(
        &self,
        ctx: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        ctx.progress("first");
        ctx.progress("second");
        Ok(orchestrator::ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: "done".into(),
            metadata: serde_json::json!({}),
        })
    }
}
struct ProgressGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for ProgressGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let first = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        Ok(ModelResponse {
            text: if first { "" } else { "done" }.into(),
            finish_reason: "stop".into(),
            tool_calls: if first {
                vec![orchestrator::ModelToolCall {
                    id: "p".into(),
                    name: "progress_tool".into(),
                    arguments: serde_json::json!({}),
                    signature: None,
                }]
            } else {
                vec![]
            },
            usage: None,
        })
    }
}
#[tokio::test]
async fn tool_progress_is_published_and_throttled() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ProgressGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_allowed_tools(["progress_tool"]),
        ])
        .host_tools(vec![Arc::new(ProgressTool)])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let mut feed = orch.subscribe(&caller, &session).await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "go")
        .await
        .unwrap();
    let messages = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let mut messages = Vec::new();
        loop {
            if let Some(orchestrator::FeedItem::Event(event)) = feed.recv().await {
                if event.event_type == "tool.progress" {
                    messages.push(event.payload["message"].as_str().unwrap().to_owned());
                }
                if event.event_type == "run.completed" {
                    break messages;
                }
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(messages, ["first"]);
    let history = orch
        .sessions()
        .history(&caller, &session, orchestrator::PageRequest::first(100))
        .await
        .unwrap();
    assert!(
        history
            .items
            .iter()
            .any(|message| message.text == "done" && message.tool_call_id.as_deref() == Some("p"))
    );
    assert!(
        history
            .items
            .iter()
            .all(|message| !message.text.contains("first") && !message.text.contains("second"))
    );
    orch.shutdown().await.unwrap();
}
