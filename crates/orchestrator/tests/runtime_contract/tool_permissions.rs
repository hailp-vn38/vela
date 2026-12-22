use super::tools::EchoTool;
use super::*;

struct DeniedGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for DeniedGateway {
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
            assert!(!request.tools.iter().any(|t| t.name == "echo"));
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "denied".into(),
                    name: "echo".into(),
                    arguments: serde_json::json!({"value":"hello"}),
                    signature: None,
                }],
                usage: None,
            })
        } else {
            assert!(
                request
                    .messages
                    .iter()
                    .any(|m| m.tool_call_id.as_deref() == Some("denied")
                        && m.text.contains("TOOL_NOT_ALLOWED"))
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
struct NeverTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for NeverTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        EchoTool.descriptor()
    }
    async fn execute(
        &self,
        _: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        panic!("denied tool executed")
    }
}
#[tokio::test]
async fn at07_denied_tool_does_not_run_or_write_and_is_paired() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(DeniedGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .host_tools(vec![Arc::new(NeverTool)])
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

struct InvalidArgsGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for InvalidArgsGateway {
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
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "bad-args".into(),
                    name: "echo".into(),
                    arguments: serde_json::json!({"value":42}),
                    signature: None,
                }],
                usage: None,
            })
        } else {
            assert!(
                request
                    .messages
                    .iter()
                    .any(|m| m.tool_call_id.as_deref() == Some("bad-args")
                        && m.text.contains("INVALID_ARGUMENTS"))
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
async fn invalid_args_become_technical_result_with_correct_pairing() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(InvalidArgsGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(NeverTool)])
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
