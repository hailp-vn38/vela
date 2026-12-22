//! A host `ModelGateway` as the only model path (rewritten from the old crate's provider runtime
//! tests). The gateway reports its providers and fingerprints; the orchestrator holds no
//! vendor config.
use orchestrator::{
    AgentDefinition, AgentMode, CallerContext, ConfigReason, GatewayError, ModelGateway,
    ModelProvider, ModelRequest, ModelResponse, ModelRole, ModelToolCall, Orchestrator,
    OrchestratorConfig, RunStatus, StreamSink,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

struct HostGateway {
    providers: Vec<ModelProvider>,
    seen: Mutex<Vec<(String, String)>>,
}

impl HostGateway {
    fn new(providers: Vec<ModelProvider>) -> Arc<Self> {
        Arc::new(Self {
            providers,
            seen: Mutex::new(Vec::new()),
        })
    }
}

#[async_trait::async_trait]
impl ModelGateway for HostGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        self.providers.clone()
    }

    async fn complete(
        &self,
        request: &ModelRequest,
        _cancel: &CancellationToken,
        _sink: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        self.seen
            .lock()
            .unwrap()
            .push((request.provider_id.clone(), request.model_id.clone()));
        let reply = |text: &str, calls: Vec<ModelToolCall>| ModelResponse {
            text: text.into(),
            finish_reason: "stop".into(),
            tool_calls: calls,
            usage: None,
        };
        if request.tools.iter().any(|tool| tool.name == "subagent") {
            let delegated = request.messages.iter().any(|m| m.role == ModelRole::Tool);
            return Ok(if delegated {
                reply("recipe completed after child", Vec::new())
            } else {
                reply(
                    "",
                    vec![ModelToolCall {
                        id: "delegate-1".into(),
                        name: "subagent".into(),
                        arguments: serde_json::json!({
                            "agent": "classifier",
                            "description": "classify collected videos",
                            "prompt": "Choose a topic",
                        }),
                        signature: None,
                    }],
                )
            });
        }
        if request.provider_id == "classifier-provider" {
            return Ok(reply("classified by child provider", Vec::new()));
        }
        Ok(reply("from the host gateway", Vec::new()))
    }
}

fn config(dir: &tempfile::TempDir) -> OrchestratorConfig {
    OrchestratorConfig::new(dir.path().join("store"))
}

fn root(provider: &str) -> AgentDefinition {
    AgentDefinition::new("root", provider, "srv-model")
        .with_mode(AgentMode::Primary)
        .with_instructions("root")
}

