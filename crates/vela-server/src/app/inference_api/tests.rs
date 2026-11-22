use crate::{
    app::{AppState, router_with_state},
    config::AppConfig,
    database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::sync::Arc;

struct Harness {
    /// Server root, e.g. `http://127.0.0.1:port`.
    root: String,
    pool: sqlx::SqlitePool,
    web_token: String,
    temp_dir: std::path::PathBuf,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.handle.abort();
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

async fn spawn(inference_api_enabled: bool) -> Harness {
    let temp_dir =
        std::env::temp_dir().join(format!("inference-api-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("inference.db");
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
jwt_secret = "inference-api-test-jwt-signing-secret-0123456789"
inference_api_enabled = {inference_api_enabled}
"#,
        db_path.display()
    );
    let config: AppConfig = toml::from_str(&config_str).unwrap();
    let database = Database::connect(&config.database).await.unwrap();
    let pool = database.pool().clone();
    let resolver: Arc<dyn SecretResolver> = Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap());
    let lifecycle = RuntimeLifecycle::from_config(&config);
    let state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        resolver,
        lifecycle,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    if let Some(database) = state.database.as_ref() {
        crate::app::admin_web_token::seed_default_admin_password(database.pool()).await;
    }
    let router = router_with_state(state);
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let root = format!("http://{addr}");
    let web_token = crate::app::admin_web_token::admin_web_token(
        &reqwest::Client::new(),
        &root,
    )
    .await;
    Harness {
        root,
        pool,
        web_token,
        temp_dir,
        handle,
    }
}

async fn create_key(h: &Harness, name: &str) -> (i64, String) {
    let resp = reqwest::Client::new()
        .post(format!("{}/api/admin/inference-api/keys", h.root))
        .bearer_auth(&h.web_token)
        .json(&json!({ "name": name }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let body: Value = resp.json().await.unwrap();
    (
        body["key"]["id"].as_i64().unwrap(),
        body["secret"].as_str().unwrap().to_owned(),
    )
}

async fn insert_pool_model(
    pool: &sqlx::SqlitePool,
    key: &str,
    config: Value,
    enabled: bool,
) {
    sqlx::query(
        "INSERT INTO providers (key, name, type, adapter, config_json, enabled, revision, created_at, updated_at) \
         VALUES (?, ?, 'llm', 'llm_gateway', ?, ?, 1, 1, 1)",
    )
    .bind(key)
    .bind(key)
    .bind(config.to_string())
    .bind(i64::from(enabled))
    .execute(pool)
    .await
    .unwrap();
}

async fn list_models(h: &Harness, secret: &str) -> (StatusCode, Value) {
    let resp = reqwest::Client::new()
        .get(format!("{}/v1/models", h.root))
        .bearer_auth(secret)
        .send()
        .await
        .unwrap();
    let status = resp.status();
    let body = resp.json::<Value>().await.unwrap_or(Value::Null);
    (status, body)
}

fn model_ids(body: &Value) -> Vec<String> {
    let mut ids: Vec<String> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn flag_off_does_not_mount_v1() {
    let h = spawn(false).await;
    let (_, secret) = create_key(&h, "machine").await;
    let (status, _) = list_models(&h, &secret).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn created_key_lists_only_enabled_chat_pool_models() {
    let h = spawn(true).await;
    insert_pool_model(
        &h.pool,
        "anthropic_chat",
        json!({"gateway_binding": "pool:anthropic", "model": "claude-sonnet-4.5", "tags": ["chat"]}),
        true,
    )
    .await;
    insert_pool_model(
        &h.pool,
        "anthropic_embed",
        json!({"gateway_binding": "pool:anthropic", "model": "embed-1", "tags": ["embedding"]}),
        true,
    )
    .await;
    insert_pool_model(
        &h.pool,
        "anthropic_off",
        json!({"gateway_binding": "pool:anthropic", "model": "old", "tags": ["chat"]}),
        false,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let (status, body) = list_models(&h, &secret).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["object"], "list");
    assert_eq!(model_ids(&body), vec!["anthropic/claude-sonnet-4.5"]);
    assert_eq!(body["data"][0]["object"], "model");
    assert_eq!(body["data"][0]["owned_by"], "anthropic");
}

#[tokio::test]
async fn auth_missing_wrong_or_duplicate_bearer_is_401_openai_error() {
    let h = spawn(true).await;
    let (_, secret) = create_key(&h, "machine").await;
    let client = reqwest::Client::new();
    let url = format!("{}/v1/models", h.root);

    let missing = client.get(&url).send().await.unwrap();
    let wrong = client.get(&url).bearer_auth("vela-sk-nope").send().await.unwrap();
    let duplicate = client
        .get(&url)
        .header("Authorization", format!("Bearer {secret}"))
        .header("Authorization", format!("Bearer {secret}"))
        .send()
        .await
        .unwrap();
    for resp in [missing, wrong, duplicate] {
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert!(resp.headers().get("x-request-id").is_some());
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["error"]["type"], "authentication_error");
        assert_eq!(body["error"]["code"], "invalid_api_key");
        assert!(body["error"]["message"].is_string());
    }
}

#[tokio::test]
async fn get_model_by_id_returns_entry_or_model_not_found() {
    let h = spawn(true).await;
    insert_pool_model(
        &h.pool,
        "gemini_chat",
        json!({"gateway_binding": "pool:gemini", "model": "gemini-2.5-pro", "tags": ["chat"]}),
        true,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let client = reqwest::Client::new();
    let ok = client
        .get(format!("{}/v1/models/gemini/gemini-2.5-pro", h.root))
        .bearer_auth(&secret)
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let body: Value = ok.json().await.unwrap();
    assert_eq!(body["id"], "gemini/gemini-2.5-pro");

    let missing = client
        .get(format!("{}/v1/models/gemini/nope", h.root))
        .bearer_auth(&secret)
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let body: Value = missing.json().await.unwrap();
    assert_eq!(body["error"]["code"], "model_not_found");
}

#[tokio::test]
async fn c4_disabled_or_revoked_key_is_rejected_on_next_request() {
    let h = spawn(true).await;
    let client = reqwest::Client::new();
    let (key_id, secret) = create_key(&h, "machine").await;
    assert_eq!(list_models(&h, &secret).await.0, StatusCode::OK);

    let disabled = client
        .patch(format!("{}/api/admin/inference-api/keys/{key_id}", h.root))
        .bearer_auth(&h.web_token)
        .header("If-Match", "\"1\"")
        .json(&json!({ "enabled": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(disabled.status(), StatusCode::OK);
    assert_eq!(list_models(&h, &secret).await.0, StatusCode::UNAUTHORIZED);

    let (rev_key_id, rev_secret) = create_key(&h, "second").await;
    let revoke = client
        .delete(format!("{}/api/admin/inference-api/keys/{rev_key_id}", h.root))
        .bearer_auth(&h.web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(revoke.status(), StatusCode::NO_CONTENT);
    assert_eq!(list_models(&h, &rev_secret).await.0, StatusCode::UNAUTHORIZED);

    let again = client
        .delete(format!("{}/api/admin/inference-api/keys/{rev_key_id}", h.root))
        .bearer_auth(&h.web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::NO_CONTENT);

    let patch_revoked = client
        .patch(format!("{}/api/admin/inference-api/keys/{rev_key_id}", h.root))
        .bearer_auth(&h.web_token)
        .header("If-Match", "\"2\"")
        .json(&json!({ "enabled": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(patch_revoked.status(), StatusCode::CONFLICT);
    let body: Value = patch_revoked.json().await.unwrap();
    assert_eq!(body["error"]["code"], "key_revoked");
}

#[tokio::test]
async fn patch_with_stale_revision_is_409() {
    let h = spawn(true).await;
    let client = reqwest::Client::new();
    let (key_id, _) = create_key(&h, "machine").await;
    let resp = client
        .patch(format!("{}/api/admin/inference-api/keys/{key_id}", h.root))
        .bearer_auth(&h.web_token)
        .header("If-Match", "\"7\"")
        .json(&json!({ "name": "renamed" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["code"], "revision_conflict");
}

#[tokio::test]
async fn c5_catalog_follows_direct_provider_update() {
    let h = spawn(true).await;
    insert_pool_model(
        &h.pool,
        "openai_codex_chat",
        json!({"gateway_binding": "pool:openai_codex", "model": "gpt-5", "tags": ["chat"]}),
        true,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let (_, body) = list_models(&h, &secret).await;
    assert_eq!(model_ids(&body), vec!["openai_codex/gpt-5"]);

    // Changed behind the gateway's back, as the shared Providers page does: disable and bump revision.
    sqlx::query("UPDATE providers SET enabled = 0, revision = revision + 1, updated_at = 2 WHERE key = 'openai_codex_chat'")
        .execute(&h.pool)
        .await
        .unwrap();
    let (_, body) = list_models(&h, &secret).await;
    assert!(model_ids(&body).is_empty());

    insert_pool_model(
        &h.pool,
        "gemini_new",
        json!({"gateway_binding": "pool:gemini", "model": "gemini-2.5-flash", "tags": ["chat"]}),
        true,
    )
    .await;
    let (_, body) = list_models(&h, &secret).await;
    assert_eq!(model_ids(&body), vec!["gemini/gemini-2.5-flash"]);
}

#[tokio::test]
async fn c5_catalog_follows_raw_tag_edit_without_revision_bump() {
    let h = spawn(true).await;
    insert_pool_model(
        &h.pool,
        "openai_codex_chat",
        json!({"gateway_binding": "pool:openai_codex", "model": "gpt-5", "tags": ["chat"]}),
        true,
    )
    .await;
    let (_, secret) = create_key(&h, "machine").await;
    let (_, body) = list_models(&h, &secret).await;
    assert_eq!(model_ids(&body), vec!["openai_codex/gpt-5"]);

    sqlx::query("UPDATE providers SET config_json = ? WHERE key = 'openai_codex_chat'")
        .bind(json!({"gateway_binding": "pool:openai_codex", "model": "gpt-5", "tags": ["embedding"]}).to_string())
        .execute(&h.pool)
        .await
        .unwrap();
    let (_, body) = list_models(&h, &secret).await;
    assert!(model_ids(&body).is_empty());
}

#[tokio::test]
async fn c7_secret_is_returned_only_by_create() {
    let h = spawn(true).await;
    let client = reqwest::Client::new();
    let (key_id, secret) = create_key(&h, "machine").await;

    let list = client
        .get(format!("{}/api/admin/inference-api/keys", h.root))
        .bearer_auth(&h.web_token)
        .send()
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let text = list.text().await.unwrap();
    assert!(!text.contains(&secret));
    assert!(!text.contains("secret"));
    assert!(!text.contains("key_hash"));

    let patch = client
        .patch(format!("{}/api/admin/inference-api/keys/{key_id}", h.root))
        .bearer_auth(&h.web_token)
        .header("If-Match", "\"1\"")
        .json(&json!({ "name": "renamed" }))
        .send()
        .await
        .unwrap();
    assert!(!patch.text().await.unwrap().contains(&secret));

    let audit: Vec<(String,)> = sqlx::query_as("SELECT COALESCE(action, '') || ' ' || resource_type FROM admin_audit_events")
        .fetch_all(&h.pool)
        .await
        .unwrap();
    assert!(audit.iter().any(|(row,)| row == "create inference_api_key"));
    let dump: String = sqlx::query_scalar(
        "SELECT group_concat(COALESCE(request_id, '') || resource_type || COALESCE(action, ''), ' ') FROM admin_audit_events",
    )
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert!(!dump.contains(&secret));

    let stored: Vec<(String,)> = sqlx::query_as("SELECT key_prefix FROM inference_api_keys")
        .fetch_all(&h.pool)
        .await
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, &secret[..12]);
}
