//! The review routes settle the reviews the Wiki auto-flow handed to a person.

use std::sync::Arc;

use ::llm_gateway::{GatewayModelSettings, GatewayModels, ModelRef};
use reqwest::{Client, StatusCode};
use serde_json::Value;

use crate::{
    app::{AppState, admin_web_token, router_with_state},
    config::AppConfig,
    database::{
        Database,
        credentials::CredentialCipher,
        wiki_reviews::{Finding, FindingKind, WikiReviews},
    },
    lifecycle::RuntimeLifecycle,
    providers::ProviderSet,
    services::task_flow::{
        LlmObservers, TaskMemoryAccess, init_from_app_config_with_catalog_and_observers,
        resolve_llm_provider_catalog,
    },
};

const KEPT: &str = "sources/trading/smc/kept.md";
const REPAIRED: &str = "sources/trading/smc/repaired.md";

async fn needs_attention(reviews: &WikiReviews, source: &str) {
    let finding = Finding {
        kind: FindingKind::Wrong,
        page: "wiki/concepts/risk.md".into(),
        quote: "Risk is 5% per trade.".into(),
        detail: "Should be 1%.".into(),
    };
    reviews.queue(source, "hash", false).await.unwrap();
    for _ in 0..2 {
        reviews
            .submit(source, (1, 1), std::slice::from_ref(&finding))
            .await
            .unwrap();
        reviews.repair_started(source).await.unwrap();
    }
}

#[tokio::test]
async fn an_operator_lists_accepts_and_rejects_reviews() {
    let temp = tempfile::tempdir().unwrap();
    let mut config: AppConfig = toml::from_str(&format!(
        "[server]\nbind='127.0.0.1:0'\npublic_ws_url='ws://127.0.0.1:0/voice/v1/'\n[database]\nurl='sqlite://{}?mode=rwc'\n[api]\nenabled=true\njwt_secret='wiki-review-test-jwt-signing-secret-0123456789'\n",
        temp.path().join("server.db").display()
    ))
    .unwrap();
    config.orchestrator.enabled = true;
    config.orchestrator.store_dir = temp.path().join("store");
    config.orchestrator.reports_dir = temp.path().join("reports");
    config.orchestrator.work_dir = temp.path().join("work");
    config.orchestrator.prompts_dir = temp.path().join("prompts");
    config.orchestrator.skills_dir = Some(temp.path().join("skills"));
    config.wiki.enabled = true;
    config.wiki.vault_dir = temp.path().join("wiki");
    let database = Database::connect(&config.database).await.unwrap();
    let pool = database.pool().clone();
    GatewayModels::new(Some(pool.clone()))
        .create(GatewayModelSettings {
            enabled: true,
            tags: vec!["chat".to_owned()],
            ..GatewayModelSettings::new(ModelRef::parse("cc/claude-a").unwrap(), "a".to_owned())
        })
        .await
        .unwrap();
    let reviews = WikiReviews::new(pool.clone());
    needs_attention(&reviews, KEPT).await;
    needs_attention(&reviews, REPAIRED).await;

    let mut state = AppState::from_provider_set_with_database_resolver_and_shutdown(
        config.clone(),
        Arc::new(ProviderSet::unavailable()),
        Some(database),
        Arc::new(CredentialCipher::new(1, &[9u8; 32]).unwrap()),
        RuntimeLifecycle::from_config(&config),
    );
    let memory = TaskMemoryAccess {
        core: None,
        database: state.database.clone(),
    };
    let catalog = resolve_llm_provider_catalog(&state.task_flow()).await;
    let runtime = init_from_app_config_with_catalog_and_observers(
        &config,
        &catalog,
        memory,
        LlmObservers::default(),
        state.get_or_init_wiki(),
    )
    .await
    .unwrap();
    let autoflow = runtime.autoflow.clone().unwrap();
    state.background.orchestrator = runtime.orchestrator;
    state.background.autoflow = runtime.autoflow;
    admin_web_token::seed_default_admin_password(&pool).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let router = router_with_state(state);
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = Client::new();
    let token = admin_web_token::admin_web_token(&client, &origin).await;
    let base = format!("{origin}/api/admin/knowledge/reviews");
    let url = |source: &str, action: &str| format!("{base}/{}{action}", source.replace('/', "%2F"));
    let post = |url: String| client.post(url).bearer_auth(&token).send();
    let get = |url: String| client.get(url).bearer_auth(&token).send();

    let listed: Value = get(base.clone()).await.unwrap().json().await.unwrap();
    let items = listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("{listed}"));
    assert_eq!(items.len(), 2, "{listed}");
    assert_eq!(items[0]["findings"][0]["detail"], "Should be 1%.");

    let accepted = post(url(KEPT, "/approve")).await.unwrap();
    assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
    let again = post(url(KEPT, "/approve")).await.unwrap();
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
    let one: Value = get(url(KEPT, "")).await.unwrap().json().await.unwrap();
    assert_eq!(one["state"], "accepted");

    let rejected = post(url(REPAIRED, "/reject")).await.unwrap();
    assert_eq!(rejected.status(), StatusCode::NO_CONTENT);
    let one: Value = get(url(REPAIRED, "")).await.unwrap().json().await.unwrap();
    // The source is not in this vault, so the auto-flow leaves the repair waiting.
    assert_eq!(
        (&one["state"], &one["repairs"]),
        (&"repair".into(), &0.into())
    );

    let listed: Value = get(base.clone()).await.unwrap().json().await.unwrap();
    assert_eq!(listed["items"], Value::Array(vec![]));
    autoflow.shutdown().await;
    server.abort();
}
