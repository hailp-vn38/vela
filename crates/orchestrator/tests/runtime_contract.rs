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
        std::future::pending().await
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

#[tokio::test]
async fn session_create_rejects_unknown_agent() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    assert!(orch.sessions().create(&caller, "missing").await.is_err());
    assert!(orch.sessions().create(&caller, "agent").await.is_ok());
    orch.shutdown().await;
}

#[tokio::test]
async fn submit_persists_claim_and_rejects_second_active_turn() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let accepted = orch
        .sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    assert_eq!(accepted.session_id, session);
    assert!(
        orch.sessions()
            .submit(&caller, &session, "again")
            .await
            .is_err()
    );
    orch.shutdown().await;
}

#[tokio::test]
async fn events_publish_only_after_successful_admission() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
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
    assert!(matches!(
        feed.recv().await,
        Some(orchestrator::FeedItem::Event(_))
    ));
    assert!(
        orch.sessions()
            .submit(&caller, &session, "duplicate")
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), feed.recv())
            .await
            .is_err()
    );
    orch.shutdown().await;
}

#[cfg(feature = "test-support")]
#[tokio::test]
async fn admission_rollback_does_not_publish_event() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let mut feed = orch.subscribe(&caller, &session).await.unwrap();
    orch.fail_next_admission_before_commit();
    assert!(
        orch.sessions()
            .submit(&caller, &session, "rolled back")
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), feed.recv())
            .await
            .is_err()
    );
    assert!(
        orch.sessions()
            .submit(&caller, &session, "retry")
            .await
            .is_ok()
    );
    orch.shutdown().await;
}

#[tokio::test]
async fn result_reports_durable_admitted_run() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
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
    let result = orch
        .sessions()
        .result(&caller, &session, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(result.session_id, session);
    assert_eq!(result.turn_id, turn.turn_id);
    orch.shutdown().await;
}

struct RecordingGateway(tokio::sync::mpsc::UnboundedSender<ModelRequest>);
#[async_trait::async_trait]
impl ModelGateway for RecordingGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        request: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.0.send(request.clone()).unwrap();
        Ok(ModelResponse {
            text: "done".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}

#[tokio::test]
async fn prompt_has_base_then_instructions() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(RecordingGateway(tx)))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_instructions("custom instructions"),
        ])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    let request = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(
        request
            .system
            .find("Orchestrator base instructions")
            .unwrap()
            < request.system.find("custom instructions").unwrap()
    );
    orch.shutdown().await;
}

struct DuplicateTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for DuplicateTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "duplicate".into(),
            description: "tool".into(),
            input_schema: serde_json::json!({"type":"object"}),
            effect: orchestrator::ToolEffect::ReadOnly,
        }
    }
    async fn execute(
        &self,
        _: orchestrator::ToolContext,
        _: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        unreachable!()
    }
}

#[tokio::test]
async fn build_rejects_duplicate_host_tools() {
    let dir = tempfile::tempdir().unwrap();
    let result = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .host_tools(vec![Arc::new(DuplicateTool), Arc::new(DuplicateTool)])
        .build()
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn history_exposes_durable_user_message_only_to_owner() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    let page = orch
        .sessions()
        .history(&caller, &session, orchestrator::PageRequest::first(10))
        .await
        .unwrap();
    assert_eq!(page.items[0].text, "hello");
    let outsider = orchestrator::CallerContext::new("other", "workspace");
    assert!(
        orch.sessions()
            .history(&outsider, &session, orchestrator::PageRequest::first(10))
            .await
            .is_err()
    );
    orch.shutdown().await;
}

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
    orch.shutdown().await;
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
    orch.shutdown().await;
}

