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
                    signature: None,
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

struct WriteTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for WriteTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "write_sample".into(),
            description: "Writes sample".into(),
            input_schema: serde_json::json!({"type":"object"}),
            effect: orchestrator::ToolEffect::Mutating,
        }
    }
    async fn execute(
        &self,
        ctx: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        let artifact = ctx
            .artifacts()
            .put(orchestrator::ArtifactInput::primary_bytes(
                "sample.txt",
                "text/plain",
                b"secret sample content".to_vec(),
            ))
            .await?;
        Ok(orchestrator::ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: artifact.id,
            metadata: serde_json::json!({}),
        })
    }
}
struct WriteReadGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for WriteReadGateway {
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
        let calls = match n {
            0 => vec![orchestrator::ModelToolCall {
                id: "one".into(),
                name: "write_sample".into(),
                arguments: serde_json::json!({}),
                signature: None,
            }],
            1 => {
                let id = &request
                    .messages
                    .iter()
                    .find(|m| m.tool_call_id.as_deref() == Some("one"))
                    .unwrap()
                    .text;
                vec![orchestrator::ModelToolCall {
                    id: "two".into(),
                    name: "artifact_read".into(),
                    arguments: serde_json::json!({"artifact_id":id}),
                    signature: None,
                }]
            }
            _ => {
                assert!(
                    request
                        .messages
                        .iter()
                        .any(|m| m.text.contains("secret sample content"))
                );
                vec![]
            }
        };
        Ok(ModelResponse {
            text: if n >= 2 { "done" } else { "" }.into(),
            finish_reason: "stop".into(),
            tool_calls: calls,
            usage: None,
        })
    }
}
#[tokio::test]
async fn tool_writes_artifact_and_agent_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(WriteReadGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_allowed_tools(["write_sample", "artifact_read"]),
        ])
        .host_tools(vec![Arc::new(WriteTool)])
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

struct FamilyGateway {
    step: std::sync::atomic::AtomicUsize,
    id: Arc<std::sync::Mutex<Option<String>>>,
}
#[async_trait::async_trait]
impl ModelGateway for FamilyGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        request: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let n = self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let calls = match n {
            0 => vec![orchestrator::ModelToolCall {
                id: "one".into(),
                name: "write_sample".into(),
                arguments: serde_json::json!({}),
                signature: None,
            }],
            1 => {
                let id = request
                    .messages
                    .iter()
                    .find(|m| m.tool_call_id.as_deref() == Some("one"))
                    .unwrap()
                    .text
                    .clone();
                *self.id.lock().unwrap() = Some(id);
                vec![]
            }
            2 => vec![orchestrator::ModelToolCall {
                id: "two".into(),
                name: "artifact_read".into(),
                arguments: serde_json::json!({"artifact_id":self.id.lock().unwrap().clone().unwrap()}),
                signature: None,
            }],
            _ => {
                assert!(
                    request
                        .messages
                        .iter()
                        .any(|m| m.text.contains("PERMISSION_DENIED"))
                );
                vec![]
            }
        };
        Ok(ModelResponse {
            text: if n == 1 || n >= 3 { "done" } else { "" }.into(),
            finish_reason: "stop".into(),
            tool_calls: calls,
            usage: None,
        })
    }
}
#[tokio::test]
async fn artifact_read_rejects_other_session_family() {
    let dir = tempfile::tempdir().unwrap();
    let id = Arc::new(std::sync::Mutex::new(None));
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(FamilyGateway {
            step: std::sync::atomic::AtomicUsize::new(0),
            id,
        }))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_allowed_tools(["write_sample", "artifact_read"]),
        ])
        .host_tools(vec![Arc::new(WriteTool)])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    for _ in 0..2 {
        let session = orch.sessions().create(&caller, "agent").await.unwrap();
        let turn = orch
            .sessions()
            .submit(&caller, &session, "go")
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
    }
    orch.shutdown().await.unwrap();
}
