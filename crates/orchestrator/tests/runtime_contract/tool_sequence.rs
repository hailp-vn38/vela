use super::*;
use std::sync::Mutex;
struct SequenceGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for SequenceGateway {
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
                tool_calls: ["a", "b"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, id)| orchestrator::ModelToolCall {
                        id: id.into(),
                        name: "probe".into(),
                        arguments: serde_json::json!({"value":i+1}),
                        signature: None,
                    })
                    .collect(),
                usage: None,
            })
        } else {
            let calls: Vec<_> = req
                .messages
                .iter()
                .filter_map(|m| m.tool_call_id.as_deref())
                .collect();
            assert_eq!(calls, vec!["a", "b"]);
            Ok(ModelResponse {
                text: "done".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        }
    }
}
struct Probe(Arc<Mutex<Vec<String>>>);
#[async_trait::async_trait]
impl orchestrator::HostTool for Probe {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "probe".into(),
            description: "probe".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"value":{"type":"integer"}},"required":["value"]}),
            effect: orchestrator::ToolEffect::ReadOnly,
        }
    }
    async fn execute(
        &self,
        ctx: orchestrator::ToolContext,
        args: serde_json::Value,
    ) -> Result<orchestrator::ToolOutcome, orchestrator::ToolError> {
        let n = args["value"].as_i64().unwrap();
        self.0.lock().unwrap().push(format!("start:{n}"));
        tokio::task::yield_now().await;
        self.0.lock().unwrap().push(format!("end:{n}"));
        Ok(orchestrator::ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: n.to_string(),
            metadata: serde_json::json!({}),
        })
    }
}
#[tokio::test]
async fn at36_all_calls_committed_before_sequential_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(SequenceGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["probe"]),
        ])
        .host_tools(vec![Arc::new(Probe(log.clone()))])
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
    assert_eq!(
        *log.lock().unwrap(),
        vec!["start:1", "end:1", "start:2", "end:2"]
    );
    let history = orch
        .sessions()
        .history(&caller, &session, orchestrator::PageRequest::first(100))
        .await
        .unwrap();
    assert!(history.items.iter().any(|m| m.tool_calls.len() == 2));
    orch.shutdown().await.unwrap();
}

struct CapGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for CapGateway {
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
                tool_calls: [("c1", 10000), ("c2", 50000)]
                    .into_iter()
                    .map(|(id, n)| orchestrator::ModelToolCall {
                        id: id.into(),
                        name: "big".into(),
                        arguments: serde_json::json!({"size":n}),
                        signature: None,
                    })
                    .collect(),
                usage: None,
            })
        } else {
            let results: Vec<_> = req
                .messages
                .iter()
                .filter(|m| m.tool_call_id.is_some())
                .collect();
            assert_eq!(results.len(), 2);
            assert!(results[0].text.len() < 2000 && results[0].text.contains("truncated"));
            assert!(results[1].text.contains("TOOL_OUTPUT_TOO_LARGE"));
            Ok(ModelResponse {
                text: "done".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        }
    }
}
struct BigTool;
#[async_trait::async_trait]
impl orchestrator::HostTool for BigTool {
    fn descriptor(&self) -> orchestrator::ToolDescriptor {
        orchestrator::ToolDescriptor {
            name: "big".into(),
            description: "big".into(),
            input_schema: serde_json::json!({"type":"object","properties":{"size":{"type":"integer"}},"required":["size"]}),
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
            content: "x".repeat(args["size"].as_u64().unwrap() as usize),
            metadata: serde_json::json!({}),
        })
    }
}
#[tokio::test]
async fn output_cap_is_explicit_and_hard_cap_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = orchestrator::RuntimeConfig {
        tool_output_cap_bytes: 1000,
        tool_result_hard_cap_bytes: 20000,
        ..Default::default()
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()).with_runtime(runtime))
        .gateway(Arc::new(CapGateway(std::sync::atomic::AtomicUsize::new(0))))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["big"]),
        ])
        .host_tools(vec![Arc::new(BigTool)])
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
