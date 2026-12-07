use super::*;

#[test]
fn video_create_descriptor_reflects_dynamic_provider_constraints() {
    let backend = Arc::new(MultiClipTestVideoBackend {
        constraints: Mutex::new(VideoProviderConstraints {
            provider_label: "Muse Web Gateway (model: muse-video)".to_string(),
            max_clip_duration_secs: 10,
            max_clips_per_call: 6,
            max_total_duration_secs: 60,
            provider_guidance: "Max 10s per clip, up to 6 clips per call; merge with video_concat."
                .to_string(),
        }),
        clip_durations: vec![10],
        provider_message: None,
    });
    let tool = VideoCreateTool::new(backend.clone());

    let d1 = tool.descriptor();
    assert!(
        d1.description
            .contains("Muse Web Gateway (model: muse-video)")
    );
    assert!(d1.description.contains("max_clip_duration_secs=10s"));
    assert!(d1.description.contains("max_clips_per_call=6"));
    assert_eq!(
        d1.input_schema["properties"]["duration_secs"]["maximum"],
        60
    );
    // Existing schema properties must be preserved
    assert!(d1.input_schema["properties"].get("width").is_some());
    assert!(d1.input_schema["properties"].get("height").is_some());
    assert!(
        d1.input_schema["properties"]
            .get("first_frame_artifact_id")
            .is_some()
    );
    assert!(
        d1.input_schema["properties"]
            .get("first_frame_image")
            .is_some()
    );
    assert!(d1.input_schema["properties"].get("role").is_some());
    assert_eq!(d1.input_schema["additionalProperties"], false);
    assert_eq!(d1.effect, ToolEffect::Resumable);

    // Switch active provider constraints dynamically
    *backend.constraints.lock().unwrap() = VideoProviderConstraints {
        provider_label: "Remote Video Provider (model: video-v2)".to_string(),
        max_clip_duration_secs: 10,
        max_clips_per_call: 1,
        max_total_duration_secs: 10,
        provider_guidance: "Single 10s clip per call.".to_string(),
    };

    let d2 = tool.descriptor();
    assert!(
        d2.description
            .contains("Remote Video Provider (model: video-v2)")
    );
    assert!(d2.description.contains("max_clips_per_call=1"));
    assert_eq!(
        d2.input_schema["properties"]["duration_secs"]["maximum"],
        10
    );
}

struct RecordingVideoBackend {
    seen_keys: Arc<Mutex<Vec<Option<String>>>>,
}

#[async_trait::async_trait]
impl VideoGeneratorBackend for RecordingVideoBackend {
    fn video_constraints(&self) -> VideoProviderConstraints {
        VideoProviderConstraints::default()
    }

    async fn generate_video(
        &self,
        req: &VideoGenerationRequest,
        _ctx: &MediaCallContext,
    ) -> Result<GeneratedVideoPayload, MediaBackendError> {
        self.seen_keys
            .lock()
            .unwrap()
            .push(req.continuation_key.clone());
        let (width, height) = req.effective_dimensions();
        let bytes = encode_minimal_mp4(&req.prompt, width, height, 5);
        Ok(GeneratedVideoPayload {
            filename: req.filename.clone(),
            mime_type: "video/mp4".to_string(),
            bytes: bytes.clone(),
            width,
            height,
            duration_secs: 5,
            provider: "test".to_string(),
            clips: vec![GeneratedVideoClip {
                filename: req.filename.clone(),
                mime_type: "video/mp4".to_string(),
                bytes,
                width,
                height,
                duration_secs: 5,
            }],
            provider_message: None,
        })
    }
}

#[tokio::test]
async fn video_create_passes_the_job_root_session_id_as_continuation_key() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();

    let seen_keys = Arc::new(Mutex::new(Vec::new()));
    let vid_tool = VideoCreateTool::new(Arc::new(RecordingVideoBackend {
        seen_keys: Arc::clone(&seen_keys),
    }))
    .with_output_dir(dir.path().join("videos"))
    .into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating",
        vec![(
            "call_vid_1",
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
        if !seen_keys.lock().unwrap().is_empty()
            && !orch
                .snapshot(&caller, &session_id)
                .await
                .unwrap()
                .has_active_work()
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(
        *seen_keys.lock().unwrap(),
        vec![Some(session_id.to_string())],
        "a root session's continuation key is its own session id"
    );
}

#[tokio::test]
async fn video_create_rejects_duration_above_provider_limit_instead_of_clamping() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();

    let seen_keys = Arc::new(Mutex::new(Vec::new()));
    let vid_tool = VideoCreateTool::new(Arc::new(RecordingVideoBackend {
        seen_keys: Arc::clone(&seen_keys),
    }))
    .with_output_dir(dir.path().join("videos"))
    .into_host_tool();

    // The recording backend advertises the default 60s ceiling.
    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating",
        vec![(
            "call_vid_90",
            "video_create",
            json!({ "filename": "long.mp4", "prompt": "scene", "duration_secs": 90 }),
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
    orch.submit(&caller, &session_id, "Make a 90s video".to_string())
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

    assert!(
        seen_keys.lock().unwrap().is_empty(),
        "the backend must not be asked for a shortened video"
    );
    let text = failed_text.expect("video_create produced a result");
    assert!(
        text.contains("INVALID_ARGUMENT") && text.contains("max_total_duration_secs=60"),
        "error names the limit so the agent can split the video: {text}"
    );
}

async fn video_create_model_text(requested_secs: u32) -> String {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();
    let vid_tool = VideoCreateTool::new(Arc::new(RecordingVideoBackend {
        seen_keys: Arc::new(Mutex::new(Vec::new())),
    }))
    .with_output_dir(dir.path().join("videos"))
    .into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating",
        vec![(
            "call_vid",
            "video_create",
            json!({ "filename": "a.mp4", "prompt": "scene", "duration_secs": requested_secs }),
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
        let snap = orch.snapshot(&caller, &session_id).await.unwrap();
        let result = snap
            .root
            .invocations
            .iter()
            .find(|i| i.tool_name == "video_create")
            .and_then(|inv| inv.result.as_ref());
        if let Some(result) = result {
            if !snap.has_active_work() {
                return result["content"].as_str().unwrap_or_default().to_string();
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("video_create did not settle");
}

#[tokio::test]
async fn video_create_text_tells_the_agent_when_the_video_is_short() {
    let text = video_create_model_text(30).await;
    assert!(
        text.contains("requested=30s actual=5s complete=false next_action=call_again_same_job"),
        "short video must say so in the text the model reads: {text}"
    );
}

#[tokio::test]
async fn video_create_text_reports_a_full_length_video_as_complete() {
    let text = video_create_model_text(5).await;
    assert!(
        text.contains("requested=5s actual=5s complete=true next_action=none"),
        "{text}"
    );
}
