//! Web-managed sync settings: deploy key, validation, save and disable.

use crate::app::admin_web_token;
use crate::{
    app::{AppState, router_with_state},
    config::AppConfig,
    providers::ProviderSet,
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::sync::Arc;

async fn web_managed_server() -> (
    String,
    String,
    tempfile::TempDir,
    tokio::task::JoinHandle<()>,
) {
    let temp = tempfile::tempdir().unwrap();
    let mut config: AppConfig = toml::from_str(
        r#"
[server]
bind = "127.0.0.1:0"
public_ws_url = "ws://127.0.0.1:0/voice/v1/"
[provider_defaults]
vad = "test"
asr = "test"
llm = "test"
tts = "test"
[api]
enabled = true
jwt_secret = "knowledge-test-jwt-signing-secret-0123456789"
"#,
    )
    .unwrap();
    config.wiki.enabled = true;
    config.wiki.vault_dir = temp.path().join("vault");
    config.orchestrator.store_dir = temp.path().join("store");
    config.database.url = format!(
        "sqlite://{}?mode=rwc",
        temp.path().join("server.db").display()
    );
    let database = crate::database::Database::connect(&config.database)
        .await
        .unwrap();
    admin_web_token::seed_default_admin_password(database.pool()).await;
    let state = AppState::from_provider_set_with_database(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = router_with_state(state);
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let token =
        admin_web_token::admin_web_token(&reqwest::Client::new(), &format!("http://{address}"))
            .await;
    (format!("http://{address}/api/admin"), token, temp, handle)
}

fn settings(remote_url: &str, auto: bool) -> Value {
    json!({ "remote_url": remote_url, "branch": "main", "auto": auto, "interval_min": 10 })
}

async fn error_code(response: reqwest::Response) -> String {
    response.json::<Value>().await.unwrap()["error"]["code"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn web_generates_a_deploy_key_then_saves_github_settings() {
    let (base, token, temp, handle) = web_managed_server().await;
    let client = reqwest::Client::new();
    let sync = format!("{base}/knowledge/sync");

    let initial: Value = client
        .get(&sync)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(initial["configuration"]["managed_by_config"], false);
    assert_eq!(initial["deploy_key"], Value::Null);

    let unsupported = client
        .put(&sync)
        .bearer_auth(&token)
        .json(&settings("https://github.com/owner/repo.git", true))
        .send()
        .await
        .unwrap();
    assert_eq!(unsupported.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error_code(unsupported).await, "sync_unsupported_remote");

    let no_key = client
        .put(&sync)
        .bearer_auth(&token)
        .json(&settings("git@github.com:owner/repo.git", true))
        .send()
        .await
        .unwrap();
    assert_eq!(no_key.status(), StatusCode::BAD_REQUEST);
    assert_eq!(error_code(no_key).await, "sync_deploy_key_missing");

    let deploy_key = format!("{sync}/deploy-key");
    let created = client
        .post(&deploy_key)
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    if created.status() == StatusCode::SERVICE_UNAVAILABLE {
        eprintln!("skipping: ssh-keygen is not installed");
        handle.abort();
        return;
    }
    assert_eq!(created.status(), StatusCode::OK);
    let created: Value = created.json().await.unwrap();
    let public_key = created["public_key"].as_str().unwrap().to_string();
    assert!(public_key.starts_with("ssh-ed25519 "));
    assert!(!created.to_string().contains("PRIVATE"));

    let again = client
        .post(&deploy_key)
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::CONFLICT);
    assert_eq!(error_code(again).await, "deploy_key_exists");

    let saved = client
        .put(&sync)
        .bearer_auth(&token)
        .json(&settings("git@github.com:owner/repo.git", false))
        .send()
        .await
        .unwrap();
    assert_eq!(saved.status(), StatusCode::OK);
    assert_eq!(
        saved.json::<Value>().await.unwrap()["status"],
        json!({"type":"disabled","reason":"not_configured"})
    );
    assert!(
        temp.path()
            .join("wiki-sync/wiki_sync_settings.json")
            .is_file()
    );

    let view: Value = client
        .get(&sync)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        view["configuration"]["remote_url"],
        "git@github.com:owner/repo.git"
    );
    assert_eq!(view["configuration"]["interval_min"], 10);
    assert_eq!(view["deploy_key"]["public_key"], public_key);
    assert!(!view.to_string().contains("deploy_key\":\"/"));

    let disabled = client
        .delete(&sync)
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::NO_CONTENT);
    handle.abort();
}
