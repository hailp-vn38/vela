#![cfg(feature = "qualification-providers")]

#[path = "support/admin_auth.rs"]
mod admin_auth;

use std::{collections::HashMap, sync::Arc};
use vela_server::{
    app::{AppState, router_with_state},
    config::AppConfig,
    database::{Database, secrets::EnvSecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
    services::provider_runtime::{FactoryMaterializer, ProviderRuntimeManager, RuntimeLimits},
};

#[tokio::test]
async fn draft_inference_uses_real_factories_without_saved_rows_or_readiness_changes() {
    let path = std::env::temp_dir().join(format!("draft-tests-{}.toml", uuid::Uuid::new_v4()));
    std::fs::write(
        &path,
        format!(
            r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[provider_defaults]
vad = "test"
asr = "test"
llm = "test"
tts = "test"
[database]
url = "sqlite://{}"
[api]
enabled = true
jwt_secret = "draft-test-signing-secret-0123456789"
"#,
            path.with_extension("db").display()
        ),
    )
    .unwrap();
    let config = AppConfig::parse_and_resolve(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let db = Database::connect(&config.database).await.unwrap();
    admin_auth::seed_default_admin_password(db.pool()).await;
    let secrets = Arc::new(EnvSecretResolver);
    let lifecycle = RuntimeLifecycle::new(std::time::Duration::from_secs(1));
    let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config.clone(),
        Arc::new(ProviderSet::unavailable()),
        Some(db),
        secrets.clone(),
        lifecycle.clone(),
    );
    let builder = FactoryMaterializer::new(
        Arc::new(config),
        secrets,
        HashMap::from([
            ("qualification_llm".into(), 1),
            ("qualification_tts".into(), 1),
            ("qualification_asr".into(), 1),
            ("openai".into(), 1),
            ("edge_tts".into(), 1),
        ]),
        state.worker_supervisor.clone(),
    )
    .unwrap();
    let manager = ProviderRuntimeManager::new(
        RuntimeLimits {
            max_parallel_loads: 1,
            max_pending_loads: 2,
            max_waiters: 8,
            max_resident_bytes: Some(64),
            max_resources: 32,
            max_version_entries: 64,
            admission_timeout_ms: 5000,
            failure_cooldown_ms: 1,
            idle_ttl_ms: 1,
        },
        Arc::new(builder),
        lifecycle.gate().clone(),
        Arc::new(vela_server::services::provider::runtime::FixedMemoryProbe::large()),
    )
    .unwrap();
    state = state.with_runtime_manager(manager.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, router_with_state(state))
            .await
            .unwrap()
    });
    let client = reqwest::Client::new();
    let admin = admin_auth::admin_web_token(&client, base.trim_end_matches("/api/admin")).await;
    let llm = client.post(format!("{base}/provider-tests/llm")).bearer_auth(&admin).json(&serde_json::json!({"provider":{"type":"llm","adapter":"qualification_llm","config_json":{}},"input":{"text":"hello"}})).send().await.unwrap();
    assert_eq!(llm.status(), 200);
    let result: serde_json::Value = llm.json().await.unwrap();
    assert_eq!(result["result"]["text"], "qualification response");
    assert!(result.get("provider_key").is_none());
    assert_eq!(result["runtime"]["persisted_runtime_modified"], false);
    let tts = client.post(format!("{base}/provider-tests/tts")).bearer_auth(&admin).json(&serde_json::json!({"provider":{"type":"tts","adapter":"qualification_tts","config_json":{}},"input":{"text":"hello"}})).send().await.unwrap();
    assert_eq!(tts.status(), 200);
    assert_eq!(tts.headers()["content-type"], "audio/wav");
    let wav = tts.bytes().await.unwrap();
    assert!(hound::WavReader::new(std::io::Cursor::new(&wav)).is_ok());
    let mut audio = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(
            &mut audio,
            hound::WavSpec {
                channels: 1,
                sample_rate: 16000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..1600 {
            writer.write_sample(100_i16).unwrap();
        }
        writer.finalize().unwrap();
    }
    let form = reqwest::multipart::Form::new()
        .text(
            "provider",
            r#"{"type":"asr","adapter":"qualification_asr","config_json":{}}"#,
        )
        .part(
            "audio",
            reqwest::multipart::Part::bytes(audio.into_inner())
                .mime_str("audio/wav")
                .unwrap(),
        );
    let asr = client
        .post(format!("{base}/provider-tests/asr"))
        .bearer_auth(&admin)
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(asr.status(), 200);
    let result: serde_json::Value = asr.json().await.unwrap();
    assert_eq!(result["result"]["text"], "qualification transcript");
    assert_eq!(result["metrics"]["audio_duration_ms"], 100);
    assert_eq!(manager.accounting().active_leases, 0);
    let mut quarantined = 0;
    // Exercise real HTTP adapter failures through the draft runtime and public envelope.
    let upstream_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr = upstream_listener.local_addr().unwrap();
    let upstream = tokio::spawn(async move {
        axum::serve(
            upstream_listener,
            axum::Router::new().fallback(|uri: axum::http::Uri| async move {
                let status: u16 = uri.path().split('/').nth(1).unwrap().parse().unwrap();
                (
                    axum::http::StatusCode::from_u16(status).unwrap(),
                    "private upstream credential endpoint body",
                )
            }),
        )
        .await
        .unwrap();
    });
    for (input, cause) in [
        (
            serde_json::json!({"text": "hello", "voice": "private-missing-voice"}),
            "unsupported_voice",
        ),
        (
            serde_json::json!({"text": "hello", "language": "private-missing-language"}),
            "unsupported_language",
        ),
    ] {
        let response = client.post(format!("{base}/provider-tests/tts")).bearer_auth(&admin).json(&serde_json::json!({
            "provider": {"type": "tts", "adapter": "edge_tts", "config_json": {}}, "input": input,
        })).send().await.unwrap();
        let response_status = response.status();
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(response_status, 502, "draft failure response: {body}");
        assert_eq!(body["error"]["code"], "provider_test_failed");
        assert_eq!(body["error"]["cause"], cause);
        assert_eq!(body["error"].as_object().unwrap().len(), 3);
        assert!(!body.to_string().contains("private"));
    }
    // Timeout must be last: its uncertain outcome deliberately quarantines shared capacity.
    // Both 408 and 504 mappings are covered at the HTTP adapter boundary.
    for (status, cause) in [
        (401, "auth"),
        (403, "auth"),
        (429, "rate_limited"),
        (503, "upstream"),
        (422, "rejected"),
        (408, "timeout"),
    ] {
        let response = client.post(format!("{base}/provider-tests/llm")).bearer_auth(&admin).json(&serde_json::json!({
            "provider": {"type": "llm", "adapter": "openai", "api_key": "sk-private-test", "config_json": {
                "base_url": format!("http://{upstream_addr}/{status}/v1/"), "model": "private-model", "tags": ["embedding"]
            }}, "input": {"text": "hello"}
        })).send().await.unwrap();
        let response_status = response.status();
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(
            response_status, 502,
            "upstream {status}: draft failure response: {body}"
        );
        assert_eq!(body["error"]["code"], "provider_test_failed");
        assert_eq!(body["error"]["cause"], cause);
        let error = body["error"].as_object().unwrap();
        assert_eq!(
            error.len(),
            3,
            "only code, cause, request_id are public: {body}"
        );
        assert!(error["request_id"].is_string());
        assert!(!body.to_string().contains("private"));
        if cause == "timeout" {
            quarantined += 1;
        }
        assert_eq!(manager.accounting().active_leases, quarantined);
    }
    upstream.abort();
    let providers: serde_json::Value = client
        .get(format!("{base}/providers"))
        .bearer_auth(&admin)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    // Only the config-declared provider exists: drafts left no saved row behind.
    assert!(
        providers["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["source"] == "config" && item["key"] == "config:vad:test"),
        "{providers}"
    );
    assert_eq!(manager.accounting().active_leases, quarantined);
    task.abort();
}
