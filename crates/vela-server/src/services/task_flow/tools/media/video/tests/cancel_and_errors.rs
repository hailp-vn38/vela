use super::*;

struct HangingVideoBackend {
    started: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait::async_trait]
impl VideoGeneratorBackend for HangingVideoBackend {
    fn video_constraints(&self) -> VideoProviderConstraints {
        VideoProviderConstraints::default()
    }

    async fn generate_video(
        &self,
        _req: &VideoGenerationRequest,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.started
            .store(true, std::sync::atomic::Ordering::SeqCst);
        std::future::pending::<()>().await;
        unreachable!("the hanging backend never completes")
    }
}

#[tokio::test]
async fn video_create_stops_waiting_for_the_provider_when_the_job_is_cancelled() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();

    let started = Arc::new(AtomicBool::new(false));
    let vid_tool = VideoCreateTool::new(Arc::new(HangingVideoBackend {
        started: Arc::clone(&started),
    }))
    .with_output_dir(dir.path().join("videos"))
    .into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating",
        vec![(
            "call_vid_hang",
            "video_create",
            json!({ "filename": "a.mp4", "prompt": "scene", "duration_secs": 5 }),
        )],
    );
    gw.push_text("done");

    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(&prompt_path)
        .with_allowed_tools(["video_create"])
        .with_steps(4);
    let llm_cfg = LlmConfig {
        providers: vec![LlmProviderConfig {
            id: "test".to_string(),
            backend: LlmBackend::OpenAiCompatible,
            endpoint: Some("http://127.0.0.1:9".to_string()),
            auth: ProviderAuth::ApiKey(SecretString::new("test-key")),
            limits: orchestrator_agent_rs::RequestLimits::uniform(Duration::from_secs(10)),
        }],
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(
        llm_cfg,
        vec![agent],
        dir.path().join("orch_store"),
    ))
    .with_gateway(gw.clone())
    .register_tool(vid_tool)
    .build()
    .await
    .unwrap();

    let caller = CallerContext::new("owner1", "ws1");
    let session_id = orch.create_session(&caller, "media_agent").await.unwrap();
    orch.submit(&caller, &session_id, "Make a video".to_string())
        .await
        .unwrap();
    for _ in 0..100 {
        if started.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(started.load(Ordering::SeqCst), "provider call started");

    orch.cancel(&caller, &session_id).await.unwrap();

    let mut idle = false;
    for _ in 0..150 {
        if !orch
            .snapshot(&caller, &session_id)
            .await
            .unwrap()
            .has_active_work()
        {
            idle = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        idle,
        "a cancelled job must not keep waiting on the provider"
    );
}

/// Runs one `video_create` call (the recording backend always delivers a 5s clip) and returns the
/// text the model receives as the tool result.

struct UnmeasurableVideoBackend;

#[async_trait::async_trait]
impl VideoGeneratorBackend for UnmeasurableVideoBackend {
    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        let (width, height) = req.effective_dimensions();
        // Bytes without an mvhd atom so inspect_mp4_duration_secs returns None.
        let raw_bytes = b"\x00\x00\x00\x14ftypisom\x00\x00\x02\x00isom".to_vec();
        Ok(GeneratedVideoPayload {
            filename: req.filename.clone(),
            mime_type: "video/mp4".to_string(),
            bytes: raw_bytes.clone(),
            width,
            height,
            duration_secs: 0,
            provider: "test".to_string(),
            clips: vec![GeneratedVideoClip {
                filename: req.filename.clone(),
                mime_type: "video/mp4".to_string(),
                bytes: raw_bytes,
                width,
                height,
                duration_secs: 0,
            }],
            provider_message: None,
        })
    }
}

