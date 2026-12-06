use super::*;

#[tokio::test]
async fn kill_after_committed() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::Unreadable,
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();

    // First run a normal turn to get a real committed artifact in the store, or seed it:
    let saved_result = json!({
        "content": "Created video artifact 'durable.mp4'\nrequested=10s actual=10s complete=true next_action=none",
        "metadata": {
            "complete": true,
            "next_action": "none",
            "artifact_kind": "video"
        }
    })
    .to_string();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "committed",
        Some(0),
        Some("sess-committed"),
        0,
        None,
        Some(&saved_result),
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
    assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.download_calls.load(Ordering::SeqCst), 0);
    assert!(
        arts.is_empty(),
        "must not re-download or create duplicate artifacts after committed"
    );
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn kill_between_batches() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let store_dir = dir.path().join("orch_store");

    let backend = Arc::new(DurablePhase4Backend::new(
        SubmittingReconciliation::Unreadable,
    ));
    let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
    let batch_paths = json!(["/tmp/muse-batch-0.mp4"]).to_string();
    let session_id = seed_crashed_video_invocation(
        &store_dir,
        &prompt_path,
        vid_tool.clone(),
        "running",
        Some(0),
        Some("sess-batches"),
        1,
        Some(&batch_paths),
        None,
    )
    .await;

    let (orch, res, arts) =
        reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
    assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
    assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 0);
    assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 1);
    assert_eq!(*backend.seen_resume_batch_index.lock().unwrap(), vec![1]);
    assert_eq!(
        *backend.seen_resume_batch_paths.lock().unwrap(),
        vec![Some(batch_paths)]
    );
    assert_eq!(arts.len(), 1);
    orch.shutdown().await.unwrap();
}