async fn wait_result(
    o: &Orchestrator,
    who: &CallerContext,
    sid: &str,
    turn_id: &str,
) -> orchestrator::AgentResult {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let r = o.sessions().result(who, sid, turn_id).await.unwrap();
        if r.status != RunStatus::Running && r.status != RunStatus::Interrupted {
            return r;
        }
        assert!(tokio::time::Instant::now() < deadline, "run stuck: {r:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn runs_through_the_host_gateway() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = HostGateway::new(vec![ModelProvider::new("server", "fp-1")]);
    let o = Orchestrator::builder(config(&dir))
        .gateway(gateway.clone())
        .agents(vec![root("server")])
        .build()
        .await
        .unwrap();

    let who = CallerContext::new("alice", "ws");
    let sid = o.sessions().create(&who, "root").await.unwrap();
    let turn = o.sessions().submit(&who, &sid, "hi").await.unwrap();
    let r = wait_result(&o, &who, &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed);
    assert_eq!(r.output.as_deref(), Some("from the host gateway"));
    assert_eq!(r.steps, 1);
    assert!(
        r.input_tokens > 0,
        "estimated input_tokens must be recorded"
    );
    assert!(
        r.output_tokens > 0,
        "estimated output_tokens must be recorded"
    );
    assert_eq!(r.total_tokens(), r.input_tokens + r.output_tokens);

    let snap = o.snapshot(&who, &sid).await.unwrap();
    let latest = snap.root.latest_run.expect("latest run");
    assert_eq!(
        (latest.steps, latest.input_tokens, latest.output_tokens),
        (r.steps, r.input_tokens, r.output_tokens)
    );
    let run = o.sessions().get_run(&who, &r.run_id).await.unwrap();
    assert_eq!(
        (run.steps, run.input_tokens, run.output_tokens),
        (r.steps, r.input_tokens, r.output_tokens)
    );
    assert_eq!(
        (run.provider_id.as_str(), run.model_id.as_str()),
        ("server", "srv-model")
    );
    assert_eq!(
        gateway.seen.lock().unwrap().as_slice(),
        [("server".to_string(), "srv-model".to_string())]
    );
    o.shutdown().await.unwrap();
}

async fn build_reason(providers: Vec<ModelProvider>, agent_provider: &str) -> ConfigReason {
    let dir = tempfile::tempdir().unwrap();
    let error = Orchestrator::builder(config(&dir))
        .gateway(HostGateway::new(providers))
        .agents(vec![root(agent_provider)])
        .build()
        .await
        .err()
        .expect("build must fail");
    error.reason().expect("config reason")
}

#[tokio::test]
async fn rejects_invalid_gateway_configuration() {
    let p = |id: &str, fp: &str| ModelProvider::new(id, fp);
    assert_eq!(
        build_reason(vec![], "server").await,
        ConfigReason::NoProviders
    );
    assert_eq!(
        build_reason(vec![p(" ", "fp")], "server").await,
        ConfigReason::EmptyProviderId
    );
    assert_eq!(
        build_reason(vec![p("a", "1"), p("a", "2")], "a").await,
        ConfigReason::DuplicateProviderId
    );
    assert_eq!(
        build_reason(vec![p("a", "1")], "missing").await,
        ConfigReason::UnknownProvider
    );
}

#[tokio::test]
async fn root_delegates_to_a_child_on_another_provider_and_keeps_both_fingerprints() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = HostGateway::new(vec![
        ModelProvider::new("recipe", "recipe:v1"),
        ModelProvider::new("classifier-provider", "classifier:v1"),
    ]);
    let o = Orchestrator::builder(config(&dir))
        .gateway(gateway.clone())
        .agents(vec![
            AgentDefinition::new("root", "recipe", "collect@1")
                .with_mode(AgentMode::Primary)
                .with_instructions("root")
                .with_allowed_tools(["subagent"])
                .with_allowed_subagents(["classifier"]),
            AgentDefinition::new("classifier", "classifier-provider", "small-model")
                .with_mode(AgentMode::Subagent)
                .with_description("classify")
                .with_instructions("child"),
        ])
        .build()
        .await
        .unwrap();

    let who = CallerContext::new("alice", "ws");
    let sid = o.sessions().create(&who, "root").await.unwrap();
    let turn = o.sessions().submit(&who, &sid, "collect").await.unwrap();
    let r = wait_result(&o, &who, &sid, &turn.turn_id).await;
    assert_eq!(r.status, RunStatus::Completed, "{r:?}");
    assert_eq!(r.output.as_deref(), Some("recipe completed after child"));
    assert_eq!(
        gateway.seen.lock().unwrap().as_slice(),
        [
            ("recipe".to_string(), "collect@1".to_string()),
            ("classifier-provider".to_string(), "small-model".to_string()),
            ("recipe".to_string(), "collect@1".to_string()),
        ]
    );

    // Each run records the provider and model of its own agent.
    let snap = o.snapshot(&who, &sid).await.unwrap();
    let child = snap
        .sessions()
        .find(|s| s.session_id != sid)
        .expect("child session");
    let child_run = o
        .sessions()
        .list_runs(
            &who,
            &child.session_id,
            None,
            orchestrator::PageRequest::first(10),
        )
        .await
        .unwrap()
        .items
        .remove(0);
    assert_eq!(child_run.provider_id, "classifier-provider");
    assert_eq!(child_run.model_id, "small-model");
    o.shutdown().await.unwrap();
}
