use super::*;

#[tokio::test]
async fn video_create_auto_merges_multiple_clips_into_primary_mp4_and_video_concat_merges_existing_mp4_artifacts()
 {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, PageRequest, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();

    let backend = Arc::new(MultiClipTestVideoBackend {
        constraints: Mutex::new(VideoProviderConstraints {
            provider_label: "Muse Web Gateway (model: muse-video)".to_string(),
            max_clip_duration_secs: 10,
            max_clips_per_call: 6,
            max_total_duration_secs: 60,
            provider_guidance: "Auto-merges 10s clips into a single primary MP4.".to_string(),
        }),
        clip_durations: vec![10, 10, 10, 10, 10, 10],
        provider_message: Some(
            "Tôi sẽ tạo bộ video 6 phân cảnh (60s):\n- Phân cảnh 1..6".to_string(),
        ),
    });

    let vid_tool = VideoCreateTool::new(backend)
        .with_output_dir(dir.path().join("videos"))
        .into_host_tool();
    let concat_tool = VideoConcatTool::with_default_backend()
        .with_output_dir(dir.path().join("videos"))
        .into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating 60s video via Muse",
        vec![(
            "call_vid_60s",
            "video_create",
            json!({
                "filename": "cang-thang-my-iran.mp4",
                "prompt": "6-scene geopolitical news overview",
                "duration_secs": 60
            }),
        )],
    );
    gw.push_text("Created merged 60s video from 6 clips.");

    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(&prompt_path)
        .with_allowed_tools(["video_create", "video_concat"])
        .with_steps(6);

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
    .register_tool(concat_tool)
    .build()
    .await
    .unwrap();

    let caller = CallerContext::new("owner1", "ws1");
    let session_id = orch.create_session(&caller, "media_agent").await.unwrap();
    let accepted1 = orch
        .submit(&caller, &session_id, "Create 60s video".to_string())
        .await
        .unwrap();

    let mut turn1_arts = Vec::new();
    for _ in 0..100 {
        let page = orch
            .list_artifacts(
                &caller,
                &session_id,
                &accepted1.turn_id,
                PageRequest::first(20),
            )
            .await
            .unwrap();
        if page.items.len() == 7
            && !orch
                .snapshot(&caller, &session_id)
                .await
                .unwrap()
                .has_active_work()
        {
            turn1_arts = page.items;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // 6 intermediate clips + 1 auto-merged primary MP4 = 7 artifacts in Turn 1
    assert_eq!(turn1_arts.len(), 7);
    let intermediate_arts: Vec<_> = turn1_arts
        .iter()
        .filter(|a| a.role == ArtifactRole::Intermediate)
        .collect();
    assert_eq!(intermediate_arts.len(), 6);
    for (idx, art) in intermediate_arts.iter().enumerate() {
        assert_eq!(art.name, format!("cang-thang-my-iran-part-{}.mp4", idx + 1));
        let bytes = orch
            .open_artifact(&caller, &art.id)
            .await
            .unwrap()
            .read_all()
            .await
            .unwrap();
        assert_eq!(inspect_mp4_duration_secs(&bytes), Some(10));
    }

    let primary_arts: Vec<_> = turn1_arts
        .iter()
        .filter(|a| a.role == ArtifactRole::Primary)
        .collect();
    assert_eq!(primary_arts.len(), 1);
    let primary_art = primary_arts[0];
    assert_eq!(primary_art.name, "cang-thang-my-iran.mp4");
    let primary_bytes = orch
        .open_artifact(&caller, &primary_art.id)
        .await
        .unwrap()
        .read_all()
        .await
        .unwrap();
    assert_eq!(inspect_mp4_duration_secs(&primary_bytes), Some(60));

    // Verify `video_create` invocation metadata has `requires_concat == false` and `intermediate_artifact_ids`
    let snap = orch.snapshot(&caller, &session_id).await.unwrap();
    let vid_inv = snap
        .root
        .invocations
        .iter()
        .find(|i| i.tool_name == "video_create")
        .expect("video_create invocation persisted");
    let meta = &vid_inv.result.as_ref().expect("video_create result")["metadata"];
    assert_eq!(meta["artifact_id"], primary_art.id);
    assert_eq!(meta["artifact_ids"], json!([primary_art.id]));
    assert_eq!(meta["total_duration_secs"], 60);
    assert_eq!(meta["requires_concat"], false);
    assert_eq!(meta["clip_count"], 6);
    assert_eq!(
        meta["intermediate_artifact_ids"].as_array().unwrap().len(),
        6
    );
    assert_eq!(
        meta["provider_message"],
        "Tôi sẽ tạo bộ video 6 phân cảnh (60s):\n- Phân cảnh 1..6"
    );

    // Also verify standalone `video_concat` merges any 2 specified MP4 artifacts
    let two_clip_ids: Vec<String> = intermediate_arts
        .iter()
        .take(2)
        .map(|a| a.id.clone())
        .collect();
    gw.push_tool_calls(
        "Concatenating 2 existing clips into a 20s highlight",
        vec![(
            "call_concat_20s",
            "video_concat",
            json!({
                "filename": "highlight-20s.mp4",
                "video_artifact_ids": two_clip_ids,
                "title": "Highlight 20s"
            }),
        )],
    );
    gw.push_text("Merged 2 clips into 20s highlight.");

    let accepted2 = orch
        .submit(&caller, &session_id, "Concatenate 2 clips".to_string())
        .await
        .unwrap();

    let mut merged_arts = Vec::new();
    for _ in 0..100 {
        let page = orch
            .list_artifacts(
                &caller,
                &session_id,
                &accepted2.turn_id,
                PageRequest::first(20),
            )
            .await
            .unwrap();
        if !page.items.is_empty()
            && !orch
                .snapshot(&caller, &session_id)
                .await
                .unwrap()
                .has_active_work()
        {
            merged_arts = page.items;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(merged_arts.len(), 1);
    let final_art = &merged_arts[0];
    assert_eq!(final_art.role, ArtifactRole::Primary);
    assert_eq!(final_art.name, "highlight-20s.mp4");
    let final_bytes = orch
        .open_artifact(&caller, &final_art.id)
        .await
        .unwrap()
        .read_all()
        .await
        .unwrap();
    assert_eq!(inspect_mp4_duration_secs(&final_bytes), Some(20));

    orch.shutdown().await.unwrap();
}

struct FailingConcatBackend;

#[async_trait::async_trait]
impl VideoConcatBackend for FailingConcatBackend {
    async fn concat_videos(
        &self,
        _req: &VideoConcatRequest,
    ) -> Result<ConcatenatedVideoPayload, String> {
        Err("simulated ffmpeg concat failure".to_string())
    }
}

#[tokio::test]
async fn video_create_falls_back_to_requires_concat_when_concat_backend_fails() {
    use orchestrator_agent_rs::test_support::ScriptedGateway;
    use orchestrator_agent_rs::{
        AgentDefinition, AgentMode, CallerContext, LlmBackend, LlmConfig, LlmProviderConfig,
        Orchestrator, OrchestratorConfig, PageRequest, ProviderAuth, SecretString,
    };
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "You are a media creator.").unwrap();

    let backend = Arc::new(MultiClipTestVideoBackend {
        constraints: Mutex::new(VideoProviderConstraints {
            provider_label: "Muse Web Gateway (model: muse-video)".to_string(),
            max_clip_duration_secs: 10,
            max_clips_per_call: 2,
            max_total_duration_secs: 20,
            provider_guidance: "Auto-merges clips.".to_string(),
        }),
        clip_durations: vec![10, 10],
        provider_message: None,
    });

    let vid_tool = VideoCreateTool::new(backend)
        .with_concat_backend(Arc::new(FailingConcatBackend))
        .into_host_tool();

    let gw = ScriptedGateway::new();
    gw.push_tool_calls(
        "Generating 20s video with failing concat",
        vec![(
            "call_vid_20s",
            "video_create",
            json!({
                "filename": "fallback-test.mp4",
                "prompt": "2-scene test",
                "duration_secs": 20
            }),
        )],
    );
    gw.push_text("Created intermediate clips.");

    let agent = AgentDefinition::new("media_agent", "test", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Media creator")
        .with_prompt_path(&prompt_path)
        .with_allowed_tools(["video_create"])
        .with_steps(6);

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
    .with_gateway(gw)
    .register_tool(vid_tool)
    .build()
    .await
    .unwrap();

    let caller = CallerContext::new("owner1", "ws1");
    let session_id = orch.create_session(&caller, "media_agent").await.unwrap();
    let accepted = orch
        .submit(&caller, &session_id, "Create 20s video".to_string())
        .await
        .unwrap();

    let mut arts = Vec::new();
    for _ in 0..100 {
        let page = orch
            .list_artifacts(
                &caller,
                &session_id,
                &accepted.turn_id,
                PageRequest::first(20),
            )
            .await
            .unwrap();
        if page.items.len() == 2
            && !orch
                .snapshot(&caller, &session_id)
                .await
                .unwrap()
                .has_active_work()
        {
            arts = page.items;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(arts.len(), 2);
    assert!(arts.iter().all(|a| a.role == ArtifactRole::Intermediate));

    let snap = orch.snapshot(&caller, &session_id).await.unwrap();
    let vid_inv = snap
        .root
        .invocations
        .iter()
        .find(|i| i.tool_name == "video_create")
        .expect("video_create invocation persisted");
    let meta = &vid_inv.result.as_ref().expect("video_create result")["metadata"];
    assert_eq!(meta["requires_concat"], true);
    assert_eq!(meta["clip_count"], 2);
    assert_eq!(
        meta["intermediate_artifact_ids"].as_array().unwrap().len(),
        2
    );

    orch.shutdown().await.unwrap();
}
