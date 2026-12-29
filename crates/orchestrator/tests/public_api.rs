//! The public surface of the agent part, as the server uses it (TK 3.3, D7, D10). This file only
//! has to compile and run a short flow on a `ScriptedGateway`; ticket 19 adds the Task part.
use orchestrator::test_support::ScriptedGateway;
use orchestrator::{
    AcceptedTurn, AgentDefinition, AgentMode, AgentResult, Agents, ArtifactDownload, ArtifactInput,
    ArtifactRef, ArtifactRole, Artifacts, CallerContext, ConfigReason, ErrorCode, ExecutionEvent,
    FamilyArtifact, FamilySnapshot, FeedItem, HistorySearch, HostTool, MAX_SUBMIT_ARTIFACTS,
    MessageRole, MessageView, ModelGateway, ModelMessage, ModelProvider, ModelToolCall,
    OperationUpdate, Operations, Orchestrator, OrchestratorBuilder, OrchestratorConfig,
    OrchestratorError, Page, PageRequest, ReasoningEffort, RequestLimits, RunBudget, RunStatus,
    RunSummary, RuntimeConfig, SessionFilter, SessionPolicy, SessionSearch, SessionSummary,
    Sessions, SkillDocument, SkillReloadReport, Skills, SubmitOptions, Subscription, ToolContext,
    ToolDescriptor, ToolEffect, ToolError, ToolOperation, ToolOperationStatus,
    ToolOperationSummary, ToolOutcome, valid_skill_id,
};
use std::sync::Arc;
use std::time::Duration;

/// Compile-time proof that the handles and kinds the server names are public.
#[allow(dead_code, clippy::type_complexity)]
fn names_are_public(
    _: (
        &Sessions<'_>,
        &Operations<'_>,
        &Artifacts<'_>,
        &Skills<'_>,
        &Agents<'_>,
    ),
    _: (
        Option<Page<RunSummary>>,
        Option<SessionSummary>,
        Option<AgentResult>,
        Option<AcceptedTurn>,
        Option<MessageView>,
    ),
    _: (
        Option<ToolOperation>,
        Option<ToolOperationSummary>,
        Option<ToolOperationStatus>,
    ),
    _: (
        Option<ArtifactRef>,
        Option<FamilyArtifact>,
        Option<ArtifactDownload>,
    ),
    _: (
        Option<FamilySnapshot>,
        Option<Subscription>,
        Option<ExecutionEvent>,
        Option<FeedItem>,
    ),
    _: (
        Option<ModelMessage>,
        Option<ModelProvider>,
        Option<OrchestratorBuilder>,
        Option<SkillReloadReport>,
    ),
    _: (
        Option<ReasoningEffort>,
        Option<RequestLimits>,
        Option<RuntimeConfig>,
        Option<OrchestratorError>,
    ),
) {
}

struct Echo;

#[async_trait::async_trait]
impl HostTool for Echo {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "echo".into(),
            description: "echo".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"]
            }),
            effect: ToolEffect::ReadOnly,
        }
    }

    async fn execute(
        &self,
        ctx: ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolOutcome, ToolError> {
        // The two capabilities the context offers a tool.
        let note = ctx
            .artifacts()
            .put(ArtifactInput::from_bytes(
                "note.md",
                "text/markdown",
                ArtifactRole::Primary,
                b"hello".to_vec(),
            ))
            .await?;
        let mut reader = ctx.artifacts().open(&note.id).await?;
        assert_eq!(reader.read_all().await?, b"hello");
        assert_eq!(ctx.checkpoint().current().await?, None);
        ctx.checkpoint().commit(&note.id, None).await?;
        Ok(ToolOutcome {
            call_id: ctx.scope().tool_call_id.clone(),
            content: args["text"].as_str().unwrap_or_default().to_owned(),
            metadata: serde_json::json!({ "artifact_ids": [note.id] }),
        })
    }
}

