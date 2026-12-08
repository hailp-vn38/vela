use super::*;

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
    let metrics = tokio::runtime::Handle::current().metrics();
    assert!(
        metrics.num_alive_tasks() > 0,
        "supervisor, scheduler and the run are alive"
    );
    orch.shutdown().await.unwrap();
    assert!(stopped.load(std::sync::atomic::Ordering::SeqCst));
    // Every task the orchestrator spawned (supervisor, scheduler, watchers, runs) has ended. The
    // runtime releases a finished task a moment after its join returns, so wait for the count.
    for _ in 0..200 {
        if metrics.num_alive_tasks() == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(metrics.num_alive_tasks(), 0);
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
    orch.shutdown().await.unwrap();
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
            if let Some(orchestrator::FeedItem::Event(event)) = feed.recv().await
                && event.event_type == "text.delta"
            {
                break event;
            }
        }
    })
    .await
    .unwrap();
    assert!(event.payload.to_string().contains("preview"));
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn subscriber_receives_committed_run_started_event() {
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
    let event = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if let Some(orchestrator::FeedItem::Event(event)) = feed.recv().await
                && event.event_type == "run.started"
            {
                break event;
            }
        }
    })
    .await
    .unwrap();
    assert!(event.state_revision.is_some());
    orch.shutdown().await.unwrap();
}

struct AuthGateway;
#[async_trait::async_trait]
impl ModelGateway for AuthGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        Err(GatewayError::Auth)
    }
}
#[tokio::test]
async fn provider_auth_failure_waits_for_user() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(AuthGateway))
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
    assert_eq!(result.status, orchestrator::RunStatus::WaitingUser);
    orch.shutdown().await.unwrap();
}

struct DrainGateway {
    entered: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}
#[async_trait::async_trait]
impl ModelGateway for DrainGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        _: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.entered.notify_one();
        self.release.notified().await;
        Ok(ModelResponse {
            text: "drained".into(),
            finish_reason: "stop".into(),
            tool_calls: vec![],
            usage: None,
        })
    }
}
#[tokio::test]
async fn shutdown_drain_allows_active_turn_to_finish() {
    let dir = tempfile::tempdir().unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let runtime = orchestrator::RuntimeConfig {
        shutdown_drain: std::time::Duration::from_secs(1),
        ..Default::default()
    };
    let gateway = Arc::new(DrainGateway {
        entered: entered.clone(),
        release: release.clone(),
    });
    let build = || {
        Orchestrator::builder(OrchestratorConfig::new(dir.path()).with_runtime(runtime.clone()))
            .gateway(gateway.clone())
            .agents(vec![AgentDefinition::new("agent", "provider", "model")])
    };
    let orch = std::sync::Arc::new(build().build().await.unwrap());
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let turn = orch
        .sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    entered.notified().await;
    let closing = orch.clone();
    let shutdown = tokio::spawn(async move { closing.shutdown().await });
    tokio::task::yield_now().await;
    release.notify_one();
    shutdown.await.unwrap().unwrap();
    let reopened = build().build().await.unwrap();
    let result = reopened
        .sessions()
        .result(&caller, &session, &turn.turn_id)
        .await
        .unwrap();
    assert_eq!(result.output.as_deref(), Some("drained"));
    reopened.shutdown().await.unwrap();
}

#[cfg(feature = "test-support")]
#[tokio::test]
async fn supervisor_sweep_recovers_dropped_admission_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let runtime = orchestrator::RuntimeConfig {
        supervisor_sweep: std::time::Duration::from_millis(100),
        ..Default::default()
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()).with_runtime(runtime))
        .gateway(Arc::new(RecordingGateway(tx)))
        .agents(vec![AgentDefinition::new("agent", "provider", "model")])
        .build()
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    orch.set_drop_admission_triggers(true);
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), rx.recv())
            .await
            .is_err()
    );
    tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
        .await
        .unwrap()
        .unwrap();
    orch.shutdown().await.unwrap();
}