#[tokio::test]
async fn reconcile_with_prior_turns() {
    use std::sync::atomic::Ordering;
    // Session already had 2 prior user turns (`user_turns_before = Some(2)`).
    // 1) When history still has 2 user turns -> not sent -> re-submits with same session.
    {
        let dir = tempfile::tempdir().unwrap();
        let prompt_path = dir.path().join("prompt.md");
        std::fs::write(&prompt_path, "You are a media creator.").unwrap();
        let store_dir = dir.path().join("orch_store");

        let backend = Arc::new(DurablePhase4Backend::new(
            SubmittingReconciliation::RemoteUserTurns(2),
        ));
        let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
        let session_id = seed_crashed_video_invocation(
            &store_dir,
            &prompt_path,
            vid_tool.clone(),
            "submitting",
            Some(2),
            Some("sess-prior-2"),
            0,
            None,
            None,
        )
        .await;

        let (orch, res, _arts) =
            reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
        assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
        assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 1);
        assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 0);
        orch.shutdown().await.unwrap();
    }

    // 2) When history has 3 user turns (> 2) -> sent -> transitions to running and resumes.
    {
        let dir = tempfile::tempdir().unwrap();
        let prompt_path = dir.path().join("prompt.md");
        std::fs::write(&prompt_path, "You are a media creator.").unwrap();
        let store_dir = dir.path().join("orch_store");

        let backend = Arc::new(DurablePhase4Backend::new(
            SubmittingReconciliation::RemoteUserTurns(3),
        ));
        let vid_tool = VideoCreateTool::new(backend.clone()).into_host_tool();
        let session_id = seed_crashed_video_invocation(
            &store_dir,
            &prompt_path,
            vid_tool.clone(),
            "submitting",
            Some(2),
            Some("sess-prior-3"),
            0,
            None,
            None,
        )
        .await;

        let (orch, res, _arts) =
            reopen_and_wait_turn(&store_dir, &prompt_path, vid_tool, &session_id).await;
        assert_eq!(res.status, orchestrator_agent_rs::RunStatus::Completed);
        assert_eq!(backend.submit_calls.load(Ordering::SeqCst), 0);
        assert_eq!(backend.resume_calls.load(Ordering::SeqCst), 1);
        orch.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn planned_shutdown_resumes_video_create_without_cancelling_operation() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::time::Duration;
    struct CooperativeVideo {
        started: tokio::sync::Notify,
        resumed: std::sync::atomic::AtomicUsize,
    }
    #[async_trait::async_trait]
    impl VideoGeneratorBackend for CooperativeVideo {
        async fn generate_video(
            &self,
            _: &VideoGenerationRequest,
            ctx: &MediaCallContext,
        ) -> Result<GeneratedVideoPayload, MediaBackendError> {
            ctx.journal
                .as_ref()
                .unwrap()
                .advance(orchestrator_agent_rs::OperationUpdate {
                    status: Some(orchestrator_agent_rs::ToolOperationStatus::Running),
                    remote_session_id: Some("render-during-shutdown".into()),
                    ..Default::default()
                })
                .await
                .unwrap();
            self.started.notify_one();
            ctx.cancel.token().cancelled().await;
            Err(MediaBackendError::new(
                "CANCELLED",
                "planned shutdown",
                false,
            ))
        }
        async fn resume_video(
            &self,
            req: &VideoGenerationRequest,
            op: &orchestrator_agent_rs::ToolOperation,
            _: &MediaCallContext,
        ) -> Result<GeneratedVideoPayload, MediaBackendError> {
            assert_eq!(
                op.status,
                orchestrator_agent_rs::ToolOperationStatus::Running
            );
            self.resumed
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(DurablePhase4Backend::make_payload(req, 5))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let prompt = dir.path().join("media.md");
    std::fs::write(&prompt, "Create videos").unwrap();
    let backend = Arc::new(CooperativeVideo {
        started: tokio::sync::Notify::new(),
        resumed: std::sync::atomic::AtomicUsize::new(0),
    });
    let tool = Arc::new(VideoCreateTool::new(backend.clone()));
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "",
        vec![(
            "v1",
            "video_create",
            json!({"filename":"movie.mp4", "prompt":"story", "duration_secs":5}),
        )],
    );
    gw.push_text("video complete");
    let config = || {
        let agent = AgentDefinition::new("media_agent", "test", "model")
            .with_mode(AgentMode::Primary)
            .with_prompt_path(&prompt)
            .with_allowed_tools(["video_create"]);
        let llm = LlmConfig {
            providers: vec![LlmProviderConfig {
                id: "test".into(),
                backend: LlmBackend::OpenAiCompatible,
                endpoint: Some("http://127.0.0.1:9".into()),
                auth: ProviderAuth::ApiKey(SecretString::new("test")),
                limits: orchestrator_agent_rs::RequestLimits::uniform(Duration::from_secs(10)),
            }],
        };
        let mut config = OrchestratorConfig::new(llm, vec![agent], dir.path().join("store"));
        config.runtime.shutdown_drain = Duration::from_millis(10);
        config.runtime.shutdown_grace = Duration::from_secs(1);
        config
    };
    let o = Orchestrator::builder(config())
        .with_gateway(gw.clone())
        .register_tool(tool.clone())
        .build()
        .await
        .unwrap();
    let caller = CallerContext::new("owner", "workspace");
    let sid = o.create_session(&caller, "media_agent").await.unwrap();
    let turn = o.submit(&caller, &sid, "render".into()).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), backend.started.notified())
        .await
        .unwrap();
    o.shutdown().await.unwrap();
    let restored = Orchestrator::builder(config())
        .with_gateway(gw)
        .register_tool(tool)
        .build()
        .await
        .unwrap();
    let result = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let r = restored.result(&caller, &sid, &turn.turn_id).await.unwrap();
            if r.status.is_terminal() {
                break r;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        result.status,
        orchestrator_agent_rs::RunStatus::Completed,
        "{result:?}"
    );
    assert_eq!(backend.resumed.load(std::sync::atomic::Ordering::SeqCst), 1);
    let ops = restored.list_tool_operations().await.unwrap();
    assert_eq!(
        ops[0].operation.status,
        orchestrator_agent_rs::ToolOperationStatus::Committed
    );
    restored.shutdown().await.unwrap();
}
