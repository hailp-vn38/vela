use super::harness::*;
use crate::admin_auth::admin_web_token;

#[tokio::test]
async fn background_http_foundation_is_authenticated_and_fails_closed_without_executor() {
    let temp_root = std::env::temp_dir().join(format!("background-http-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_root).unwrap();
    let config: AppConfig = toml::from_str(&format!(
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
jwt_secret = "background-test-jwt-signing-secret-0123456789"
[orchestrator]
store_dir = "{}"
prompts_dir = "{}"
"#,
        temp_root.join("vela.db").display(),
        temp_root.join("orch-store").display(),
        temp_root.join("prompts").display(),
    ))
    .unwrap();
    let router = bootstrap_with_providers(config, Arc::new(ProviderSet::unavailable()))
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let web_token =
        admin_web_token(&reqwest::Client::new(), base.trim_end_matches("/api/admin")).await;
    let client = Client::new();
    assert_eq!(
        client
            .get(format!("{base}/background/settings"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let response = client
        .get(format!("{base}/background/settings"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let settings: Value = response.json().await.unwrap();
    assert_eq!(settings["enabled"], false);
    assert_eq!(settings["revision"], 1);
    let updated = client
        .put(format!("{base}/background/settings"))
        .bearer_auth(&web_token)
        .header("If-Match", "\"1\"")
        .json(&json!({"enabled": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(updated.status(), StatusCode::OK);
    let updated_json: Value = updated.json().await.unwrap();
    assert_eq!(updated_json["enabled"], true);
    assert_eq!(updated_json["revision"], 2);
    let fetched = client
        .get(format!("{base}/background/settings"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(fetched["enabled"], true);
    assert_eq!(fetched["revision"], 2);
    let conflict = client
        .put(format!("{base}/background/settings"))
        .bearer_auth(&web_token)
        .header("If-Match", "\"1\"")
        .json(&json!({"enabled": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(
        conflict.json::<Value>().await.unwrap()["error"]["code"],
        "revision_conflict"
    );
    let response = client
        .post(format!("{base}/jobs"))
        .bearer_auth(&web_token)
        .json(&json!({"goal":"Collect public AI posts"}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        response.json::<Value>().await.unwrap()["error"]["code"],
        "runtime_unavailable"
    );

    // /api/admin/artifacts requires authentication and returns empty catalog when unbacked
    assert_eq!(
        client
            .get(format!("{base}/artifacts"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let artifacts_resp = client
        .get(format!("{base}/artifacts?page=1&page_size=24"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(artifacts_resp.status(), StatusCode::OK);
    let artifacts_json: Value = artifacts_resp.json().await.unwrap();
    assert_eq!(artifacts_json["items"], json!([]));
    assert_eq!(artifacts_json["total"], 0);
    assert_eq!(artifacts_json["summary"]["total_artifacts"], 0);

    server.abort();
}

#[tokio::test]
async fn recipe_job_http_projection_returns_the_recipe_progress_view() {
    let temp_root =
        std::env::temp_dir().join(format!("background-recipe-http-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_root).unwrap();
    let config: AppConfig = toml::from_str(&format!(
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
jwt_secret = "background-test-jwt-signing-secret-0123456789"
[orchestrator]
enabled = true
endpoint = "http://127.0.0.1:9/v1"
api_key = "test-key"
model = "test-model"
store_dir = "{}"
reports_dir = "{}"
work_dir = "{}"
prompts_dir = "{}"
skills_dir = "{}"
[wiki]
vault_dir = "{}"
"#,
        temp_root.join("vela.db").display(),
        temp_root.join("orch-store").display(),
        temp_root.join("reports").display(),
        temp_root.join("work").display(),
        temp_root.join("prompts").display(),
        temp_root.join("skills").display(),
        temp_root.join("wiki").display(),
    ))
    .unwrap();
    let router = bootstrap_with_providers(config, Arc::new(ProviderSet::unavailable()))
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let web_token =
        admin_web_token(&reqwest::Client::new(), base.trim_end_matches("/api/admin")).await;
    let client = Client::new();

    let created = client
        .post(format!("{base}/jobs"))
        .bearer_auth(&web_token)
        .json(&json!({
            "recipe": {
                "id": "playlist_sources",
                "params": {"url":"https://www.youtube.com/playlist?list=PL1"}
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let created: Value = created.json().await.unwrap();
    let expected_progress = created["recipe"]["progress"].clone();
    assert_eq!(created["recipe"]["id"], "playlist_sources");
    assert_eq!(created["recipe"]["version"], 1);
    assert_eq!(
        created["recipe"]["params"]["url"],
        "https://www.youtube.com/playlist?list=PL1"
    );
    assert_eq!(expected_progress["current_step"], 0);

    let list: Value = client
        .get(format!("{base}/jobs"))
        .bearer_auth(&web_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == created["id"])
        .unwrap();
    assert_eq!(item["recipe"]["progress"], expected_progress);

    server.abort();
}

#[tokio::test]
async fn voice_task_submit_rejects_task_delete_and_uses_shared_catalog_specs() {
    use std::time::Duration;
    use vela_server::services::task_flow::VoiceTaskSubmit;

    let handle = VoiceTaskSubmit::unbacked_for_test();
    let defs = handle.tool_definitions();
    assert_eq!(defs.len(), 9);
    assert!(!defs.iter().any(|d| d.name == "task_delete"));

    let rejected = handle
        .execute(
            "task_delete",
            json!({ "task_id": "t-123" }),
            Duration::from_secs(1),
        )
        .await;
    assert_eq!(rejected["isError"], true);
    assert_eq!(rejected["error"]["code"], "invalid_arguments");
}
