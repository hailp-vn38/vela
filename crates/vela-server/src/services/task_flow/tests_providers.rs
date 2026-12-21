use super::*;

#[test]
fn resolved_llm_provider_exposes_capability_tags_and_enforces_agent_compatibility() {
    use crate::services::task_flow::agent_settings::{
        AgentConfigOverride, ResolvedLlmProvider, find_provider_by_tag, validate_agent_overrides,
    };
    use std::collections::BTreeMap;

    let chat_provider = ResolvedLlmProvider {
        provider_ref: "llm_chat".into(),
        name: "GPT-4o".into(),
        source: "database",
        adapter: "openai".into(),
        model: "gpt-4o".into(),
        base_url: "https://api.example.com/v1".into(),
        api_key: None,
        timeout_ms: 30_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 4_096,
        context_limit_tokens: 128_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".into(), "vision".into()],
        gateway_model: None,
    };
    let image_only_provider = ResolvedLlmProvider {
        provider_ref: "llm_image".into(),
        name: "Flux Image".into(),
        source: "database",
        adapter: "openai".into(),
        model: "flux-1".into(),
        base_url: "https://api.example.com/v1".into(),
        api_key: None,
        timeout_ms: 30_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 4_096,
        context_limit_tokens: 32_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["image".into()],
        gateway_model: None,
    };

    let summary = chat_provider.to_json_summary();
    assert_eq!(summary["tags"], serde_json::json!(["chat", "vision"]));

    let catalog = vec![chat_provider, image_only_provider];
    assert_eq!(
        find_provider_by_tag(&catalog, "image").map(|p| p.provider_ref.as_str()),
        Some("llm_image")
    );
    assert_eq!(
        find_provider_by_tag(&catalog, "vision").map(|p| p.provider_ref.as_str()),
        Some("llm_chat")
    );
    assert!(find_provider_by_tag(&catalog, "video").is_none());

    // Orchestrator provider must support `chat`
    assert_eq!(
        validate_agent_overrides("llm_image", "llm_chat", &BTreeMap::new(), &catalog),
        Err("provider_capability_mismatch")
    );

    // Media creator can use an `image`- or `video`-tagged provider, whereas `wiki_researcher` requires `chat`
    let video_only_provider = ResolvedLlmProvider {
        provider_ref: "llm_video".into(),
        name: "Sora Video".into(),
        source: "database",
        adapter: "openai".into(),
        model: "sora-1".into(),
        base_url: "https://api.example.com/v1".into(),
        api_key: None,
        timeout_ms: 60_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 4_096,
        context_limit_tokens: 32_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["video".into()],
        gateway_model: None,
    };
    let audio_only_provider = ResolvedLlmProvider {
        provider_ref: "llm_audio".into(),
        name: "TTS Model".into(),
        source: "database",
        adapter: "openai".into(),
        model: "tts-1".into(),
        base_url: "https://api.example.com/v1".into(),
        api_key: None,
        timeout_ms: 30_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 4_096,
        context_limit_tokens: 32_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["audio".into()],
        gateway_model: None,
    };
    let mut catalog = catalog;
    catalog.push(video_only_provider);
    catalog.push(audio_only_provider);

    let mut media_overrides = BTreeMap::new();
    media_overrides.insert(
        "media_creator".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_image".to_owned()),
            ..Default::default()
        },
    );
    assert!(validate_agent_overrides("llm_chat", "llm_chat", &media_overrides, &catalog).is_ok());

    media_overrides.insert(
        "media_creator".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_video".to_owned()),
            ..Default::default()
        },
    );
    assert!(validate_agent_overrides("llm_chat", "llm_chat", &media_overrides, &catalog).is_ok());

    // `media_creator` LLM provider only serves chat/reasoning/image/video; TTS uses `tts_synthesize` tool
    let mut audio_media_overrides = BTreeMap::new();
    audio_media_overrides.insert(
        "media_creator".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_audio".to_owned()),
            ..Default::default()
        },
    );
    assert_eq!(
        validate_agent_overrides("llm_chat", "llm_chat", &audio_media_overrides, &catalog),
        Err("provider_capability_mismatch")
    );

    // When `media_creator` is assigned a dedicated `video` (or `image`) provider without `chat`,
    // `project_agents_json` reports `llm_video`, while `build_agent_definitions` binds the
    // Orchestrator subagent's tool-calling session to the worker `chat` provider (`llm_chat`).
    let settings = crate::services::task_flow::PersistedBackgroundSettings {
        orchestrator_llm_provider: "llm_chat".into(),
        worker_llm_provider: "llm_chat".into(),
        agents: media_overrides,
        ..Default::default()
    };
    let projected_agents = crate::services::task_flow::project_agents_json(
        &crate::config::OrchestratorSectionConfig::default(),
        &settings,
        &catalog,
    );
    let media_json = projected_agents
        .iter()
        .find(|a| a["id"] == "media_creator")
        .unwrap();
    assert_eq!(media_json["effective_provider_ref"], "llm_video");
    assert_eq!(media_json["effective_model"], "sora-1");
    assert_eq!(
        media_json["allowed_capability_tags"],
        serde_json::json!(["chat", "reasoning", "image", "video"])
    );

    let defs = crate::services::task_flow::build_agent_definitions(
        &crate::config::OrchestratorSectionConfig::default(),
        &settings,
        &catalog,
    );
    let media_def = defs.iter().find(|d| d.id == "media_creator").unwrap();
    assert_eq!(
        media_def.provider_id, "llm_chat",
        "non-chat media provider must fall back to worker chat provider for Orchestrator tool-calling loop"
    );

    let mut wiki_overrides = BTreeMap::new();
    wiki_overrides.insert(
        "wiki_researcher".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_image".to_owned()),
            ..Default::default()
        },
    );
    assert_eq!(
        validate_agent_overrides("llm_chat", "llm_chat", &wiki_overrides, &catalog),
        Err("provider_capability_mismatch")
    );

    // Per-tool provider configuration (`tool_providers`) across `media_creator` and `media_processor`:
    // allows binding `media_creator` (`image_create` -> `llm_image`, `video_create` -> `llm_video`)
    // and `media_processor` (`tts_synthesize` -> `llm_audio`).
    let mut per_tool_overrides = BTreeMap::new();
    per_tool_overrides.insert(
        "media_creator".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_chat".to_owned()),
            tool_providers: Some(BTreeMap::from([
                ("image_create".to_owned(), "llm_image".to_owned()),
                ("video_create".to_owned(), "llm_video".to_owned()),
            ])),
            ..Default::default()
        },
    );
    per_tool_overrides.insert(
        "media_processor".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_chat".to_owned()),
            tool_providers: Some(BTreeMap::from([(
                "tts_synthesize".to_owned(),
                "llm_audio".to_owned(),
            )])),
            ..Default::default()
        },
    );
    assert!(
        validate_agent_overrides("llm_chat", "llm_chat", &per_tool_overrides, &catalog).is_ok()
    );

    let per_tool_settings = crate::services::task_flow::PersistedBackgroundSettings {
        orchestrator_llm_provider: "llm_chat".into(),
        worker_llm_provider: "llm_chat".into(),
        agents: per_tool_overrides,
        ..Default::default()
    };
    let projected_per_tool = crate::services::task_flow::project_agents_json(
        &crate::config::OrchestratorSectionConfig::default(),
        &per_tool_settings,
        &catalog,
    );
    let media_per_tool_json = projected_per_tool
        .iter()
        .find(|a| a["id"] == "media_creator")
        .unwrap();
    assert_eq!(
        media_per_tool_json["tool_capability_tags"],
        serde_json::json!({
            "image_create": "image",
            "video_create": "video"
        })
    );
    assert_eq!(
        media_per_tool_json["tool_providers"],
        serde_json::json!({
            "image_create": "llm_image",
            "video_create": "llm_video"
        })
    );
    assert_eq!(
        media_per_tool_json["effective_tool_providers"],
        serde_json::json!({
            "image_create": "llm_image",
            "video_create": "llm_video"
        })
    );
    let proc_per_tool_json = projected_per_tool
        .iter()
        .find(|a| a["id"] == "media_processor")
        .unwrap();
    assert_eq!(
        proc_per_tool_json["allowed_capability_tags"],
        serde_json::json!(["chat", "reasoning", "tts", "asr", "audio"])
    );
    assert_eq!(
        proc_per_tool_json["tool_capability_tags"],
        serde_json::json!({
            "tts_synthesize": "tts",
            "asr_transcribe": "asr"
        })
    );
    assert_eq!(
        proc_per_tool_json["tool_providers"],
        serde_json::json!({
            "tts_synthesize": "llm_audio"
        })
    );
    assert_eq!(
        proc_per_tool_json["effective_tool_providers"]["tts_synthesize"],
        "llm_audio"
    );

    // Verify legacy `agent_settings.json` migration: `tts_synthesize` and `asr_transcribe`
    // under `media_creator.tool_providers` are automatically migrated to `media_processor`
    // with `media_processor.enabled == true`.
    let mig_dir = std::env::temp_dir().join(format!("legacy-media-mig-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&mig_dir).unwrap();
    std::fs::write(
        mig_dir.join("agent_settings.json"),
        serde_json::json!({
            "revision": 3,
            "orchestrator_llm_provider": "llm_chat",
            "worker_llm_provider": "llm_chat",
            "agents": {
                "media_creator": {
                    "enabled": true,
                    "tool_providers": {
                        "image_create": "llm_image",
                        "tts_synthesize": "llm_audio",
                        "asr_transcribe": "config:asr:zipformer_vi"
                    }
                }
            }
        })
        .to_string(),
    )
    .unwrap();
    let migrated =
        crate::services::task_flow::load_persisted_settings(&mig_dir).expect("migrated settings");
    let mig_creator = migrated.agents.get("media_creator").unwrap();
    assert_eq!(
        mig_creator.tool_providers.as_ref().unwrap(),
        &BTreeMap::from([("image_create".to_owned(), "llm_image".to_owned())])
    );
    let mig_proc = migrated
        .agents
        .get("media_processor")
        .expect("media_processor created during migration");
    assert!(
        mig_proc.enabled,
        "migrated media_processor must remain enabled (true)"
    );
    assert_eq!(
        mig_proc.tool_providers.as_ref().unwrap(),
        &BTreeMap::from([
            (
                "asr_transcribe".to_owned(),
                "config:asr:zipformer_vi".to_owned()
            ),
            ("tts_synthesize".to_owned(), "llm_audio".to_owned()),
        ])
    );
    let _ = std::fs::remove_dir_all(&mig_dir);

    // Assigning a non-image provider (`llm_video`) to `image_create` must fail with `provider_capability_mismatch`
    let mut bad_tool_overrides = BTreeMap::new();
    bad_tool_overrides.insert(
        "media_creator".to_owned(),
        AgentConfigOverride {
            enabled: true,
            tool_providers: Some(BTreeMap::from([(
                "image_create".to_owned(),
                "llm_video".to_owned(),
            )])),
            ..Default::default()
        },
    );
    assert_eq!(
        validate_agent_overrides("llm_chat", "llm_chat", &bad_tool_overrides, &catalog),
        Err("provider_capability_mismatch")
    );

    assert!(crate::providers::llm::valid_llm_tags(Some(&[
        "tts".to_owned()
    ])));
    assert!(crate::providers::llm::valid_llm_tags(Some(&[
        "TTS".to_owned()
    ])));
    assert_eq!(
        crate::providers::llm::llm_config_tags(r#"{"tags":["tts"]}"#),
        vec!["tts".to_owned()]
    );
    assert!(crate::providers::llm::llm_config_supports_tag(
        r#"{"tags":["tts"]}"#,
        "audio"
    ));
}

#[test]
fn multi_part_video_output_becomes_one_clip_per_part() {
    // A two-part media output becomes two clips, with the duration each MP4 header reports
    // (parsed via `inspect_mp4_duration_secs`), and the assistant message is kept.
    let cfg = OrchestratorSectionConfig::default();
    let constraints = default_orchestrator_provider(&cfg).video_constraints();

    let mut mvhd_10s = Vec::new();
    let mvhd_body_len = 4 + 8 + 4 + 4; // version/flags + creation/modification + timescale + duration
    let mvhd_box_len = (8 + mvhd_body_len) as u32;
    let moov_box_len = 8 + mvhd_box_len;
    mvhd_10s.extend_from_slice(&20u32.to_be_bytes());
    mvhd_10s.extend_from_slice(b"ftypisom\x00\x00\x02\x00isom");
    mvhd_10s.extend_from_slice(&moov_box_len.to_be_bytes());
    mvhd_10s.extend_from_slice(b"moov");
    mvhd_10s.extend_from_slice(&mvhd_box_len.to_be_bytes());
    mvhd_10s.extend_from_slice(b"mvhd");
    mvhd_10s.extend_from_slice(&[0, 0, 0, 0]); // version 0
    mvhd_10s.extend_from_slice(&[0u8; 8]); // creation + modification time
    mvhd_10s.extend_from_slice(&1_000u32.to_be_bytes()); // timescale = 1000
    mvhd_10s.extend_from_slice(&10_000u32.to_be_bytes()); // duration = 10_000 -> 10s
    let multi_media = crate::providers::LlmOutput::from_media_parts(
        vec![
            crate::providers::MediaPart {
                bytes: mvhd_10s.clone(),
                mime_type: "video/mp4".into(),
            },
            crate::providers::MediaPart {
                bytes: mvhd_10s,
                mime_type: "video/mp4".into(),
            },
        ],
        Some("Scene 1 (0-10s)\n\nScene 2 (10-20s)".into()),
    )
    .unwrap();
    let multi_payload = crate::services::task_flow::agent_settings::build_generated_video_payload(
        &crate::services::task_flow::tools::media::types::VideoGenerationRequest {
            prompt: "Two scenes".into(),
            title: None,
            filename: "two-scenes.mp4".into(),
            width: 1280,
            height: 720,
            duration_secs: 20,
            first_frame: None,
            continuation_key: None,
        },
        "gateway:vd/video-model",
        &constraints,
        1280,
        720,
        20,
        multi_media,
    )
    .unwrap();
    assert_eq!(multi_payload.clips.len(), 2);
    assert_eq!(multi_payload.clips[0].filename, "two-scenes-part-1.mp4");
    assert_eq!(multi_payload.clips[1].filename, "two-scenes-part-2.mp4");
    assert_eq!(multi_payload.clips[0].duration_secs, 10);
    assert_eq!(multi_payload.clips[1].duration_secs, 10);
    assert_eq!(multi_payload.duration_secs, 20);
    assert_eq!(
        multi_payload.provider_message.as_deref(),
        Some("Scene 1 (0-10s)\n\nScene 2 (10-20s)")
    );
}

#[test]
fn load_persisted_settings_migrates_legacy_media_creator_tts_and_asr_tool_providers_to_media_processor()
 {
    let temp_dir = std::env::temp_dir().join(format!(
        "vela-legacy-media-settings-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let settings_path = temp_dir.join("agent_settings.json");

    // 1. Legacy settings without `media_processor`, where `media_creator` holds `tts_synthesize` & `asr_transcribe`
    let legacy_json = serde_json::json!({
        "enabled": true,
        "orchestrator_llm_provider": "orchestrator:default",
        "worker_llm_provider": "orchestrator:default",
        "revision": 3,
        "agents": {
            "media_creator": {
                "enabled": true,
                "tool_providers": {
                    "image_create": "img_prov",
                    "tts_synthesize": "tts_prov",
                    "asr_transcribe": "asr_prov"
                }
            }
        }
    });
    std::fs::write(
        &settings_path,
        serde_json::to_string_pretty(&legacy_json).unwrap(),
    )
    .unwrap();

    let loaded = load_persisted_settings(&temp_dir).expect("loaded legacy settings");

    let mc = loaded.agents.get("media_creator").expect("media_creator");
    let mc_tools = mc.tool_providers.as_ref().expect("mc tool_providers");
    assert_eq!(
        mc_tools.get("image_create").map(String::as_str),
        Some("img_prov")
    );
    assert!(!mc_tools.contains_key("tts_synthesize"));
    assert!(!mc_tools.contains_key("asr_transcribe"));

    let mp = loaded
        .agents
        .get("media_processor")
        .expect("migrated media_processor");
    assert!(
        mp.enabled,
        "migrated media_processor must default to enabled: true"
    );
    let mp_tools = mp.tool_providers.as_ref().expect("mp tool_providers");
    assert_eq!(
        mp_tools.get("tts_synthesize").map(String::as_str),
        Some("tts_prov")
    );
    assert_eq!(
        mp_tools.get("asr_transcribe").map(String::as_str),
        Some("asr_prov")
    );

    // 2. When `media_processor` already has an explicit override, legacy keys on `media_creator` do not overwrite it
    let mixed_json = serde_json::json!({
        "enabled": true,
        "orchestrator_llm_provider": "orchestrator:default",
        "worker_llm_provider": "orchestrator:default",
        "revision": 4,
        "agents": {
            "media_creator": {
                "enabled": true,
                "tool_providers": {
                    "tts_synthesize": "old_tts_prov"
                }
            },
            "media_processor": {
                "enabled": true,
                "tool_providers": {
                    "tts_synthesize": "new_tts_prov"
                }
            }
        }
    });
    std::fs::write(
        &settings_path,
        serde_json::to_string_pretty(&mixed_json).unwrap(),
    )
    .unwrap();
    let loaded_mixed = load_persisted_settings(&temp_dir).expect("loaded mixed settings");
    assert!(
        loaded_mixed
            .agents
            .get("media_creator")
            .unwrap()
            .tool_providers
            .as_ref()
            .is_none_or(|m| m.is_empty())
    );
    assert_eq!(
        loaded_mixed
            .agents
            .get("media_processor")
            .unwrap()
            .tool_providers
            .as_ref()
            .unwrap()
            .get("tts_synthesize")
            .map(String::as_str),
        Some("new_tts_prov")
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

/// A saved per-tool provider stays shown when it is a disabled Gateway Model (`retained_refs`) or a
/// catalog provider that lacks the tool's tag. A ref in neither is dropped.
#[test]
fn a_disabled_or_untagged_tool_provider_stays_saved_for_its_tool() {
    use std::collections::BTreeMap;

    let chat_provider = ResolvedLlmProvider {
        provider_ref: "llm_chat".into(),
        name: "GPT-4o".into(),
        source: "database",
        adapter: "openai".into(),
        model: "gpt-4o".into(),
        base_url: "https://api.example.com/v1".into(),
        api_key: None,
        timeout_ms: 30_000,
        timeout_profile: None,
        first_byte_ms: None,
        idle_ms: None,
        max_total_ms: None,
        max_tokens: 4_096,
        context_limit_tokens: 128_000,
        reasoning_effort: None,
        temperature_percent: None,
        tags: vec!["chat".into()],
        gateway_model: None,
    };
    let overrides = BTreeMap::from([(
        "media_creator".to_owned(),
        AgentConfigOverride {
            enabled: true,
            provider_ref: Some("llm_chat".to_owned()),
            tool_providers: Some(BTreeMap::from([
                ("image_create".to_owned(), "gateway:cc/off".to_owned()),
                ("video_create".to_owned(), "llm_chat".to_owned()),
                ("tts_synthesize".to_owned(), "gateway:cc/gone".to_owned()),
            ])),
            ..Default::default()
        },
    )]);
    let settings = PersistedBackgroundSettings {
        orchestrator_llm_provider: "llm_chat".into(),
        worker_llm_provider: "llm_chat".into(),
        agents: overrides,
        ..Default::default()
    };
    let skills = crate::services::task_flow::skills::catalog_snapshot_blocking(None);

    let projected = crate::services::task_flow::project_agents_json_with_skills(
        &crate::config::OrchestratorSectionConfig::default(),
        &settings,
        &[chat_provider],
        &["gateway:cc/off".to_owned()],
        &skills,
    );

    let media = projected
        .iter()
        .find(|a| a["id"] == "media_creator")
        .unwrap();
    assert_eq!(
        media["tool_providers"],
        serde_json::json!({
            "image_create": "gateway:cc/off",
            "video_create": "llm_chat",
        })
    );
}
