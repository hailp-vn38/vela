//! Background settings that name a Gateway Model (`gateway:<ref>`): a saved choice stays visible
//! when its row is disabled or loses a tag, a deleted row falls back to the default, and a save
//! that changes nothing keeps the stored refs. Routing still never picks a disabled row.

use std::{path::PathBuf, sync::Arc};

use ::llm_gateway::{GatewayModel, GatewayModelSettings, GatewayModels, ModelRef};
use serde_json::{Value, json};

use crate::{
    app::{AppState, admin_web_token, router_with_state},
    config::AppConfig,
    database::{Database, credentials::CredentialCipher, secrets::SecretResolver},
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
    services::task_flow::DEFAULT_ORCHESTRATOR_PROVIDER_REF,
};

const CLAUDE: &str = "gateway:cc/claude-a";
const CODEX: &str = "gateway:cx/codex-b";

struct Fixture {
    base: String,
    token: String,
    models: GatewayModels,
    server: tokio::task::JoinHandle<()>,
    temp: PathBuf,
}

async fn fixture() -> Fixture {
    let temp =
        std::env::temp_dir().join(format!("admin-gateway-settings-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp).unwrap();
    let config: AppConfig = toml::from_str(&format!(
        "[server]\nbind='127.0.0.1:0'\npublic_ws_url='ws://127.0.0.1:0/voice/v1/'\n[database]\nurl='sqlite://{}?mode=rwc'\n[api]\nenabled=true\njwt_secret='gateway-settings-test-jwt-signing-secret-0123456789'\n",
        temp.join("server.db").display()
    ))
    .unwrap();
    let database = Database::connect(&config.database).await.unwrap();
    let pool = database.pool().clone();
    let resolver: Arc<dyn SecretResolver> = Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap());
    let state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config.clone(),
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        resolver,
        RuntimeLifecycle::from_config(&config),
    );
    admin_web_token::seed_default_admin_password(&pool).await;
    let router = router_with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/admin", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let token = admin_web_token::admin_web_token(
        &reqwest::Client::new(),
        base.trim_end_matches("/api/admin"),
    )
    .await;
    Fixture {
        base,
        token,
        models: GatewayModels::new(Some(pool)),
        server,
        temp,
    }
}

fn row(model: &str, enabled: bool, tags: &[&str]) -> GatewayModelSettings {
    GatewayModelSettings {
        enabled,
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        ..GatewayModelSettings::new(ModelRef::parse(model).unwrap(), model.to_owned())
    }
}

async fn create(fx: &Fixture, model: &str, tags: &[&str]) -> GatewayModel {
    fx.models.create(row(model, true, tags)).await.unwrap()
}

