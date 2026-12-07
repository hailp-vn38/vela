use super::*;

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
    first.shutdown().await.unwrap();
    build().build().await.unwrap().shutdown().await.unwrap();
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
    orch.shutdown().await.unwrap();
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
    orch.shutdown().await.unwrap();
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
    let duplicate_event = tokio::time::timeout(std::time::Duration::from_millis(20), async {
        loop {
            if let Some(orchestrator::FeedItem::Event(event)) = feed.recv().await
                && event.event_type == "session.changed"
            {
                break;
            }
        }
    })
    .await;
    assert!(duplicate_event.is_err());
    orch.shutdown().await.unwrap();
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
    orch.shutdown().await.unwrap();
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
    orch.shutdown().await.unwrap();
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
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn build_rejects_zero_tool_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = orchestrator::RuntimeConfig {
        tool_timeout: std::time::Duration::ZERO,
        ..Default::default()
    };
    let result = Orchestrator::builder(OrchestratorConfig::new(dir.path()).with_runtime(runtime))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn blank_turn_is_rejected_before_admission() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    assert!(
        orch.sessions()
            .submit(&caller, &session, "  \n")
            .await
            .is_err()
    );
    assert!(
        orch.sessions()
            .history(&caller, &session, orchestrator::PageRequest::first(10))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    orch.shutdown().await.unwrap();
}

struct DuplicateProviders;
#[async_trait::async_trait]
impl ModelGateway for DuplicateProviders {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![
            ModelProvider::new("provider", "one"),
            ModelProvider::new("provider", "two"),
        ]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        unreachable!()
    }
}
#[tokio::test]
async fn build_rejects_duplicate_provider_ids() {
    let dir = tempfile::tempdir().unwrap();
    let result = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(DuplicateProviders))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await;
    assert!(result.is_err());
}

struct SerialGateway {
    calls: std::sync::atomic::AtomicUsize,
    started: tokio::sync::Notify,
    release: tokio::sync::Notify,
}
#[async_trait::async_trait]
impl ModelGateway for SerialGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.started.notify_one();
        if n == 0 {
            self.release.notified().await;
        }
        Ok(ModelResponse {
            text: "done".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}
#[tokio::test]
async fn configured_root_run_limit_waits_for_available_slot() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = Arc::new(SerialGateway {
        calls: std::sync::atomic::AtomicUsize::new(0),
        started: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
    });
    let runtime = orchestrator::RuntimeConfig {
        max_concurrent_root_runs: Some(1),
        ..Default::default()
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()).with_runtime(runtime))
        .gateway(gateway.clone())
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let first = orch.sessions().create(&caller, "agent").await.unwrap();
    let second = orch.sessions().create(&caller, "agent").await.unwrap();
    orch.sessions()
        .submit(&caller, &first, "one")
        .await
        .unwrap();
    gateway.started.notified().await;
    orch.sessions()
        .submit(&caller, &second, "two")
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(
            std::time::Duration::from_millis(30),
            gateway.started.notified()
        )
        .await
        .is_err()
    );
    gateway.release.notify_one();
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        gateway.started.notified(),
    )
    .await
    .unwrap();
    assert_eq!(gateway.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn subagent_cannot_be_root_session() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(Gateway))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model")
                .with_mode(orchestrator::AgentMode::Subagent),
        ])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    assert!(orch.sessions().create(&caller, "agent").await.is_err());
    orch.shutdown().await.unwrap();
}
