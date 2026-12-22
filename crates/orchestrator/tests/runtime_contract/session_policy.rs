use super::*;
struct LoadBeta;
#[async_trait::async_trait]
impl ModelGateway for LoadBeta {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        req: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        if req
            .messages
            .iter()
            .any(|m| m.tool_call_id.as_deref() == Some("load"))
        {
            Ok(ModelResponse {
                text: "done".into(),
                finish_reason: "stop".into(),
                tool_calls: vec![],
                usage: None,
            })
        } else {
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "load".into(),
                    name: "skill".into(),
                    arguments: serde_json::json!({"id":"beta"}),
                    signature: None,
                }],
                usage: None,
            })
        }
    }
}
#[tokio::test]
async fn at39_session_policy_narrows_catalog_tools_and_loading() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    for (id, body) in [("alpha", "ALPHA-BODY"), ("beta", "BETA-BODY")] {
        std::fs::create_dir_all(skills.join(id)).unwrap();
        std::fs::write(
            skills.join(id).join("SKILL.md"),
            format!("---\nname: {id}\ndescription: useful\n---\n{body}\n"),
        )
        .unwrap();
    }
    let orch = Orchestrator::builder(
        OrchestratorConfig::new(dir.path().join("store")).with_skills_dir(&skills),
    )
    .gateway(Arc::new(LoadBeta))
    .agents(vec![
        AgentDefinition::new("agent", "provider", "model")
            .with_allowed_tools(["skill"])
            .with_allowed_skills(["alpha", "beta"]),
    ])
    .build()
    .await
    .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let narrow = orch
        .sessions()
        .create_with_policy(
            &caller,
            "agent",
            orchestrator::SessionPolicy {
                allowed_tools: Some(vec!["skill".into()]),
                allowed_skills: Some(vec!["alpha".into()]),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let wide = orch.sessions().create(&caller, "agent").await.unwrap();
    for session in [&narrow, &wide] {
        let turn = orch
            .sessions()
            .submit(&caller, session, "load beta")
            .await
            .unwrap();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let r = orch
                    .sessions()
                    .result(&caller, session, &turn.turn_id)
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
    }
    let narrow_history = orch
        .sessions()
        .history(&caller, &narrow, orchestrator::PageRequest::first(100))
        .await
        .unwrap();
    let wide_history = orch
        .sessions()
        .history(&caller, &wide, orchestrator::PageRequest::first(100))
        .await
        .unwrap();
    assert!(
        narrow_history
            .items
            .iter()
            .any(|m| m.text.contains("PERMISSION_DENIED"))
    );
    assert!(
        !narrow_history
            .items
            .iter()
            .any(|m| m.text.contains("BETA-BODY"))
    );
    assert!(
        wide_history
            .items
            .iter()
            .any(|m| m.text.contains("BETA-BODY"))
    );
    orch.shutdown().await.unwrap();
}

struct ReusedCallGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for ReusedCallGateway {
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
        if n < 2 {
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "call_0".into(),
                    name: "echo".into(),
                    arguments: serde_json::json!({"value":if n==0 {"one"}else{"two"}}),
                    signature: None,
                }],
                usage: None,
            })
        } else {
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
async fn at43_provider_call_ids_are_not_global_keys() {
    let dir = tempfile::tempdir().unwrap();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(ReusedCallGateway(
            std::sync::atomic::AtomicUsize::new(0),
        )))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(super::tools::EchoTool)])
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
    let history = orch
        .sessions()
        .history(&caller, &session, orchestrator::PageRequest::first(100))
        .await
        .unwrap();
    let tools: Vec<_> = history
        .items
        .iter()
        .filter(|m| m.tool_call_id.as_deref() == Some("call_0"))
        .map(|m| m.text.as_str())
        .collect();
    assert_eq!(tools, vec!["one", "two"]);
    orch.shutdown().await.unwrap();
}
