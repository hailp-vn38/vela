use super::*;

struct ToolGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for ToolGateway {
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
        if n == 0 {
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "call-1".into(),
                    name: "echo".into(),
                    arguments: serde_json::json!({"value":"hello"}),
                }],
                usage: None,
            })
        } else {
            assert!(
                request
                    .messages
                    .iter()
                    .any(|m| m.tool_call_id.as_deref() == Some("call-1") && m.text == "hello")
            );
            Ok(ModelResponse {
                text: "finished".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        }
    }
}
struct EchoTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for EchoTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "echo".into(),
            description: "Echo".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"value":{"type":"string"}},"required":["value"]}),
            effect: orchestrator::ToolEffect::ReadOnly,
        }
    }
    async fn execute(
        &self,
        ctx: orchestrator::ToolContext,
        args: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        Ok(orchestrator::ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: args["value"].as_str().unwrap().into(),
            metadata: serde_json::json!({}),
        })
    }
}
#[tokio::test]
async fn model_calls_tool_then_receives_result() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ToolGateway(std::sync::atomic::AtomicUsize::new(
            0,
        ))))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(EchoTool)])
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
    assert_eq!(result.output.as_deref(), Some("finished"));
    orch.shutdown().await.unwrap();
}

struct HangingTool(Arc<tokio::sync::Notify>);
#[async_trait::async_trait]
impl orchestrator::HostTool for HangingTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "echo".into(),
            description: "Hangs".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"value":{"type":"string"}},"required":["value"]}),
            effect: orchestrator::ToolEffect::ReadOnly,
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
struct TimeoutGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for TimeoutGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        request: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let first = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        if first {
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "call-1".into(),
                    name: "echo".into(),
                    arguments: serde_json::json!({"value":"hello"}),
                }],
                usage: None,
            })
        } else {
            assert!(
                request
                    .messages
                    .iter()
                    .any(|m| m.text.contains("TOOL_TIMEOUT"))
            );
            Ok(ModelResponse {
                text: "handled".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        }
    }
}
#[tokio::test]
async fn tool_timeout_uses_paused_clock() {
    let dir = tempfile::tempdir().unwrap();
    let mut runtime = orchestrator::RuntimeConfig::default();
    runtime.tool_timeout = std::time::Duration::from_secs(5);
    let config = OrchestratorConfig::new(dir.path()).with_runtime(runtime);
    let entered = Arc::new(tokio::sync::Notify::new());
    let orch = Orchestrator::builder(config)
        .gateway(Arc::new(TimeoutGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(HangingTool(entered.clone()))])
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
    entered.notified().await;
    tokio::time::pause();
    tokio::time::advance(std::time::Duration::from_secs(5)).await;
    tokio::time::resume();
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
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(result.output.as_deref(), Some("handled"));
    orch.shutdown().await.unwrap();
}

struct StepGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for StepGateway {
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
                    id: "call-1".into(),
                    name: "echo".into(),
                    arguments: serde_json::json!({"value":"hello"}),
                }],
                usage: None,
            })
        } else {
            assert!(request.tools.is_empty());
            Ok(ModelResponse {
                text: "partial summary".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        }
    }
}
#[tokio::test]
async fn step_limit_requests_text_without_tools() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(StepGateway(std::sync::atomic::AtomicUsize::new(
            0,
        ))))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_allowed_tools(["echo"])
                .with_steps(1),
        ])
        .host_tools(vec![Arc::new(EchoTool)])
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
    assert_eq!(result.output.as_deref(), Some("partial summary"));
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn tool_invocation_events_follow_durable_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ToolGateway(std::sync::atomic::AtomicUsize::new(
            0,
        ))))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(EchoTool)])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let mut feed = orch.subscribe(&caller, &session).await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    let events = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let mut found = Vec::new();
        loop {
            if let Some(orchestrator::FeedItem::Event(event)) = feed.recv().await {
                if event.event_type == "tool.started" || event.event_type == "tool.completed" {
                    assert!(event.state_revision.is_some());
                    found.push(event.event_type);
                    if found.len() == 2 {
                        break found;
                    }
                }
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(events, ["tool.started", "tool.completed"]);
    orch.shutdown().await.unwrap();
}

struct RetryTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for RetryTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "echo".into(),
            description: "Retry".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"value":{"type":"string"}},"required":["value"]}),
            effect: orchestrator::ToolEffect::Resumable,
        }
    }
    async fn execute(
        &self,
        _: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        Err(orchestrator::ToolError {
            code: orchestrator::CODE_TOOL_RETRY_LATER.into(),
            message: "temporary".into(),
        })
    }
}
#[tokio::test]
async fn resumable_tool_retry_enters_waiting_retry() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ToolGateway(std::sync::atomic::AtomicUsize::new(
            0,
        ))))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(RetryTool)])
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
    assert_eq!(result.status, orchestrator::RunStatus::WaitingRetry);
    orch.shutdown().await.unwrap();
}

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