#[tokio::test]
async fn unmeasurable_video_not_complete() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let vid_tool = VideoCreateTool::new(Arc::new(UnmeasurableVideoBackend))
        .with_output_dir(dir.path().join("videos"))
        .into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating",
        vec![(
            "call_vid",
            "video_create",
            json!({ "filename": "a.mp4", "prompt": "scene", "duration_secs": 10 }),
        )],
    );
    gw.push_text("done");
    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(&prompt_path)
        .with_allowed_tools(["video_create"])
        .with_steps(4);
    let llm_cfg = LlmConfig {
        providers: vec![LlmProviderConfig {
            id: "test".to_string(),
            backend: LlmBackend::OpenAiCompatible,
            endpoint: Some("http://127.0.0.1:9".to_string()),
            auth: ProviderAuth::ApiKey(SecretString::new("test-key")),
            limits: orchestrator_agent_rs::RequestLimits::uniform(Duration::from_secs(10)),
        }],
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(
        llm_cfg,
        vec![agent],
        dir.path().join("orch_store"),
    ))
    .with_gateway(gw.clone())
    .register_tool(vid_tool)
    .build()
    .await
    .unwrap();
    let caller = CallerContext::new("owner1", "ws1");
    let session_id = orch.create_session(&caller, "media_agent").await.unwrap();
    orch.submit(&caller, &session_id, "Make a video".to_string())
        .await
        .unwrap();
    let mut text = None;
    for _ in 0..100 {
        let snap = orch.snapshot(&caller, &session_id).await.unwrap();
        let result = snap
            .root
            .invocations
            .iter()
            .find(|i| i.tool_name == "video_create")
            .and_then(|inv| inv.result.as_ref());
        if let Some(result) = result {
            if !snap.has_active_work() {
                assert_eq!(result["metadata"]["complete"], "unknown");
                text = Some(result["content"].as_str().unwrap_or_default().to_string());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let text = text.expect("video_create settled");
    assert!(
        text.contains("complete=unknown"),
        "unmeasurable MP4 duration must report complete=unknown: {text}"
    );
    orch.shutdown().await.unwrap();
}

struct TimeoutVideoBackend;

#[async_trait::async_trait]
impl VideoGeneratorBackend for TimeoutVideoBackend {
    async fn generate_video(
        &self,
        _req: &VideoGenerationRequest,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        Err(MediaBackendError::new(
            "VIDEO_GENERATION_TIMEOUT",
            "the video provider did not finish in time",
            true,
        ))
    }
}

#[tokio::test]
async fn video_timeout_code() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let vid_tool = VideoCreateTool::new(Arc::new(TimeoutVideoBackend)).into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating",
        vec![(
            "call_vid_to",
            "video_create",
            json!({ "filename": "a.mp4", "prompt": "scene", "duration_secs": 10 }),
        )],
    );
    gw.push_text("done");
    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(&prompt_path)
        .with_allowed_tools(["video_create"])
        .with_steps(4);
    let llm_cfg = LlmConfig {
        providers: vec![LlmProviderConfig {
            id: "test".to_string(),
            backend: LlmBackend::OpenAiCompatible,
            endpoint: Some("http://127.0.0.1:9".to_string()),
            auth: ProviderAuth::ApiKey(SecretString::new("test-key")),
            limits: orchestrator_agent_rs::RequestLimits::uniform(Duration::from_secs(10)),
        }],
    };
    let orch = Orchestrator::builder(OrchestratorConfig::new(
        llm_cfg,
        vec![agent],
        dir.path().join("orch_store"),
    ))
    .with_gateway(gw.clone())
    .register_tool(vid_tool)
    .build()
    .await
    .unwrap();
    let caller = CallerContext::new("owner1", "ws1");
    let session_id = orch.create_session(&caller, "media_agent").await.unwrap();
    orch.submit(&caller, &session_id, "Make a video".to_string())
        .await
        .unwrap();
    let mut failed_text = None;
    for _ in 0..100 {
        let snap = orch.snapshot(&caller, &session_id).await.unwrap();
        let result = snap
            .root
            .invocations
            .iter()
            .find(|i| i.tool_name == "video_create")
            .and_then(|inv| inv.result.as_ref());
        if let Some(result) = result {
            if !snap.has_active_work() {
                failed_text = Some(result.to_string());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let text = failed_text.expect("video_create produced a result");
    assert!(
        text.contains("VIDEO_GENERATION_TIMEOUT"),
        "video_create must propagate VIDEO_GENERATION_TIMEOUT in ToolError: {text}"
    );
    orch.shutdown().await.unwrap();
}
