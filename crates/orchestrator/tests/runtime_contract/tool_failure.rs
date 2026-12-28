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
                    signature: None,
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

struct MutatingGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for MutatingGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let n = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(n, 0, "model must not be called again after unknown outcome");
        Ok(ModelResponse {
            text: String::new(),
            finish_reason: "tool_calls".into(),
            tool_calls: vec![orchestrator::ModelToolCall {
                id: "mutating".into(),
                name: "mutating_tool".into(),
                arguments: serde_json::json!({}),
                signature: None,
            }],
            usage: None,
        })
    }
}
struct HangingMutation(Arc<tokio::sync::Notify>);
#[async_trait::async_trait]
impl orchestrator::HostTool for HangingMutation {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "mutating_tool".into(),
            description: "mutation".into(),
            input_schema: serde_json::json!({"type":"object"}),
            effect: orchestrator::ToolEffect::Mutating,
        }
    }
    async fn execute(
        &self,
        _: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        self.0.notify_one();
        std::future::pending().await
    }
}
#[tokio::test]
async fn mutating_tool_timeout_has_unknown_outcome_and_is_not_replayed() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = orchestrator::RuntimeConfig {
        tool_timeout: std::time::Duration::from_secs(5),
        ..Default::default()
    };
    let entered = Arc::new(tokio::sync::Notify::new());
    let gw = Arc::new(MutatingGateway(std::sync::atomic::AtomicUsize::new(0)));
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()).with_runtime(runtime))
        .gateway(gw.clone())
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_allowed_tools(["mutating_tool"]),
        ])
        .host_tools(vec![Arc::new(HangingMutation(entered.clone()))])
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
    entered.notified().await;
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(5)).await;
    tokio::time::resume();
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
    assert_eq!(result.status, orchestrator::RunStatus::Interrupted);
    assert_eq!(
        result.error.as_ref().map(|e| e.code.as_str()),
        Some("TOOL_OUTCOME_UNKNOWN")
    );
    assert_eq!(gw.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    orch.shutdown().await.unwrap();
}