#[tokio::test]
async fn the_agent_surface_works_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let skills = dir.path().join("skills");
    std::fs::create_dir_all(skills.join("guide")).unwrap();
    std::fs::write(
        skills.join("guide/SKILL.md"),
        "---\nname: guide\ndescription: d\n---\nBody\n",
    )
    .unwrap();

    let gateway = ScriptedGateway::new();
    gateway.push_tool_calls("", vec![("c1", "echo", serde_json::json!({"text": "hi"}))]);
    gateway.push_text("done");
    let gateway: Arc<dyn ModelGateway> = gateway;
    let mut config = OrchestratorConfig::new(dir.path().join("store")).with_skills_dir(&skills);
    config.runtime.supervisor_sweep = Duration::from_millis(50);
    let agents = vec![
        AgentDefinition::new("root", "fake", "model")
            .with_mode(AgentMode::Primary)
            .with_instructions("root")
            .with_allowed_tools(["echo"])
            .with_reasoning_effort(ReasoningEffort::Low)
            .with_allowed_skills(["guide"]),
        AgentDefinition::new("helper", "fake", "model").with_mode(AgentMode::Subagent),
    ];
    let o = Orchestrator::builder(config)
        .gateway(gateway)
        .agents(agents.clone())
        .host_tools(vec![Arc::new(Echo) as Arc<dyn HostTool>])
        .build()
        .await
        .unwrap();
    let who = CallerContext::new("owner", "workspace");

    // agents(): ids, definitions, reconfigure.
    assert_eq!(o.agents().ids(), vec!["helper", "root"]);
    assert_eq!(o.agents().definitions().len(), 2);
    o.agents().reconfigure(agents).await.unwrap();

    // skills(): scan, reload, get.
    assert_eq!(o.skills().scan().await.unwrap().skills.len(), 1);
    assert_eq!(o.skills().reload().await.unwrap().loaded, vec!["guide"]);
    let document: SkillDocument = o.skills().get("guide").await.unwrap();
    assert_eq!(document.body, "Body");
    assert!(valid_skill_id("guide"));

    // sessions(): create, submit with options, result, history and the read API.
    let sessions = o.sessions();
    let sid = sessions
        .create_with_policy(&who, "root", SessionPolicy::default())
        .await
        .unwrap();
    let mut events = o.subscribe(&who, &sid).await.unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let budget = RunBudget {
        started_at: now,
        total_deadline_at: now + 3600,
        active_limit_secs: 3600,
        reserve_secs: 60,
        max_tokens: None,
        waited_secs: 0,
    };
    let (turn, refs) = sessions
        .submit_with_artifacts_and_options(
            &who,
            &sid,
            vec![ArtifactInput::from_bytes(
                "in.txt",
                "text/plain",
                ArtifactRole::Primary,
                b"input".to_vec(),
            )],
            SubmitOptions {
                budget: Some(budget),
            },
            |refs| format!("use {}", refs[0].name),
        )
        .await
        .unwrap();
    assert_eq!(refs.len(), 1);
    assert!(refs.len() <= MAX_SUBMIT_ARTIFACTS);
    let result = loop {
        let result = sessions.result(&who, &sid, &turn.turn_id).await.unwrap();
        if result.status != RunStatus::Running {
            break result;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(result.status, RunStatus::Completed, "{result:?}");
    assert_eq!(result.output.as_deref(), Some("done"));
    assert!(matches!(events.recv().await, Some(FeedItem::Event(_))));

    let page = PageRequest::first(10);
    let history = sessions.history(&who, &sid, page.clone()).await.unwrap();
    assert!(history.items.iter().any(|m| m.role == MessageRole::Tool));
    assert_eq!(
        sessions
            .list(&who, &SessionFilter::default(), page.clone())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        sessions
            .search(&who, &SessionSearch::new("done"), page.clone())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(sessions.get(&who, &sid).await.unwrap().agent_id, "root");
    let runs = sessions
        .list_runs(&who, &sid, None, page.clone())
        .await
        .unwrap();
    assert_eq!(
        sessions
            .get_run(&who, &runs.items[0].run_id)
            .await
            .unwrap()
            .status,
        RunStatus::Completed
    );
    assert_eq!(
        sessions
            .list_turns(&who, &sid, page.clone())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    assert!(
        !sessions
            .search_history(&who, &HistorySearch::new("done"), page.clone())
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        sessions
            .waiting_descendant(&who, &sid)
            .await
            .unwrap()
            .is_none()
    );
    sessions.cancel(&who, &sid).await.unwrap();
    assert_eq!(sessions.mark_remote_deleted("none").await.unwrap(), 0);
    let snapshot = o.snapshot(&who, &sid).await.unwrap();
    assert!(!snapshot.has_active_work());

    // artifacts(): the tool's output and the submitted input.
    let family = o.artifacts().list_family(&who, &sid).await.unwrap();
    assert_eq!(family.len(), 2);
    let listed = o
        .artifacts()
        .list(&who, &sid, &turn.turn_id, page)
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 2);
    let download = o.artifacts().open(&who, &refs[0].id).await.unwrap();
    assert_eq!(download.read_all().await.unwrap(), b"input");
    let again = o
        .artifacts()
        .open_family(&who, &sid, &refs[0].id)
        .await
        .unwrap();
    assert_eq!(again.metadata().name, "in.txt");
    let extra = o
        .artifacts()
        .put(
            &who,
            &sid,
            &turn.turn_id,
            ArtifactInput::from_bytes(
                "extra.txt",
                "text/plain",
                ArtifactRole::Intermediate,
                b"x".to_vec(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(extra.name, "extra.txt");
    o.artifacts()
        .backup_to(dir.path().join("backup"))
        .await
        .unwrap();

    // operations(): nothing long-running here, but the handle answers.
    assert!(o.operations().list().await.unwrap().is_empty());
    assert_eq!(o.operations().sweep_stale().await.unwrap(), 0);
    let missing = o
        .operations()
        .update("none", OperationUpdate::default())
        .await
        .unwrap_err();
    assert_eq!(missing.code(), ErrorCode::NotFound);

    // Build errors name the agent and the reason.
    let bad = Orchestrator::builder(OrchestratorConfig::new(dir.path().join("other")))
        .gateway(ScriptedGateway::new())
        .agents(vec![AgentDefinition::new("a", "nope", "m")])
        .build()
        .await
        .err()
        .unwrap();
    assert_eq!(bad.reason(), Some(ConfigReason::UnknownProvider));
    let _ = (
        ModelToolCall {
            id: String::new(),
            name: String::new(),
            arguments: serde_json::Value::Null,
            signature: None,
        },
        RunSummary::total_tokens,
    );

    o.shutdown().await.unwrap();
}

/// Compile-time proof that the Task part of the surface is public (ticket 19).
#[allow(dead_code, clippy::type_complexity)]
fn task_names_are_public(
    _: (
        &orchestrator::Tasks<'_>,
        &orchestrator::Schedules<'_>,
        Option<orchestrator::TaskTools>,
    ),
    _: (
        Option<orchestrator::CreateTask>,
        Option<orchestrator::TaskFilter>,
        Option<orchestrator::ScopeFilter>,
    ),
    _: (
        Option<orchestrator::TaskScope>,
        Option<orchestrator::TaskStatus>,
        Option<orchestrator::TaskEvent>,
    ),
    _: (
        Option<orchestrator::CreateSchedule>,
        Option<orchestrator::ScheduleView>,
        Option<orchestrator::RecipeMetadata>,
    ),
    _: (
        Option<Arc<dyn orchestrator::TaskRecipe>>,
        Option<Arc<dyn orchestrator::Clock>>,
        Option<orchestrator::TaskToolSpec>,
    ),
    _: Option<orchestrator::test_support::FakeClock>,
) {
}

#[tokio::test]
async fn the_task_surface_works_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let gateway = ScriptedGateway::new();
    gateway.push_text("done");
    let clock = Arc::new(orchestrator::test_support::FakeClock::new(
        jiff::Timestamp::now(),
    ));
    let mut config = OrchestratorConfig::new(dir.path().join("store"));
    config.runtime.supervisor_sweep = Duration::from_millis(50);
    let o = Orchestrator::builder(config)
        .gateway(gateway)
        .agents(vec![
            AgentDefinition::new("root", "fake", "m").with_mode(AgentMode::Primary),
        ])
        .clock(clock)
        .build()
        .await
        .unwrap();
    let task = o
        .tasks()
        .create(orchestrator::CreateTask::new("t", "p"))
        .await
        .unwrap();
    let filter = orchestrator::TaskFilter {
        scope: orchestrator::ScopeFilter::Any,
        ..Default::default()
    };
    assert_eq!(o.tasks().list(&filter).await.unwrap().items[0].id, task.id);
    let schedules = o
        .schedules()
        .list(&orchestrator::ScheduleFilter::default())
        .await
        .unwrap();
    assert!(schedules.is_empty());
    assert_eq!(o.task_tools().definitions().len(), 10);
    o.shutdown().await.unwrap();
}
