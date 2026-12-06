//! Admin knowledge keeps `wiki/index.md` current on its own and sees pages written by the flow
//! engine behind its back.

use crate::app::admin_web_token;
use crate::{
    app::{AppState, router_with_state},
    config::AppConfig,
    providers::ProviderSet,
    services::task_flow::sources_watch::{scan_once, snapshot_vault},
};
use reqwest::StatusCode;
use serde_json::Value;
use std::sync::Arc;

struct Fixture {
    base: String,
    token: String,
    vault: std::path::PathBuf,
    temp_root: std::path::PathBuf,
    wiki: wiki::Wiki,
    engine: Arc<llm_wiki::WikiEngine>,
    server: tokio::task::JoinHandle<()>,
}

async fn fixture() -> Fixture {
    let temp_root =
        std::env::temp_dir().join(format!("knowledge-vault-sync-{}", uuid::Uuid::new_v4()));
    let vault = temp_root.join("vault");
    std::fs::create_dir_all(&temp_root).unwrap();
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
    config.wiki.vault_dir = vault.clone();
    config.database.url = format!(
        "sqlite://{}?mode=rwc",
        temp_root.join("server.db").display()
    );
    let database = crate::database::Database::connect(&config.database)
        .await
        .unwrap();
    let engine = Arc::new(llm_wiki::WikiEngine::open(&vault).unwrap());
    let mut state = AppState::from_provider_set_with_database(
        config,
        Arc::new(ProviderSet::unavailable()),
        Some(database),
    );
    state.flow_wiki_engine = Some(Arc::clone(&engine));
    let wiki = state.get_or_init_wiki().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    admin_web_token::seed_default_admin_password(state.database.as_ref().unwrap().pool()).await;
    let router = router_with_state(state);
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    let base = format!("http://{addr}/api/admin");
    let token = admin_web_token::admin_web_token(
        &reqwest::Client::new(),
        base.trim_end_matches("/api/admin"),
    )
    .await;
    Fixture {
        base,
        token,
        vault,
        temp_root,
        wiki,
        engine,
        server,
    }
}

#[tokio::test]
async fn admin_write_page_updates_index_md_without_extra_call() {
    let fx = fixture().await;
    let created = reqwest::Client::new()
        .post(format!("{}/knowledge/pages", fx.base))
        .bearer_auth(&fx.token)
        .json(&serde_json::json!({
            "title": "Quokka Habitat",
            "body": "Quokkas live on Rottnest Island.",
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);

    let index = std::fs::read_to_string(fx.vault.join("wiki/index.md")).unwrap();
    assert!(index.contains("quokka-habitat"), "index.md: {index}");

    fx.server.abort();
    let _ = std::fs::remove_dir_all(fx.temp_root);
}

#[tokio::test]
async fn flow_written_page_reaches_admin_search() {
    let fx = fixture().await;
    let baseline = snapshot_vault(&fx.vault);

    // The flow agent writes behind `wiki`'s back.
    let page = fx.vault.join("wiki/concepts/flow-written.md");
    std::fs::create_dir_all(page.parent().unwrap()).unwrap();
    std::fs::write(
        &page,
        "---\ntitle: Flow Written\n---\n\n# Flow Written\n\nThe axolotl regenerates limbs.\n",
    )
    .unwrap();

    let (_, scanned) = scan_once(&fx.vault, &fx.engine, Some(&fx.wiki), baseline);
    scanned.unwrap();

    let found: Value = reqwest::Client::new()
        .get(format!(
            "{}/knowledge/pages?q=axolotl&space=wiki&mode=lex",
            fx.base
        ))
        .bearer_auth(&fx.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(found["items"][0]["path"], "wiki/concepts/flow-written.md");

    fx.server.abort();
    let _ = std::fs::remove_dir_all(fx.temp_root);
}