async fn get_settings(fx: &Fixture) -> Value {
    reqwest::Client::new()
        .get(format!("{}/background/settings", fx.base))
        .bearer_auth(&fx.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn save(fx: &Fixture, revision: i64, orchestrator: &str, worker: &str) -> reqwest::Response {
    reqwest::Client::new()
        .put(format!("{}/background/settings", fx.base))
        .bearer_auth(&fx.token)
        .header("if-match", format!("\"{revision}\""))
        .json(&json!({
            "enabled": true,
            "orchestrator_llm_provider": orchestrator,
            "worker_llm_provider": worker,
        }))
        .send()
        .await
        .unwrap()
}

fn provider_entry<'a>(settings: &'a Value, reference: &str) -> Option<&'a Value> {
    settings["llm_providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["ref"] == reference)
}

#[tokio::test]
async fn a_disabled_gateway_choice_stays_saved_and_is_marked_disabled() {
    let fx = fixture().await;
    let claude = create(&fx, "cc/claude-a", &["chat"]).await;
    let revision = get_settings(&fx).await["revision"].as_i64().unwrap();
    assert_eq!(
        save(&fx, revision, CLAUDE, CLAUDE).await.status(),
        reqwest::StatusCode::OK
    );
    fx.models
        .update(claude.id, row("cc/claude-a", false, &["chat"]))
        .await
        .unwrap();

    let settings = get_settings(&fx).await;

    assert_eq!(settings["orchestrator_llm_provider"], CLAUDE);
    assert_eq!(settings["worker_llm_provider"], CLAUDE);
    assert_eq!(provider_entry(&settings, CLAUDE).unwrap()["disabled"], true);
    let _ = std::fs::remove_dir_all(&fx.temp);
    fx.server.abort();
}

#[tokio::test]
async fn an_unchanged_save_keeps_a_disabled_choice_instead_of_the_default() {
    let fx = fixture().await;
    let claude = create(&fx, "cc/claude-a", &["chat"]).await;
    let revision = get_settings(&fx).await["revision"].as_i64().unwrap();
    save(&fx, revision, CLAUDE, CLAUDE).await;
    fx.models
        .update(claude.id, row("cc/claude-a", false, &["chat"]))
        .await
        .unwrap();
    let revision = get_settings(&fx).await["revision"].as_i64().unwrap();

    let response = save(&fx, revision, CLAUDE, CLAUDE).await;

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let settings: Value = response.json().await.unwrap();
    assert_eq!(settings["orchestrator_llm_provider"], CLAUDE);
    assert_eq!(settings["worker_llm_provider"], CLAUDE);
    let _ = std::fs::remove_dir_all(&fx.temp);
    fx.server.abort();
}

#[tokio::test]
async fn a_saved_choice_that_lost_the_chat_tag_is_still_shown() {
    let fx = fixture().await;
    let codex = create(&fx, "cx/codex-b", &["chat"]).await;
    let revision = get_settings(&fx).await["revision"].as_i64().unwrap();
    save(&fx, revision, DEFAULT_ORCHESTRATOR_PROVIDER_REF, CODEX).await;
    fx.models
        .update(codex.id, row("cx/codex-b", true, &["vision"]))
        .await
        .unwrap();

    let settings = get_settings(&fx).await;

    assert_eq!(settings["worker_llm_provider"], CODEX);
    assert_eq!(
        provider_entry(&settings, CODEX).unwrap()["disabled"],
        Value::Null
    );
    let _ = std::fs::remove_dir_all(&fx.temp);
    fx.server.abort();
}

#[tokio::test]
async fn a_deleted_choice_falls_back_to_the_default() {
    let fx = fixture().await;
    let claude = create(&fx, "cc/claude-a", &["chat"]).await;
    let revision = get_settings(&fx).await["revision"].as_i64().unwrap();
    save(&fx, revision, CLAUDE, DEFAULT_ORCHESTRATOR_PROVIDER_REF).await;
    fx.models.delete(claude.id).await.unwrap();

    let settings = get_settings(&fx).await;

    assert_eq!(
        settings["orchestrator_llm_provider"],
        DEFAULT_ORCHESTRATOR_PROVIDER_REF
    );
    assert!(provider_entry(&settings, CLAUDE).is_none());
    let _ = std::fs::remove_dir_all(&fx.temp);
    fx.server.abort();
}

#[tokio::test]
async fn a_disabled_model_stays_on_an_agent_while_routing_uses_the_default() {
    let fx = fixture().await;
    let claude = create(&fx, "cc/claude-a", &["chat"]).await;
    let revision = get_settings(&fx).await["revision"].as_i64().unwrap();
    let response = reqwest::Client::new()
        .put(format!("{}/background/settings", fx.base))
        .bearer_auth(&fx.token)
        .header("if-match", format!("\"{revision}\""))
        .json(&json!({
            "enabled": true,
            "agents": { "media_creator": { "provider_ref": CLAUDE } },
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    fx.models
        .update(claude.id, row("cc/claude-a", false, &["chat"]))
        .await
        .unwrap();

    let settings = get_settings(&fx).await;
    let agent = settings["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|agent| agent["id"] == "media_creator")
        .unwrap();

    assert_eq!(agent["provider_ref"], CLAUDE);
    assert_eq!(
        agent["effective_provider_ref"],
        DEFAULT_ORCHESTRATOR_PROVIDER_REF
    );
    let _ = std::fs::remove_dir_all(&fx.temp);
    fx.server.abort();
}