#[tokio::test]
async fn prompt_has_base_then_instructions_then_skills() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    std::fs::create_dir_all(skills.join("guide")).unwrap();
    std::fs::write(
        skills.join("guide/SKILL.md"),
        "---\nname: Guide\ndescription: Useful\n---\nBody\n",
    )
    .unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let orch = Orchestrator::builder(
        OrchestratorConfig::new(dir.path().join("store")).with_skills_dir(&skills),
    )
    .gateway(Arc::new(RecordingGateway(tx)))
    .agents(vec![
        AgentDefinition::new("agent", "provider", "model")
            .with_instructions("custom instructions")
            .with_allowed_skills(["guide"]),
    ])
    .build()
    .await
    .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    let request = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
        .await
        .unwrap()
        .unwrap();
    let prompt = request.system;
    assert!(
        prompt.find("Orchestrator base instructions").unwrap()
            < prompt.find("custom instructions").unwrap()
    );
    assert!(
        prompt.find("custom instructions").unwrap() < prompt.find("<available_skills>").unwrap()
    );
    assert!(prompt.contains("<id>guide</id>"));
    orch.shutdown().await;
}

struct SkillGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for SkillGateway {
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
            assert!(request.tools.iter().any(|tool| tool.name == "skill"));
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "call-skill".into(),
                    name: "skill".into(),
                    arguments: serde_json::json!({"id":"guide"}),
                }],
                usage: None,
            })
        } else {
            assert!(
                request
                    .messages
                    .iter()
                    .any(|message| message.text.contains("Follow these steps"))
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
async fn agent_loads_permitted_skill_through_builtin_tool() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    std::fs::create_dir_all(skills.join("guide")).unwrap();
    std::fs::write(
        skills.join("guide/SKILL.md"),
        "---\nname: Guide\ndescription: Useful\n---\nFollow these steps\n",
    )
    .unwrap();
    let orch = Orchestrator::builder(
        OrchestratorConfig::new(dir.path().join("store")).with_skills_dir(&skills),
    )
    .gateway(Arc::new(SkillGateway(std::sync::atomic::AtomicUsize::new(
        0,
    ))))
    .agents(vec![
        AgentDefinition::new("agent", "provider", "model")
            .with_allowed_skills(["guide"])
            .with_allowed_tools(["skill"]),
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
    orch.shutdown().await;
}

struct ShutdownGateway {
    entered: Arc<tokio::sync::Notify>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
}
#[async_trait::async_trait]
impl ModelGateway for ShutdownGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        cancel: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        struct Mark(Arc<std::sync::atomic::AtomicBool>);
        impl Drop for Mark {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let _mark = Mark(self.stopped.clone());
        self.entered.notify_one();
        cancel.cancelled().await;
        Err(GatewayError::Cancelled)
    }
}
#[tokio::test]
async fn shutdown_joins_background_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ShutdownGateway {
            entered: entered.clone(),
            stopped: stopped.clone(),
        }))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    entered.notified().await;
    orch.shutdown().await;
    assert!(stopped.load(std::sync::atomic::Ordering::SeqCst));
}

struct UsageGateway;
#[async_trait::async_trait]
impl ModelGateway for UsageGateway {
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
            text: "done".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: Some(orchestrator::ModelUsage::new(10, 20)),
        })
    }
}
#[tokio::test]
async fn result_contains_gateway_token_usage() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(UsageGateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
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
    assert_eq!((result.input_tokens, result.output_tokens), (10, 20));
    orch.shutdown().await;
}

struct StreamingGateway;
#[async_trait::async_trait]
impl ModelGateway for StreamingGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        sink(orchestrator::StreamEvent::TextDelta("preview".into()));
        Ok(ModelResponse {
            text: "preview".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}
#[tokio::test]
async fn subscriber_receives_model_text_preview() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(StreamingGateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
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
    let event = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if let Some(orchestrator::FeedItem::Event(event)) = feed.recv().await {
                if event.event_type == "text.delta" {
                    break event;
                }
            }
        }
    })
    .await
    .unwrap();
    assert!(event.payload.to_string().contains("preview"));
    orch.shutdown().await;
}
