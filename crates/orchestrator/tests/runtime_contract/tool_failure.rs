use super::*;
struct PanicGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for PanicGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        req: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "panic".into(),
                    name: "panic_tool".into(),
                    arguments: serde_json::json!({}),
                }],
                usage: None,
            })
        } else {
            assert!(
                req.messages
                    .iter()
                    .any(|m| m.tool_call_id.as_deref() == Some("panic")
                        && m.text.contains("TOOL_PANICKED"))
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
struct PanicTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for PanicTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "panic_tool".into(),
            description: "panic".into(),
            input_schema: serde_json::json!({"type":"object"}),
            effect: orchestrator::ToolEffect::ReadOnly,
        }
    }
    async fn execute(
        &self,
        _: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        panic!("tool panic")
    }
}
#[tokio::test]
async fn readonly_tool_panic_becomes_technical_result_and_run_continues() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(PanicGateway(std::sync::atomic::AtomicUsize::new(
            0,
        ))))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["panic_tool"]),
        ])
        .host_tools(vec![Arc::new(PanicTool)])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let turn = orch
        .sessions()
        .submit(&caller, &session, "go")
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
    assert_eq!(result.output.as_deref(), Some("done"));
    orch.shutdown().await.unwrap();
}
