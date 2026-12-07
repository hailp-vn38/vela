use crate::app::admin_web_token;

use super::attachments::{
    JobAttachmentMediaKind, decode_attachment_base64, sanitize_job_attachment_name,
    sanitize_wav_attachment_name, valid_attachment_mime_for_kind, valid_mp4_mime, valid_wav_mime,
};

#[test]
fn wav_and_mp4_attachment_validation_sanitizes_name_mime_and_base64() {
    assert_eq!(
        sanitize_wav_attachment_name("C:\\fakepath\\cuoc-hop.WAV").as_deref(),
        Some("cuoc-hop.WAV")
    );
    assert_eq!(
        sanitize_wav_attachment_name("/tmp/recordings/voice_note.wav").as_deref(),
        Some("voice_note.wav")
    );
    assert_eq!(
        sanitize_job_attachment_name("/tmp/videos/demo-clip.MP4"),
        Some(("demo-clip.MP4".to_owned(), JobAttachmentMediaKind::Mp4))
    );
    assert!(sanitize_job_attachment_name("not-supported.mp3").is_none());
    assert!(sanitize_job_attachment_name("").is_none());

    assert!(valid_wav_mime("audio/wav"));
    assert!(valid_wav_mime("audio/x-wav"));
    assert!(valid_wav_mime("audio/wave"));
    assert!(!valid_wav_mime("audio/mpeg"));
    assert!(valid_mp4_mime("video/mp4"));
    assert!(!valid_mp4_mime("video/webm"));
    assert!(valid_attachment_mime_for_kind(
        "video/mp4",
        JobAttachmentMediaKind::Mp4
    ));
    assert!(!valid_attachment_mime_for_kind(
        "audio/wav",
        JobAttachmentMediaKind::Mp4
    ));

    let decoded = decode_attachment_base64("UklGRg==").expect("base64");
    assert_eq!(decoded, b"RIFF");
}

#[tokio::test]
async fn resume_waiting_api() {
    use crate::{
        app::{AppState, router_with_state},
        config::AppConfig,
        database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
        lifecycle::RuntimeLifecycle,
        providers::ProviderSet,
    };
    use orchestrator::{
        AgentDefinition, AgentMode, CreateTask, GatewayError, Orchestrator, OrchestratorConfig,
        ScopeFilter, TaskStatus, test_support::ScriptedGateway,
    };
    use std::{sync::Arc, time::Duration};

    let temp_dir =
        std::env::temp_dir().join(format!("admin-jobs-resume-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("server.db");
    let prompt_path = temp_dir.join("daily_root.md");
    std::fs::write(&prompt_path, "You are a helpful test assistant.").unwrap();

    let config_str = format!(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[database]
url = "sqlite://{}?mode=rwc"
[provider_defaults]
vad = "test"
asr = "test"
llm = "test"
tts = "test"
[api]
enabled = true
jwt_secret = "jobs-test-jwt-signing-secret-0123456789"
"#,
        db_path.display()
    );
    let config: AppConfig = toml::from_str(&config_str).unwrap();
    let database = Database::connect(&config.database).await.unwrap();
    let resolver: Arc<dyn SecretResolver> = Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap());
    let lifecycle = RuntimeLifecycle::from_config(&config);
    let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        resolver,
        lifecycle,
    );

    let gateway = ScriptedGateway::new();
    gateway.push_error(GatewayError::RateLimited {
        retry_after_secs: Some(60),
    });
    gateway.push_text("Resumed and completed.");
    let agent = AgentDefinition::new("daily_root", "fake", "gpt-test")
        .with_mode(AgentMode::Primary)
        .with_description("Daily root")
        .with_instructions("test");
    let mut orch_cfg = OrchestratorConfig::new(temp_dir.join("orch_store"));
    orch_cfg.default_root_agent = Some("daily_root".to_owned());
    let task_mgr = Arc::new(
        Orchestrator::builder(orch_cfg)
            .gateway(gateway)
            .agents(vec![agent])
            .build()
            .await
            .unwrap(),
    );
    state.orchestrator = Some(Arc::clone(&task_mgr));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    if let Some(database) = state.database.as_ref() {
        admin_web_token::seed_default_admin_password(database.pool()).await;
    }
    let router = router_with_state(state);
    let server_handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let base = format!("http://{addr}/api/admin");
    let web_token = admin_web_token::admin_web_token(
        &reqwest::Client::new(),
        base.trim_end_matches("/api/admin"),
    )
    .await;
    let client = reqwest::Client::new();

    let created = task_mgr
        .tasks()
        .create(CreateTask::new("Test waiting", "Run task"))
        .await
        .unwrap();

    // Wait until task transitions to Waiting
    for _ in 0..50 {
        let view = task_mgr
            .tasks()
            .get(&created.id, &ScopeFilter::Any)
            .await
            .unwrap();
        if view.status == TaskStatus::Waiting {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let waiting_view = task_mgr
        .tasks()
        .get(&created.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(waiting_view.status, TaskStatus::Waiting);

    // POST /api/admin/jobs/{id}/resume on waiting task -> 200 OK
    let resume_resp = client
        .post(format!("{base}/jobs/{}/resume", created.id))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(resume_resp.status(), reqwest::StatusCode::OK);
    let body: serde_json::Value = resume_resp.json().await.unwrap();
    assert!(
        matches!(body["status"].as_str(), Some("running" | "succeeded")),
        "unexpected status after resume: {:?}",
        body["status"]
    );

    // Wait until task reaches Completed
    for _ in 0..50 {
        let view = task_mgr
            .tasks()
            .get(&created.id, &ScopeFilter::Any)
            .await
            .unwrap();
        if view.status == TaskStatus::Completed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let done_view = task_mgr
        .tasks()
        .get(&created.id, &ScopeFilter::Any)
        .await
        .unwrap();
    assert_eq!(done_view.status, TaskStatus::Completed);

    // POST /api/admin/jobs/{id}/resume on completed task -> 409 CONFLICT
    let conflict_resp = client
        .post(format!("{base}/jobs/{}/resume", created.id))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(conflict_resp.status(), reqwest::StatusCode::CONFLICT);

    server_handle.abort();
    let _ = std::fs::remove_dir_all(&temp_dir);
}
