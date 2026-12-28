use super::*;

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
    orch.shutdown().await.unwrap();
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
    orch.shutdown().await.unwrap();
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
                    signature: None,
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
async fn at08_skill_loaded_into_history_and_catalog_lists_only_allowed() {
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
    let history = orch
        .sessions()
        .history(&caller, &session, orchestrator::PageRequest::first(100))
        .await
        .unwrap();
    assert!(
        history.items.iter().any(
            |message| message.tool_call_id.as_deref() == Some("call-skill")
                && message.text.contains("Follow these steps")
        )
    );
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn session_policy_narrows_allowed_tools_in_model_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let orch = Orchestrator::builder(OrchestratorConfig::new(dir.path()))
        .gateway(Arc::new(RecordingGateway(tx)))
        .agents(vec![
            AgentDefinition::new("agent", "provider", "model").with_allowed_tools(["echo"]),
        ])
        .host_tools(vec![Arc::new(super::tools::EchoTool)])
        .build()
        .await
        .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let policy = orchestrator::SessionPolicy {
        allowed_tools: Some(vec![]),
        ..Default::default()
    };
    let session = orch
        .sessions()
        .create_with_policy(&caller, "agent", policy)
        .await
        .unwrap();
    orch.sessions()
        .submit(&caller, &session, "hello")
        .await
        .unwrap();
    let request = tokio::time::timeout(std::time::Duration::from_secs(1), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(request.tools.is_empty());
    orch.shutdown().await.unwrap();
}

struct DeniedSkillGateway(std::sync::atomic::AtomicUsize);
#[async_trait::async_trait]
impl ModelGateway for DeniedSkillGateway {
    fn providers(&self) -> Vec<ModelProvider> {
        vec![ModelProvider::new("provider", "fingerprint")]
    }
    async fn complete(
        &self,
        req: &ModelRequest,
        _: &CancellationToken,
        _: StreamSink<'_>,
    ) -> Result<ModelResponse, GatewayError> {
        assert!(!req.system.contains("BETA-SECRET"));
        if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            assert!(!req.system.contains("<id>beta</id>"));
            Ok(ModelResponse {
                text: String::new(),
                finish_reason: "tool_calls".into(),
                tool_calls: vec![orchestrator::ModelToolCall {
                    id: "denied-skill".into(),
                    name: "skill".into(),
                    arguments: serde_json::json!({"id":"beta"}),
                    signature: None,
                }],
                usage: None,
            })
        } else {
            assert!(
                req.messages
                    .iter()
                    .any(|m| m.tool_call_id.as_deref() == Some("denied-skill")
                        && m.text.contains("PERMISSION_DENIED")
                        && !m.text.contains("BETA-SECRET"))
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
async fn at09_denied_skill_is_permission_denied_without_leak() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    for (id, body) in [("alpha", "ALPHA-BODY"), ("beta", "BETA-SECRET")] {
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
    .gateway(Arc::new(DeniedSkillGateway(
        std::sync::atomic::AtomicUsize::new(0),
    )))
    .agents(vec![
        AgentDefinition::new("agent", "provider", "model")
            .with_allowed_tools(["skill"])
            .with_allowed_skills(["alpha"]),
    ])
    .build()
    .await
    .unwrap();
    let caller = orchestrator::CallerContext::new("owner", "workspace");
    let session = orch.sessions().create(&caller, "agent").await.unwrap();
    let turn = orch
        .sessions()
        .submit(&caller, &session, "load beta")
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
